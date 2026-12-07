//! KI-Vorschläge through the API, with scripted stand-ins for the model: no network. The
//! model proposes, the judge checks, a person confirms; nothing else writes.
//! [007-ki-raender/SR-001] [007-ki-raender/SR-002] [007-ki-raender/SR-003]
//! [007-ki-raender/SR-004] [007-ki-raender/SR-005] [007-ki-raender/SR-007]
//! [007-ki-raender/SR-008] [007-ki-raender/SR-009] [007-ki-raender/SR-010]

mod common;

use std::sync::{Arc, Mutex};

use agentplane::model::{Completion, ModelError, ModelProvider, Request};
use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request as HttpRequest, StatusCode, header};
use nameplate_core::register::Fact;
use nameplated::api::{self, Api};
use nameplated::model::{Model, Scripted};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

const LOCAL: &str = "127.0.0.1:8080";
const DISCLOSURE_START: &str = "KI-generiert";

async fn send(
    app: &axum::Router,
    method: &str,
    path: &str,
    host: &str,
    ty: &str,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let r = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, host)
        .header(header::CONTENT_TYPE, ty)
        .body(Body::from(body))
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

async fn post(app: &axum::Router, path: &str, body: Value) -> (StatusCode, Value) {
    send(app, "POST", path, LOCAL, "application/json", body.to_string().into_bytes()).await
}

/// A stand-in that keeps every prompt it is sent, as text, and answers with one value.
#[derive(Debug)]
struct Recorder {
    prompts: Mutex<Vec<String>>,
    answer: Value,
}

#[async_trait]
impl ModelProvider for Recorder {
    fn gen_ai_provider(&self) -> Option<&str> {
        None
    }

    async fn complete(&self, request: Request<'_>) -> Result<Completion, ModelError> {
        self.prompts.lock().unwrap().push(request.prompt.to_string());
        Ok(Completion { structured: Some(self.answer.clone()), ..Completion::default() })
    }
}

struct Register {
    gas: Uuid,
    meter: Uuid,
    facts: Vec<Fact>,
}

/// A gas Bauart without a row (its devices' DIN numbers say gas), and an electricity meter
/// marked M20 with a row.
fn register() -> Register {
    let mut facts = Vec::new();
    let mut n = 0u32;
    let mut fact = |effective: &str, body: Value| {
        n += 1;
        let mut v = json!({"id": Uuid::now_v7(), "recorded_at": format!("2026-10-01T08:00:{n:02}Z"),
            "effective": effective, "source": "test"});
        v.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        facts.push(Fact::parse(&v.to_string()).unwrap());
    };
    let (gas, electricity, meter) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    fact("2020-01-01", json!({"kind":"bauart-recorded","bauart":gas,"flag":"ELS","designation":"BK-G4 T"}));
    fact(
        "2020-01-01",
        json!({"kind":"bauart-recorded","bauart":electricity,"flag":"EMH","designation":"eHZ-IW8E2A5","row":"6.3"}),
    );
    for i in 0..3 {
        fact(
            "2020-02-01",
            json!({"kind":"device-received","device":Uuid::now_v7(),"bauart":gas,
            "serial":format!("0000100{i}"),"number":format!("G-{i}"),"din":format!("7ELS000000100{i}"),"marking":"M20"}),
        );
    }
    fact(
        "2020-02-01",
        json!({"kind":"device-received","device":meter,"bauart":electricity,
        "serial":"12345678","number":"Z-1","din":"1EMH0012345678","marking":"M20"}),
    );
    Register { gas, meter, facts }
}

async fn setup(db: &common::TestDb, model: Option<Model>) -> (axum::Router, Register) {
    let r = register();
    db.store.record(&r.facts).await.map_err(|(i, e)| format!("{i}: {e}")).unwrap();
    let api = Api {
        today: Some("2026-11-02".parse().unwrap()),
        model: model.map(Arc::new),
        ..Api::new(db.store.clone())
    };
    (api::router(api), r)
}

