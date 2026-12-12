//! J13, the Turnuswechsel, end to end on one machine: Musterstadt, a plan, its commit,
//! the requests to a stand-in field system, every outcome back signed, the exchanges as
//! facts, the new meters with their Fristen, the events out, a redelivery that changes
//! nothing. [008-auftraege/SR-002] [008-auftraege/SR-007] [008-auftraege/SR-010]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use jiff::civil::Date;
use nameplate_core::plan::{Month, PlanSettings, Reason};
use nameplate_core::register::Fact;
use nameplate_service::health::Readiness;
use nameplate_service::serve::Server;
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key};
use nameplated::contract::DATASCHEMA;
use nameplated::delivery::Backoff;
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::plans::PlanRef;
use nameplated::work_hook::{self, Hook};
use nameplated::work_send::{self, Sender};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
const APPROVAL: &str = "DE-16-MI003-PTB012";

/// The field system: takes each request once, keeps it.
#[derive(Default)]
struct Field {
    taken: Mutex<HashMap<String, Value>>,
}

async fn take(
    State(f): State<Arc<Field>>,
    headers: HeaderMap,
    Json(doc): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let key = headers["idempotency-key"].to_str().unwrap().to_owned();
    let n = {
        let mut t = f.taken.lock().unwrap();
        assert!(t.insert(key, doc).is_none(), "each request once");
        t.len()
    };
    (StatusCode::CREATED, Json(json!({"id": format!("wo-{n}")})))
}

async fn token() -> Json<Value> {
    Json(json!({"access_token": "field-token", "token_type": "Bearer", "expires_in": 3600}))
}

/// The outcome the field reports for a request: every line exchanged on `done`.
fn outcome(doc: &Value, done: &str, n: usize) -> Value {
    let lines: Vec<Value> = doc["lines"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let d = &l["device"];
            json!({
                "id": l["id"], "state": "completed", "done_on": done,
                "removed": {"serial": d["serial"], "manufacturer": d["manufacturer"]},
                "installed": {"serial": format!("J13-{n:05}-{i:02}"), "manufacturer": "ESY", "approval": APPROVAL,
                              "number": format!("Z-J13-{n:05}-{i:02}"), "marking_year": 2027}
            })
        })
        .collect();
    json!({
        "specversion": "1.0",
        "id": format!("done-{n}"),
        "source": "urn:example:field",
        "type": "org.example.work-order.completed",
        "dataschema": DATASCHEMA,
        "datacontenttype": "application/json",
        "data": {
            "profile": "work-request@1",
            "client_reference": doc["client_reference"],
            "work_order": {"id": format!("wo-{n}")},
            "state": "completed",
            "lines": lines,
            "at": format!("{done}T15:00:00Z")
        }
    })
}

async fn deliver(hooks: &axum::Router, event: &Value, msg: &str) -> StatusCode {
    let body = event.to_string().into_bytes();
    let mut b = Request::post(work_hook::PATH).header("content-type", "application/cloudevents+json");
    for (k, v) in
        webhook::headers(&Key::parse(SECRET).unwrap(), msg, jiff::Timestamp::now().as_second(), &body)
    {
        b = b.header(k, v);
    }
    hooks.clone().oneshot(b.body(Body::from(body)).unwrap()).await.unwrap().status()
}

