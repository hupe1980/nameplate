//! Imports over HTTP: the profiles, a preview that writes nothing, a commit against
//! the preview's basis, and the guards the fact write has: this machine, a CSV body, a
//! bounded size, and a profile named, never a path.
//! [003-abgleich/SR-001] [003-abgleich/SR-005] [003-abgleich/SR-009]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use nameplated::api::{self, Api};
use serde_json::Value;
use tower::ServiceExt as _;

const CSV: &str = "flag;designation;row;serial;number;marking;place;installed\n\
                   EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01\n\
                   EMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01\n";

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    host: &str,
    content_type: Option<&str>,
    body: impl Into<Body>,
) -> (StatusCode, Value) {
    let mut r = Request::builder().method(method).uri(uri).header(header::HOST, host);
    if let Some(t) = content_type {
        r = r.header(header::CONTENT_TYPE, t);
    }
    let response = app.clone().oneshot(r.body(body.into()).expect("request")).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 16 << 20).await.expect("body");
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn post(app: &axum::Router, uri: &str, body: impl Into<Body>) -> (StatusCode, Value) {
    send(app, "POST", uri, "127.0.0.1:8080", Some("text/csv; charset=utf-8"), body).await
}

async fn facts(db: &common::TestDb) -> i64 {
    let mut owner = common::owner(db).await;
    sqlx::query_scalar("SELECT count(*) FROM fact").fetch_one(&mut owner).await.unwrap()
}

#[tokio::test]
async fn the_profiles_are_listed_with_their_columns() {
    let db = db_or_skip!();
    let app = api::router(Api::new(db.store.clone()));
    let (status, v) = send(&app, "GET", "/api/v1/profiles", "127.0.0.1:8080", None, Body::empty()).await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> =
        v["profiles"].as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(names, ["standard", "sap-isu"]);
    let sap = &v["profiles"][1];
    assert_eq!(sap["encoding"], "windows-1252");
    let number = sap["fields"].as_array().unwrap().iter().find(|f| f["field"] == "number").unwrap();
    assert_eq!((number["column"].as_str(), number["required"].as_bool()), (Some("EQUNR"), Some(true)));
}

#[tokio::test]
async fn a_preview_then_a_commit_against_its_basis() {
    let db = db_or_skip!();
    let app = api::router(Api { today: Some("2026-12-07".parse().unwrap()), ..Api::new(db.store.clone()) });

    let (status, p) = post(&app, "/api/v1/imports/preview?profile=standard", CSV).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["contract"], "nameplate.import/1");
    assert_eq!((p["counts"]["new"].as_u64(), p["import"].is_null()), (Some(2), true));
    assert_eq!(facts(&db).await, 0, "a preview writes nothing");
    let basis = p["basis"].as_str().unwrap().to_owned();

    // Without a handle nothing is committed.
    let uri = format!("/api/v1/imports?profile=standard&basis={basis}");
    let (status, e) = post(&app, &uri, CSV).await;
    assert_eq!((status, e["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("handle-invalid")));

    let (status, c) = post(&app, &format!("{uri}&by=mk"), CSV).await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    assert_eq!(c["import"]["by"], "mk");
    assert!(facts(&db).await > 0);

    // The register moved since that basis: the same commit is refused, nothing recorded.
    let before = facts(&db).await;
    let (status, e) = post(&app, &format!("{uri}&by=mk"), CSV).await;
    assert_eq!((status, e["code"].as_str()), (StatusCode::CONFLICT, Some("register-changed")));
    assert_eq!(facts(&db).await, before);

    // A preview now: the file was committed, nothing to record.
    let (_, p) = post(&app, "/api/v1/imports/preview", CSV).await;
    assert_eq!((p["counts"]["unchanged"].as_u64(), p["counts"]["facts"].as_u64()), (Some(2), Some(0)));
    assert_eq!(p["previously"]["by"], "mk");
}

#[tokio::test]
async fn the_guards_refuse_before_the_register() {
    let db = db_or_skip!();
    let app = api::router(Api::new(db.store.clone()));

    // SR-005: another Host cannot commit; another media type is not read.
    let (status, e) =
        send(&app, "POST", "/api/v1/imports?by=mk", "evil.example:8080", Some("text/csv"), CSV).await;
    assert_eq!((status, e["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    let (status, e) =
        send(&app, "POST", "/api/v1/imports/preview", "evil.example", Some("text/csv"), CSV).await;
    assert_eq!((status, e["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    for t in [Some("text/plain"), Some("multipart/form-data; boundary=x"), None] {
        let (status, e) = send(&app, "POST", "/api/v1/imports?by=mk", "localhost:8080", t, CSV).await;
        assert_eq!(
            (status, e["code"].as_str()),
            (StatusCode::UNSUPPORTED_MEDIA_TYPE, Some("media-type-unsupported"))
        );
    }

    // SR-001: more than 64 MiB is refused without being read.
    let huge = vec![b'a'; nameplate_core::import::read::MAX_FILE + 1];
    let (status, e) = post(&app, "/api/v1/imports/preview", huge).await;
    assert_eq!((status, e["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("request-too-large")));

    // SR-009: a profile is a name among those offered, never a path.
    for name in ["../../etc/passwd", "/etc/passwd", "standard.toml", "Standard", "nope"] {
        let uri = format!("/api/v1/imports/preview?profile={}", name.replace('/', "%2F"));
        let (status, e) = post(&app, &uri, CSV).await;
        assert_eq!(
            (status, e["code"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("profile-unknown")),
            "{name}"
        );
        assert!(!e["detail"].as_str().unwrap_or_default().contains("No such file"), "{e}");
    }
    assert_eq!(facts(&db).await, 0);
}