fn scripted(answers: Vec<(&str, Value)>, processor: bool) -> Model {
    let s = Scripted::new(answers.into_iter().map(|(n, v)| (n.to_owned(), v)).collect());
    Model::stand_in("anthropic", "claude-test", Arc::new(s), processor)
}

async fn facts(db: &common::TestDb) -> i64 {
    let mut c = common::app(db).await;
    sqlx::query_scalar("SELECT count(*) FROM fact").fetch_one(&mut *c).await.unwrap()
}

#[tokio::test]
async fn without_a_model_nameplate_proposes_nothing_and_says_so() {
    let db = db_or_skip!();
    let (app, r) = setup(&db, None).await;
    let (s, caps) = send(&app, "GET", "/api/v1/proposals", LOCAL, "application/json", vec![]).await;
    assert_eq!((s, caps["model"].clone(), caps["kinds"].clone()), (StatusCode::OK, Value::Null, json!([])));
    for (path, body) in [
        ("/api/v1/proposals/query", json!({"question": "Gaszähler"})),
        ("/api/v1/proposals/bauart", json!({"bauart": r.gas})),
        ("/api/v1/proposals/bauart/confirm", json!({"bauart": r.gas, "row": "5.6.2", "by": "mk"})),
    ] {
        let (s, p) = post(&app, path, body).await;
        assert_eq!(
            (s, p["code"].as_str()),
            (StatusCode::NOT_IMPLEMENTED, Some("model-unconfigured")),
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_question_becomes_a_query_the_parser_reads() {
    let db = db_or_skip!();
    let model = scripted(
        vec![
            // Refused first, then right: the retry carries the parser's message.
            ("sparte:gaz frist:2027“ wurde abgelehnt", json!({"query": "sparte:gas frist:2027"})),
            ("Frage: Gaszähler, die 2027 ablaufen", json!({"query": "sparte:gaz frist:2027"})),
            ("Frage: Wasser", json!({"query": "farbe:blau"})),
        ],
        false,
    );
    let (app, _) = setup(&db, Some(model)).await;
    let before = facts(&db).await;
    let (s, q) =
        post(&app, "/api/v1/proposals/query", json!({"question": "Gaszähler, die 2027 ablaufen"})).await;
    assert_eq!(s, StatusCode::OK, "{q}");
    assert_eq!(q["query"], "sparte:gas frist:2027");
    assert!(q["generated"]["disclosure"].as_str().unwrap().starts_with(DISCLOSURE_START));
    assert_eq!(q["generated"]["model"], "anthropic:claude-test");

    // Refused twice: 422 with the parser's word, never a query nameplate cannot read.
    let (s, p) = post(&app, "/api/v1/proposals/query", json!({"question": "Wasser"})).await;
    assert_eq!(
        (s, p["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("question-unanswered")),
        "{p}"
    );

    // The question itself: empty, too long, control characters.
    for bad in ["  ", &"x".repeat(501), "Gas\u{7}zähler"] {
        let (s, p) = post(&app, "/api/v1/proposals/query", json!({"question": bad})).await;
        assert_eq!(
            (s, p["code"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("question-invalid")),
            "{bad:?}"
        );
    }
    assert_eq!(facts(&db).await, before, "a proposal records nothing");
}

#[tokio::test]
async fn every_proposal_is_for_this_machine_with_a_json_body() {
    let db = db_or_skip!();
    let recorder = Arc::new(Recorder { prompts: Mutex::new(vec![]), answer: json!({"query": "sparte:gas"}) });
    let model = Model::stand_in("anthropic", "claude-test", recorder.clone(), true);
    let (app, r) = setup(&db, Some(model)).await;
    let body = json!({"question": "Gas"}).to_string().into_bytes();
    for path in [
        "/api/v1/proposals/query",
        "/api/v1/proposals/bauart",
        "/api/v1/proposals/bauart/confirm",
        "/api/v1/proposals/plate/confirm",
    ] {
        let (s, p) = send(&app, "POST", path, "nameplate.example", "application/json", body.clone()).await;
        assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")), "{path}");
        let (s, _) = send(&app, "POST", path, LOCAL, "text/plain", body.clone()).await;
        assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{path}");
    }
    let (s, _) =
        send(&app, "POST", "/api/v1/proposals/profile", "nameplate.example", "text/csv", b"a;b\n".to_vec())
            .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let plate = format!("/api/v1/proposals/plate?device={}", r.meter);
    let (s, _) = send(&app, "POST", &plate, "nameplate.example", "image/png", vec![1, 2, 3]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = send(&app, "POST", &plate, LOCAL, "text/plain", vec![1, 2, 3]).await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (s, p) = send(&app, "POST", &plate, LOCAL, "image/png", vec![0; 8 * 1024 * 1024 + 1]).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("request-too-large")));
    assert!(recorder.prompts.lock().unwrap().is_empty(), "refused before any model call");
}

const EXPORT: &str = "Zählernummer;Hersteller;Typ;Seriennr;Materialgruppe;Kunde\n\
    100001;EMH metering;eHZ-IW8E2A5;00000001;EZ-ELEKTR;Erika Mustermann\n\
    100002;Elster;BK-G4 T;00000002;GZ-BALG;Max Mustermann\n";

const PROPOSED: &str = "profile = \"nameplate.profile/1\"\nname = \"vorschlag\"\ntitle = \"Vorschlag\"\n\n[fields]\n\
    number = \"Zählernummer\"\nflag = { column = \"Hersteller\", codes = \"hersteller\" }\n\
    designation = \"Typ\"\nserial = \"Seriennr\"\nrow = { column = \"Materialgruppe\", codes = \"anlage7\" }\n\n\
    [codes.hersteller]\n\"EMH metering\" = \"EMH\"\n\"Elster\" = \"ELS\"\n\n\
    [codes.anlage7]\n\"EZ-ELEKTR\" = \"6.3\"\n\"GZ-BALG\" = \"5.6.2\"\n";

#[tokio::test]
async fn a_profile_is_judged_over_the_whole_file_and_sees_no_person() {
    let db = db_or_skip!();
    let answer = json!({"toml": PROPOSED, "explanations": [
        {"column": "Zählernummer", "value": "100001", "text": "Die Spalte\u{7} heißt anders.\n"},
        {"column": "Erfunden", "value": "x", "text": "Diese Gruppe gibt es nicht."}]});
    let recorder = Arc::new(Recorder { prompts: Mutex::new(vec![]), answer });
    let model = Model::stand_in("anthropic", "claude-test", recorder.clone(), false);
    let (app, _) = setup(&db, Some(model)).await;
    let before = facts(&db).await;
    let (s, p) =
        send(&app, "POST", "/api/v1/proposals/profile", LOCAL, "text/csv", EXPORT.as_bytes().to_vec()).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let j = &p["judgement"];
    assert_eq!(
        (j["verdict"].as_str(), j["rows"].as_u64(), j["refused_after"].as_u64()),
        (Some("better"), Some(2), Some(0)),
        "{p}"
    );
    assert!(j["refused_before"].as_u64().unwrap() > 0);
    // Only groups the preview has; text without control characters.
    for e in p["explanations"].as_array().unwrap() {
        assert_ne!(e["column"], "Erfunden");
        assert!(!e["text"].as_str().unwrap().chars().any(char::is_control), "{e}");
    }
    // Not a processor: header, shapes and device values, never the customer's name.
    let prompts = recorder.prompts.lock().unwrap().clone();
    assert_eq!(prompts.len(), 1);
    assert!(
        prompts[0].contains("Kunde") && prompts[0].contains("EMH metering"),
        "the header and device values"
    );
    assert!(!prompts[0].contains("Mustermann"), "no person reaches the provider");
    assert_eq!(facts(&db).await, before, "a proposal records nothing");
}

#[tokio::test]
async fn a_profile_that_reads_worse_names_the_lines() {
    let db = db_or_skip!();
    // The current profile reads this file; the proposal swaps serial and number.
    let file = "flag;designation;serial;number;row\nEMH;eHZ;00000001;Z-1;6.3\nEMH;eHZ;00000002;Z-2;6.3\n";
    let swapped = "profile = \"nameplate.profile/1\"\nname = \"x\"\ntitle = \"x\"\n[fields]\nflag = \"flag\"\n\
        designation = \"designation\"\nserial = \"number\"\nnumber = \"serial\"\nrow = \"row\"\n";
    let model = scripted(vec![("designation", json!({"toml": swapped, "explanations": []}))], false);
    let (app, _) = setup(&db, Some(model)).await;
    let (s, p) =
        send(&app, "POST", "/api/v1/proposals/profile", LOCAL, "text/csv", file.as_bytes().to_vec()).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let j = &p["judgement"];
    assert_eq!((j["verdict"].as_str(), j["worse_count"].as_u64()), (Some("worse"), Some(2)), "{p}");
    assert_eq!(j["worse"][0]["line"], 2, "the file's line");
}

#[tokio::test]
async fn a_proposal_that_is_no_profile_is_invalid() {
    let file = "flag;designation;serial;number;row\nEMH;eHZ;00000001;Z-1;6.3\n";
    for toml in ["das ist kein Profil", "profile = \"nameplate.profile/1\"\nname = \"x\"\ntitle = \"x\"\n"] {
        let db = db_or_skip!();
        let model = scripted(vec![("designation", json!({"toml": toml, "explanations": []}))], false);
        let (app, _) = setup(&db, Some(model)).await;
        let (s, p) =
            send(&app, "POST", "/api/v1/proposals/profile", LOCAL, "text/csv", file.as_bytes().to_vec())
                .await;
        assert_eq!(s, StatusCode::OK, "{p}");
        assert_eq!(p["judgement"]["verdict"], "invalid", "{toml}: {p}");
    }
}

#[tokio::test]
async fn a_bauart_the_model_cannot_place_comes_back_as_a_question() {
    let db = db_or_skip!();
    let ask = "Ist der BK-G4 T ein Balgengaszähler bis 10 m³/h?";
    let model = scripted(
        vec![("Typ: BK-G4 T\n", json!({"row": null, "exempt": null, "question": ask, "reason": "Unklar."}))],
        false,
    );
    let (app, r) = setup(&db, Some(model)).await;
    let (s, p) = post(&app, "/api/v1/proposals/bauart", json!({"bauart": r.gas})).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (p["question"].as_str(), &p["row"], &p["verdict"]),
        (Some(ask), &Value::Null, &Value::Null),
        "{p}"
    );
    let (s, p) = post(&app, "/api/v1/proposals/bauart", json!({"bauart": Uuid::nil()})).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::NOT_FOUND, Some("bauart-unknown")));
}

#[tokio::test]
async fn a_bauart_row_is_judged_against_its_devices_and_confirmed_as_a_correction() {
    let db = db_or_skip!();
    let model = scripted(
        vec![(
            "Typ: BK-G4 T\n",
            json!({"row": "6.3", "exempt": null, "question": null, "reason": "Elektronisch."}),
        )],
        false,
    );
    let (app, r) = setup(&db, Some(model)).await;
    let before = facts(&db).await;
    let (s, p) = post(&app, "/api/v1/proposals/bauart", json!({"bauart": r.gas})).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (p["row"].as_str(), p["verdict"].as_str()),
        (Some("6.3"), Some("contradicts")),
        "the DIN numbers say gas"
    );
    let source = p["generated"]["source"].as_str().unwrap().to_owned();
    assert_eq!(source, "ki:bauart:claude-test");
    assert_eq!(facts(&db).await, before);

    // The person confirms the right row: one corrected fact, its source naming model and person.
    for (body, code) in [
        (json!({"bauart": r.gas, "by": "mk"}), "confirm-invalid"),
        (json!({"bauart": r.gas, "row": "9.9", "by": "mk"}), "row-unknown"),
        (json!({"bauart": r.gas, "row": "5.6.2", "by": ""}), "sign-invalid"),
    ] {
        let (s, p) = post(&app, "/api/v1/proposals/bauart/confirm", body).await;
        assert_eq!((s, p["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(code)), "{p}");
    }
    let (s, c) =
        post(&app, "/api/v1/proposals/bauart/confirm", json!({"bauart": r.gas, "row": "5.6.2", "by": "mk"}))
            .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    assert_eq!(c["source"], "ki:bauart:claude-test:mk");
    assert_eq!(facts(&db).await, before + 1);
    let (_, d) = send(&app, "GET", "/api/v1/devices/G-0", LOCAL, "application/json", vec![]).await;
    assert_eq!(
        (d["frist"]["row"].as_str(), d["received"].as_str()),
        (Some("5.6.2"), Some("2020-02-01")),
        "{d}"
    );
    let mut c = common::app(&db).await;
    let source: String = sqlx::query_scalar("SELECT source FROM fact WHERE corrects IS NOT NULL")
        .fetch_one(&mut *c)
        .await
        .unwrap();
    assert_eq!(source, "ki:bauart:claude-test:mk", "the fact shows its source");
}

#[tokio::test]
async fn a_plate_is_compared_field_by_field_only_by_a_processor() {
    let db = db_or_skip!();
    let photo = b"\x89PNG plate".to_vec();
    let digest = nameplated::model::hex(&<sha2::Sha256 as sha2::Digest>::digest(&photo));
    let reading = json!({"flag": "EMH", "designation": "eHZ-IW8E2A5", "serial": "12345678", "marking": "M 18",
        "approval": null, "din": "1 ITR 00 12345678"});
    // Not a processor: refused before the model sees the photo.
    let (app, r) = setup(&db, Some(scripted(vec![(&digest, reading.clone())], false))).await;
    let path = format!("/api/v1/proposals/plate?device={}", r.meter);
    let (s, p) = send(&app, "POST", &path, LOCAL, "image/png", photo.clone()).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("processor-required")));

    let db = db_or_skip!();
    let (app, r) = setup(&db, Some(scripted(vec![(&digest, reading)], true))).await;
    let path = format!("/api/v1/proposals/plate?device={}", r.meter);
    let before = facts(&db).await;
    let (s, p) = send(&app, "POST", &path, LOCAL, "image/png", photo).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let field = |f: &str| p["fields"].as_array().unwrap().iter().find(|x| x["field"] == f).unwrap().clone();
    assert_eq!(field("serial")["check"], "equal");
    assert_eq!(field("marking")["check"], "differs");
    assert_eq!(field("approval")["check"], "unread", "left empty, never guessed");
    assert_eq!(field("din")["check"], "inconsistent", "its FLAG is not the manufacturer read");
    let fristende = &p["fristende"];
    assert_ne!(fristende["register"], fristende["plate"], "{p}");
    assert_eq!(facts(&db).await, before);

    let (s, c) = post(
        &app,
        "/api/v1/proposals/plate/confirm",
        json!({"device": r.meter, "marking": "M 18", "by": "mk"}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    assert_eq!(c["source"], "ki:typenschild:claude-test:mk");
    let (_, d) = send(&app, "GET", "/api/v1/devices/Z-1", LOCAL, "application/json", vec![]).await;
    assert_eq!((d["marking"].as_str(), d["received"].as_str()), (Some("M18"), Some("2020-02-01")), "{d}");
}

#[tokio::test]
async fn a_photo_is_a_bounded_image_of_a_known_device() {
    let db = db_or_skip!();
    let (app, r) = setup(&db, Some(scripted(vec![], true))).await;
    let path = format!("/api/v1/proposals/plate?device={}", r.meter);
    let (s, p) = send(&app, "POST", &path, LOCAL, "text/plain", b"x".to_vec()).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, Some("media-type-unsupported")));
    let (s, p) = send(&app, "POST", &path, LOCAL, "image/jpeg", vec![0; 8 * 1024 * 1024 + 1]).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("request-too-large")));
    let (s, p) =
        send(&app, "POST", "/api/v1/proposals/plate?device=X-404", LOCAL, "image/jpeg", b"x".to_vec()).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::NOT_FOUND, Some("device-unknown")));
}
