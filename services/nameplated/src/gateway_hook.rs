//! Gateway states in: `POST /hooks/gateway-state` on the hooks listener ([`crate::hooks`]).
//!
//! A delivery is imsys's `de.imsys.gateway.state.changed` as a structured CloudEvent,
//! signed by Standard Webhooks with `NAMEPLATE_GATEWAY_HOOK_SECRET`. The event is selected
//! by its `type` and `dataschema`, its data checked against imsys's schema
//! ([`crate::gateway::parse`]). imsys delivers in order and holds later events until one
//! is acknowledged, so only a broken contract is refused: an older revision or a repeat is
//! acknowledged and ignored. Answers: `204` kept or ignored, `401` unsigned or stale, `400`
//! not a CloudEvent, `413` over 1 MiB, `415` not JSON, `422` a foreign event or invalid
//! data (`gateway-invalid`, with the JSON pointer), `503` the store is down.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use nameplate_events::envelope::cloudevents_kit;
use nameplate_service::Problem;

use crate::gateway::{self, DATASCHEMA, Kept, Origin, TYPE};
use crate::hooks::{Hook, MAX_BODY};
use crate::store::Store;

/// The path.
pub const PATH: &str = "/hooks/gateway-state";

/// The hook's router.
pub fn router(store: Store, hook: Hook) -> Router {
    Router::new().route(PATH, post(deliver)).layer(DefaultBodyLimit::max(MAX_BODY)).with_state((store, hook))
}

async fn deliver(State((store, hook)): State<(Store, Hook)>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(r) = hook.admit(&headers, &body, "gateway") {
        return r;
    }
    match receive(&store, &body).await {
        Ok(kept) => {
            tracing::info!(kept = ?kept, "gateway-state");
            StatusCode::NO_CONTENT.into_response()
        }
        Err(p) => p.into_response(),
    }
}

/// One gateway-state event, already authenticated: parse, select, keep. Also the command
/// line's `gateway receive`.
pub async fn receive(store: &Store, body: &[u8]) -> Result<Kept, Problem> {
    let event = cloudevents_kit::json::from_slice(body).map_err(|e| {
        Problem::new(
            StatusCode::BAD_REQUEST,
            "event-invalid",
            format!("Kein CloudEvent: {} ({}).", e, e.code()),
        )
    })?;
    if event.ty() != TYPE || event.dataschema() != Some(DATASCHEMA) {
        return Err(Problem::refused(
            "dataschema-foreign",
            format!("Angenommen werden nur {TYPE} mit dataschema {DATASCHEMA}."),
        ));
    }
    let data = event.data().map(cloudevents_kit::Data::as_bytes).unwrap_or_default();
    let state = gateway::parse(data)
        .map_err(|e| Problem::refused("gateway-invalid", format!("{}: {}", e.path, e.message)))?;
    let time = event.time().and_then(|t| t.as_str().parse().ok()).unwrap_or_else(jiff::Timestamp::now);
    store.keep_gateway(&state, Origin { source: event.source(), id: event.id(), time }).await.map_err(|e| {
        match e {
            crate::store::Error::Refused(r) => Problem::refused(r.code, r.message),
            crate::store::Error::Db(e) => Problem::unavailable(&e),
        }
    })
}
