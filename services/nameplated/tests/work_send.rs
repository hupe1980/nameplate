//! The sender against a stand-in on this machine: two workers, every request taken exactly
//! once with its Idempotency-Key and a client-credentials token, a refused token asked for
//! again, a 503 tried again, a 422 kept as the receiver's reason, a 409 (REF-4: still being
//! processed) waited for, never taken as a refusal.
//! [008-auftraege/SR-007] [008-auftraege/SR-008] [010-nachweis/SR-001] [010-nachweis/SR-002]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use jiff::civil::Date;
use nameplate_core::plan::{Month, PlanSettings, Reason};
use nameplate_service::health::Readiness;
use nameplate_service::shutdown::Shutdown;
use nameplated::delivery::Backoff;
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::plans::PlanRef;
use nameplated::work_send::{self, Sender};
use serde_json::{Value, json};

#[derive(Default)]
struct StandIn {
    grants: Mutex<u32>,
    /// Every POST's key and the token it carried.
    posts: Mutex<Vec<(String, String)>>,
    /// Keys taken (2xx).
    taken: Mutex<HashMap<String, u32>>,
    refuse_first_token: Mutex<bool>,
    unavailable_once: Mutex<Option<String>>,
    reject: Mutex<Option<String>>,
    /// Answered 409 with `Retry-After`: the key, how often (`u32::MAX`: always), the seconds.
    busy: Mutex<Option<(String, u32, &'static str)>>,
}

async fn token(State(s): State<Arc<StandIn>>, headers: HeaderMap, body: String) -> Response {
    assert!(body.contains("grant_type=client_credentials"), "{body}");
    assert!(body.contains("scope=work.write"), "{body}");
    assert!(headers.get("authorization").unwrap().to_str().unwrap().starts_with("Basic "));
    let mut g = s.grants.lock().unwrap();
    *g += 1;
    Json(json!({"access_token": format!("t{g}"), "token_type": "Bearer", "expires_in": 3600})).into_response()
}

async fn work(State(s): State<Arc<StandIn>>, headers: HeaderMap, Json(doc): Json<Value>) -> Response {
    let key = headers.get("idempotency-key").unwrap().to_str().unwrap().to_owned();
    assert_eq!(doc["client_reference"], key.as_str(), "the key is the client_reference");
    let bearer =
        headers.get("authorization").unwrap().to_str().unwrap().trim_start_matches("Bearer ").to_owned();
    s.posts.lock().unwrap().push((key.clone(), bearer.clone()));
    if std::mem::take(&mut *s.refuse_first_token.lock().unwrap()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if s.unavailable_once.lock().unwrap().as_deref() == Some(&key) {
        *s.unavailable_once.lock().unwrap() = None;
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if let Some((busy, left, after)) = s.busy.lock().unwrap().as_mut()
        && *busy == key
        && *left > 0
    {
        *left -= 1;
        return (
            StatusCode::CONFLICT,
            [("retry-after", *after)],
            Json(json!({"type": "about:blank", "title": "Conflict", "detail": "wird noch bearbeitet"})),
        )
            .into_response();
    }
    if s.reject.lock().unwrap().as_deref() == Some(&key) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"type": "about:blank", "title": "Unprocessable", "detail": "Zähler\nunbekannt"})),
        )
            .into_response();
    }
    *s.taken.lock().unwrap().entry(key.clone()).or_default() += 1;
    (StatusCode::CREATED, Json(json!({"id": format!("wo-{}", key.rsplit('/').next().unwrap())})))
        .into_response()
}

