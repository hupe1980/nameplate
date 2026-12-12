//! The listeners.
//!
//! The public one carries the daemon's routes, hardened ([`crate::headers`]). The
//! operations one carries `/livez` and `/readyz` and nothing else, so a probe is
//! never reachable where a browser is and a browser never reaches a probe. An optional
//! hooks listener carries deliveries from other systems, each authenticated by its own
//! signature, and nothing else.
//!
//! Without sign-in ([`crate::auth`]) the public and the operations listener bind loopback
//! only ([`loopback_only`]): the register's history is its operator's, and an address that
//! is reachable by accident is a leak. The hooks listener may bind any address.
//!
//! A container's loopback is not its host's: publishing a port needs a non-loopback bind
//! inside. Only the development switch `NAMEPLATE_DEV_PUBLIC=true` ([`dev_public`]) allows
//! that without sign-in; it is refused together with sign-in, warned at start and reported
//! on `/readyz` as `info.exposure`, and the API's `Host` check stays on.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::json;

use std::sync::Arc;

use crate::auth::SignIn;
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
    /// The development switch is on and sign-in is set.
    DevPublicWithSignIn,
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
                    "Ohne Anmeldung ({}) lauscht der Dienst nur auf dieser Maschine (127.0.0.1 oder ::1), nicht auf {a}. \
                     Nur zum Entwickeln, etwa in einem Container mit Port auf 127.0.0.1: {}=true.",
                    config::env_var("auth-issuer"),
                    config::env_var(DEV_PUBLIC)
                )
            }
            Self::DevPublicWithSignIn => write!(
                f,
                "{}=true ist nur für die Entwicklung ohne Anmeldung; mit Anmeldung ({}) entfällt es.",
                config::env_var(DEV_PUBLIC),
                config::env_var("auth-issuer")
            ),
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

/// The development switch's setting.
pub const DEV_PUBLIC: &str = "dev-public";

