//! The two listeners.
//!
//! The public one carries the daemon's routes, hardened ([`crate::headers`]). The
//! operations one carries `/livez` and `/readyz` and nothing else, so a probe is
//! never reachable where a browser is and a browser never reaches a probe.
//!
//! Both bind loopback unless told otherwise, and until the register has sign-in a
//! daemon refuses any other address ([`loopback_only`]): the register's history is
//! its operator's, and an address that is reachable by accident is a leak.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::json;

use crate::config::{self, ConfigError};
use crate::health::{Identity, Readiness};
use crate::shutdown::Shutdown;

/// How long a stopping daemon keeps serving after it reported itself unready.
pub const DRAIN: Duration = Duration::from_secs(2);

/// Why a daemon could not serve. German, naming the address.
#[derive(Debug)]
pub enum ServerError {
    /// A setting is wrong.
    Config(ConfigError),
    /// The address is not loopback.
    NotLoopback(SocketAddr),
    /// The address could not be bound.
    Bind(SocketAddr, std::io::Error),
    /// Serving failed.
    Serve(std::io::Error),
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(e) => e.fmt(f),
            Self::NotLoopback(a) => {
                write!(
                    f,
                    "Ohne Anmeldung lauscht der Dienst nur auf dieser Maschine (127.0.0.1 oder ::1), nicht auf {a}."
                )
            }
            Self::Bind(a, e) => write!(f, "{a} ist nicht frei: {e}"),
            Self::Serve(e) => write!(f, "Der Dienst ist ausgefallen: {e}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<ConfigError> for ServerError {
    fn from(e: ConfigError) -> Self {
        Self::Config(e)
    }
}

/// The public address: `NAMEPLATE_HTTP_BIND`, else `fallback`.
///
/// # Panics
///
/// When `fallback`, the daemon's own constant, is not a socket address.
pub fn public_address(fallback: &str) -> Result<SocketAddr, ServerError> {
    let addr = config::parsed("http-bind", "Socket-Adresse")?;
    Ok(addr.unwrap_or_else(|| fallback.parse().expect("the daemon's own default is an address")))
}

/// The operations address: `NAMEPLATE_OPS_BIND`, else the public address with its port
/// plus 100 (port 0 stays 0).
pub fn ops_address(public: SocketAddr) -> Result<SocketAddr, ServerError> {
    if let Some(addr) = config::parsed("ops-bind", "Socket-Adresse")? {
        return Ok(addr);
    }
    let port = if public.port() == 0 { 0 } else { public.port().saturating_add(100) };
    Ok(SocketAddr::new(public.ip(), port))
}

/// Refuse an address that is not loopback.
pub fn loopback_only(addr: SocketAddr) -> Result<SocketAddr, ServerError> {
    if addr.ip().is_loopback() { Ok(addr) } else { Err(ServerError::NotLoopback(addr)) }
}

/// A daemon's HTTP surface.
#[derive(Debug, Clone)]
pub struct Server {
    identity: Identity,
    readiness: Readiness,
    shutdown: Shutdown,
    routes: Router,
}

impl Server {
    /// A server with no routes of its own yet.
    pub fn new(identity: Identity, readiness: Readiness, shutdown: Shutdown) -> Self {
        Self { identity, readiness, shutdown, routes: Router::new() }
    }

    /// Add the daemon's routes.
    #[must_use]
    pub fn with(mut self, routes: Router) -> Self {
        self.routes = self.routes.merge(routes);
        self
    }

    /// The public router, hardened.
    pub fn router(&self) -> Router {
        self.routes.clone().layer(axum::middleware::from_fn(crate::headers::harden))
    }

