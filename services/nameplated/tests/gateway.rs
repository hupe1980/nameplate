//! Gateway states from imsys: a signed state lands, the latest revision wins, the Befunde
//! follow it, and only a broken contract is refused.
//! [SR-001] [SR-002] [SR-003] [SR-010]

mod common;

use std::time::Instant;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use jiff::civil::Date;
use nameplate_core::finding::Check;
use nameplate_core::query::Query;
use nameplate_service::health::Readiness;
use nameplate_service::serve::Server;
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key};
use nameplated::gateway::{self, DATASCHEMA, Kept, Origin};
use nameplated::gateway_hook::PATH;
use nameplated::hooks::{Hook, Hooks};
use nameplated::musterstadt::{Plan, generate, load};
use nameplated::store::Store;
use serde_json::{Value, json};
use sqlx::Row as _;
use tower::ServiceExt as _;
use uuid::Uuid;

const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
const OTHER: &str = "whsec_C2FVsBQIhrscChlQIMV+b5sSYspob7oD";
const ON: &str = "2026-11-02";
const SCHEMA: &str = include_str!("contracts/imsys/de.imsys.gateway.state.changed.schema.json");
const EXAMPLE: &str = include_str!("contracts/imsys/de.imsys.gateway.state.changed.example.json");

fn day(s: &str) -> Date {
    s.parse().unwrap()
}

/// A gateway installed in a building, and a meter installed in another.
struct Scene {
    gateway: Uuid,
    din: String,
    meter: String,
}

async fn scene(store: &Store) -> Scene {
    let mut e = generate(Plan { scale: 1, seed: 11, on: day(ON) });
    e.devices.truncate(3_000);
    load(store, &e).await.unwrap();
    let pick =
        |sql: &'static str| async move { sqlx::query(sql).bind(ON).fetch_one(store.pool()).await.unwrap() };
    let g = pick(
        "SELECT d.id, d.din, p.building FROM device d JOIN installation i ON i.device_id = d.id \
         AND upper_inf(i.recorded) AND i.valid @> $1::date AND i.role = 'gateway' JOIN place p ON p.id = i.place_id \
         WHERE d.din IS NOT NULL AND p.building IS NOT NULL ORDER BY d.id LIMIT 1",
    )
    .await;
    let building: String = g.get(2);
    let m = sqlx::query(
        "SELECT d.flag::text || d.serial FROM device d JOIN installation i ON i.device_id = d.id \
         AND upper_inf(i.recorded) AND i.valid @> $1::date AND i.role = 'meter' JOIN place p ON p.id = i.place_id \
         WHERE p.building IS NOT NULL AND p.building <> $2 AND d.serial ~ '^[0-9]{8}$' ORDER BY d.id LIMIT 1",
    )
    .bind(ON)
    .bind(&building)
    .fetch_one(store.pool())
    .await
    .unwrap();
    Scene { gateway: g.get(0), din: g.get(1), meter: m.get(0) }
}

/// imsys's example, made to name `din` at `revision`.
fn event(din: &str, revision: i64, id: &str, f: impl FnOnce(&mut Value)) -> Value {
    let mut e: Value = serde_json::from_str(EXAMPLE).unwrap();
    e["id"] = id.into();
    e["data"]["identification"] = din.into();
    e["data"]["revision"] = revision.into();
    e["data"]["state"]["meters"] = json!([]);
    f(&mut e["data"]);
    e
}

fn hooks(store: &Store) -> axum::Router {
    let hooks = Hooks { work: None, gateway: Some(Hook::new(SECRET).unwrap()) };
    Server::new(nameplate_service::identity!(), Readiness::new(), Shutdown::new())
        .with_hooks("127.0.0.1:0".parse().unwrap(), hooks.router(store))
        .hooks_router()
        .unwrap()
}

