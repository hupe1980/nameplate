//! Aufträge against the store: a commit freezes one request per visit part, a withdrawal
//! takes the unsent ones with it, and outcomes land in the register as facts and notes,
//! once, only forward, only for what was requested.
//! [008-auftraege/SR-002] [008-auftraege/SR-003] [008-auftraege/SR-009] [008-auftraege/SR-011]
//! [008-auftraege/SR-012] [008-auftraege/SR-013]

mod common;

use jiff::civil::Date;
use nameplate_core::finding::Check;
use nameplate_core::plan::{Month, PlanSettings, Reason};
use nameplate_core::register::Fact;
use nameplate_core::work::State;
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::plans::PlanRef;
use nameplated::store::{Error, Store};
use nameplated::work::{ApplyReport, Received};
use serde_json::{Value, json};
use uuid::Uuid;

const ON: &str = "2026-11-02";

fn day(s: &str) -> Date {
    s.parse().unwrap()
}

fn settings(reason: Reason, bundle: bool) -> PlanSettings {
    PlanSettings {
        title: "Strom 2027".into(),
        reason,
        scope: "sparte:strom frist:..2028".into(),
        start: Month::parse("2026-12").unwrap(),
        capacity: 200,
        compare: None,
        bundle,
        target: None,
        notice: (reason == Reason::Imsys).then(|| day("2027-01-15")),
    }
}

async fn seeded(db: &common::TestDb) {
    let mut e = generate(Plan { scale: 1, seed: 11, on: day(ON) });
    e.devices.truncate(2_000);
    load(&db.store, &e).await.unwrap();
}

async fn committed(store: &Store, reason: Reason, bundle: bool) -> (Uuid, i32) {
    let draft = store.save_plan(None, settings(reason, bundle)).await.unwrap();
    let p = store.commit_plan(PlanRef::Id(draft.id), "fh", day(ON)).await.unwrap();
    (p.id, p.number.unwrap())
}

fn code(e: &Error) -> &'static str {
    match e {
        Error::Refused(r) => r.code,
        Error::Db(e) => panic!("database: {e}"),
    }
}

async fn documents(store: &Store, plan: Uuid) -> Vec<Value> {
    store.work_documents(plan).await.unwrap().iter().map(|d| serde_json::from_str(d).unwrap()).collect()
}

#[tokio::test]
async fn a_commit_freezes_one_request_per_visit_part() {
    let db = db_or_skip!();
    seeded(&db).await;
    let (plan, n) = committed(&db.store, Reason::Turnuswechsel, true).await;
    let docs = documents(&db.store, plan).await;
    assert_ne!(docs, Vec::<Value>::new());
    let members: i64 = sqlx::query_scalar("SELECT count(*) FROM plan_member WHERE plan_id = $1")
        .bind(plan)
        .fetch_one(db.store.pool())
        .await
        .unwrap();
    let w = db.store.plan_work(plan, &[], None).await.unwrap();
    let lines: usize = docs.iter().map(|d| d["lines"].as_array().unwrap().len()).sum();
    assert_eq!(i64::try_from(lines).unwrap() + w.left_out, members, "every member is a line or counted out");
    assert_eq!(w.counts.get("ready").copied(), Some(i64::try_from(docs.len()).unwrap()));
    for d in &docs {
        let reference = d["client_reference"].as_str().unwrap();
        assert!(reference.starts_with(&format!("nameplate:plan/P-{n}/")), "{reference}");
        assert_eq!(d["cause"], json!({"code": "eichfrist", "plan": format!("P-{n}")}));
        assert!(d["site"].get("address").is_none(), "SR-009: no address");
        assert!(d["lines"].as_array().unwrap().len() <= 20);
        assert!(
            d["earliest_date"].as_str().unwrap() <= d["due_date"].as_str().unwrap()
                || d["due_date"].is_string()
        );
        for l in d["lines"].as_array().unwrap() {
            assert_eq!(l["kind"], "exchange");
            assert_eq!(l["install"]["model"], l["device"]["model"]);
        }
    }
    // The documents are frozen, whatever the runtime role tries (SR-011).
    let r = sqlx::query("UPDATE work_request SET document = '{}'::json WHERE plan_id = $1")
        .bind(plan)
        .execute(db.store.pool())
        .await;
    assert!(r.is_err(), "the document is frozen");
    let r =
        sqlx::query("DELETE FROM work_request WHERE plan_id = $1").bind(plan).execute(db.store.pool()).await;
    assert!(r.is_err(), "requests are not deleted");
}

