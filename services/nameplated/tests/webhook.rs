//! The webhook against a receiver on this machine: every event in order, signed so the
//! receiver's `verify` accepts it, sent again after a 500 with the same `webhook-id`,
//! and the cursor in the database where delivery stopped.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use nameplate_core::register::Fact;
use nameplate_service::health::Readiness;
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key};
use nameplated::delivery::{Backoff, Webhook};
use sqlx::Row as _;

const BAUART: &str = r#"{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"}"#;
const DEVICE: &str = r#"{"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}"#;
const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";

/// What the receiver was sent, and how many times it still answers 500.
#[derive(Default)]
struct Receiver {
    got: Mutex<Vec<(HeaderMap, Bytes)>>,
    fail: Mutex<u32>,
}

async fn receive(State(r): State<Arc<Receiver>>, headers: HeaderMap, body: Bytes) -> StatusCode {
    r.got.lock().unwrap().push((headers, body));
    let mut fail = r.fail.lock().unwrap();
    if *fail > 0 {
        *fail -= 1;
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    StatusCode::NO_CONTENT
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn every_event_arrives_in_order_signed_and_again_after_a_500() {
    let db = db_or_skip!();
    let receiver = Arc::new(Receiver { fail: Mutex::new(1), ..Receiver::default() });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route("/hooks/nameplate", axum::routing::post(receive))
        .with_state(receiver.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let facts: Vec<Fact> = [BAUART, DEVICE].iter().map(|f| Fact::parse(f).unwrap()).collect();
    db.store.record(&facts).await.unwrap();
    let outbox = db.store.events(0, 100).await.unwrap();
    assert_eq!(outbox.len(), 3, "bauart, device, its Frist");

    let mut hook = Webhook::new(
        &format!("http://{addr}/hooks/nameplate"),
        SECRET,
        &nameplated::delivery::AllowHosts::default(),
    )
    .unwrap();
    hook.backoff = Backoff { first: Duration::from_millis(50), cap: Duration::from_millis(200) };
    let (readiness, shutdown) = (Readiness::new().expecting("postgres"), Shutdown::new());
    readiness.up("postgres");
    let worker = nameplated::delivery::spawn(db.store.clone(), hook, readiness.clone(), shutdown.clone());

    until("four deliveries", || receiver.got.lock().unwrap().len() >= 4).await;
    let got = receiver.got.lock().unwrap().clone();
    assert_eq!(got.len(), 4, "one failure, then each event once");
    let key = Key::parse(SECRET).unwrap();
    let now = jiff::Timestamp::now().as_second();
    let ids: Vec<String> = got
        .iter()
        .map(|(h, body)| {
            assert_eq!(h[header::CONTENT_TYPE], "application/cloudevents+json");
            let id = webhook::verify_headers(&key, h, body, now).expect("the receiver verifies it");
            let (event, _) = nameplate_events::envelope::open(body).expect("a register event");
            assert_eq!(event.id(), id, "webhook-id is the CloudEvent id");
            id
        })
        .collect();
    let want: Vec<String> = outbox.iter().map(|e| e.id.to_string()).collect();
    assert_eq!(ids[0], ids[1], "the event refused with 500 is sent again, before any other");
    assert_eq!(ids[1..], want[..], "in order, each once after the retry");

    // The cursor is in the database: a restart resumes after the last delivered event.
    let mut c = common::app(&db).await;
    let row = sqlx::query("SELECT delivered_seq, attempts, last_error FROM webhook_delivery")
        .fetch_one(&mut *c)
        .await
        .unwrap();
    assert_eq!(row.get::<i64, _>(0), outbox.last().unwrap().seq);
    assert_eq!(row.get::<i32, _>(1), 0);
    assert_eq!(row.get::<Option<String>, _>(2), None);
    until("an idle report", || readiness.info().first().is_some_and(|(_, v)| v["pending"] == 0)).await;
    let (name, info) = readiness.info().remove(0);
    assert_eq!(name, "webhook");
    assert_eq!(info["endpoint"], format!("http://{addr}"), "the path is not reported");
    assert!(readiness.is_ready(), "the webhook never decides readiness");

    // A receiver that keeps failing: the register stays ready, the backlog shows.
    *receiver.fail.lock().unwrap() = u32::MAX;
    db.store
        .record(&[Fact::parse(
            &DEVICE
                .replace("000000000002", "000000000003")
                .replace("0000000000a1", "0000000000a2")
                .replace("12345678", "2")
                .replace("Z-1", "Z-2")
                .replace("08:01", "08:02"),
        )
        .unwrap()])
        .await
        .unwrap();
    until("a reported failure", || {
        readiness.info().first().is_some_and(|(_, v)| v["pending"] == 2 && v["last_error"] == "HTTP 500")
    })
    .await;
    assert!(readiness.is_ready());

    shutdown.stop();
    tokio::time::timeout(Duration::from_secs(5), worker)
        .await
        .expect("the worker stops on shutdown")
        .unwrap();
}