/// A count; the SQL is this test's own, the only value in it a plan id.
async fn count(db: &common::TestDb, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned())).fetch_one(db.store.pool()).await.unwrap()
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // one journey, read top to bottom
async fn j13_the_turnuswechsel_end_to_end() {
    let db = db_or_skip!();
    let on: Date = "2026-11-02".parse().unwrap();
    let mut estate = generate(Plan { scale: 1, seed: 13, on });
    estate.devices.truncate(6_000);
    load(&db.store, &estate).await.unwrap();
    // The new meters' Bauart, known by its approval.
    let bauart = Fact::parse(&format!(
        r#"{{"id":"{}","recorded_at":"2026-11-02T08:00:00Z","effective":"2026-11-02","source":"test",
            "kind":"bauart-recorded","bauart":"{}","flag":"ESY","designation":"eBZD","approval":"{APPROVAL}","row":"6.1"}}"#,
        Uuid::now_v7(),
        Uuid::now_v7()
    ))
    .unwrap();
    db.store.record(&[bauart]).await.map_err(|(_, e)| e.to_string()).unwrap();

    // The plan, committed with its requests (SC-001).
    let settings = PlanSettings {
        title: "Turnuswechsel Strom 2027".into(),
        reason: Reason::Turnuswechsel,
        scope: "sparte:strom frist:..2028".into(),
        start: Month::parse("2026-12").unwrap(),
        capacity: 2_000,
        compare: None,
        bundle: false,
        target: None,
        notice: None,
    };
    let draft = db.store.save_plan(None, settings).await.unwrap();
    let started = Instant::now();
    let plan = db.store.commit_plan(PlanRef::Id(draft.id), "fh", on).await.unwrap();
    let committed_in = started.elapsed();
    let members =
        count(&db, &format!("SELECT count(*) FROM plan_member WHERE plan_id = '{}'", plan.id)).await;
    let lines = count(
        &db,
        &format!(
            "SELECT count(*) FROM work_line l JOIN work_request r USING (reference) WHERE r.plan_id = '{}'",
            plan.id
        ),
    )
    .await;
    eprintln!("J13: {members} members, {lines} lines, committed in {committed_in:?}");
    assert!(members >= 1_000, "a plan of at least 1,000 members: {members}");
    assert!(
        committed_in < Duration::from_secs(5) * u32::try_from((members + 999) / 1_000).unwrap(),
        "SC-001: {committed_in:?}"
    );

    // Sent to the field, each once (SC-002).
    let field = Arc::new(Field::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route("/token", axum::routing::post(token))
        .route("/work-orders", axum::routing::post(take))
        .with_state(field.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let sender = Sender {
        url: format!("http://{addr}/work-orders").parse().unwrap(),
        token_url: format!("http://{addr}/token").parse().unwrap(),
        client_id: "nameplate".into(),
        client_secret: nameplate_service::config::Secret::new("s"),
        scope: None,
        backoff: Backoff { first: Duration::from_millis(20), cap: Duration::from_millis(100) },
    };
    let shutdown = Shutdown::new();
    work_send::spawn(db.store.clone(), sender, Readiness::new(), shutdown.clone());
    let requests =
        count(&db, &format!("SELECT count(*) FROM work_request WHERE plan_id = '{}'", plan.id)).await;
    for _ in 0..3_000 {
        if count(&db, "SELECT count(*) FROM work_request WHERE state = 'ready'").await == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    shutdown.stop();
    assert_eq!(
        i64::try_from(field.taken.lock().unwrap().len()).unwrap(),
        requests,
        "every request reached the field"
    );

    // Every outcome back, signed (SC-003).
    let hooks = Server::new(nameplate_service::identity!(), Readiness::new(), Shutdown::new())
        .with_hooks(
            "127.0.0.1:0".parse().unwrap(),
            work_hook::router(db.store.clone(), Hook::new(SECRET).unwrap()),
        )
        .hooks_router()
        .unwrap();
    let docs: Vec<Value> = field.taken.lock().unwrap().values().cloned().collect();
    let events: Vec<Value> = docs.iter().enumerate().map(|(n, d)| outcome(d, "2027-01-12", n)).collect();
    let before =
        count(&db, "SELECT count(*) FROM event_outbox WHERE type = 'de.nameplate.fact.recorded'").await;
    let started = Instant::now();
    for (n, e) in events.iter().enumerate() {
        assert_eq!(deliver(&hooks, e, &format!("m-{n}")).await, StatusCode::NO_CONTENT);
    }
    let applied_in = started.elapsed();
    eprintln!("J13: {} outcomes applied in {applied_in:?}", events.len());
    assert!(applied_in < Duration::from_secs(60), "SC-003: {applied_in:?}");

    // Three facts a line, as by hand: removed, device-received, installed; nothing left open.
    let facts = count(&db, "SELECT count(*) FROM fact WHERE source LIKE 'work:%'").await;
    assert_eq!(facts, 3 * lines);
    assert_eq!(count(&db, "SELECT count(*) FROM work_line WHERE notes <> '[]'").await, 0);
    assert_eq!(
        count(
            &db,
            &format!(
                "SELECT count(*) FROM work_request WHERE plan_id = '{}' AND state <> 'completed'",
                plan.id
            )
        )
        .await,
        0
    );
    let after =
        count(&db, "SELECT count(*) FROM event_outbox WHERE type = 'de.nameplate.fact.recorded'").await;
    assert_eq!(after - before, facts, "every fact went out as an event");

    // The old meter is out, the new one in with its Frist: marked 2027, row 6.1, 16 years.
    let (n, doc) = (0, &docs[0]);
    let today: Date = "2027-01-13".parse().unwrap();
    let number = doc["lines"][0]["device"]["number"].as_str().unwrap();
    let old = db.store.find(number).await.unwrap().expect("the old meter");
    assert!(db.store.entry(old, today).await.unwrap().unwrap().entry.place.is_none(), "removed");
    let new = db.store.find(&format!("Z-J13-{n:05}-00")).await.unwrap().expect("the new meter is registered");
    let e = db.store.entry(new, today).await.unwrap().unwrap().entry;
    assert!(e.place.is_some(), "installed");
    assert_eq!(e.due, Some("2043-12-31".parse().unwrap()));

    // Every outcome again: nothing new (SC-004).
    for (n, e) in events.iter().enumerate() {
        assert_eq!(deliver(&hooks, e, &format!("again-{n}")).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(count(&db, "SELECT count(*) FROM fact WHERE source LIKE 'work:%'").await, facts);
}
