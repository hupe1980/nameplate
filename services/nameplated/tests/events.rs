//! The events: appended in the transaction that records their cause, history the runtime
//! role cannot rewrite, a re-derivation that reports only what moved, and a feed that
//! pages through all of it as CloudEvents.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use nameplate_core::register::Fact;
use nameplate_events::envelope::{self, Payload};
use nameplate_events::payload::{Cause, FristChanged, Status};
use nameplated::api::{self, Api};
use nameplated::outbox::Stored;
use serde_json::Value;
use tower::ServiceExt as _;

const BAUART: &str = r#"{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"}"#;
const DEVICE: &str = r#"{"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}"#;
const INSTALLED: &str = r#"{"id":"00000000-0000-7000-8000-000000000003","recorded_at":"2024-01-03T08:00:00Z","effective":"2024-01-03","source":"test","kind":"installed","device":"00000000-0000-7000-8000-0000000000a1","place":{"site":"Pumpwerk 3"},"role":"meter"}"#;
const EICHUNG: &str = r#"{"id":"00000000-0000-7000-8000-000000000004","recorded_at":"2024-03-01T08:00:00Z","effective":"2024-03-01","source":"test","kind":"eichung","device":"00000000-0000-7000-8000-0000000000a1"}"#;
const OTHER: &str = r#"{"id":"00000000-0000-7000-8000-000000000005","recorded_at":"2024-03-02T08:00:00Z","effective":"2024-03-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a2","bauart":"00000000-0000-7000-8000-00000000000b","serial":"87654321","number":"Z-2","marking":"M20"}"#;
const RETRACTED: &str = r#"{"id":"00000000-0000-7000-8000-000000000006","recorded_at":"2024-03-03T08:00:00Z","effective":"2024-03-03","source":"test","kind":"corrected","corrects":"00000000-0000-7000-8000-000000000005","replacement":null}"#;
// The same serial of the same manufacturer: refused.
const TWIN: &str = r#"{"id":"00000000-0000-7000-8000-000000000007","recorded_at":"2024-03-04T08:00:00Z","effective":"2024-03-04","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a3","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-3","marking":"M19"}"#;

const A1: &str = "00000000-0000-7000-8000-0000000000a1";

fn fact(json: &str) -> Fact {
    Fact::parse(json).unwrap()
}

async fn all(db: &common::TestDb) -> Vec<Stored> {
    db.store.events(0, 10_000).await.unwrap()
}

fn changed(s: &Stored) -> FristChanged {
    match envelope::open(&envelope::to_json(&s.event().unwrap())).unwrap().1 {
        Payload::FristChanged(c) => *c,
        Payload::FactRecorded(f) => panic!("a fact: {f:?}"),
    }
}

#[tokio::test]
async fn every_fact_is_one_event_and_a_frist_that_moves_is_another() {
    let db = db_or_skip!();
    let summary =
        |events: &[Stored]| events.iter().map(|e| (e.ty.clone(), e.subject.clone())).collect::<Vec<_>>();

    db.store.record(&[fact(BAUART)]).await.unwrap();
    let events = all(&db).await;
    assert_eq!(
        summary(&events),
        [("de.nameplate.fact.recorded".into(), "bauart/00000000-0000-7000-8000-00000000000b".into())]
    );
    assert_eq!(events[0].time, "2024-01-02T08:00:00Z", "the time is the fact's recorded_at");
    assert_eq!(
        serde_json::from_str::<Value>(&events[0].data).unwrap(),
        serde_json::from_str::<Value>(BAUART).unwrap()
    );

    // Received: the fact, then the Frist it gets.
    db.store.record(&[fact(DEVICE), fact(INSTALLED)]).await.unwrap();
    let events = all(&db).await;
    let device = format!("device/{A1}");
    assert_eq!(
        summary(&events[1..]),
        [
            ("de.nameplate.fact.recorded".into(), device.clone()),
            ("de.nameplate.frist.changed".into(), device.clone()),
            // An installation moves no Frist: only its fact.
            ("de.nameplate.fact.recorded".into(), device.clone()),
        ]
    );
    let c = changed(&events[2]);
    assert_eq!(c.before, None, "nothing was derived before receipt");
    let first = c.after.unwrap();
    assert_eq!(first.due.unwrap().to_string(), "2027-12-31");
    assert_eq!(c.number, "Z-1");
    assert_eq!(c.on.to_string(), "2024-01-02", "the day of the cause, in Berlin");
    assert_eq!(c.cause, Cause::Fact { fact: fact(DEVICE).id });
    assert!(events.windows(2).all(|w| w[0].seq < w[1].seq));

    // A Nacheichung: the device is due later.
    db.store.record(&[fact(EICHUNG)]).await.unwrap();
    let events = all(&db).await;
    assert_eq!(events.len(), 6);
    let c = changed(&events[5]);
    assert_eq!(c.before, Some(first));
    assert!(c.later(), "{c:?}");

    // A receipt retracted: the device leaves the books, `after` is null.
    db.store.record(&[fact(OTHER), fact(RETRACTED)]).await.unwrap();
    let events = all(&db).await;
    let gone = changed(events.last().unwrap());
    assert_eq!((gone.number.as_str(), gone.after), ("Z-2", None));
    assert!(gone.before.is_some_and(|b| b.status == Status::Valid || b.status == Status::Expiring));
    assert_eq!(gone.cause, Cause::Fact { fact: fact(RETRACTED).id });

    // A refused batch commits no fact and no event; a batch sent again adds none.
    let before = all(&db).await.len();
    let twin = Fact { id: "00000000-0000-7000-8000-000000000008".parse().unwrap(), ..fact(TWIN) };
    assert!(db.store.record(&[fact(TWIN)]).await.is_err());
    assert!(db.store.record(&[twin]).await.is_err());
    db.store.record(&[fact(BAUART), fact(DEVICE)]).await.unwrap();
    assert_eq!(all(&db).await.len(), before);
}

