//! Queries and Befunde: the store answers what the pure core means, over all of
//! Musterstadt plus the cases it lacks. [004-befunde/SR-002] [004-befunde/SR-003]
//! [004-befunde/SR-004] [004-befunde/SR-005] [004-befunde/SR-007]

mod common;

use std::collections::HashMap;

use jiff::civil::Date;
use nameplate_core::finding::{Check, SubjectKind};
use nameplate_core::import::ErpFrist;
use nameplate_core::query::{Entry, Query};
use nameplate_core::register::Fact;
use nameplate_core::register::device::{Bauart, Device, effective_facts};
use nameplate_core::register::frist::{FristState, frist_of};
use nameplated::api::{self, Api, ListParams, OnParam};
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::store::Store;
use uuid::Uuid;

fn day(s: &str) -> Date {
    s.parse().unwrap()
}

const ON: &str = "2026-11-02";

/// Facts Musterstadt lacks: a Bauart without a basis for a Frist (three devices: installed,
/// in stock, retired), and a Bauart whose designation and device number hold LIKE's
/// wildcards.
fn extras() -> Vec<String> {
    let at = |n: u32| format!("2026-11-02T22:{n:02}:00Z");
    let mut n = 0;
    let mut f = |kind: &str, effective: &str, body: &str| {
        n += 1;
        format!(
            r#"{{"id":"00000000-0000-7000-9000-{n:012}","recorded_at":"{}","effective":"{effective}","source":"test","kind":"{kind}",{body}}}"#,
            at(n)
        )
    };
    let nobasis = "00000000-0000-7000-9000-0000000000b1";
    let wild = "00000000-0000-7000-9000-0000000000b2";
    let mut out = vec![
        f(
            "bauart-recorded",
            "2020-01-01",
            &format!(r#""bauart":"{nobasis}","flag":"XMZ","designation":"Alt_1 100%""#),
        ),
        f(
            "bauart-recorded",
            "2020-01-01",
            &format!(r#""bauart":"{wild}","flag":"XMZ","designation":"AltX1 100x","row":"6.1""#),
        ),
    ];
    for (i, (bauart, serial, number)) in
        [(nobasis, "Z1", "Z-1"), (nobasis, "Z2", "Z-2"), (nobasis, "Z3", "Z-3"), (wild, "Z4", "Z%4")]
            .iter()
            .enumerate()
    {
        let device = format!("00000000-0000-7000-9000-0000000000d{i}");
        out.push(f(
            "device-received",
            "2021-03-01",
            &format!(r#""device":"{device}","bauart":"{bauart}","serial":"{serial}","number":"{number}","marking":"M20""#),
        ));
        if i == 0 || i == 3 {
            out.push(f(
                "installed",
                "2021-04-01",
                &format!(r#""device":"{device}","place":{{"site":"ZZ-{i:07}"}},"role":"meter""#),
            ));
        }
        if i == 2 {
            out.push(f("retired", "2022-01-01", &format!(r#""device":"{device}""#)));
        }
    }
    out
}

struct World {
    api: Api,
    entries: Vec<Entry>,
    replayed: Vec<(Device, Bauart, FristState)>,
}

impl World {
    /// The pure lines on another Stichtag, with the same claims.
    fn on(&self, on: Date) -> Vec<Entry> {
        self.replayed
            .iter()
            .zip(&self.entries)
            .map(|((d, b, f), e)| Entry {
                erp: e.erp,
                plans: e.plans.clone(),
                ..Entry::of(d, b, Some(f), on)
            })
            .collect()
    }
}

/// Musterstadt and the extras in the store, the same replayed by the pure core, and ERP
/// claims on a few devices: some agree, some do not.
async fn world(db: &common::TestDb) -> World {
    let on = day(ON);
    let estate = generate(Plan { scale: 1, seed: 7, on });
    load(&db.store, &estate).await.unwrap();
    let extras: Vec<Fact> = extras().iter().map(|j| Fact::parse(j).unwrap()).collect();
    db.store.record(&extras).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();

    let bauarten: HashMap<Uuid, Bauart> = estate
        .bauarten
        .iter()
        .chain(&extras)
        .filter_map(|f| Bauart::from_content(&f.content))
        .map(|b| (b.id, b))
        .collect();
    let mut units: Vec<Vec<Fact>> = estate.devices.clone();
    let mut by_device: HashMap<Uuid, Vec<Fact>> = HashMap::new();
    for f in &extras {
        if let nameplate_core::register::Subject::Device(d) = f.content.subject() {
            by_device.entry(d).or_default().push(f.clone());
        }
    }
    units.extend(by_device.into_values());
    let replayed: Vec<(Device, Bauart, FristState)> = units
        .iter()
        .filter_map(|unit| {
            let id = unit.iter().find_map(|f| match f.content.subject() {
                nameplate_core::register::Subject::Device(d) => Some(d),
                _ => None,
            })?;
            let d = Device::replay(id, &effective_facts(unit), |b| bauarten.get(&b)).ok()?;
            let b = bauarten.get(&d.identity.bauart)?;
            let f = frist_of(&d, b).ok()?;
            Some((d, b.clone(), f))
        })
        .collect();
    let mut entries: Vec<Entry> = replayed.iter().map(|(d, b, f)| Entry::of(d, b, Some(f), on)).collect();

    // Claims: every 997th device on the books, the even ones agreeing, the odd ones a year off.
    let import = Uuid::now_v7();
    let mut c = common::owner(db).await;
    sqlx::query(
        "INSERT INTO import (id, committed_at, committed_by, profile, profile_digest, file_digest, rows, facts, counts) \
         VALUES ($1, '2026-10-01T09:00:00Z', 'test', 'standard', repeat('0', 64), repeat('0', 64), 0, 0, '{}')",
    )
    .bind(import)
    .execute(&mut c)
    .await
    .unwrap();
    let mut n = 0;
    for e in entries.iter_mut().filter(|e| e.on_books).step_by(997) {
        n += 1;
        let claim = match (e.due, n % 3) {
            (Some(d), 0) => ErpFrist::Year(d.year()),
            (Some(d), 1) => ErpFrist::Year(d.year() + 1),
            (Some(d), _) => ErpFrist::Day(d.yesterday().unwrap()),
            (None, _) => ErpFrist::Year(2030),
        };
        let (dd, yy) = match claim {
            ErpFrist::Day(d) => (Some(d.to_string()), None),
            ErpFrist::Year(y) => (None, Some(y)),
        };
        sqlx::query("INSERT INTO erp_claim (device_id, day, year, import_id) VALUES ($1, $2::date, $3, $4)")
            .bind(e.id)
            .bind(dd)
            .bind(yy)
            .bind(import)
            .execute(&mut c)
            .await
            .unwrap();
        e.erp = Some((claim, day("2026-10-01")));
    }
    commit_plans(db, &mut c, &mut entries, on).await;
    sqlx::query("ANALYZE").execute(&mut c).await.unwrap();
    let api = Api { today: Some(on), ..Api::new(db.store.clone()) };
    World { api, entries, replayed }
}

/// Two committed plans and a withdrawn one: a tight one with late visits, an ample one, and
/// one withdrawn that counts for nothing. The pure lines read the frozen visits.
async fn commit_plans(db: &common::TestDb, c: &mut sqlx::PgConnection, entries: &mut [Entry], on: Date) {
    for (scope, capacity, withdraw) in
        [("frist:..2028", 3, false), ("sparte:wasser", 100_000, false), ("frist:2027", 5, true)]
    {
        let s = nameplate_core::plan::PlanSettings {
            title: scope.into(),
            reason: nameplate_core::plan::Reason::Turnuswechsel,
            scope: scope.into(),
            start: nameplate_core::plan::Month::parse("2026-12").unwrap(),
            capacity,
            compare: None,
            bundle: true,
            target: None,
            notice: None,
        };
        let p = db.store.save_plan(None, s).await.unwrap();
        let p = db.store.commit_plan(nameplated::plans::PlanRef::Id(p.id), "test", on).await.unwrap();
        if withdraw {
            db.store.withdraw_plan(nameplated::plans::PlanRef::Id(p.id), "test", "Probe").await.unwrap();
        }
    }
    let frozen: Vec<(Uuid, i32, Option<String>, String)> = sqlx::query_as(
        "SELECT m.device_id, p.number, v.month::text, (p.committed_at AT TIME ZONE 'Europe/Berlin')::date::text \
         FROM plan_member m JOIN plan p ON p.id = m.plan_id AND p.state = 'committed' \
         JOIN plan_visit v ON v.plan_id = m.plan_id AND v.n = m.visit",
    )
    .fetch_all(&mut *c)
    .await
    .unwrap();
    let mut plans: HashMap<Uuid, Vec<nameplate_core::query::Planned>> = HashMap::new();
    for (device, number, month, committed) in frozen {
        plans.entry(device).or_default().push(nameplate_core::query::Planned {
            plan: u32::try_from(number).unwrap(),
            month: month.map(|m| nameplate_core::plan::Month::of(day(&m))),
            done: false,
            committed: day(&committed),
        });
    }
    for e in entries.iter_mut() {
        e.plans = plans.remove(&e.id).unwrap_or_default();
    }
}

/// Every page of a query through the store, in order.
async fn all(store: &Store, q: &Query, on: Date) -> Vec<Uuid> {
    let mut out = Vec::new();
    let mut after = None;
    loop {
        let page = store.matching(q, on, after, 500).await.unwrap();
        out.extend(page.iter().map(|f| f.entry.id));
        match page.last() {
            Some(l) if page.len() == 500 => after = Some((l.entry.due, l.entry.id)),
            _ => return out,
        }
    }
}

fn pure(entries: &[Entry], q: &Query, on: Date) -> Vec<Uuid> {
    let mut hit: Vec<&Entry> = entries.iter().filter(|e| q.matches(e, on)).collect();
    hit.sort_by_key(|e| e.order());
    hit.iter().map(|e| e.id).collect()
}

const QUERIES: [&str; 54] = [
    "",
    "frist:2027",
    "frist:2026..2028",
    "frist:..2025",
    "frist:2031..",
    "frist:31.12.2027",
    "frist:01.01.2027..30.06.2027",
    "frist:6m",
    "frist:120m",
    "frist:keine",
    "-frist:keine",
    "status:gültig",
    "status:läuft-ab",
    "status:abgelaufen",
    "status:vorzeitig",
    "status:ohne-frist",
    "status:abgelaufen,vorzeitig",
    "ist:eingebaut",
    "ist:lager",
    "-ist:eingebaut",
    "sparte:strom",
    "sparte:gas",
    "sparte:wasser",
    "sparte:wärme",
    "sparte:gas,wasser -sparte:wasser",
    "-sparte:strom",
    "zeile:6",
    "zeile:6.1",
    "zeile:5.6",
    "zeile:6.8",
    "hersteller:XMA",
    "-hersteller:XMA,XMB",
    "bauart:\"Musterzähler F16\"",
    "bauart:muster*",
    "bauart:*eHZ*",
    "bauart:alt_1*",
    "bauart:*100%",
    "platz:DE99999*",
    "platz:ws-*",
    "-platz:DE*",
    "E-00000*",
    "befund:überfällig",
    "befund:vorzeitig",
    "befund:erp",
    "befund:ohne-beginn",
    "befund:ohne-grundlage",
    "befund:bald",
    "befund:nach-frist",
    "plan:ja",
    "plan:nein",
    "plan:P-1",
    "plan:P-2,P-3 -befund:nach-frist",
    "-plan:P-1 sparte:strom",
    "sparte:gas frist:2027 ist:eingebaut -hersteller:XMB",
];

#[tokio::test]
async fn the_store_answers_what_the_core_means() {
    let db = db_or_skip!();
    let w = world(&db).await;
    let on = day(ON);
    for text in QUERIES {
        let q = Query::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        let want = pure(&w.entries, &q, on);
        let got = all(&db.store, &q, on).await;
        assert_eq!(got.len(), want.len(), "{text}: count");
        assert_eq!(got, want, "{text}: order");
        assert_eq!(db.store.count(&q, on).await.unwrap(), want.len() as u64, "{text}: total");
    }
    // Other Stichtage, for the keys that depend on one.
    for on in [day("2025-01-01"), day("2027-06-30"), day("2030-12-31")] {
        for text in [
            "status:läuft-ab",
            "status:gültig",
            "ist:lager",
            "frist:12m",
            "befund:überfällig",
            "befund:bald",
            "befund:nach-frist",
        ] {
            let q = Query::parse(text).unwrap();
            assert_eq!(all(&db.store, &q, on).await, pure(&w.on(on), &q, on), "{text} on {on}");
        }
    }
    // Every check finds something here, and the wildcards matched literally.
    // `auftrag` needs a field report and the gateway checks imsys's state, which only the
    // store holds (tests/work.rs, tests/gateway.rs).
    for c in Check::ALL.into_iter().filter(|c| *c != Check::Auftrag && !c.is_gateway()) {
        let q = Query::parse(&format!("befund:{}", c.word())).unwrap();
        assert!(!pure(&w.entries, &q, on).is_empty(), "{} finds nothing", c.code());
    }
    let q = Query::parse("bauart:alt_1*").unwrap();
    assert_eq!(
        pure(&w.entries, &q, on).len(),
        2,
        "the _ is literal: Alt_1 (the retired one off the books), not AltX1"
    );
}

#[tokio::test]
async fn the_befunde_count_what_the_checks_find() {
    let db = db_or_skip!();
    let w = world(&db).await;
    let on = day(ON);
    let tally = db.store.tally(on).await.unwrap();
    assert_eq!(tally.iter().map(|t| t.check).collect::<Vec<_>>(), Check::ALL);
    for t in &tally {
        let hit: Vec<&Entry> = w.entries.iter().filter(|e| t.check.holds(e, on)).collect();
        assert_eq!(t.devices, hit.len() as u64, "{}", t.check.code());
        let subjects = match t.check.subject() {
            SubjectKind::Device => hit.len(),
            SubjectKind::Bauart => {
                hit.iter().map(|e| e.bauart).collect::<std::collections::HashSet<_>>().len()
            }
            // No gateway state in this world (tests/gateway.rs).
            SubjectKind::Gateway => 0,
        };
        assert_eq!(t.subjects, subjects as u64, "{}", t.check.code());
        assert_eq!(t.since, hit.iter().filter_map(|e| t.check.since(e, on)).min(), "{}", t.check.code());
        if t.check.subject() == SubjectKind::Device {
            let mut want: Vec<(Date, Uuid)> =
                hit.iter().map(|e| (t.check.since(e, on).unwrap(), e.id)).collect();
            want.sort();
            let want: Vec<Uuid> = want.into_iter().take(3).map(|(_, id)| id).collect();
            assert_eq!(t.oldest, want, "{}", t.check.code());
        }
    }
    let nobasis = db.store.bauarten_without_basis(on, 3).await.unwrap();
    assert_eq!(nobasis.len(), 1);
    assert_eq!(
        (nobasis[0].designation.as_str(), nobasis[0].devices),
        ("Alt_1 100%", 2),
        "the retired one is off the books"
    );

    // The answer lists every check, also at zero, and each count is its query's total.
    let f = api::read_findings(&w.api, &OnParam { on: None }).await.unwrap();
    assert_eq!(f.checks.len(), Check::ALL.len());
    for c in &f.checks {
        let list = api::read_devices(&w.api, &ListParams { q: Some(c.query.clone()), ..Default::default() })
            .await
            .unwrap();
        assert_eq!(list.total, Some(c.devices), "{}", c.code);
        assert!(c.oldest.len() <= 3);
    }
}

#[tokio::test]
async fn a_query_is_bounded_and_never_sql() {
    let db = db_or_skip!();
    let w = world(&db).await;
    let ask = |q: &str, cursor: Option<String>, limit: Option<u32>| {
        let p = ListParams { q: Some(q.to_owned()), on: None, cursor, limit };
        let api = w.api.clone();
        async move { api::read_devices(&api, &p).await }
    };
    // Values are bound, wildcards literal: nothing matches, nothing changes.
    for q in [r#"bauart:"x' OR 1=1 --""#, r#"platz:"'; DROP TABLE device; --""#, "%", "_*", r"\*"] {
        let l = ask(q, None, None).await.unwrap();
        assert_eq!(l.total, Some(0), "{q}");
    }
    assert!(ask("", None, Some(1)).await.unwrap().total.unwrap() > 50_000);
    // LIKE's wildcards in a number are its own characters: `Z%*` is Z%4, `Z_*` nothing.
    let literal = ask("Z%*", None, None).await.unwrap();
    assert_eq!(literal.items.iter().map(|i| i.number.as_str()).collect::<Vec<_>>(), ["Z%4"]);
    assert_eq!(ask("Z_*", None, None).await.unwrap().total, Some(0));

    // Refused whole, with the position.
    let p = ask("frsit:2027 ist:eingebaut", None, None).await.unwrap_err();
    assert_eq!(
        (p.status, p.code.as_str(), p.position, p.hint.as_deref()),
        (400, "query-invalid", Some(1), Some("frist"))
    );
    let many = vec!["ist:eingebaut"; 21].join(" ");
    assert_eq!(ask(&many, None, None).await.unwrap_err().position, Some(281));

    // A page is at most 500; a cursor belongs to its query.
    let big = ask("", None, Some(100_000)).await.unwrap();
    assert_eq!(big.items.len(), 500);
    let first = ask("ist:eingebaut", None, Some(2)).await.unwrap();
    let cursor = first.next_cursor.clone().unwrap();
    let second = ask("ist:eingebaut", Some(cursor.clone()), Some(2)).await.unwrap();
    assert_eq!(second.total, None, "the total comes with the first page");
    assert_ne!(second.items[0].device, first.items[1].device);
    assert_eq!(ask("ist:lager", Some(cursor), Some(2)).await.unwrap_err().code, "cursor-invalid");

    // A statement past its limit is cancelled and said so, not taken for an outage.
    let hasty = Api { store: db.store.clone().with_read_timeout(1), ..w.api.clone() };
    let p = api::read_findings(&hasty, &api::OnParam::default()).await.unwrap_err();
    assert_eq!((p.status, p.code.as_str()), (503, "query-too-slow"), "{}", p.detail);
}

#[tokio::test]
async fn an_erp_claim_never_moves_a_frist() {
    let db = db_or_skip!();
    let w = world(&db).await;
    let on = day(ON);
    let differs = w.entries.iter().find(|e| Check::ErpDiffers.holds(e, on) && e.due.is_some()).unwrap();
    let d = api::read_device(&w.api, &differs.id.to_string(), &api::Dates::default()).await.unwrap();
    assert_eq!(d.frist.due, differs.due.map(|d| d.to_string()), "the derivation stands");
    assert_eq!(d.cache_matches, Some(true));
    assert!(
        d.findings.iter().any(|f| f.code == "erp-differs"),
        "{:?}",
        d.findings.iter().map(|f| &f.code).collect::<Vec<_>>()
    );
    let r = db.store.rederive(false).await.unwrap();
    assert_eq!(r.changed, 0, "claims are no input: {r:?}");
}

#[tokio::test]
async fn a_befund_ends_when_its_cause_is_recorded_away() {
    // [004-befunde/SR-007] Nothing closes a Befund but a fact: the removal of a meter that is
    // overdue, ended early or due soon; the Eichung of a meter without a start.
    let db = db_or_skip!();
    let w = world(&db).await;
    let on = day(ON);
    let one = |c: Check| w.entries.iter().find(|e| c.holds(e, on)).unwrap().id;
    let removed = [Check::ExpiredInstalled, Check::EndedEarlyInstalled, Check::DueSoon].map(|c| (c, one(c)));
    let unstarted = one(Check::NoStart);
    let before = db.store.tally(on).await.unwrap();

    let mut facts: Vec<String> = removed
        .iter()
        .enumerate()
        .map(|(n, (_, device))| {
            format!(
                r#"{{"id":"{}","recorded_at":"2026-11-03T08:0{n}:00Z","effective":"{ON}","source":"test","kind":"removed","device":"{device}"}}"#,
                Uuid::now_v7()
            )
        })
        .collect();
    facts.push(format!(
        r#"{{"id":"{}","recorded_at":"2026-11-03T08:09:00Z","effective":"2026-10-01","source":"test","kind":"eichung","device":"{unstarted}"}}"#,
        Uuid::now_v7()
    ));
    let facts: Vec<Fact> = facts.iter().map(|j| Fact::parse(j).unwrap()).collect();
    db.store.record(&facts).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();

    let codes = |key: Uuid| {
        let api = w.api.clone();
        async move {
            let d = api::read_device(&api, &key.to_string(), &api::Dates::default()).await.unwrap();
            d.findings.into_iter().map(|f| f.code).collect::<Vec<_>>()
        }
    };
    let after = db.store.tally(on).await.unwrap();
    let count = |t: &[nameplated::find::Tally], c: Check| t.iter().find(|x| x.check == c).unwrap().devices;
    for (c, device) in removed.iter().copied().chain([(Check::NoStart, unstarted)]) {
        assert!(!codes(device).await.contains(&c.code().to_owned()), "{c:?} still on {device}");
        assert_eq!(count(&after, c), count(&before, c) - 1, "{c:?}");
        let q = format!("befund:{}", c.word());
        let still =
            api::read_devices(&w.api, &ListParams { q: Some(q), ..Default::default() }).await.unwrap();
        assert!(still.items.iter().all(|i| i.device != device), "{c:?} still lists {device}");
    }
}

#[tokio::test]
async fn a_bauart_given_its_basis_is_no_befund_any_more() {
    // [004-befunde/SR-007] The Bauart without a basis ends with the corrected record that gives
    // it an Anlage 7 row; its devices then get a Frist.
    let db = db_or_skip!();
    let w = world(&db).await;
    let on = day(ON);
    let nobasis = |t: &[nameplated::find::Tally]| {
        let t = t.iter().find(|x| x.check == Check::NoBasis).unwrap();
        (t.subjects, t.devices)
    };
    assert_eq!(nobasis(&db.store.tally(on).await.unwrap()), (1, 2), "the installed and the stocked device");

    let fix = format!(
        r#"{{"id":"{}","recorded_at":"2026-11-03T08:00:00Z","effective":"2020-01-01","source":"test","kind":"corrected","corrects":"00000000-0000-7000-9000-000000000001","replacement":{{"kind":"bauart-recorded","bauart":"00000000-0000-7000-9000-0000000000b1","flag":"XMZ","designation":"Alt_1 100%","row":"6.1"}}}}"#,
        Uuid::now_v7()
    );
    db.store.record(&[Fact::parse(&fix).unwrap()]).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();

    assert_eq!(nobasis(&db.store.tally(on).await.unwrap()), (0, 0));
    let d = api::read_device(&w.api, "Z-1", &api::Dates::default()).await.unwrap();
    assert!(d.frist.due.is_some(), "{:?}", d.frist);
    assert!(d.findings.iter().all(|f| f.code != "no-basis"));
}