async fn post(app: &axum::Router, e: &Value, secret: &str) -> (StatusCode, String) {
    let body = serde_json::to_vec(e).unwrap();
    let mut b = Request::post(PATH).header("content-type", "application/cloudevents+json");
    for (k, v) in
        webhook::headers(&Key::parse(secret).unwrap(), "msg-1", jiff::Timestamp::now().as_second(), &body)
    {
        b = b.header(k, v);
    }
    let r = app.clone().oneshot(b.body(Body::from(body)).unwrap()).await.unwrap();
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn holds(store: &Store, c: Check) -> u64 {
    store.tally(day(ON)).await.unwrap().into_iter().find(|t| t.check == c).unwrap().subjects
}

#[tokio::test]
async fn a_signed_state_lands_and_the_latest_revision_wins() {
    let db = db_or_skip!();
    let s = scene(&db.store).await;
    let app = hooks(&db.store);
    // Another key: refused, nothing kept (SR-001).
    let e = event(&s.din, 3, "e-3", |_| {});
    assert_eq!(post(&app, &e, OTHER).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(db.store.gateways(day(ON), None).await.unwrap().len(), 0);
    // Revision 3 lands; the page shows it, no certificate Befund (ends 02.10.2028).
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    let rows = db.store.gateways(day(ON), Some(s.gateway)).await.unwrap();
    assert_eq!((rows.len(), rows[0].state.revision), (1, 3));
    assert_eq!(rows[0].device.as_ref().unwrap().0, s.gateway, "{} is the device's DIN", s.din);
    // Revision 2 later: acknowledged and ignored; a repeat changes nothing (FR-018).
    let older = event(&s.din, 2, "e-2", |d| d["tr_edition"] = "1.1".into());
    assert_eq!(post(&app, &older, SECRET).await.0, StatusCode::NO_CONTENT);
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    let rows = db.store.gateways(day(ON), None).await.unwrap();
    assert_eq!((rows[0].state.revision, rows[0].state.tr_edition.as_str()), (3, "2.0"));
    for c in [Check::GatewayCertificateEnded, Check::GatewayCertificateEnds, Check::GatewaySilent] {
        assert_eq!(holds(&db.store, c).await, 0, "{}", c.code());
    }
}

#[tokio::test]
async fn the_befunde_follow_the_state() {
    let db = db_or_skip!();
    let s = scene(&db.store).await;
    let app = hooks(&db.store);
    let on = day(ON);
    // Ends in 60 days, silent since 01.10., hears a meter installed in another building.
    let meter = s.meter.clone();
    let e = event(&s.din, 4, "e-4", |d| {
        d["certificate_expires"] = "2027-01-01T08:00:00Z".into();
        d["last_contact"] = "2026-10-01T06:00:00Z".into();
        d["state"]["meters"] = json!([{"identification": meter, "last_seen": "2026-10-01T05:59:00Z"}]);
    });
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    let found = db.store.entry(s.gateway, on).await.unwrap().unwrap();
    let pure = Check::of(&found.entry, on);
    for c in [Check::GatewaySilent, Check::GatewayForeignMeter, Check::GatewayCertificateEnds] {
        assert!(pure.contains(&c), "{} in {pure:?}", c.code());
        assert_eq!(holds(&db.store, c).await, 1, "{}", c.code());
        let q = Query::parse(&format!("befund:{}", c.word())).unwrap();
        let listed = db.store.matching(&q, on, None, 50).await.unwrap();
        assert_eq!(listed.iter().map(|f| f.entry.id).collect::<Vec<_>>(), [s.gateway], "{}", c.code());
        let t = db.store.tally(on).await.unwrap().into_iter().find(|t| t.check == c).unwrap();
        assert_eq!(t.since, c.since(&found.entry, on), "{}: the store and the core agree", c.code());
    }
    let row = &db.store.gateways(on, None).await.unwrap()[0];
    assert!(row.meters[0].elsewhere(row.place.as_ref()), "the page names both places");
    // Ended yesterday: graver. A newer state without meters drops them (SR-010).
    let e = event(&s.din, 5, "e-5", |d| {
        d["certificate_expires"] = "2026-11-01T08:00:00Z".into();
        d["state"].as_object_mut().unwrap().remove("meters");
    });
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    assert_eq!(holds(&db.store, Check::GatewayCertificateEnded).await, 1);
    assert_eq!(holds(&db.store, Check::GatewayCertificateEnds).await, 0);
    assert_eq!(holds(&db.store, Check::GatewayForeignMeter).await, 0);
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM gateway_meter").fetch_one(db.store.pool()).await.unwrap();
    assert_eq!(kept, 0);
    // Retired by imsys: no operating Befund any more.
    let e = event(&s.din, 6, "e-6", |d| {
        d["active"] = false.into();
        d["certificate_expires"] = "2026-11-01T08:00:00Z".into();
    });
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    for c in Check::ALL.into_iter().filter(|c| c.is_gateway()) {
        assert_eq!(holds(&db.store, c).await, 0, "{}", c.code());
    }
}

#[tokio::test]
async fn an_unknown_gateway_and_the_hex_block() {
    let db = db_or_skip!();
    let s = scene(&db.store).await;
    let app = hooks(&db.store);
    let e = event("ETST0A12345678", 1, "e-1", |d| d["gateway"] = "0e54535400000000ff".into());
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    let t = db
        .store
        .tally(day(ON))
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.check == Check::GatewayUnknown)
        .unwrap();
    assert_eq!((t.subjects, t.gateways.as_slice()), (1, &["ETST0A12345678".to_owned()][..]));
    // The register's DINs carry a hex block too: Musterstadt's gateways have „0A“.
    assert_eq!(&s.din[4..6], "0A", "{}", s.din);
}

#[tokio::test]
async fn only_a_broken_contract_is_refused() {
    let db = db_or_skip!();
    let app = hooks(&db.store);
    let e = event("ETST0000000001", 1, "e-1", |d| d["state"]["clock"]["drift"] = 3.into());
    let (status, body) = post(&app, &e, SECRET).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("gateway-invalid") && body.contains("/state/clock/drift"), "{body}");
    let mut foreign = event("ETST0000000001", 1, "e-1", |_| {});
    foreign["type"] = "de.imsys.gateway.alarm.raised".into();
    assert_eq!(post(&app, &foreign, SECRET).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // More than 1,000 heard meters: refused at the first one too many (009-zusammenspiel/SR-004).
    let crowd = event("ETST0000000001", 1, "e-2", |d| {
        d["state"]["meters"] = (0..=1000)
            .map(|n| json!({"identification": format!("EMH{n:08}"), "last_seen": "2026-11-30T06:49:40Z"}))
            .collect();
    });
    let (status, body) = post(&app, &crowd, SECRET).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("/state/meters/1000"), "{body}");
    assert_eq!(db.store.gateways(day(ON), None).await.unwrap().len(), 0, "nothing kept");
    // Over 1 MiB, and not JSON: refused before anything is read (SR-004).
    let huge = vec![b' '; nameplated::hooks::MAX_BODY + 1];
    let signed = |body: &[u8], ct: &str| {
        let mut b = Request::post(PATH).header("content-type", ct);
        for (k, v) in
            webhook::headers(&Key::parse(SECRET).unwrap(), "m", jiff::Timestamp::now().as_second(), body)
        {
            b = b.header(k, v);
        }
        b.body(Body::from(body.to_vec())).unwrap()
    };
    let status = app.clone().oneshot(signed(&huge, "application/cloudevents+json")).await.unwrap().status();
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let status = app.clone().oneshot(signed(b"<x/>", "application/xml")).await.unwrap().status();
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    // Free text the schema allows is cleaned and kept (SR-003).
    let e = event("ETST0000000001", 1, "e-1", |d| d["state"]["firmware"] = "1.4\u{1b}[2J".into());
    assert_eq!(post(&app, &e, SECRET).await.0, StatusCode::NO_CONTENT);
    let fw = db.store.gateways(day(ON), None).await.unwrap()[0].state.read.as_ref().unwrap().firmware.clone();
    assert_eq!(fw, "1.4[2J");
}

