//! Pläne against the store: the members a scope names are the pure core's, a preview is
//! the pure schedule, a commit freezes it against later facts and the trigger refuses any
//! change, progress is read from facts recorded since, a withdrawal ends `geplant`, and a
//! write from another host is refused.
//! [005-plaene/SR-001] [005-plaene/SR-002] [005-plaene/SR-003] [005-plaene/SR-007]

mod common;

use std::collections::HashMap;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use jiff::civil::Date;
use nameplate_core::plan::{self, Member, Month, PlanSettings, Reason};
use nameplate_core::query::{Entry, Query};
use nameplate_core::register::device::{Bauart, Device, effective_facts};
use nameplate_core::register::frist::frist_of;
use nameplate_core::register::{Content, Fact};
use nameplated::api::{self, Api};
use nameplated::musterstadt::{Estate, Plan, generate, load};
use nameplated::plans::{PlanRef, PlanState};
use nameplated::store::Error;
use tower::ServiceExt as _;
use uuid::Uuid;

fn day(s: &str) -> Date {
    s.parse().unwrap()
}

const ON: &str = "2026-11-02";

fn settings(scope: &str, capacity: u32) -> PlanSettings {
    PlanSettings {
        title: "Turnuswechsel Gas".into(),
        reason: Reason::Turnuswechsel,
        scope: scope.into(),
        start: Month::parse("2026-12").unwrap(),
        capacity,
        compare: (capacity <= 50_000).then_some(capacity * 2),
        bundle: true,
        target: None,
        notice: None,
    }
}

/// A slice of Musterstadt, loaded.
async fn estate(db: &common::TestDb) -> Estate {
    let mut e = generate(Plan { scale: 1, seed: 7, on: day(ON) });
    e.devices.truncate(3_000);
    load(&db.store, &e).await.unwrap();
    e
}

/// The members the pure core names: matching, installed, with the place's building.
fn pure_members(e: &Estate, q: &Query, on: Date) -> Vec<Member> {
    let bauarten: HashMap<Uuid, Bauart> =
        e.bauarten.iter().filter_map(|f| Bauart::from_content(&f.content)).map(|b| (b.id, b)).collect();
    let mut out: Vec<Member> = e
        .devices
        .iter()
        .filter_map(|unit| {
            let id = unit.iter().find_map(|f| match f.content {
                Content::DeviceReceived { device, .. } => Some(device),
                _ => None,
            })?;
            let d = Device::replay(id, &effective_facts(unit), |b| bauarten.get(&b)).ok()?;
            let b = bauarten.get(&d.identity.bauart)?;
            let f = frist_of(&d, b).ok()?;
            let entry = Entry::of(&d, b, Some(&f), on);
            let here = d.installation_on(on)?;
            q.matches(&entry, on).then(|| Member {
                device: id,
                number: entry.number.clone(),
                place: here.place.to_string(),
                building: here.building.clone(),
                due: entry.due,
            })
        })
        .collect();
    out.sort_by_key(|m| m.device);
    out
}

#[tokio::test]
async fn the_members_and_the_preview_are_the_pure_cores() {
    let db = db_or_skip!();
    let e = estate(&db).await;
    let on = day(ON);
    for scope in ["frist:2027", "sparte:gas,wasser frist:..2028", "befund:überfällig", "ist:lager"] {
        let q = Query::parse(scope).unwrap();
        let want = pure_members(&e, &q, on);
        let got = db.store.plan_members(&q, on).await.unwrap();
        assert_eq!(got, want, "{scope}");
        let s = settings(scope, 40);
        let (_, preview) = db.store.preview_plan(s.clone(), on).await.unwrap();
        let (s, _) = s.validate().unwrap();
        assert_eq!(preview, plan::schedule(&s, &want).unwrap(), "{scope}: preview");
    }
    // Musterstadt's houses make bundling pay (SC-003).
    let q = Query::parse("frist:..2030").unwrap();
    let m = pure_members(&e, &q, on);
    let s = settings("frist:..2030", 100).validate().unwrap().0;
    let f = plan::schedule(&s, &m).unwrap();
    let (bundled, separate) = (f.scenarios[0].visits, f.scenarios[1].visits);
    assert!(f64::from(bundled) <= f64::from(separate) * 0.85, "{bundled} bundled, {separate} separate");
}

