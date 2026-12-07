//! Stadtwerke Musterstadt: deterministic, valid by construction, consistent once loaded.

mod common;

use jiff::civil::Date;
use nameplate_core::query::Query;
use nameplated::musterstadt::{Plan, generate, load};
use sha2_free::digest;

/// A dependency-free fingerprint of every fact's JSON (FNV-1a, 64 bit).
mod sha2_free {
    pub fn digest(lines: impl Iterator<Item = String>) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for l in lines {
            for b in l.bytes().chain(*b"\n") {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    }
}

fn on() -> Date {
    "2026-11-02".parse().unwrap()
}

#[test]
fn the_same_seed_gives_the_same_estate() {
    let plan = Plan { scale: 1, seed: 7, on: on() };
    let a = generate(plan);
    let b = generate(plan);
    assert_eq!(
        digest(a.facts().map(nameplate_core::register::Fact::to_json)),
        digest(b.facts().map(nameplate_core::register::Fact::to_json))
    );
    let c = generate(Plan { seed: 8, ..plan });
    assert_ne!(
        digest(a.facts().map(nameplate_core::register::Fact::to_json)),
        digest(c.facts().map(nameplate_core::register::Fact::to_json))
    );
    // Nothing happens after the Stichtag, and every fact is one the contract accepts.
    for f in a.facts() {
        assert!(f.effective <= on(), "{}", f.to_json());
        nameplate_core::register::Fact::parse(&f.to_json())
            .unwrap_or_else(|r| panic!("{}: {}", r.code, f.to_json()));
    }
    // A device is received before anything else about it is recorded, at any scale: the
    // store replays each device in record order.
    for unit in &a.devices {
        let receipt = unit
            .iter()
            .find(|f| matches!(f.content, nameplate_core::register::Content::DeviceReceived { .. }))
            .expect("a receipt");
        for f in unit.iter().filter(|f| f.id != receipt.id) {
            assert!(receipt.recorded_at < f.recorded_at, "{} before {}", f.to_json(), receipt.to_json());
        }
    }
    let devices = a.devices.len();
    assert!((50_000..58_000).contains(&devices), "{devices} devices");
}

#[tokio::test]
async fn musterstadt_loads_and_its_cache_holds() {
    let db = db_or_skip!();
    let estate = generate(Plan { scale: 1, seed: 7, on: on() });
    let started = std::time::Instant::now();
    let loaded = load(&db.store, &estate).await.unwrap();
    assert_eq!(db.store.events(0, 10).await.unwrap(), vec![], "the seed emits no events");
    eprintln!("loaded {loaded:?} in {:?}", started.elapsed());
    assert_eq!(usize::try_from(loaded.devices).unwrap(), estate.devices.len());
    // The planner has statistics before the first question: without them the due list walks
    // every device (seconds at ×20, not milliseconds).
    let unanalyzed: Vec<String> = sqlx::query_scalar(
        "SELECT relname::text FROM pg_stat_user_tables \
         WHERE relname IN ('device', 'frist', 'installation', 'fact') AND last_analyze IS NULL",
    )
    .fetch_all(db.store.pool())
    .await
    .unwrap();
    assert_eq!(unanalyzed, Vec::<String>::new(), "the seed analyzes what it loaded");
    // A second load is refused: Musterstadt goes into an empty register only.
    assert!(load(&db.store, &estate).await.is_err());

    let h = db.store.horizon(on(), 2035).await.unwrap();
    let (overdue, without, books) =
        (h.total(None), h.without.values().sum::<u64>(), h.devices.values().sum::<u64>());
    eprintln!("overdue {overdue} without {without} on the books {books}");
    assert!(overdue > 0 && overdue * 10 < books, "{h:?}");
    assert!(without > 0, "gateways have no Frist");

    let q = Query::parse("status:abgelaufen ist:eingebaut").unwrap();
    let first = db.store.matching(&q, on(), None, 50).await.unwrap();
    assert_eq!(first.len(), 50);
    assert!(first.windows(2).all(|w| w[0].entry.order() < w[1].entry.order()));
    let last = &first.last().unwrap().entry;
    let next = db.store.matching(&q, on(), Some((last.due, last.id)), 50).await.unwrap();
    assert!(next[0].entry.order() > last.order());

    // A recorded fact afterwards goes through the same store, and nothing drifted.
    let r = db.store.rederive(false).await.unwrap();
    assert_eq!(r.changed, 0, "{r:?}");
}
