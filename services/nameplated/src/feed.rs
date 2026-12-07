//! `GET /api/v1/events`: the register's events as a pull feed.
//!
//! A page is `{"items": [...], "next_cursor": "..."}`, like the due list: each item a CloudEvent
//! in structured JSON (any CloudEvents SDK reads one), `next_cursor` the value to pass
//! as `cursor` for what follows. Not a `application/cloudevents-batch+json` array: a bare
//! array has no room for the cursor, and a feed is read by following it. `next_cursor`
//! is always there: on the last page it is the cursor to poll with, the same one again
//! until something new is recorded. Events are in commit order and never change, so a
//! consumer that stores `next_cursor` after handling a page reads every event exactly once.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use nameplate_service::Problem;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::Api;

/// Events per page, at most.
pub const PAGE_MAX: u32 = 500;
/// Events per page without `limit`.
pub const PAGE_DEFAULT: u32 = 100;

/// Which events.
#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventsParams {
    /// The `next_cursor` of the previous page; absent from the first event on.
    cursor: Option<String>,
    /// At most this many (1–500, default 100).
    limit: Option<u32>,
}

/// A page of the event feed.
#[derive(Debug, Serialize, ToSchema)]
pub struct EventPage {
    /// The events after the cursor, oldest first.
    #[schema(value_type = Vec<CloudEvent>)]
    pub items: Vec<nameplate_events::envelope::Event>,
    /// Pass as `cursor` for the next page; on the last page, the cursor to poll with.
    #[schema(example = "1042")]
    pub next_cursor: String,
}

/// A CloudEvent 1.0 in structured JSON, as `nameplate-events` defines it.
#[derive(Debug, Serialize, ToSchema)]
pub struct CloudEvent {
    /// Always `1.0`.
    #[schema(example = "1.0")]
    pub specversion: String,
    /// A UUIDv7, unique per event: the consumer's deduplication key (and the webhook's `webhook-id`).
    #[schema(example = "019af5c2-6a40-7d2e-9a3c-2b1f0e6d4c11")]
    pub id: String,
    /// Always `urn:nameplate:register`.
    #[schema(example = "urn:nameplate:register")]
    pub source: String,
    /// `de.nameplate.fact.recorded` or `de.nameplate.frist.changed`.
    #[serde(rename = "type")]
    #[schema(example = "de.nameplate.frist.changed")]
    pub ty: String,
    /// `device/<uuid>` or `bauart/<uuid>`.
    #[schema(example = "device/0190a0f0-0000-7000-8000-0000000000a1")]
    pub subject: String,
    /// When it happened: a fact's `recorded_at`, or when a re-derivation was applied.
    #[schema(example = "2026-11-02T08:00:00Z")]
    pub time: String,
    /// Always `application/json`.
    #[schema(example = "application/json")]
    pub datacontenttype: String,
    /// The JSON Schema `data` follows, versioned by its path.
    #[schema(
        example = "https://hupe1980.github.io/nameplate/schemas/events/v1/de.nameplate.frist.changed.json"
    )]
    pub dataschema: String,
    /// The payload: a `nameplate.fact/1` fact, or a Frist change.
    #[schema(value_type = Object)]
    pub data: serde_json::Value,
}

#[utoipa::path(get, path = "/api/v1/events", operation_id = "listEvents", params(EventsParams), tag = "events",
    responses(
        (status = 200, description = "The events after the cursor, as CloudEvents", body = EventPage),
        (status = 400, description = "The cursor is malformed (`cursor-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(crate) async fn events(State(api): State<Arc<Api>>, Query(p): Query<EventsParams>) -> Response {
    let after = match p.cursor.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        None => 0,
        Some(a) => match a.parse::<i64>() {
            Ok(n) if n >= 0 && a.bytes().all(|b| b.is_ascii_digit()) => n,
            _ => {
                return Problem::bad_request(
                    "cursor-invalid",
                    "Diesen Stand der Ereignisse gibt es nicht; fang ohne cursor an.",
                )
                .into_response();
            }
        },
    };
    let limit = p.limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let stored = match api.store.events(after, limit).await {
        Ok(s) => s,
        Err(crate::store::Error::Db(e)) => return Problem::unavailable(&e).into_response(),
        Err(crate::store::Error::Refused(r)) => return Problem::refused(r.code, r.message).into_response(),
    };
    let next_cursor = stored.last().map_or(after, |s| s.seq).to_string();
    let mut items = Vec::with_capacity(stored.len());
    for s in &stored {
        match s.event() {
            Ok(e) => items.push(e),
            Err(e) => return Problem::unavailable(&format!("event {}: {e}", s.seq)).into_response(),
        }
    }
    axum::Json(EventPage { items, next_cursor }).into_response()
}
