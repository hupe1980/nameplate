//! Outcomes in: `POST /hooks/work-request` on the hooks listener (`NAMEPLATE_HOOKS_BIND`).
//!
//! A delivery is a work-request@1 outcome as a structured CloudEvent, signed by Standard
//! Webhooks with `NAMEPLATE_WORK_HOOK_SECRET`. The signature is checked first, on the
//! bytes as received, before anything is parsed; the event is selected by its
//! `dataschema`, never by its `type`. Answers: `204` applied or already known, `401`
//! unsigned or stale, `400` not a CloudEvent, `413` over 1 MiB, `415` not JSON, `422` a
//! foreign schema, an invalid outcome or an unknown request, `503` the store is down.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use nameplate_core::work::{self, DATASCHEMA, Outcome};
use nameplate_events::envelope::cloudevents_kit;
use nameplate_service::Problem;
use nameplate_service::config::{self, ConfigError};
use nameplate_service::webhook::{self, Key, WebhookError};
use sha2::{Digest as _, Sha256};

use crate::store::Store;
use crate::work::{ApplyReport, Received};

/// The path.
pub const PATH: &str = "/hooks/work-request";
/// The largest delivery read.
pub const MAX_BODY: usize = 1 << 20;

/// The key deliveries are signed with.
#[derive(Clone)]
pub struct Hook(Key);

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hook(…)")
    }
}

/// Why the hook cannot start. German.
#[derive(Debug)]
pub enum HookError {
    /// A setting could not be read.
    Config(ConfigError),
    /// The secret is not a `whsec_` key.
    Secret(WebhookError),
    /// The listener is set without a secret, or the other way round.
    Half,
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (bind, secret) = (config::env_var("hooks-bind"), config::env_var("work-hook-secret"));
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Secret(e) => write!(f, "{secret}: {e}"),
            Self::Half => write!(
                f,
                "Rückmeldungen brauchen beides: {bind} und {secret} (oder {}).",
                config::file_var("work-hook-secret")
            ),
        }
    }
}

impl std::error::Error for HookError {}

impl Hook {
    /// A hook checking signatures with `secret` (`whsec_…`).
    pub fn new(secret: &str) -> Result<Self, WebhookError> {
        Key::parse(secret).map(Self)
    }

    /// From `NAMEPLATE_WORK_HOOK_SECRET[_FILE]`, when `NAMEPLATE_HOOKS_BIND` is set too;
    /// `None` when neither is.
    pub fn from_env(bind: bool) -> Result<Option<Self>, HookError> {
        match (bind, config::secret("work-hook-secret").map_err(HookError::Config)?) {
            (false, None) => Ok(None),
            (true, Some(s)) => Self::new(s.expose()).map(Some).map_err(HookError::Secret),
            _ => Err(HookError::Half),
        }
    }
}

/// The hooks router.
pub fn router(store: Store, hook: Hook) -> Router {
    Router::new().route(PATH, post(deliver)).layer(DefaultBodyLimit::max(MAX_BODY)).with_state((store, hook))
}

async fn deliver(State((store, hook)): State<(Store, Hook)>, headers: HeaderMap, body: Bytes) -> Response {
    let now = jiff::Timestamp::now().as_second();
    if let Err(e) = webhook::verify_headers(&hook.0, &headers, &body, now) {
        tracing::warn!(error = %e, "work-hook-unsigned");
        return Problem::new(
            StatusCode::UNAUTHORIZED,
            "signature-invalid",
            "Die Zustellung ist nicht gültig signiert.",
        )
        .into_response();
    }
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|t| matches!(t.trim(), "application/cloudevents+json" | "application/json"));
    if !json {
        return Problem::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type",
            "Erwartet wird ein CloudEvent als application/cloudevents+json.",
        )
        .into_response();
    }
    match receive(&store, &body).await {
        Ok(r) => {
            tracing::info!(state = ?r.state.map(work::State::as_str), recorded = r.recorded, duplicate = r.duplicate, notes = r.notes.len(), unknown_lines = ?r.unknown_lines, "work-outcome");
            StatusCode::NO_CONTENT.into_response()
        }
        Err(p) => p.into_response(),
    }
}

/// One outcome event, already authenticated: parse, select, apply. Also the command line's
/// `work receive`.
pub async fn receive(store: &Store, body: &[u8]) -> Result<ApplyReport, Problem> {
    let event = cloudevents_kit::json::from_slice(body).map_err(|e| {
        Problem::new(
            StatusCode::BAD_REQUEST,
            "event-invalid",
            format!("Kein CloudEvent: {} ({}).", e, e.code()),
        )
    })?;
    if event.dataschema() != Some(DATASCHEMA) {
        return Err(Problem::refused(
            "dataschema-foreign",
            format!("Angenommen werden nur Ereignisse mit dataschema {DATASCHEMA}."),
        ));
    }
    let data = event.data().map(cloudevents_kit::Data::as_bytes).unwrap_or_default();
    let outcome = Outcome::parse(data).map_err(|e| {
        Problem::refused(
            "outcome-invalid",
            format!("{}: {}", if e.path.is_empty() { "/" } else { &e.path }, e.message),
        )
    })?;
    let digest = hex(&Sha256::digest(body));
    let received = Received { source: event.source(), id: event.id(), digest: &digest, outcome: &outcome };
    store.apply_outcome(&received).await.map_err(|e| match e {
        crate::store::Error::Refused(r) => Problem::refused(r.code, r.message),
        crate::store::Error::Db(e) => Problem::unavailable(&e),
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
