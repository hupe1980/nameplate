//! The store's own guarantees: history the runtime role cannot rewrite, constraints that
//! hold without the code, bound parameters, and a cache that equals the derivation.
//! [002-register/SR-001] [002-register/SR-002] [002-register/SR-004] [002-register/SR-007]

mod common;

#[path = "../../../crates/nameplate-core/tests/common/histories.rs"]
mod histories;

use std::collections::BTreeSet;

use nameplate_core::register::ids::PlaceKey;
use nameplate_core::register::{Content, Fact};
use nameplated::store::Store;
use uuid::Uuid;

fn golden(name: &str) -> Vec<Fact> {
    let path = histories::files().into_iter().find(|p| p.to_string_lossy().contains(name)).unwrap();
    histories::recorded(&path).iter().map(|v| Fact::parse(&v.to_string()).unwrap()).collect()
}

async fn record_all(store: &Store, facts: &[Fact]) {
    for f in facts {
        store.record(std::slice::from_ref(f)).await.unwrap_or_else(|(_, e)| panic!("{}: {e}", f.id));
    }
}

async fn refused(c: &mut sqlx::PgConnection, sql: &'static str) -> String {
    match sqlx::raw_sql(sql).execute(c).await {
        Ok(_) => panic!("allowed: {sql}"),
        Err(e) => e.to_string(),
    }
}

#[tokio::test]
async fn the_runtime_role_cannot_rewrite_history() {
    let db = db_or_skip!();
    record_all(&db.store, &golden("H01")).await;
    let mut app = common::app(&db).await;
    for sql in [
        "UPDATE fact SET source = 'x'",
        "DELETE FROM fact",
        "TRUNCATE fact",
        "DELETE FROM installation",
        "DROP TABLE frist",
        "ALTER TABLE fact ADD COLUMN x int",
        "CREATE TABLE y (x int)",
        "UPDATE clock SET last_recorded = '1900-01-01'",
    ] {
        let e = refused(&mut app, sql).await;
        assert!(
            ["permission denied", "must be owner", "history", "only moves forward"]
                .iter()
                .any(|m| e.contains(m)),
            "{sql}: {e}"
        );
    }
    // Only an open record period may be closed; nothing else of an Einbau changes.
    for sql in [
        "UPDATE installation SET valid = daterange('2000-01-01', NULL)",
        "UPDATE installation SET recorded = tstzrange('2000-01-01', NULL)",
        "UPDATE installation SET recorded = tstzrange(lower(recorded), now()) WHERE NOT upper_inf(recorded)",
    ] {
        let e = refused(&mut app, sql).await;
        assert!(e.contains("installation history"), "{sql}: {e}");
    }
    // Not even the owner rewrites a fact.
    let mut owner = common::owner(&db).await;
    let e = refused(&mut owner, "UPDATE fact SET source = 'x'").await;
    assert!(e.contains("facts are history"), "{e}");
}

#[tokio::test]
async fn the_schema_refuses_overlaps_the_code_did_not_check() {
    let db = db_or_skip!();
    let mut facts = golden("H01");
    facts.truncate(3); // the Bauart, the receipt, the installation at the MeLo
    record_all(&db.store, &facts).await;
    let mut owner = common::owner(&db).await;
    // A second device in the same slot, straight into the table.
    let e = refused(
        &mut owner,
        "INSERT INTO device (id, bauart_id, flag, serial, number, received) \
         SELECT '00000000-0000-7000-8000-0d00000000ff', bauart_id, flag, 'other', 'other', received FROM device; \
         INSERT INTO installation (device_id, place_id, role, valid, recorded, fact_id) \
         SELECT '00000000-0000-7000-8000-0d00000000ff', place_id, role, daterange('2024-03-01', NULL), \
                tstzrange(now(), NULL), fact_id FROM installation",
    )
    .await;
    assert!(e.contains("slot_taken"), "{e}");
    // The same device in a second place.
    let e = refused(
        &mut owner,
        "INSERT INTO place (site) VALUES ('elsewhere'); \
         INSERT INTO installation (device_id, place_id, role, valid, recorded, fact_id) \
         SELECT device_id, (SELECT id FROM place WHERE site = 'elsewhere'), role, daterange('2024-03-01', NULL), \
                tstzrange(now(), NULL), fact_id FROM installation",
    )
    .await;
    assert!(e.contains("device_in_two_places"), "{e}");
}

