//! A daemon of your own beside the register: settings, probes, sign-in, a signed webhook.
//!
//! ```sh
//! NAMEPLATE_HOOK_SECRET=whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw \
//!   cargo run -p nameplate-service --example own_daemon
//! ```

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use nameplate_service::auth::{CALLER_HEADER, SignIn};
use nameplate_service::health::Readiness;
use nameplate_service::serve::{self, Server};
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key};
use nameplate_service::{Problem, config};

/// The hooks listener when `NAMEPLATE_HOOKS_BIND` is not set.
const HOOKS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8090);

/// `GET /api/v1/hello`: who asked, when signed in.
async fn hello(headers: HeaderMap) -> String {
    let who = headers.get(CALLER_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("diese Maschine");
    format!("Hallo, {who}\n")
}

/// `POST /hooks/demo`: a Standard Webhooks delivery, checked before anything else.
async fn hook(State(key): State<Arc<Key>>, headers: HeaderMap, body: Bytes) -> Result<StatusCode, Problem> {
    let now = unix_now();
    let id = webhook::verify_headers(&key, &headers, &body, now)
        .map_err(|_| Problem::new(StatusCode::UNAUTHORIZED, "signature-invalid", "Signatur ungültig."))?;
    tracing::info!(%id, bytes = body.len(), "delivered");
    Ok(StatusCode::NO_CONTENT)
}

fn unix_now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let me = nameplate_service::identity!();
    nameplate_service::telemetry::init(me);

    // Ready once every declared dependency is up; here only the settings.
    let readiness = Readiness::new().expecting("settings");
    let mut server = Server::new(me, readiness.clone(), Shutdown::new())
        .with(Router::new().route("/api/v1/hello", get(hello)))
        // NAMEPLATE_AUTH_ISSUER, _AUDIENCE, _JWKS_FILE, NAMEPLATE_PUBLIC_URL: all or none.
        .signed_in(SignIn::from_env()?);
    if let Some(secret) = config::secret("HOOK_SECRET")? {
        let key = Arc::new(Key::parse(secret.expose())?);
        let hooks = Router::new().route("/hooks/demo", post(hook)).with_state(key);
        server = server.with_hooks(serve::hooks_address()?.unwrap_or(HOOKS), hooks);
    }
    readiness.up("settings");
    server.run(serve::public_address("127.0.0.1:8070")?).await?;
    Ok(())
}