/// `NAMEPLATE_DEV_PUBLIC`: `true` serves without sign-in on any address. Development only.
///
/// # Errors
///
/// A value other than `true` or `false`.
pub fn dev_public() -> Result<bool, ServerError> {
    Ok(config::parsed(DEV_PUBLIC, "true oder false")?.unwrap_or(false))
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

/// The hooks address: `NAMEPLATE_HOOKS_BIND`; `None` when unset.
pub fn hooks_address() -> Result<Option<SocketAddr>, ServerError> {
    Ok(config::parsed("hooks-bind", "Socket-Adresse")?)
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
    sign_in: Option<Arc<SignIn>>,
    dev_public: bool,
    hooks: Option<(SocketAddr, Router)>,
}

impl Server {
    /// A server with no routes of its own yet.
    pub fn new(identity: Identity, readiness: Readiness, shutdown: Shutdown) -> Self {
        Self {
            identity,
            readiness,
            shutdown,
            routes: Router::new(),
            sign_in: None,
            dev_public: false,
            hooks: None,
        }
    }

    /// Add the daemon's routes.
    #[must_use]
    pub fn with(mut self, routes: Router) -> Self {
        self.routes = self.routes.merge(routes);
        self
    }

    /// Require sign-in on `/api/` and `/mcp`; the public listener may then bind any address.
    #[must_use]
    pub fn signed_in(mut self, sign_in: Option<SignIn>) -> Self {
        self.sign_in = sign_in.map(Arc::new);
        self
    }

    /// The development switch ([`dev_public`]): serve without sign-in on any address.
    ///
    /// # Errors
    ///
    /// [`ServerError::DevPublicWithSignIn`] when sign-in is set.
    pub fn dev_public(mut self, on: bool) -> Result<Self, ServerError> {
        if on && self.sign_in.is_some() {
            return Err(ServerError::DevPublicWithSignIn);
        }
        self.dev_public = on;
        if on {
            self.readiness.inform("exposure", json!("dev-public"));
        }
        Ok(self)
    }

    /// Serve `routes` on a hooks listener at `addr`, hardened, everything else `404`.
    #[must_use]
    pub fn with_hooks(mut self, addr: SocketAddr, routes: Router) -> Self {
        self.hooks = Some((addr, routes));
        self
    }

    /// The public router: sign-in when set ([`crate::auth::guard`] always strips a forged
    /// caller), hardened.
    pub fn router(&self) -> Router {
        let mut routes = self.routes.clone();
        if let Some(s) = &self.sign_in {
            routes = routes.merge(s.metadata_router());
        }
        routes
            .layer(axum::middleware::from_fn_with_state(self.sign_in.clone(), crate::auth::guard))
            .layer(axum::middleware::from_fn(crate::headers::harden))
    }

    /// The hooks router, if any: its routes, `404` for everything else, hardened.
    pub fn hooks_router(&self) -> Option<Router> {
        self.hooks.as_ref().map(|(_, routes)| {
            routes
                .clone()
                .fallback(|| async {
                    crate::problem::Problem::new(
                        StatusCode::NOT_FOUND,
                        "not-found",
                        "Hier gibt es nur Zustellungen.",
                    )
                })
                .layer(axum::middleware::from_fn(crate::headers::harden))
        })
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

    /// Refuse `addr` unless it is loopback, sign-in is set, or the development switch is on.
    pub fn allowed(&self, addr: SocketAddr) -> Result<SocketAddr, ServerError> {
        if self.sign_in.is_some() || self.dev_public { Ok(addr) } else { loopback_only(addr) }
    }

    /// Bind the listeners and serve until `SIGTERM` or `Ctrl-C`: then report unready,
    /// drain for [`DRAIN`], stop.
    pub async fn run(self, public: SocketAddr) -> Result<(), ServerError> {
        let public = self.allowed(public)?;
        let ops = self.allowed(ops_address(public)?)?;
        if self.dev_public {
            tracing::warn!(
                setting = %config::env_var(DEV_PUBLIC),
                "dev-public: serving without sign-in on any address; for development only"
            );
        }
        let bind = |addr| async move {
            tokio::net::TcpListener::bind(addr).await.map_err(|e| ServerError::Bind(addr, e))
        };
        let (pl, ol) = (bind(public).await?, bind(ops).await?);
        let hl = match &self.hooks {
            Some((addr, _)) => Some(bind(*addr).await?),
            None => None,
        };
        let at = |l: &tokio::net::TcpListener| l.local_addr().map_err(ServerError::Serve);
        tracing::info!(
            public = %at(&pl)?,
            ops = %at(&ol)?,
            hooks = ?hl.as_ref().map(at).transpose()?,
            signed_in = self.sign_in.is_some(),
            "listening"
        );
        self.serve_all(pl, ol, hl).await
    }

    /// Serve on listeners the caller bound.
    pub async fn serve(
        self,
        public: tokio::net::TcpListener,
        ops: tokio::net::TcpListener,
    ) -> Result<(), ServerError> {
        self.serve_all(public, ops, None).await
    }

    async fn serve_all(
        self,
        public: tokio::net::TcpListener,
        ops: tokio::net::TcpListener,
        hooks: Option<tokio::net::TcpListener>,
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
        let hooks = match (hooks, self.hooks_router()) {
            (Some(l), Some(r)) => {
                let stop = shutdown.clone();
                Some(tokio::spawn(async move {
                    axum::serve(l, r).with_graceful_shutdown(async move { stop.wait().await }).await
                }))
            }
            _ => None,
        };
        let served = axum::serve(public, app).with_graceful_shutdown(stopped).await;
        shutdown.stop();
        let _ = ops.await;
        if let Some(h) = hooks {
            let _ = h.await;
        }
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
    fn signed_in_any_address_is_served() {
        let any = "0.0.0.0:8080".parse().expect("addr");
        let server = || Server::new(crate::identity!(), Readiness::new(), Shutdown::new());
        assert!(server().allowed(any).is_err());
        assert_eq!(server().signed_in(Some(crate::auth::tests::sign_in())).allowed(any).ok(), Some(any));
    }

    #[tokio::test]
    async fn the_hooks_listener_carries_its_routes_only() {
        let hook = Router::new().route("/hooks/x", axum::routing::post(|| async { StatusCode::NO_CONTENT }));
        let server = Server::new(crate::identity!(), Readiness::new(), Shutdown::new())
            .with_hooks("0.0.0.0:0".parse().expect("addr"), hook);
        let router = server.hooks_router().expect("hooks");
        let ask = |m: &str, p: &str| {
            router.clone().oneshot(Request::builder().method(m).uri(p).body(Body::empty()).expect("request"))
        };
        assert_eq!(ask("POST", "/hooks/x").await.expect("r").status(), StatusCode::NO_CONTENT);
        assert_eq!(ask("GET", "/api/v1/devices").await.expect("r").status(), StatusCode::NOT_FOUND);
        assert!(server.allowed("0.0.0.0:8080".parse().expect("addr")).is_err(), "no sign-in: loopback");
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

    #[test]
    fn the_dev_switch_lifts_loopback_only_and_never_with_sign_in() {
        let any = "0.0.0.0:8080".parse().expect("addr");
        let server = || Server::new(crate::identity!(), Readiness::new(), Shutdown::new());
        assert!(matches!(server().allowed(any), Err(ServerError::NotLoopback(_))));
        assert_eq!(server().dev_public(true).expect("no sign-in").allowed(any).ok(), Some(any));
        assert_eq!(server().dev_public(false).expect("off").allowed(any).ok(), None);
        let signed = server().signed_in(Some(crate::auth::tests::sign_in()));
        assert!(matches!(signed.dev_public(true), Err(ServerError::DevPublicWithSignIn)));
        let said = ServerError::NotLoopback(any).to_string();
        assert!(said.contains("NAMEPLATE_DEV_PUBLIC=true"), "{said}");
    }

    /// The switch on is never silent: `/readyz` says so (009-zusammenspiel/SR-006).
    #[tokio::test]
    async fn readyz_reports_the_dev_switch() {
        let exposure = |server: Server| async move {
            let r =
                server.ops_router().oneshot(Request::get("/readyz").body(Body::empty()).expect("request"));
            let body =
                axum::body::to_bytes(r.await.expect("response").into_body(), 4096).await.expect("body");
            serde_json::from_slice::<serde_json::Value>(&body).expect("json")["info"]["exposure"].clone()
        };
        let server = || Server::new(crate::identity!(), Readiness::new(), Shutdown::new());
        assert_eq!(exposure(server().dev_public(true).expect("on")).await, "dev-public");
        assert_eq!(exposure(server().dev_public(false).expect("off")).await, serde_json::Value::Null);
    }
}