#[tokio::test]
async fn hostile_keys_are_only_ever_values() {
    let db = db_or_skip!();
    record_all(&db.store, &golden("H01")).await;
    for key in ["' OR 1=1 --", "Z-1' OR '1'='1", "x/y/' OR ''='", "EMH:' OR 1=1 --", "%", "*"] {
        assert_eq!(db.store.find(key).await.unwrap(), None, "{key}");
    }
    let place = PlaceKey::parse("WS-7' OR 1=1 --", "").unwrap();
    assert_eq!(
        db.store.place(&place, "2024-07-01".parse().unwrap(), None).await.unwrap(),
        [] as [(nameplate_core::register::ids::Role, uuid::Uuid); 0]
    );
    // The store still answers, and nothing was dropped.
    assert!(db.store.find("Z-1").await.unwrap().is_some());
}

#[tokio::test]
async fn the_cache_equals_the_derivation_after_every_fact() {
    let db = db_or_skip!();
    let mut devices = BTreeSet::new();
    for name in ["H01", "H02", "H03", "H04"] {
        let db = common::fresh().await.unwrap_or_else(|| unreachable!("{}", db.name));
        for f in golden(name) {
            if let Content::DeviceReceived { device, .. } = &f.content {
                devices.insert(*device);
            }
            db.store
                .record(std::slice::from_ref(&f))
                .await
                .unwrap_or_else(|(_, e)| panic!("{name} {}: {e}", f.id));
            for d in &devices {
                let Some(v) = db.store.device(*d, None).await.unwrap() else { continue };
                let c = v.cached.as_ref().unwrap_or_else(|| panic!("{name} {d}: no cache row"));
                assert_eq!(c.digest, v.frist.digest, "{name} {d} after {}", f.id);
                assert_eq!(c.due, v.frist.due(), "{name} {d} after {}", f.id);
            }
            // What the horizon reads from the cache row is what the device row says.
            let stale: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM frist f JOIN device d ON d.id = f.device_id \
                 WHERE f.bauart_id <> d.bauart_id \
                    OR f.on_books <> (d.retired IS NULL AND d.disposed IS NULL)",
            )
            .fetch_one(db.store.pool())
            .await
            .unwrap();
            assert_eq!(stale, 0, "{name} after {}", f.id);
        }
        devices.clear();
    }
}

#[tokio::test]
async fn a_rederivation_reports_drift_and_writes_only_with_apply() {
    let db = db_or_skip!();
    record_all(&db.store, &golden("H04")).await;
    let clean = db.store.rederive(false).await.unwrap();
    assert!(clean.checked > 0);
    assert_eq!(clean.changed, 0, "{clean:?}");

    let mut owner = common::owner(&db).await;
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT device_id FROM frist WHERE due IS NOT NULL ORDER BY device_id LIMIT 2")
            .fetch_all(&mut owner)
            .await
            .unwrap();
    assert_eq!(ids.len(), 2);
    sqlx::query("UPDATE frist SET due = due + 365 WHERE device_id = $1")
        .bind(ids[0])
        .execute(&mut owner)
        .await
        .unwrap();
    sqlx::query("UPDATE frist SET rule_version = 'old' WHERE device_id = $1")
        .bind(ids[1])
        .execute(&mut owner)
        .await
        .unwrap();

    let dry = db.store.rederive(false).await.unwrap();
    assert_eq!(dry.changed, 2, "{dry:?}");
    assert_eq!(dry.earlier, 1);
    let listed: BTreeSet<Uuid> = dry.examples.iter().map(|c| c.device).collect();
    assert_eq!(listed, ids.iter().copied().collect());
    assert!(dry.examples.iter().any(|c| c.rule_changed));
    assert_eq!(db.store.rederive(false).await.unwrap().changed, 2, "a dry run wrote");

    let applied = db.store.rederive(true).await.unwrap();
    assert_eq!(applied.changed, 2);
    assert_eq!(db.store.rederive(false).await.unwrap().changed, 0);
}
