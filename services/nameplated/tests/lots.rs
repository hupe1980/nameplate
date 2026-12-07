//! Lose against the store: candidate lots and their assessment are the Stichprobe rule's
//! for a hand-built register, the Losakte holds its columns only, and a Bescheid records
//! one fact per member, all or none, from this machine only.
//! [006-lose/SR-001] [006-lose/SR-002] [006-lose/SR-003] [006-lose/SR-004] [006-lose/SR-005]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use jiff::civil::{Date, date};
use nameplate_core::lose::{Bundesland, LotId};
use nameplate_core::register::Fact;
use nameplate_core::stichprobe::{self, Category, DeviceKind, Lot};
use nameplated::api::{self, Api};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

const ON: &str = "2026-11-02";
const LOCAL: &str = "127.0.0.1:8080";

struct Register {
    ferraris: Uuid,
    lots: Vec<Fact>,
}

/// 60 Ferraris meters marked 2011 and 10 marked 2012, installed; one more of 2011 in stock,
/// one with an early end; and a charging point (Anlage 7 Nr. 6.7), which forms no lot.
fn register() -> Register {
    let mut facts = Vec::new();
    let mut n = 0u32;
    let mut fact = |effective: &str, body: Value| {
        n += 1;
        let mut v = json!({
            "id": Uuid::now_v7(),
            "recorded_at": format!("2026-10-01T08:{:02}:{:02}Z", n / 60, n % 60),
            "effective": effective,
            "source": "test",
        });
        v.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        facts.push(Fact::parse(&v.to_string()).unwrap());
    };
    let ferraris = Uuid::now_v7();
    let charger = Uuid::now_v7();
    fact(
        "2010-01-01",
        json!({"kind":"bauart-recorded","bauart":ferraris,"flag":"EMH","designation":"AEG C114","approval":"PTB 20.11","row":"6.1"}),
    );
    fact(
        "2010-01-01",
        json!({"kind":"bauart-recorded","bauart":charger,"flag":"EMH","designation":"Wallbox","row":"6.7"}),
    );
    let mut device = |i: u32, bauart: Uuid, marking: &str, installed: bool, early: bool| {
        let id = Uuid::now_v7();
        fact(
            "2012-01-01",
            json!({"kind":"device-received","device":id,"bauart":bauart,"serial":format!("{i:08}"),"number":format!("Z-{i}"),"marking":marking}),
        );
        if installed {
            fact(
                "2012-01-02",
                json!({"kind":"installed","device":id,"place":{"site":format!("S-{i}")},"role":"meter","building":"H-1"}),
            );
        }
        if early {
            fact("2026-06-01", json!({"kind":"early-end","device":id,"ground":1}));
        }
    };
    for i in 0..60 {
        device(i, ferraris, "M11", true, false);
    }
    for i in 60..70 {
        device(i, ferraris, "M12", true, false);
    }
    device(70, ferraris, "M11", false, false);
    device(71, ferraris, "M11", true, true);
    device(72, charger, "M20", true, false);
    Register { ferraris, lots: facts }
}

async fn send(app: &axum::Router, method: &str, path: &str, host: &str, body: &str) -> (StatusCode, Value) {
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
    (
        status,
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into())),
    )
}

async fn setup(db: &common::TestDb) -> (axum::Router, Uuid) {
    let r = register();
    db.store.record(&r.lots).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();
    let on: Date = ON.parse().unwrap();
    (api::router(Api { today: Some(on), ..Api::new(db.store.clone()) }), r.ferraris)
}

fn id(bauart: Uuid, year: i16, prior: u8) -> String {
    LotId { bauart, year, prior }.to_string()
}