#[tokio::test]
async fn a_commit_freezes_and_only_a_withdrawal_follows() {
    let db = db_or_skip!();
    estate(&db).await;
    let on = day(ON);
    let draft = db.store.save_plan(None, settings("sparte:gas frist:..2028", 5)).await.unwrap();
    assert_eq!(draft.state, PlanState::Draft);
    // A draft changes freely and writes no visit.
    let draft = db.store.save_plan(Some(draft.id), settings("sparte:gas frist:..2028", 3)).await.unwrap();
    assert_eq!(draft.settings.capacity, 3);

    let committed = db.store.commit_plan(PlanRef::Id(draft.id), "mk", on).await.unwrap();
    assert_eq!(
        (committed.state, committed.number, committed.label().as_deref()),
        (PlanState::Committed, Some(1), Some("P-1"))
    );
    assert_eq!(committed.committed.as_ref().map(|c| c.1.as_str()), Some("mk"));
    let before = db.store.plan_visits(draft.id).await.unwrap();
    assert!(!before.is_empty());

    // Again, a change, a delete: refused, from the store and from the trigger beneath it.
    let code = |e: Error| match e {
        Error::Refused(r) => r.code,
        Error::Db(e) => panic!("{e}"),
    };
    assert_eq!(
        code(db.store.commit_plan(PlanRef::Id(draft.id), "mk", on).await.unwrap_err()),
        "plan-committed"
    );
    assert_eq!(
        code(db.store.save_plan(Some(draft.id), settings("frist:2027", 3)).await.unwrap_err()),
        "plan-committed"
    );
    assert_eq!(code(db.store.delete_plan(PlanRef::Number(1)).await.unwrap_err()), "plan-committed");
    for sql in [
        "UPDATE plan_visit SET month = NULL",
        "DELETE FROM plan_member",
        "UPDATE plan SET title = 'x'",
        "UPDATE plan SET state = 'draft', number = NULL, committed_at = NULL, committed_by = NULL",
        "DELETE FROM plan",
        "INSERT INTO plan_visit (plan_id, n, key) SELECT id, 9999, 'x' FROM plan",
    ] {
        let r = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(db.store.pool()).await;
        assert!(r.is_err(), "{sql} went through");
    }

    // A fact on a member does not move its visit; it finishes it.
    let first = &before[0];
    let members = db.store.plan_members_of(draft.id, &[first.n]).await.unwrap();
    let facts: Vec<Fact> = members
        .iter()
        .enumerate()
        .map(|(i, m)| {
            Fact::parse(&format!(
                r#"{{"id":"{}","recorded_at":"2030-01-01T08:00:{i:02}Z","effective":"2026-12-15","source":"test","kind":"removed","device":"{}"}}"#,
                Uuid::now_v7(),
                m.device
            ))
            .unwrap()
        })
        .collect();
    db.store.record(&facts).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();
    let after = db.store.plan_visits(draft.id).await.unwrap();
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(
            (a.n, a.month, &a.key, a.deadline, a.devices),
            (b.n, b.month, &b.key, b.deadline, b.devices)
        );
    }
    assert!(after[0].done_at.is_some() && before[0].done_at.is_none());
    assert_eq!(after.iter().filter(|v| v.done_at.is_some()).count(), 1);

    // `plan:` and `geplant` follow; a withdrawal ends them.
    let open = Query::parse("plan:ja").unwrap();
    let in_p1 = Query::parse("plan:P-1").unwrap();
    let planned = db.store.count(&open, on).await.unwrap();
    assert!(planned > 0);
    assert_eq!(db.store.count(&in_p1, on).await.unwrap(), planned + members.len() as u64);
    assert_eq!(code(db.store.withdraw_plan(PlanRef::Number(1), "mk", "").await.unwrap_err()), "plan-why");
    let w = db.store.withdraw_plan(PlanRef::Number(1), "mk", "Lieferung verschoben").await.unwrap();
    assert_eq!(w.state, PlanState::Withdrawn);
    assert_eq!(db.store.count(&open, on).await.unwrap(), 0);
    assert_eq!(db.store.count(&in_p1, on).await.unwrap(), 0);
    assert_eq!(
        code(db.store.withdraw_plan(PlanRef::Number(1), "mk", "nochmal").await.unwrap_err()),
        "plan-not-committed"
    );
    assert_eq!(
        db.store.plan_visits(draft.id).await.unwrap().len(),
        before.len(),
        "a withdrawal keeps the visits"
    );
}

