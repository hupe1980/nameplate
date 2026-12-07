//! The service shell of the nameplate asset register.
//!
//! A daemon built on this crate reads its settings, serves its probes, logs, refuses
//! and hardens its responses exactly as `nameplated` does, so it can sit beside the
//! register and an operator runs both the same way. None of it knows what a meter is:
//! every rule lives in `nameplate-core`, under test there.
//!
//! | Module | What it holds |
//! |---|---|
//! | [`auth`] | sign-in as a resource server: RFC 9068 access tokens, scopes, RFC 9728 metadata |
//! | [`config`] | `NAMEPLATE_<KEY>` settings, `NAMEPLATE_<KEY>_FILE` secrets, [`config::Secret`] |
//! | [`health`] | named readiness probes; liveness that is only liveness |
//! | [`shutdown`] | `SIGTERM` and `Ctrl-C`, then a drain window |
//! | [`telemetry`] | structured logs to stderr, filtered by `NAMEPLATE_LOG` |
//! | [`problem`] | RFC 9457 `application/problem+json` with a stable code and a German sentence |
//! | [`headers`] | the response hardening and the content security policy, with a style nonce |
//! | [`desk`] | a built single-page desk, its `index.html` given a fresh nonce per response |
//! | [`serve`] | the public and the operations listener (`/livez`, `/readyz`), loopback unless told |
//! | [`database`] | the PostgreSQL pool, its readiness probe and the schema apply |
//! | [`webhook`] | Standard Webhooks: sign a delivery, verify one, pure and replayable |
//!
//! ```no_run
//! use nameplate_service::{health::Readiness, serve::Server, shutdown::Shutdown};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let me = nameplate_service::identity!();
//! nameplate_service::telemetry::init(me);
//! let readiness = Readiness::new().expecting("postgres");
//! let routes = axum::Router::new();
//! let public = nameplate_service::serve::public_address("127.0.0.1:8080")?;
//! Server::new(me, readiness, Shutdown::new()).with(routes).run(public).await?;
//! # Ok(())
//! # }
//! ```
//!
//! Without [`auth::SignIn`] a daemon binds loopback only; with it, any address.
#![forbid(unsafe_code)]

pub mod auth;
pub mod config;
pub mod database;
pub mod desk;
pub mod headers;
pub mod health;
pub mod problem;
pub mod serve;
pub mod shutdown;
pub mod telemetry;
pub mod webhook;

pub use config::{ENV_PREFIX, env_var, file_var};
pub use problem::Problem;