    /// The operations router: `/livez` and `/readyz`.
    pub fn ops_router(&self) -> Router {
        Router::new()
            .route(
                "/livez",
                get(|State(s): State<(Identity, Readiness)>| async move {
                    axum::Json(json!({"name": s.0.name, "version": s.0.version}))
                }),
            )
            .route(
                "/readyz",
                get(|State(s): State<(Identity, Readiness)>| async move {
                    let report: serde_json::Map<String, serde_json::Value> =
                        s.1.report()
                            .into_iter()
                            .map(|(name, probe)| (name, serde_json::to_value(probe).unwrap_or_default()))
                            .collect();
                    let info: serde_json::Map<String, serde_json::Value> = s.1.info().into_iter().collect();
                    let status =
                        if s.1.is_ready() { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
                    (status, axum::Json(json!({"ready": s.1.is_ready(), "probes": report, "info": info})))
                        .into_response()
                }),
            )
            .layer(axum::middleware::from_fn(crate::headers::harden))
            .with_state((self.identity, self.readiness.clone()))
    }

    /// Bind both listeners (loopback only) and serve until `SIGTERM` or `Ctrl-C`: then
    /// report unready, drain for [`DRAIN`], stop.
    pub async fn run(self, public: SocketAddr) -> Result<(), ServerError> {
        let public = loopback_only(public)?;
        let ops = loopback_only(ops_address(public)?)?;
        let bind = |addr| async move {
            tokio::net::TcpListener::bind(addr).await.map_err(|e| ServerError::Bind(addr, e))
        };
        let (pl, ol) = (bind(public).await?, bind(ops).await?);
        tracing::info!(public = %pl.local_addr().map_err(ServerError::Serve)?, ops = %ol.local_addr().map_err(ServerError::Serve)?, "listening");
        self.serve(pl, ol).await
    }

    /// Serve on listeners the caller bound.
    pub async fn serve(
        self,
        public: tokio::net::TcpListener,
        ops: tokio::net::TcpListener,
    ) -> Result<(), ServerError> {
        let (shutdown, readiness) = (self.shutdown.clone(), self.readiness.clone());
        tokio::spawn({
            let shutdown = shutdown.clone();
            async move { shutdown.on_signal().await }
        });
        let stopped = {
            let shutdown = shutdown.clone();
            async move {
                shutdown.wait().await;
                readiness.set("shutdown", crate::health::Probe::down("stopping"));
                tokio::time::sleep(DRAIN).await;
            }
        };
        let (app, probes) = (self.router(), self.ops_router());
        let ops_stop = shutdown.clone();
        let ops = tokio::spawn(async move {
            axum::serve(ops, probes).with_graceful_shutdown(async move { ops_stop.wait().await }).await
        });
        let served = axum::serve(public, app).with_graceful_shutdown(stopped).await;
        shutdown.stop();
        let _ = ops.await;
        served.map_err(ServerError::Serve)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt as _;

    use super::*;

    #[test]
    fn only_loopback_is_served() {
        assert!(loopback_only("127.0.0.1:8080".parse().expect("addr")).is_ok());
        assert!(loopback_only("[::1]:8080".parse().expect("addr")).is_ok());
        assert!(matches!(
            loopback_only("0.0.0.0:8080".parse().expect("addr")),
            Err(ServerError::NotLoopback(_))
        ));
    }

    #[test]
    fn the_ops_port_is_the_public_one_plus_100() {
        let ops = ops_address("127.0.0.1:8080".parse().expect("addr")).expect("ops");
        assert_eq!(ops.port(), 8180);
    }

    #[tokio::test]
    async fn readyz_says_what_it_waits_for() {
        let readiness = Readiness::new().expecting("postgres");
        let server = Server::new(crate::identity!(), readiness.clone(), Shutdown::new());
        let ask = |path: &'static str| {
            server.ops_router().oneshot(Request::get(path).body(Body::empty()).expect("request"))
        };
        let r = ask("/readyz").await.expect("response");
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(r.into_body(), 4096).await.expect("body");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["probes"]["postgres"]["state"], "down");
        readiness.up("postgres");
        readiness.inform("webhook", json!({"pending": 3}));
        let r = ask("/readyz").await.expect("response");
        assert_eq!(r.status(), StatusCode::OK, "information does not decide readiness");
        let body = axum::body::to_bytes(r.into_body(), 4096).await.expect("body");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["info"]["webhook"]["pending"], 3);
        assert_eq!(ask("/livez").await.expect("response").status(), StatusCode::OK);
    }
}
