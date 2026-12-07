//! The hooks listener: a signed work-request@1 outcome lands, everything else is refused
//! before it reaches the register.
//! [008-auftraege/SR-001] [008-auftraege/SR-002] [008-auftraege/SR-010]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use jiff::civil::Date;
use nameplate_core::plan::{Month, PlanSettings, Reason};
use nameplate_core::register::Fact;
use nameplate_core::work::DATASCHEMA;
use nameplate_service::health::Readiness;
use nameplate_service::serve::Server;
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key};
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::plans::PlanRef;
use nameplated::store::Store;
use nameplated::work_hook::{self, Hook};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
const ON: &str = "2026-11-02";

fn day(s: &str) -> Date {
    s.parse().unwrap()
}

/// A committed Turnuswechsel plan's first request, and a completed outcome for its first
/// line as a CloudEvent.
async fn scene(store: &Store) -> (String, Value) {
    let mut e = generate(Plan { scale: 1, seed: 11, on: day(ON) });
    e.devices.truncate(2_000);
    load(store, &e).await.unwrap();
    let settings = PlanSettings {
        title: "Strom 2027".into(),
        reason: Reason::Turnuswechsel,
        scope: "sparte:strom frist:..2028".into(),
        start: Month::parse("2026-12").unwrap(),
        capacity: 200,
        compare: None,
        bundle: false,
        target: None,
        notice: None,
    };
    let draft = store.save_plan(None, settings).await.unwrap();
    let p = store.commit_plan(PlanRef::Id(draft.id), "fh", day(ON)).await.unwrap();
    let doc: Value = serde_json::from_str(&store.work_documents(p.id).await.unwrap()[0]).unwrap();
    let reference = doc["client_reference"].as_str().unwrap().to_owned();
    let bauart = Fact::parse(&format!(
        r#"{{"id":"{}","recorded_at":"2026-11-02T08:00:00Z","effective":"2026-11-02","source":"test",
            "kind":"bauart-recorded","bauart":"{}","flag":"ESY","designation":"eBZD","approval":"DE-16-MI003-PTB012","row":"6.1"}}"#,
        Uuid::now_v7(),
        Uuid::now_v7()
    ))
    .unwrap();
    store.record(&[bauart]).await.map_err(|(_, e)| e.to_string()).unwrap();
    let device = &doc["lines"][0]["device"];
    let event = json!({
        "specversion": "1.0",
        "id": "e-1",
        "source": "urn:example:field",
        "type": "org.example.work.completed",
        "time": "2027-01-12T09:30:00Z",
        "dataschema": DATASCHEMA,
        "datacontenttype": "application/json",
        "data": {
            "profile": "work-request@1",
            "client_reference": reference,
            "work_order": {"id": "job-1"},
            "state": "completed",
            "lines": [{
                "id": "1", "state": "completed", "done_on": "2027-01-12",
                "removed": {"serial": device["serial"], "manufacturer": device["manufacturer"]},
                "installed": {"serial": "NEW-0001", "manufacturer": "ESY", "approval": "DE-16-MI003-PTB012",
                              "number": "Z-NEW-0001", "marking_year": 2026}
            }],
            "at": "2027-01-12T09:30:00Z"
        }
    });
    (reference, event)
}

fn hooks(store: &Store) -> axum::Router {
    Server::new(nameplate_service::identity!(), Readiness::new(), Shutdown::new())
        .with_hooks(
            "127.0.0.1:0".parse().unwrap(),
            work_hook::router(store.clone(), Hook::new(SECRET).unwrap()),
        )
        .hooks_router()
        .unwrap()
}

/// POST `body` to `path`, signed at `at` (seconds from now) unless `sign` is false.
async fn post(app: &axum::Router, path: &str, body: &[u8], sign: Option<i64>) -> StatusCode {
    let mut b = Request::post(path).header("content-type", "application/cloudevents+json");
    if let Some(offset) = sign {
        let ts = jiff::Timestamp::now().as_second() + offset;
        for (k, v) in webhook::headers(&Key::parse(SECRET).unwrap(), "msg-1", ts, body) {
            b = b.header(k, v);
        }
    }
    app.clone().oneshot(b.body(Body::from(body.to_vec())).unwrap()).await.unwrap().status()
}

async fn facts_from(store: &Store, reference: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM fact WHERE source = $1")
        .bind(format!("work:{reference}"))
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_signed_outcome_lands_and_nothing_else_does() {
    let db = db_or_skip!();
    let (reference, event) = scene(&db.store).await;
    let app = hooks(&db.store);
    let body = event.to_string().into_bytes();
    let path = work_hook::PATH;

    // Unsigned, signed with another key, a byte changed after signing, 301 s old: 401.
    assert_eq!(post(&app, path, &body, None).await, StatusCode::UNAUTHORIZED);
    let other = Key::parse("whsec_dGhpcyBpcyBhbm90aGVyIGtleSBvZiAyNCBieXRlcw==").unwrap();
    let ts = jiff::Timestamp::now().as_second();
    let mut b = Request::post(path).header("content-type", "application/cloudevents+json");
    for (k, v) in webhook::headers(&other, "msg-1", ts, &body) {
        b = b.header(k, v);
    }
    assert_eq!(
        app.clone().oneshot(b.body(Body::from(body.clone())).unwrap()).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let mut tampered = body.clone();
    tampered.insert(1, b' ');
    let ts = jiff::Timestamp::now().as_second();
    let mut b = Request::post(path).header("content-type", "application/cloudevents+json");
    for (k, v) in webhook::headers(&Key::parse(SECRET).unwrap(), "msg-1", ts, &body) {
        b = b.header(k, v);
    }
    assert_eq!(
        app.clone().oneshot(b.body(Body::from(tampered)).unwrap()).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(post(&app, path, &body, Some(-301)).await, StatusCode::UNAUTHORIZED);
    assert_eq!(facts_from(&db.store, &reference).await, 0, "nothing reached the register");

    // Signed but not a CloudEvent, a foreign schema, an invalid outcome, an unknown request.
    assert_eq!(post(&app, path, b"{}", Some(0)).await, StatusCode::BAD_REQUEST);
    let mut foreign = event.clone();
    foreign["dataschema"] = "urn:example:other:1".into();
    assert_eq!(
        post(&app, path, foreign.to_string().as_bytes(), Some(0)).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut invalid = event.clone();
    invalid["data"]["state"] = "finished".into();
    assert_eq!(
        post(&app, path, invalid.to_string().as_bytes(), Some(0)).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut unknown = event.clone();
    unknown["data"]["client_reference"] = "nameplate:plan/P-999/0001".into();
    assert_eq!(
        post(&app, path, unknown.to_string().as_bytes(), Some(0)).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Over 1 MiB, and any other path.
    let huge = vec![b' '; work_hook::MAX_BODY + 1];
    assert_eq!(post(&app, path, &huge, Some(0)).await, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(post(&app, "/api/v1/devices", &body, Some(0)).await, StatusCode::NOT_FOUND);

    // Signed: applied, whatever its type; again: known, nothing new.
    let mut typed = event.clone();
    typed["type"] = "com.vendor.anything".into();
    assert_eq!(post(&app, path, typed.to_string().as_bytes(), Some(0)).await, StatusCode::NO_CONTENT);
    assert_eq!(facts_from(&db.store, &reference).await, 3);
    assert_eq!(post(&app, path, typed.to_string().as_bytes(), Some(0)).await, StatusCode::NO_CONTENT);
    assert_eq!(facts_from(&db.store, &reference).await, 3, "a redelivery records nothing");
}