#[tokio::test]
async fn a_late_visit_is_a_befund_and_two_plans_count_once() {
    let db = db_or_skip!();
    estate(&db).await;
    let on = day(ON);
    // One visit a month for everything due by 2028: most come too late.
    let late = db.store.save_plan(None, settings("frist:..2028", 1)).await.unwrap();
    db.store.commit_plan(PlanRef::Id(late.id), "mk", on).await.unwrap();
    let ample = db.store.save_plan(None, settings("frist:..2028", 100_000)).await.unwrap();
    let p2 = db.store.commit_plan(PlanRef::Id(ample.id), "mk", on).await.unwrap();
    assert_eq!(p2.number, Some(2));
    // The next visit is the earliest: P-2 puts everything in December, so nothing is late.
    let nach = Query::parse("befund:nach-frist").unwrap();
    let overdue_now = db.store.count(&Query::parse("frist:..2026-11-30 plan:ja").unwrap(), on).await.unwrap();
    assert_eq!(db.store.count(&nach, on).await.unwrap(), overdue_now, "only what is due before December");

    // A fact that ends a member's Frist early moves no visit, and makes the member nach-frist.
    let visits = db.store.plan_visits(ample.id).await.unwrap();
    let ns: Vec<i32> = visits.iter().map(|v| v.n).collect();
    let later = db.store.plan_members_of(ample.id, &ns).await.unwrap();
    let m = later.iter().find(|m| m.deadline.is_some_and(|d| d > day("2026-12-31"))).unwrap();
    let ended = Fact::parse(&format!(
        r#"{{"id":"{}","recorded_at":"{}","effective":"2026-11-05","source":"test","kind":"early-end","device":"{}","ground":1}}"#,
        Uuid::now_v7(),
        jiff::Timestamp::now(),
        m.device
    ))
    .unwrap();
    db.store.record(&[ended]).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();
    let this = Query::parse(&format!("befund:nach-frist {}", m.number)).unwrap();
    assert_eq!(db.store.count(&this, on).await.unwrap(), 1, "{} is nach-frist", m.number);
    let again = db.store.plan_visits(ample.id).await.unwrap();
    assert_eq!(
        again.iter().map(|v| (v.n, v.month, v.deadline)).collect::<Vec<_>>(),
        visits.iter().map(|v| (v.n, v.month, v.deadline)).collect::<Vec<_>>(),
        "the committed visits stay as they were"
    );
    let overdue_now = overdue_now + 1;
    db.store.withdraw_plan(PlanRef::Number(2), "mk", "zu viel").await.unwrap();
    assert!(db.store.count(&nach, on).await.unwrap() > overdue_now);
    let t = db.store.tally(on).await.unwrap();
    let pl = t.iter().find(|t| t.check == nameplate_core::finding::Check::PlanLate).unwrap();
    assert_eq!(pl.devices, db.store.count(&nach, on).await.unwrap());
}

#[tokio::test]
async fn refusals_name_their_reason() {
    let db = db_or_skip!();
    estate(&db).await;
    let on = day(ON);
    let code = |e: Error| match e {
        Error::Refused(r) => r.code,
        Error::Db(e) => panic!("{e}"),
    };
    let empty = db.store.save_plan(None, settings("hersteller:QQQ", 10)).await.unwrap();
    assert_eq!(code(db.store.commit_plan(PlanRef::Id(empty.id), "mk", on).await.unwrap_err()), "plan-empty");
    let mut past = settings("frist:2027", 10);
    past.start = Month::parse("2026-10").unwrap();
    let past = db.store.save_plan(None, past).await.unwrap();
    assert_eq!(
        code(db.store.commit_plan(PlanRef::Id(past.id), "mk", on).await.unwrap_err()),
        "plan-start-past"
    );
    assert_eq!(code(db.store.commit_plan(PlanRef::Id(past.id), "", on).await.unwrap_err()), "sign-invalid");
    assert_eq!(
        code(db.store.save_plan(None, settings("frsit:2027", 10)).await.unwrap_err()),
        "query-invalid"
    );
    assert_eq!(code(db.store.commit_plan(PlanRef::Number(77), "mk", on).await.unwrap_err()), "plan-unknown");
    let mut imsys = settings("frist:2027", 10);
    imsys.reason = Reason::Imsys;
    assert_eq!(code(db.store.save_plan(None, imsys).await.unwrap_err()), "plan-notice-missing");
    db.store.delete_plan(PlanRef::Id(empty.id)).await.unwrap();
    assert!(db.store.plan(PlanRef::Id(empty.id)).await.unwrap().is_none());
}