#[tokio::test]
async fn the_lots_are_the_stichprobe_rules_for_the_register() {
    let db = db_or_skip!();
    let (app, ferraris) = setup(&db).await;
    let (s, list) = send(&app, "GET", "/api/v1/lots?land=NW&capacity=60", "nameplate.example", "").await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert_eq!(list["decision"], "Die Entscheidung trifft die Eichbehörde.");
    assert_eq!(list["without"], 1, "the charging point forms no lot");
    let lots = list["lots"].as_array().unwrap();
    assert_eq!(lots.len(), 2, "{list}");
    let first = &lots[0];
    assert_eq!(first["id"], id(ferraris, 2027, 0));
    assert_eq!((first["size"].as_u64(), first["last_day"].as_str()), (Some(60), Some("2027-12-31")));
    assert_eq!(first["years"], json!([2011]));
    assert_eq!(first["category"], "4.1");
    assert!(first["category_assumed"].as_str().unwrap().starts_with("angenommen"));

    let (expected, _) = stichprobe::assess(&Lot {
        kind: DeviceKind::ElectricityInduction,
        category: Category::K41,
        size: 60,
        years: vec![2011],
        eichfrist_years: 16,
        previously_extended: 0,
        last_day: Some(date(2027, 12, 31)),
        instruction: None,
        half: false,
        ptb_lot: false,
        capacity: 60,
        state: Bundesland::Nw,
        stichtag: Some(date(2026, 11, 2)),
    })
    .unwrap();
    assert_eq!(first["verdict"], expected.verdict.code());
    assert_eq!(first["safe_start"], json!(expected.safe_start.map(|d| d.to_string())));
    assert_eq!(first["sample"], json!(expected.plan.as_ref().map(|p| p.stages[0].n)));

    let second = &lots[1];
    assert_eq!((second["size"].as_u64(), second["verdict"].as_str()), (Some(10), Some("not-sampleable")));

    // One lot: its rest left out, its homogeneity named, another category on request.
    let path = format!("/api/v1/lots/{}?land=NW&capacity=60", id(ferraris, 2027, 0));
    let (s, one) = send(&app, "GET", &path, "nameplate.example", "").await;
    assert_eq!(s, StatusCode::OK, "{one}");
    assert_eq!(
        (one["homogeneity"]["in_stock"].as_u64(), one["homogeneity"]["ended_early"].as_u64()),
        (Some(1), Some(1))
    );
    assert!(one["homogeneity"]["unchecked"].as_array().unwrap().iter().any(|u| u == "Softwareversion"));
    assert_eq!(one["derivation"]["value"], json!(expected.safe_start.map(|d| d.to_string())));
    let (_, named) = send(&app, "GET", &format!("{path}&category=4.1"), LOCAL, "").await;
    assert_eq!(
        (named["lot"]["category"].as_str(), named["lot"]["category_assumed"].as_str()),
        (Some("4.1"), None)
    );
    let (s, p) = send(&app, "GET", &format!("{path}&category=4.2"), LOCAL, "").await;
    assert_eq!(
        (s, p["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("category-device")),
        "the rule refuses"
    );

    // The device list reads the same members.
    let (_, members) =
        send(&app, "GET", &format!("/api/v1/devices?q=los:{}&limit=500", id(ferraris, 2027, 0)), LOCAL, "")
            .await;
    assert_eq!(members["items"].as_array().unwrap().len(), 60, "{members}");
}

#[tokio::test]
async fn refusals_name_their_reason() {
    let db = db_or_skip!();
    let (app, ferraris) = setup(&db).await;
    for (q, code) in [
        ("capacity=60", "land-missing"),
        ("land=XX&capacity=60", "land-unknown"),
        ("land=NW", "capacity-missing"),
        ("land=NW&capacity=0", "capacity-invalid"),
    ] {
        let (s, p) = send(&app, "GET", &format!("/api/v1/lots?{q}"), LOCAL, "").await;
        assert_eq!((s, p["code"].as_str()), (StatusCode::BAD_REQUEST, Some(code)), "{q}");
    }
    let (s, p) = send(&app, "GET", "/api/v1/lots/nope?land=NW&capacity=60", LOCAL, "").await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::BAD_REQUEST, Some("lot-id-malformed")));
    let (s, p) =
        send(&app, "GET", &format!("/api/v1/lots/{}?land=NW&capacity=60", id(ferraris, 2029, 0)), LOCAL, "")
            .await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::NOT_FOUND, Some("lot-unknown")));
    let (s, p) = send(
        &app,
        "GET",
        &format!("/api/v1/lots/{}?land=NW&capacity=60&category=5", id(ferraris, 2027, 0)),
        LOCAL,
        "",
    )
    .await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::BAD_REQUEST, Some("category-unknown")));
}

#[tokio::test]
async fn the_losakte_has_its_columns_and_nothing_else() {
    let db = db_or_skip!();
    let (app, ferraris) = setup(&db).await;
    let (s, csv) =
        send(&app, "GET", &format!("/api/v1/lots/{}/losakte.csv", id(ferraris, 2027, 0)), LOCAL, "").await;
    assert_eq!(s, StatusCode::OK);
    let csv = csv.as_str().unwrap();
    let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').trim_end().split("\r\n").collect();
    assert_eq!(lines.len(), 61, "header and 60 members");
    assert_eq!(lines[1], "Z-0;00000000;EMH;AEG C114;PTB 20.11;2011;31.12.2027;0;;S-0");
    assert!(!csv.contains("H-1"), "no building key");
}

