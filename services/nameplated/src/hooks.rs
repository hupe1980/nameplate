//! The hooks listener (`NAMEPLATE_HOOKS_BIND`): what other platforms deliver to nameplate.
//!
//! Two hooks, each with its own Standard Webhooks key: the field's outcomes
//! ([`crate::work_hook`], `NAMEPLATE_WORK_HOOK_SECRET`) and imsys's gateway states
//! ([`crate::gateway_hook`], `NAMEPLATE_GATEWAY_HOOK_SECRET`). The listener needs at least
//! one; a hook without its key is not routed. Both check the signature first, on the bytes
//! as received, before anything is parsed.

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nameplate_service::Problem;
use nameplate_service::config::{self, ConfigError};
use nameplate_service::webhook::{self, Key, WebhookError};

use crate::store::Store;

/// The largest delivery read.
pub const MAX_BODY: usize = 1 << 20;

/// The key a hook's deliveries are signed with.
#[derive(Clone)]
pub struct Hook(Key);

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hook(…)")
    }
}

impl Hook {
    /// A hook checking signatures with `secret` (`whsec_…`).
    pub fn new(secret: &str) -> Result<Self, WebhookError> {
        Key::parse(secret).map(Self)
    }

    /// The delivery is signed by this key and fresh, and is JSON: else the answer.
    pub(crate) fn admit(&self, headers: &HeaderMap, body: &[u8], what: &str) -> Result<(), Response> {
        let now = jiff::Timestamp::now().as_second();
        if let Err(e) = webhook::verify_headers(&self.0, headers, body, now) {
            tracing::warn!(error = %e, hook = what, "hook-unsigned");
            return Err(Problem::new(
                StatusCode::UNAUTHORIZED,
                "signature-invalid",
                "Die Zustellung ist nicht gültig signiert.",
            )
            .into_response());
        }
        let json = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|t| matches!(t.trim(), "application/cloudevents+json" | "application/json"));
        if !json {
            return Err(Problem::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "media-type",
                "Erwartet wird ein CloudEvent als application/cloudevents+json.",
            )
            .into_response());
        }
        Ok(())
    }
}

/// Why the hooks cannot start. German.
#[derive(Debug)]
pub enum HookError {
    /// A setting could not be read.
    Config(ConfigError),
    /// A secret is not a `whsec_` key: which one.
    Secret(&'static str, WebhookError),
    /// The listener is set without any secret.
    NoSecret,
    /// A secret is set without the listener: which one.
    NoListener(&'static str),
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bind = config::env_var("hooks-bind");
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Secret(name, e) => write!(f, "{}: {e}", config::env_var(name)),
            Self::NoSecret => write!(
                f,
                "{bind} braucht mindestens einen Schlüssel: {} (Rückmeldungen aus dem Feld) oder {} (Gateways von imsys).",
                config::env_var(WORK),
                config::env_var(GATEWAY)
            ),
            Self::NoListener(name) => write!(f, "{} ist gesetzt, aber {bind} nicht.", config::env_var(name)),
        }
    }
}

impl std::error::Error for HookError {}

const WORK: &str = "work-hook-secret";
const GATEWAY: &str = "gateway-hook-secret";

/// The hooks the listener serves.
#[derive(Debug, Clone)]
pub struct Hooks {
    /// The field's outcomes.
    pub work: Option<Hook>,
    /// imsys's gateway states.
    pub gateway: Option<Hook>,
}

impl Hooks {
    /// From `NAMEPLATE_WORK_HOOK_SECRET[_FILE]` and `NAMEPLATE_GATEWAY_HOOK_SECRET[_FILE]`,
    /// when `NAMEPLATE_HOOKS_BIND` is set; `None` when nothing is.
    pub fn from_env(bind: bool) -> Result<Option<Self>, HookError> {
        let read = |name: &'static str| -> Result<Option<Hook>, HookError> {
            match config::secret(name).map_err(HookError::Config)? {
                None => Ok(None),
                Some(_) if !bind => Err(HookError::NoListener(name)),
                Some(s) => Hook::new(s.expose()).map(Some).map_err(|e| HookError::Secret(name, e)),
            }
        };
        let hooks = Self { work: read(WORK)?, gateway: read(GATEWAY)? };
        match (bind, hooks.work.is_some() || hooks.gateway.is_some()) {
            (false, _) => Ok(None),
            (true, false) => Err(HookError::NoSecret),
            (true, true) => Ok(Some(hooks)),
        }
    }

    /// The paths served, for the start-up message.
    pub fn paths(&self) -> Vec<&'static str> {
        [
            self.work.as_ref().map(|_| crate::work_hook::PATH),
            self.gateway.as_ref().map(|_| crate::gateway_hook::PATH),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The listener's router.
    pub fn router(self, store: &Store) -> Router {
        let mut r = Router::new();
        if let Some(h) = self.work {
            r = r.merge(crate::work_hook::router(store.clone(), h));
        }
        if let Some(h) = self.gateway {
            r = r.merge(crate::gateway_hook::router(store.clone(), h));
        }
        r
    }
}