async fn send(
    app: &axum::Router,
    method: &str,
    path: &str,
    host: &str,
    body: &str,
) -> (StatusCode, serde_json::Value) {
    let r = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, host)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app.clone().oneshot(r).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

#[tokio::test]
async fn the_api_writes_from_this_machine_only_and_reads_alike() {
    let db = db_or_skip!();
    estate(&db).await;
    let app = api::router(Api { today: Some(day(ON)), ..Api::new(db.store.clone()) });
    let body = r#"{"title":"Gas 2027","reason":"turnuswechsel","scope":"sparte:gas frist:2027","start":"2026-12","capacity":20}"#;
    let local = "127.0.0.1:8080";
    // A preview writes nothing and needs no loopback.
    let (s, preview) = send(&app, "POST", "/api/v1/plans/preview", "nameplate.example", body).await;
    assert_eq!(s, StatusCode::OK, "{preview}");
    assert!(preview["figures"]["members"].as_u64().unwrap() > 0);
    for (method, path) in [("POST", "/api/v1/plans")] {
        let (s, p) = send(&app, method, path, "nameplate.example", body).await;
        assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    }
    // A form body is refused before it is read.
    let form = Request::builder()
        .method("POST")
        .uri("/api/v1/plans")
        .header(header::HOST, local)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("title=x"))
        .unwrap();
    let r = app.clone().oneshot(form).await.unwrap();
    assert_eq!(r.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert!(db.store.plans().await.unwrap().is_empty(), "nothing saved");
    let (s, bad) = send(&app, "POST", "/api/v1/plans", local, &body.replace("20}", "0}")).await;
    assert_eq!(
        (s, bad["code"].as_str(), bad["field"].as_str()),
        (StatusCode::BAD_REQUEST, Some("plan-capacity"), Some("capacity"))
    );
    let (s, bad) =
        send(&app, "POST", "/api/v1/plans", local, &body.replace("sparte:gas", "sparte:gaz")).await;
    assert_eq!(
        (s, bad["code"].as_str(), bad["position"].as_u64()),
        (StatusCode::BAD_REQUEST, Some("query-invalid"), Some(8))
    );

    let (s, draft) = send(&app, "POST", "/api/v1/plans", local, body).await;
    assert_eq!(s, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["schedule"]["figures"], preview["figures"]);
    let id = draft["id"].as_str().unwrap();
    let (s, p) =
        send(&app, "POST", &format!("/api/v1/plans/{id}/commit"), "nameplate.example", r#"{"by":"mk"}"#)
            .await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    let (s, p) = send(&app, "POST", &format!("/api/v1/plans/{id}/commit"), local, r#"{"by":"mk"}"#).await;
    assert_eq!((s, p["number"].as_str()), (StatusCode::OK, Some("P-1")), "{p}");
    assert_eq!(p["progress"]["visits"], preview["figures"]["visits"]);
    let (s, again) = send(&app, "PUT", &format!("/api/v1/plans/{id}"), local, body).await;
    assert_eq!((s, again["code"].as_str()), (StatusCode::CONFLICT, Some("plan-committed")));
    let (s, list) = send(&app, "GET", "/api/v1/plans", "nameplate.example", "").await;
    assert_eq!((s, list["items"][0]["number"].as_str()), (StatusCode::OK, Some("P-1")));
    let (s, by_number) = send(&app, "GET", "/api/v1/plans/P-1", "nameplate.example", "").await;
    assert_eq!((s, by_number["id"].as_str()), (StatusCode::OK, Some(id)));
    let (s, _) = send(&app, "GET", "/api/v1/plans/P-9", local, "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