#[tokio::test]
async fn a_bescheid_is_recorded_once_for_every_member_from_this_machine_only() {
    let db = db_or_skip!();
    let (app, ferraris) = setup(&db).await;
    let lot = id(ferraris, 2027, 0);
    let path = format!("/api/v1/lots/{lot}/bescheid");
    let body = r#"{"decided":"2026-10-15","tests_began":2026,"years":5,"losnummer":"MS-2026-001","members":60,"by":"hp"}"#;
    let recorded = || async {
        let mut c = common::owner(&db).await;
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fact WHERE kind = 'lot-extended'")
            .fetch_one(&mut c)
            .await
            .unwrap()
    };

    let (s, p) = send(&app, "POST", &path, "nameplate.example", body).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    let form = Request::builder()
        .method("POST")
        .uri(&path)
        .header(header::HOST, LOCAL)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("members=60"))
        .unwrap();
    assert_eq!(app.clone().oneshot(form).await.unwrap().status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (s, p) = send(&app, "POST", &path, LOCAL, &body.replace("\"hp\"", "\"h\\u001bp\"")).await;
    assert_eq!(
        (s, p["code"].as_str(), p["field"].as_str()),
        (StatusCode::BAD_REQUEST, Some("sign-invalid"), Some("by"))
    );
    // A Losnummer travels into every later Losakte: no control characters there either.
    let (s, p) = send(&app, "POST", &path, LOCAL, &body.replace("MS-2026-001", "MS\\r\\n=1")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{p}");
    assert!(p["field"].as_str().is_some_and(|f| f.ends_with("lot")), "{p}");
    let (s, p) = send(&app, "POST", &path, LOCAL, &body.replace("\"members\":60", "\"members\":59")).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::CONFLICT, Some("lot-changed")));
    let (s, p) = send(&app, "POST", &path, LOCAL, &body.replace("\"years\":5", "\"years\":21")).await;
    assert_eq!((s, p["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("years")), "{p}");
    assert_eq!(recorded().await, 0, "nothing recorded by a refusal");

    let (s, p) = send(&app, "POST", &path, LOCAL, body).await;
    assert_eq!(
        (s, p["recorded"].as_u64(), p["source"].as_str()),
        (StatusCode::CREATED, Some(60), Some("bescheid:hp")),
        "{p}"
    );
    let mut c = common::owner(&db).await;
    let sources: Vec<(String, String)> =
        sqlx::query_as("SELECT DISTINCT source, body->>'lot' FROM fact WHERE kind = 'lot-extended'")
            .fetch_all(&mut c)
            .await
            .unwrap();
    assert_eq!(sources, [("bescheid:hp".to_owned(), "MS-2026-001".to_owned())]);

    // The lot moved: tests began 2026, five years, so every member now ends 31.12.2031.
    let (_, list) = send(&app, "GET", "/api/v1/lots?land=NW&capacity=60", LOCAL, "").await;
    let moved = list["lots"].as_array().unwrap().iter().find(|l| l["id"] == id(ferraris, 2031, 5)).cloned();
    let moved = moved.unwrap_or_else(|| panic!("{list}"));
    assert_eq!((moved["size"].as_u64(), moved["last_day"].as_str()), (Some(60), Some("2031-12-31")));
    assert!(list["lots"].as_array().unwrap().iter().all(|l| l["id"] != lot));
    let (_, one) =
        send(&app, "GET", &format!("/api/v1/lots/{}?land=NW&capacity=60", id(ferraris, 2031, 5)), LOCAL, "")
            .await;
    assert_eq!(one["prior_lots"], json!(["MS-2026-001"]));
}

/// One Bauart per kind, 80 installed devices each, and warm-water meters of two years:
/// six lots whose members, Fristende and default category are computed by hand from
/// Anlage 7 (5.5.1 and 5.5.2: 6 years, 5.6.2: 8, 6.3: 8, 7.1: 6).
#[tokio::test]
async fn every_kind_of_lot_is_the_hand_computation() {
    let db = db_or_skip!();
    let mut facts = Vec::new();
    let mut n = 0u32;
    let mut fact = |body: Value| {
        n += 1;
        let mut v = json!({
            "id": Uuid::now_v7(),
            "recorded_at": format!("2026-10-01T{:02}:{:02}:{:02}Z", 8 + n / 3600, (n / 60) % 60, n % 60),
            "effective": "2022-01-01",
            "source": "test",
        });
        v.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        facts.push(Fact::parse(&v.to_string()).unwrap());
    };
    let mut serial = 0u32;
    let mut bauart = |row: &str, kinds: &[(&str, u32)]| {
        let b = Uuid::now_v7();
        fact(
            json!({"kind":"bauart-recorded","bauart":b,"flag":"XMA","designation":format!("Bauart {row}"),"row":row}),
        );
        for (marking, count) in kinds {
            for _ in 0..*count {
                serial += 1;
                let d = Uuid::now_v7();
                fact(
                    json!({"kind":"device-received","device":d,"bauart":b,"serial":format!("{serial:08}"),"number":format!("K-{serial}"),"marking":marking}),
                );
                fact(
                    json!({"kind":"installed","device":d,"place":{"site":format!("K-{serial}")},"role":"meter"}),
                );
            }
        }
        b
    };
    let cold = bauart("5.5.1", &[("M21", 80)]);
    let warm = bauart("5.5.2", &[("M20", 80), ("M21", 80)]);
    let gas = bauart("5.6.2", &[("M20", 80)]);
    let electronic = bauart("6.3", &[("M20", 80)]);
    let heat = bauart("7.1", &[("M21", 80)]);
    db.store.record(&facts).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();
    let on: Date = ON.parse().unwrap();
    let app = api::router(Api { today: Some(on), ..Api::new(db.store.clone()) });

    // id, kind, category, period, years, Fristende: by hand.
    let expected = [
        (id(warm, 2026, 0), DeviceKind::Water, Category::K41, 6, 2020, date(2026, 12, 31)),
        (id(cold, 2027, 0), DeviceKind::Water, Category::K41, 6, 2021, date(2027, 12, 31)),
        (id(warm, 2027, 0), DeviceKind::Water, Category::K41, 6, 2021, date(2027, 12, 31)),
        (id(heat, 2027, 0), DeviceKind::Heat, Category::K42, 6, 2021, date(2027, 12, 31)),
        (id(gas, 2028, 0), DeviceKind::Gas, Category::K41, 8, 2020, date(2028, 12, 31)),
        (
            id(electronic, 2028, 0),
            DeviceKind::ElectricityElectronic,
            Category::K42,
            8,
            2020,
            date(2028, 12, 31),
        ),
    ];
    let (s, list) = send(&app, "GET", "/api/v1/lots?land=NW&capacity=20", LOCAL, "").await;
    assert_eq!(s, StatusCode::OK, "{list}");
    let lots = list["lots"].as_array().unwrap();
    assert_eq!(lots.len(), expected.len(), "{list}");
    for (lot, kind, category, period, year, last_day) in expected {
        let line = lots.iter().find(|l| l["id"] == lot).unwrap_or_else(|| panic!("{lot}: {list}"));
        assert_eq!(
            (line["size"].as_u64(), line["last_day"].as_str(), line["category"].as_str()),
            (Some(80), Some(last_day.to_string().as_str()), Some(category.code())),
            "{lot}"
        );
        assert_eq!(line["years"], json!([year]), "{lot}");
        let (rule, _) = stichprobe::assess(&Lot {
            kind,
            category,
            size: 80,
            years: vec![year],
            eichfrist_years: period,
            previously_extended: 0,
            last_day: Some(last_day),
            instruction: None,
            half: false,
            ptb_lot: false,
            capacity: 20,
            state: Bundesland::Nw,
            stichtag: Some(on),
        })
        .unwrap();
        assert_eq!(line["verdict"], rule.verdict.code(), "{lot}");
        let safe = rule.safe_start.filter(|_| rule.verdict != stichprobe::Verdict::NotSampleable);
        assert_eq!(line["safe_start"], json!(safe.map(|d| d.to_string())), "{lot}");
    }
    // Savable lots lead, each group by its latest safe start.
    let savable: Vec<bool> = lots.iter().map(|l| l["verdict"] == "savable").collect();
    assert!(savable.windows(2).all(|w| w[0] >= w[1]), "{list}");
}
