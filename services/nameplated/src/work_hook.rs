//! Outcomes in: `POST /hooks/work-request` on the hooks listener ([`crate::hooks`]).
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
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use nameplate_core::work;
use nameplate_events::envelope::cloudevents_kit;
use nameplate_service::Problem;
use sha2::{Digest as _, Sha256};

use crate::contract::{self, DATASCHEMA};
use crate::store::Store;
use crate::work::{ApplyReport, Received};

/// The path.
pub const PATH: &str = "/hooks/work-request";
pub use crate::hooks::{Hook, MAX_BODY};

/// The hooks router.
pub fn router(store: Store, hook: Hook) -> Router {
    Router::new().route(PATH, post(deliver)).layer(DefaultBodyLimit::max(MAX_BODY)).with_state((store, hook))
}

async fn deliver(State((store, hook)): State<(Store, Hook)>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(r) = hook.admit(&headers, &body, "work") {
        return r;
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
    let outcome = contract::outcome(data).map_err(|e| {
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

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