#[tokio::test]
async fn ten_thousand_states_in_under_a_minute() {
    let db = db_or_skip!();
    let base = gateway::parse(
        serde_json::to_string(&event("ETST0000000001", 1, "x", |_| {})["data"]).unwrap().as_bytes(),
    )
    .unwrap();
    let started = Instant::now();
    for n in 0..10_000_u32 {
        let mut s = base.clone();
        s.recipient = format!("{n:018x}");
        s.identification = format!("ETST00{n:08}");
        let id = format!("e-{n}");
        let kept = db
            .store
            .keep_gateway(&s, Origin { source: "test", id: &id, time: jiff::Timestamp::now() })
            .await
            .unwrap();
        assert_eq!(kept, Kept::Newer);
    }
    let took = started.elapsed();
    assert!(took.as_secs() < 60, "SC-005: {took:?}");
    eprintln!("10,000 gateway states in {took:?}");
}

/// A change to imsys's example.
type Change = fn(&mut Value);

/// What the receiver accepts is what imsys's schema accepts.
#[test]
fn the_receiver_reads_imsys_schema() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let v = jsonschema::options().should_validate_formats(true).build(&schema).unwrap();
    let base: Value = serde_json::from_str::<Value>(EXAMPLE).unwrap()["data"].clone();
    let cases: Vec<(&str, Change)> = vec![
        ("example", |_| {}),
        ("hex block", |d| d["identification"] = "ETST0A12345678".into()),
        ("ten digits", |d| d["identification"] = "ETST001234567890".into()),
        ("lower-case block", |d| d["identification"] = "ETST0a12345678".into()),
        ("upper-case recipient", |d| d["gateway"] = "0E5453540000000001".into()),
        ("revision 0", |d| d["revision"] = 0.into()),
        ("edition", |d| d["tr_edition"] = "3.0".into()),
        ("offset time", |d| d["last_contact"] = "2026-11-30T06:50:02+01:00".into()),
        ("no state", |d| {
            d.as_object_mut().unwrap().remove("state");
        }),
        ("no meters", |d| {
            d["state"].as_object_mut().unwrap().remove("meters");
        }),
        ("extra field", |d| d["x"] = 1.into()),
        ("extra in meter", |d| d["state"]["meters"][0]["rssi"] = 1.into()),
        ("lower-case meter", |d| d["state"]["meters"][0]["identification"] = "emh12345678".into()),
        ("no firmware_update", |d| {
            d["state"].as_object_mut().unwrap().remove("firmware_update");
        }),
        ("negative key", |d| d["state"]["security_module"]["administrator_keys"][0] = (-1).into()),
        ("no last_sync", |d| {
            d["state"]["clock"].as_object_mut().unwrap().remove("last_sync");
        }),
        ("no active", |d| {
            d.as_object_mut().unwrap().remove("active");
        }),
    ];
    for (name, f) in cases {
        let mut d = base.clone();
        f(&mut d);
        let schema_ok = v.is_valid(&d);
        let ours = gateway::parse(&serde_json::to_vec(&d).unwrap());
        assert_eq!(ours.is_ok(), schema_ok, "{name}: {ours:?}");
    }
    assert_eq!(DATASCHEMA, schema["$id"].as_str().unwrap());
}