#[tokio::test]
async fn imsys_requests_start_three_months_after_the_notice_and_a_draft_has_none() {
    let db = db_or_skip!();
    seeded(&db).await;
    let draft = db.store.save_plan(None, settings(Reason::Imsys, false)).await.unwrap();
    assert_eq!(db.store.work_documents(draft.id).await.unwrap(), Vec::<String>::new());
    let p = db.store.commit_plan(PlanRef::Id(draft.id), "fh", day(ON)).await.unwrap();
    for d in documents(&db.store, p.id).await {
        assert!(d["earliest_date"].as_str().unwrap() >= "2027-05-01", "{}", d["earliest_date"]);
        assert_eq!(d["cause"]["code"], "rollout");
        assert_eq!(d["lines"][0]["install"], json!({"class": "iMSys"}));
    }
}

#[tokio::test]
async fn a_withdrawal_takes_the_unsent_requests_and_marks_the_sent_ones() {
    let db = db_or_skip!();
    seeded(&db).await;
    let (plan, _) = committed(&db.store, Reason::Turnuswechsel, true).await;
    let first: String = sqlx::query_scalar(
        "SELECT reference FROM work_request WHERE plan_id = $1 ORDER BY visit, part LIMIT 1",
    )
    .bind(plan)
    .fetch_one(db.store.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE work_request SET state = 'sent', sent_at = now() WHERE reference = $1")
        .bind(&first)
        .execute(db.store.pool())
        .await
        .unwrap();
    db.store.withdraw_plan(PlanRef::Id(plan), "fh", "Kapazität fehlt").await.unwrap();
    let w = db.store.plan_work(plan, &[], None).await.unwrap();
    assert_eq!(w.counts.get("ready"), None);
    assert_eq!(w.counts.get("sent"), Some(&1));
    let sent = db.store.work_request(&first).await.unwrap().unwrap();
    assert!(sent.summary.cancel_by_hand);
}

/// The first request of a plan with its first line's device, and a completed outcome for
/// that line: the plate matches, a new meter of a known Bauart goes in.
async fn scene(db: &common::TestDb) -> (String, Value) {
    seeded(db).await;
    let (plan, _) = committed(&db.store, Reason::Turnuswechsel, true).await;
    let doc = documents(&db.store, plan).await.remove(0);
    let reference = doc["client_reference"].as_str().unwrap().to_owned();
    let device = &doc["lines"][0]["device"];
    // The new meter's Bauart, by its approval.
    let (approval, flag) = ("DE-16-MI003-PTB012", "ESY");
    let bauart = Fact::parse(&format!(
        r#"{{"id":"{}","recorded_at":"2026-11-02T08:00:00Z","effective":"2026-11-02","source":"test",
            "kind":"bauart-recorded","bauart":"{}","flag":"{flag}","designation":"eBZD","approval":"{approval}","row":"6.1"}}"#,
        Uuid::now_v7(),
        Uuid::now_v7()
    ))
    .unwrap();
    db.store.record(&[bauart]).await.map_err(|(_, e)| e.to_string()).unwrap();
    let outcome = json!({
        "profile": "work-request@1",
        "client_reference": reference,
        "work_order": {"id": "job-1"},
        "state": "completed",
        "lines": [{
            "id": "1", "state": "completed", "done_on": "2027-01-12",
            "removed": {"serial": device["serial"], "manufacturer": device["manufacturer"],
                        "readings": [{"obis": "1-0:1.8.0", "value": "18342.7", "unit": "kWh", "at": "2027-01-12T08:41:00Z"}],
                        "seals_intact": true},
            "installed": {"serial": "NEW-0001", "manufacturer": flag, "approval": approval,
                          "number": "Z-NEW-0001", "marking_year": 2026}
        }],
        "firm": "firm-1",
        "at": "2027-01-12T09:30:00Z"
    });
    (reference, outcome)
}

async fn deliver(store: &Store, id: &str, outcome: &Value) -> Result<ApplyReport, Error> {
    let o = nameplated::contract::outcome(outcome.to_string().as_bytes()).unwrap();
    store
        .apply_outcome(&Received { source: "urn:test:field", id, digest: &"0".repeat(64), outcome: &o })
        .await
}

