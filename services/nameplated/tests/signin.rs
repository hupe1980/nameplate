//! Sign-in in front of the register's API: a token of the issuer reads, a token with the
//! write scope writes from any host, everything else is refused, and without sign-in a
//! forged caller header does not get past the Host check.
//! [008-auftraege/SR-004] [008-auftraege/SR-005] [008-auftraege/SR-006]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use nameplate_service::auth::{CALLER_HEADER, METADATA_PATH, READ, SignIn, WRITE};
use nameplate_service::health::Readiness;
use nameplate_service::serve::Server;
use nameplate_service::shutdown::Shutdown;
use nameplated::api::{self, Api};
use serde_json::{Value, json};
use tower::ServiceExt as _;

// An Ed25519 key pair made for these tests only.
const PRIVATE_PKCS8: &str = "MC4CAQAwBQYDK2VwBCIEIPDmhTYg/0oEb5ndzKLIqajmpJIdoRoT4IT/Pnv2dM+P";
const PUBLIC_X: &str = "pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o";
const ISSUER: &str = "https://idp.example";

fn token(scope: &str) -> String {
    let mut h = Header::new(Algorithm::EdDSA);
    h.kid = Some("k1".into());
    h.typ = Some("at+jwt".into());
    let now = get_current_timestamp();
    let claims =
        json!({"iss": ISSUER, "aud": "nameplate", "sub": "planner-7", "exp": now + 300, "scope": scope});
    let der = base64::engine::general_purpose::STANDARD.decode(PRIVATE_PKCS8).unwrap();
    encode(&h, &claims, &EncodingKey::from_ed_der(&der)).unwrap()
}

fn server(store: &nameplated::store::Store, signed_in: bool) -> axum::Router {
    let jwks =
        json!({"keys": [{"kty": "OKP", "crv": "Ed25519", "x": PUBLIC_X, "kid": "k1", "alg": "EdDSA"}]});
    let sign_in = signed_in.then(|| {
        SignIn::from_jwks(ISSUER, "nameplate", &jwks.to_string(), "https://nameplate.example")
            .unwrap()
            .read_only(nameplated::mcp::PATH)
    });
    Server::new(nameplate_service::identity!(), Readiness::new(), Shutdown::new())
        .signed_in(sign_in)
        .with(api::router(Api::new(store.clone())))
        .with(nameplated::mcp::router(Api::new(store.clone())))
        .router()
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    forged: bool,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "nameplate.example")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    if forged {
        b = b.header(CALLER_HEADER, "admin");
    }
    let body = if method == "POST" { Body::from("[]") } else { Body::empty() };
    let r = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_signed_in_caller_reads_and_writes_by_scope_from_any_host() {
    let db = db_or_skip!();
    let app = server(&db.store, true);
    let (s, p) = call(&app, "GET", "/api/v1/plans", None, false).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("sign-in-required")));
    assert_eq!(
        call(&app, "GET", "/api/v1/plans", Some("not.a.token"), false).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(call(&app, "GET", "/api/v1/plans", Some(&token(READ)), false).await.0, StatusCode::OK);
    let (s, p) = call(&app, "POST", "/api/v1/facts", Some(&token(READ)), false).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("scope-insufficient")));
    // A write token passes the Host check: the facts are taken, from nameplate.example.
    let (s, p) = call(&app, "POST", "/api/v1/facts", Some(&token(WRITE)), false).await;
    assert_ne!(p["code"], "host-refused", "{s} {p}");
    assert!(s.is_success(), "{s} {p}");
    // MCP from another host: refused without a token, served with one.
    let mcp = |token: Option<String>| {
        let mut b = Request::post("/mcp")
            .header(header::HOST, "nameplate.example")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-11-25");
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params":
            {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}});
        app.clone().oneshot(b.body(Body::from(init.to_string())).unwrap())
    };
    assert_eq!(mcp(None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(mcp(Some(token(READ))).await.unwrap().status(), StatusCode::OK);
    let (s, m) = call(&app, "GET", METADATA_PATH, None, false).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(m["resource"], "https://nameplate.example");
    assert_eq!(m["authorization_servers"], json!([ISSUER]));
}

#[tokio::test]
async fn without_sign_in_a_forged_caller_is_still_a_foreign_host() {
    let db = db_or_skip!();
    let app = server(&db.store, false);
    let (s, p) = call(&app, "POST", "/api/v1/facts", None, true).await;
    assert_eq!((s, p["code"].as_str()), (StatusCode::FORBIDDEN, Some("host-refused")));
    assert_eq!(call(&app, "GET", METADATA_PATH, None, false).await.0, StatusCode::NOT_FOUND);
}