#[tokio::test]
async fn events_are_history_and_the_cursor_only_moves_forward() {
    let db = db_or_skip!();
    db.store.record(&[fact(BAUART), fact(DEVICE)]).await.unwrap();
    let mut app = common::app(&db).await;
    sqlx::raw_sql("UPDATE webhook_delivery SET delivered_seq = 2")
        .execute(&mut *app)
        .await
        .expect("the cursor moves on");
    for sql in [
        "UPDATE event_outbox SET subject = 'x'",
        "DELETE FROM event_outbox",
        "TRUNCATE event_outbox",
        "UPDATE webhook_delivery SET delivered_seq = 1",
        "DELETE FROM webhook_delivery",
        "INSERT INTO webhook_delivery VALUES (true, 0, NULL, 0, NULL)",
    ] {
        let e = sqlx::raw_sql(sql)
            .execute(&mut *app)
            .await
            .err()
            .unwrap_or_else(|| panic!("allowed: {sql}"))
            .to_string();
        assert!(
            ["permission denied", "history", "only moves forward"].iter().any(|m| e.contains(m)),
            "{sql}: {e}"
        );
    }
    let mut owner = common::owner(&db).await;
    let e = sqlx::raw_sql("DELETE FROM event_outbox").execute(&mut owner).await.unwrap_err().to_string();
    assert!(e.contains("events are history"), "not even the owner: {e}");
}

#[tokio::test]
async fn an_applied_rederivation_reports_only_the_devices_whose_frist_moved() {
    let db = db_or_skip!();
    db.store.record(&[fact(BAUART), fact(DEVICE), fact(OTHER)]).await.unwrap();
    let recorded = all(&db).await.len();
    // Drift: one cache entry wrong in its due day, another only in its digest.
    let mut owner = common::owner(&db).await;
    sqlx::raw_sql(
        "UPDATE frist SET due = '2030-12-31', last_day = '2030-12-31' WHERE device_id = '00000000-0000-7000-8000-0000000000a1';
         UPDATE frist SET digest = repeat('0', 64) WHERE device_id = '00000000-0000-7000-8000-0000000000a2'",
    )
    .execute(&mut owner)
    .await
    .unwrap();

    let dry = db.store.rederive(false).await.unwrap();
    assert_eq!(dry.changed, 2);
    assert_eq!(all(&db).await.len(), recorded, "a dry run emits nothing");

    let applied = db.store.rederive(true).await.unwrap();
    assert_eq!(applied.changed, 2);
    let events = all(&db).await;
    assert_eq!(events.len(), recorded + 1, "the digest-only change moved no Frist");
    let c = changed(events.last().unwrap());
    assert_eq!(c.device.to_string(), A1);
    assert_eq!(c.cause, Cause::Rederive);
    assert_eq!(c.before.unwrap().due.unwrap().to_string(), "2030-12-31");
    assert_eq!(c.after.unwrap().due.unwrap().to_string(), "2027-12-31");
    assert!(c.earlier());

    assert_eq!(db.store.rederive(true).await.unwrap().changed, 0);
    assert_eq!(all(&db).await.len(), recorded + 1, "nothing moved, nothing sent");
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let r = app.clone().oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 22).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn the_feed_pages_through_every_event_in_order() {
    let db = db_or_skip!();
    db.store.record(&[fact(BAUART), fact(DEVICE), fact(INSTALLED), fact(EICHUNG)]).await.unwrap();
    let stored = all(&db).await;
    assert_eq!(stored.len(), 6);
    let app = api::router(Api { store: db.store.clone(), today: None });

    let (mut seen, mut after, mut pages) = (Vec::new(), String::new(), 0);
    loop {
        let (status, page) = get(&app, &format!("/api/v1/events?limit=4&cursor={after}")).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let items = page["items"].as_array().unwrap();
        after = page["next_cursor"].as_str().unwrap().to_owned();
        if items.is_empty() {
            break;
        }
        pages += 1;
        for item in items {
            assert_eq!(item["specversion"], "1.0");
            assert_eq!(item["source"], nameplate_events::SOURCE);
            let (event, _) = envelope::open(item.to_string().as_bytes()).expect("a register event");
            seen.push(event.id().to_owned());
        }
    }
    assert_eq!(pages, 2);
    assert_eq!(seen, stored.iter().map(|s| s.id.to_string()).collect::<Vec<_>>());
    assert_eq!(
        after,
        stored.last().unwrap().seq.to_string(),
        "the last page's next is the cursor to poll with"
    );

    // Something new: the stored cursor finds exactly it.
    db.store.record(&[fact(OTHER)]).await.unwrap();
    let (_, page) = get(&app, &format!("/api/v1/events?cursor={after}")).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(page["items"][0]["data"]["id"], "00000000-0000-7000-8000-000000000005");
    assert_eq!(page["items"][1]["type"], "de.nameplate.frist.changed");
    assert_eq!(page["items"][1]["dataschema"], nameplate_events::FRIST_CHANGED.dataschema);

    for bad in ["-1", "abc", "1.5", "99999999999999999999"] {
        let (status, p) = get(&app, &format!("/api/v1/events?cursor={bad}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(p["code"], "cursor-invalid");
    }
}