async fn facts_from(store: &Store, reference: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM fact WHERE source = $1 ORDER BY recorded_at")
        .bind(format!("work:{reference}"))
        .fetch_all(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_completed_exchange_lands_once_and_only_forward() {
    let db = db_or_skip!();
    let (reference, outcome) = scene(&db).await;
    let r = deliver(&db.store, "e-1", &outcome).await.unwrap();
    assert_eq!((r.state, r.recorded), (Some(State::Completed), 3), "{r:?}");
    assert_eq!(facts_from(&db.store, &reference).await, ["removed", "device-received", "installed"]);
    // The events go out with the facts.
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM event_outbox WHERE type = 'de.nameplate.fact.recorded' \
         AND data::jsonb ->> 'source' = $1",
    )
    .bind(format!("work:{reference}"))
    .fetch_one(db.store.pool())
    .await
    .unwrap();
    assert_eq!(events, 3);
    // The same event again, and the same outcome under a new id: nothing new (SR-002).
    assert!(deliver(&db.store, "e-1", &outcome).await.unwrap().duplicate);
    let again = deliver(&db.store, "e-2", &outcome).await.unwrap();
    assert_eq!(again.recorded, 0);
    // A later `inProgress` does not undo `completed`.
    let mut late = outcome.clone();
    late["state"] = "inProgress".into();
    late["lines"] = json!([]);
    late["at"] = "2027-01-13T09:30:00Z".into();
    assert_eq!(deliver(&db.store, "e-3", &late).await.unwrap().state, Some(State::Completed));
    // Kept without readings, with its digest (SR-009, SR-012).
    let kept: String = sqlx::query_scalar("SELECT data::text FROM work_event WHERE id = 'e-1'")
        .fetch_one(db.store.pool())
        .await
        .unwrap();
    assert!(!kept.contains("18342.7") && !kept.contains("readings"), "{kept}");
    let v = db.store.work_request(&reference).await.unwrap().unwrap();
    assert_eq!(v.summary.work_order.as_deref(), Some("job-1"));
    assert_eq!(v.events.len(), 3);
    assert_eq!(v.lines[0].state, Some(State::Completed));
}

#[tokio::test]
async fn what_nameplate_cannot_record_is_a_note_and_a_befund() {
    let db = db_or_skip!();
    let (reference, mut outcome) = scene(&db).await;
    // An unknown Bauart: removed, not installed.
    outcome["lines"][0]["installed"]["approval"] = "XX-00-UNKNOWN".into();
    outcome["lines"][0]["metrology_concern"] = json!({"code": "seal-broken"});
    let r = deliver(&db.store, "e-1", &outcome).await.unwrap();
    assert_eq!(facts_from(&db.store, &reference).await, ["removed"]);
    let codes: Vec<&str> = r.notes.iter().map(|(_, c)| c.as_str()).collect();
    assert_eq!(codes, ["metrology-concern", "bauart-unknown"]);
    let device: Uuid =
        sqlx::query_scalar("SELECT device_id FROM work_line WHERE reference = $1 AND line = '1'")
            .bind(&reference)
            .fetch_one(db.store.pool())
            .await
            .unwrap();
    let befund = db.store.device_findings(device, day("2027-01-13")).await.unwrap();
    assert!(befund.contains(&Check::Auftrag), "{befund:?}");
    // No early end from a field report (SR-013).
    let early: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fact WHERE kind = 'early-end' AND source LIKE 'work:%'")
            .fetch_one(db.store.pool())
            .await
            .unwrap();
    assert_eq!(early, 0);
    // Retry before the Bauart exists: still not installed, notes as before.
    let again = db.store.retry_line(&reference, "1").await.unwrap();
    assert_eq!(again.recorded, 0);
    // A person settles it.
    db.store.settle_line(&reference, "1", "fh").await.unwrap();
    assert!(!db.store.device_findings(device, day("2027-01-13")).await.unwrap().contains(&Check::Auftrag));
    assert_eq!(code(&db.store.settle_line(&reference, "1", "fh").await.unwrap_err()), "line-nothing-open");
}

#[tokio::test]
async fn a_plate_that_differs_records_nothing_and_unknown_requests_are_refused() {
    let db = db_or_skip!();
    let (reference, mut outcome) = scene(&db).await;
    outcome["lines"][0]["removed"]["serial"] = "SOMEONE-ELSE".into();
    let r = deliver(&db.store, "e-1", &outcome).await.unwrap();
    assert_eq!(facts_from(&db.store, &reference).await, Vec::<String>::new());
    assert_eq!(r.notes, [("1".to_owned(), "plate-differs".to_owned())]);
    let mut other = outcome.clone();
    other["lines"][0]["id"] = "19".into();
    let r = deliver(&db.store, "e-2", &other).await.unwrap();
    assert_eq!(r.unknown_lines, ["19"]);
    other["client_reference"] = "nameplate:plan/P-999/0001".into();
    assert_eq!(code(&deliver(&db.store, "e-3", &other).await.unwrap_err()), "request-unknown");
}