#[tokio::test]
async fn every_ready_request_is_taken_exactly_once() {
    let db = db_or_skip!();
    let on: Date = "2026-11-02".parse().unwrap();
    let mut e = generate(Plan { scale: 1, seed: 11, on });
    e.devices.truncate(2_000);
    load(&db.store, &e).await.unwrap();
    let draft = db
        .store
        .save_plan(
            None,
            PlanSettings {
                title: "Strom 2027".into(),
                reason: Reason::Turnuswechsel,
                scope: "sparte:strom frist:..2028".into(),
                start: Month::parse("2026-12").unwrap(),
                capacity: 200,
                compare: None,
                bundle: true,
                target: None,
                notice: None,
            },
        )
        .await
        .unwrap();
    let plan = db.store.commit_plan(PlanRef::Id(draft.id), "fh", on).await.unwrap();
    let references: Vec<String> =
        sqlx::query_scalar("SELECT reference FROM work_request WHERE plan_id = $1 ORDER BY visit, part")
            .bind(plan.id)
            .fetch_all(db.store.pool())
            .await
            .unwrap();
    assert!(references.len() >= 3, "{}", references.len());

    let stand_in = Arc::new(StandIn {
        refuse_first_token: Mutex::new(true),
        unavailable_once: Mutex::new(Some(references[1].clone())),
        reject: Mutex::new(Some(references[2].clone())),
        busy: Mutex::new(Some((references[0].clone(), 1, "0"))),
        ..StandIn::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route("/token", axum::routing::post(token))
        .route("/work", axum::routing::post(work))
        .with_state(stand_in.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let sender = Sender {
        url: format!("http://{addr}/work").parse().unwrap(),
        token_url: format!("http://{addr}/token").parse().unwrap(),
        client_id: "nameplate".into(),
        client_secret: nameplate_service::config::Secret::new("s3cr3t"),
        scope: Some("work.write".into()),
        backoff: Backoff { first: Duration::from_millis(20), cap: Duration::from_millis(50) },
    };
    let shutdown = Shutdown::new();
    for _ in 0..2 {
        work_send::spawn(db.store.clone(), sender.clone(), Readiness::new(), shutdown.clone());
    }
    for _ in 0..1_500 {
        let ready: i64 = sqlx::query_scalar("SELECT count(*) FROM work_request WHERE state = 'ready'")
            .fetch_one(db.store.pool())
            .await
            .unwrap();
        if ready == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    shutdown.stop();

    let taken = stand_in.taken.lock().unwrap().clone();
    assert_eq!(taken.len(), references.len() - 1, "all but the rejected one");
    assert!(taken.values().all(|n| *n == 1), "each exactly once: {taken:?}");
    // One token per worker, one more after the refusal; a refused token is not used again.
    assert_eq!(*stand_in.grants.lock().unwrap(), 3);
    let posts = stand_in.posts.lock().unwrap().clone();
    let refused = &posts[0].1;
    assert_eq!(posts.iter().filter(|(_, t)| t == refused).count(), 1);
    let row = |r: &str| {
        sqlx::query_as::<_, (String, Option<String>, Option<String>, i32)>(
            "SELECT state, reason, work_order, attempts FROM work_request WHERE reference = $1",
        )
        .bind(r.to_owned())
        .fetch_one(db.store.pool())
    };
    let (state, reason, ..) = row(&references[2]).await.unwrap();
    assert_eq!((state.as_str(), reason.as_deref()), ("rejected", Some("Zähler unbekannt")));
    let (state, _, work_order, attempts) = row(&references[1]).await.unwrap();
    assert_eq!(state, "sent");
    assert_eq!(attempts, 0, "reset once sent");
    assert!(work_order.unwrap().starts_with("wo-"));
    let (state, reason, work_order, _) = row(&references[0]).await.unwrap();
    assert_eq!((state.as_str(), reason), ("sent", None), "a 409 is waited for, not a refusal");
    assert!(work_order.unwrap().starts_with("wo-"));
}

/// A receiver busy with one request forever holds back nothing else, and its `Retry-After`
/// sets the next attempt.
#[tokio::test]
async fn a_busy_request_waits_and_holds_back_no_other() {
    let db = db_or_skip!();
    let on: Date = "2026-11-02".parse().unwrap();
    let mut e = generate(Plan { scale: 1, seed: 12, on });
    e.devices.truncate(800);
    load(&db.store, &e).await.unwrap();
    let draft = db
        .store
        .save_plan(
            None,
            PlanSettings {
                title: "Strom 2027".into(),
                reason: Reason::Turnuswechsel,
                scope: "sparte:strom frist:..2028".into(),
                start: Month::parse("2026-12").unwrap(),
                capacity: 200,
                compare: None,
                bundle: true,
                target: None,
                notice: None,
            },
        )
        .await
        .unwrap();
    let plan = db.store.commit_plan(PlanRef::Id(draft.id), "fh", on).await.unwrap();
    let references: Vec<String> =
        sqlx::query_scalar("SELECT reference FROM work_request WHERE plan_id = $1 ORDER BY visit, part")
            .bind(plan.id)
            .fetch_all(db.store.pool())
            .await
            .unwrap();
    assert!(references.len() >= 2, "{}", references.len());
    let busy = references[0].clone();
    let stand_in =
        Arc::new(StandIn { busy: Mutex::new(Some((busy.clone(), u32::MAX, "30"))), ..StandIn::default() });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route("/token", axum::routing::post(token))
        .route("/work", axum::routing::post(work))
        .with_state(stand_in.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let sender = Sender {
        url: format!("http://{addr}/work").parse().unwrap(),
        token_url: format!("http://{addr}/token").parse().unwrap(),
        client_id: "nameplate".into(),
        client_secret: nameplate_service::config::Secret::new("s3cr3t"),
        scope: Some("work.write".into()),
        backoff: Backoff { first: Duration::from_millis(20), cap: Duration::from_millis(50) },
    };
    let shutdown = Shutdown::new();
    work_send::spawn(db.store.clone(), sender, Readiness::new(), shutdown.clone());
    for _ in 0..1_500 {
        let ready: i64 = sqlx::query_scalar("SELECT count(*) FROM work_request WHERE state = 'ready'")
            .fetch_one(db.store.pool())
            .await
            .unwrap();
        if ready == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Long enough for a 50 ms backoff to come round many times, far short of 30 s.
    tokio::time::sleep(Duration::from_millis(300)).await;
    shutdown.stop();

    let (state, attempts, error, wait): (String, i32, Option<String>, f64) = sqlx::query_as(
        "SELECT state, attempts, last_error, extract(epoch FROM next_attempt - now())::float8          FROM work_request WHERE reference = $1",
    )
    .bind(&busy)
    .fetch_one(db.store.pool())
    .await
    .unwrap();
    assert_eq!((state.as_str(), attempts), ("ready", 1), "asked once, then waits its Retry-After");
    assert_eq!(error.as_deref(), Some("HTTP 409: wird noch bearbeitet"));
    assert!(wait > 25.0, "next attempt in {wait} s");
    let taken = stand_in.taken.lock().unwrap().clone();
    assert_eq!(taken.len(), references.len() - 1, "every other request went out");
    let rejected: i64 = sqlx::query_scalar("SELECT count(*) FROM work_request WHERE state = 'rejected'")
        .fetch_one(db.store.pool())
        .await
        .unwrap();
    assert_eq!(rejected, 0);
}
