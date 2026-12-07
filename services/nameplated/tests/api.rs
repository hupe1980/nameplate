//! `POST /api/v1/facts` against the database: all or none, safe to retry, and every
//! refusal a problem a program can branch on.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use nameplated::api::{self, Api};
use serde_json::{Value, json};
use tower::ServiceExt as _;

const BAUART: &str = r#"{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"}"#;
const DEVICE: &str = r#"{"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}"#;
// The same serial of the same manufacturer: refused by the register.
const TWIN: &str = r#"{"id":"00000000-0000-7000-8000-000000000003","recorded_at":"2024-01-02T08:02:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a2","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-2","marking":"M19"}"#;

async fn post(
    app: &axum::Router,
    content_type: Option<&str>,
    body: impl Into<Body>,
) -> (StatusCode, String, Value) {
    let mut r = Request::post("/api/v1/facts").header(header::HOST, "127.0.0.1:8080");
    if let Some(t) = content_type {
        r = r.header(header::CONTENT_TYPE, t);
    }
    let response = app.clone().oneshot(r.body(body.into()).expect("request")).await.expect("response");
    let status = response.status();
    let media =
        response.headers().get(header::CONTENT_TYPE).map(|v| v.to_str().unwrap_or_default().to_owned());
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.expect("body");
    (status, media.unwrap_or_default(), serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn batch(facts: &[&str]) -> String {
    format!("[{}]", facts.join(","))
}

#[tokio::test]
async fn a_batch_is_recorded_all_or_none_and_a_retry_changes_nothing() {
    let db = db_or_skip!();
    let app = api::router(Api { store: db.store.clone(), today: Some("2026-11-02".parse().unwrap()) });

    // A refused fact in the batch: nothing is recorded, and the problem names it.
    let (status, media, p) = post(&app, Some("application/json"), batch(&[BAUART, DEVICE, TWIN])).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{p}");
    assert_eq!(media, "application/problem+json");
    assert_eq!(p["code"], "device-known");
    assert_eq!(p["index"], 2);
    assert_eq!(p["field"], "serial");
    assert_eq!(p["status"], 422);
    assert!(p["detail"].as_str().is_some_and(|d| d.contains("Seriennummer")), "{p}");
    assert_eq!(db.store.find("Z-1").await.unwrap(), None, "all or none");

    let (status, _, r) = post(&app, Some("application/json; charset=utf-8"), batch(&[BAUART, DEVICE])).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r, json!({"recorded": 2, "already_recorded": 0}));
    assert!(db.store.find("Z-1").await.unwrap().is_some());

    // The answer was lost; the caller sends the batch again.
    let (status, _, r) = post(&app, Some("application/json"), batch(&[BAUART, DEVICE])).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r, json!({"recorded": 0, "already_recorded": 2}));

    // A known id with other content stays a refusal.
    let changed = DEVICE.replace("M19", "M20");
    let (status, _, p) = post(&app, Some("application/json"), changed).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{p}");
    assert_eq!(
        (p["code"].as_str(), p["index"].as_u64(), p["field"].as_str()),
        (Some("fact-known"), Some(0), Some("id"))
    );

    // A retry beside a new fact: the new one is recorded, the known one counted.
    let next = TWIN.replace("12345678", "87654321");
    let (status, _, r) = post(&app, Some("application/json"), batch(&[DEVICE, &next])).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r, json!({"recorded": 1, "already_recorded": 1}));
}

#[tokio::test]
async fn what_is_not_a_json_batch_is_refused_before_the_register() {
    let db = db_or_skip!();
    let app = api::router(Api { store: db.store.clone(), today: None });

    let (status, media, p) = post(&app, Some("text/plain"), BAUART).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(media, "application/problem+json");
    assert_eq!(p["code"], "media-type-unsupported");
    assert_eq!(post(&app, None, BAUART).await.0, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let huge = " ".repeat(nameplate_core::register::MAX_BATCH + 1);
    let (status, _, p) = post(&app, Some("application/json"), huge).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(p["code"], "request-too-large");

    let (status, _, p) = post(&app, Some("application/json"), "[{").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(p["code"], "body-malformed");

    let missing = BAUART.replace(r#""source":"test","#, "");
    let (status, _, p) = post(&app, Some("application/json"), batch(&[BAUART, &missing])).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        (p["code"].as_str(), p["index"].as_u64(), p["field"].as_str()),
        (Some("fact-malformed"), Some(1), Some("source"))
    );

    // A page that rebinds its own name to 127.0.0.1 cannot write.
    let r = Request::post("/api/v1/facts")
        .header(header::HOST, "evil.example:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(BAUART))
        .unwrap();
    assert_eq!(app.clone().oneshot(r).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(db.store.find("EMH:12345678").await.unwrap(), None);
}
