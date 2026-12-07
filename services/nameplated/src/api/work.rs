//! `/api/v1/plans/{id}/work` and `/api/v1/work/{reference}`: a committed plan's Aufträge.
//!
//! Reading is open like the rest of the API. Settling a line's notes and applying a line
//! again are writes: this machine (or a signed-in caller with the write scope) and a JSON
//! body, as every other write.

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{Answer, Problem, Shared, json_body, loopback_host, problem};
use crate::plans::PlanRef;
use crate::store::Error;
use crate::work::{EventView, LineView, RequestLine, RequestView};

/// A plan's Aufträge: counts by state and one page of requests.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct WorkAnswer {
    /// Nothing is sent: no receiving endpoint is set (Schattenbetrieb).
    pub shadow: bool,
    /// Where requests go, as an origin, when one is set.
    pub endpoint: Option<String>,
    /// Requests per state.
    #[schema(example = json!({"ready": 12, "completed": 3}))]
    pub counts: BTreeMap<String, i64>,
    /// Members in no request: their Bauart has no Anlage 7 row.
    pub left_out: i64,
    /// Lines with notes no person has settled.
    pub open_notes: i64,
    /// The page, in plan order.
    pub requests: Vec<RequestSummary>,
    /// Pass as `after` for the next page.
    pub next: Option<String>,
}

/// One request in a list.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct RequestSummary {
    /// Its `client_reference`.
    #[schema(example = "nameplate:plan/P-3/0042")]
    pub reference: String,
    /// The visit.
    pub visit: i32,
    /// The part, from 1; a building of more than 20 lines has several.
    pub part: i32,
    /// `ready`, `sent`, `withdrawn` or a TMF697 state (`acknowledged`, `inProgress`, `completed` …).
    #[schema(example = "ready")]
    pub state: String,
    /// The state in German.
    #[schema(example = "bereit")]
    pub state_label: String,
    /// When it reached it.
    pub state_at: String,
    /// The window's first day.
    pub earliest: Option<String>,
    /// Its last day.
    pub due: Option<String>,
    /// The site: the building's or the place's key.
    pub site: String,
    /// Lines in all.
    pub lines_total: i64,
    /// Lines done.
    pub lines_done: i64,
    /// Lines with unsettled notes.
    pub open_notes: i64,
    /// Sending attempts since the last success.
    pub attempts: i32,
    /// The last sending error.
    pub last_error: Option<String>,
    /// The field's or the endpoint's reason.
    pub reason: Option<String>,
    /// The field's work order id.
    pub work_order: Option<String>,
    /// Sent and unfinished when its plan was withdrawn: cancel it by hand.
    pub cancel_by_hand: bool,
}

/// One request: its summary, the document as sent, its lines and the outcomes received.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct RequestAnswer {
    /// The summary.
    #[serde(flatten)]
    pub summary: RequestSummary,
    /// The plan's id.
    pub plan: Uuid,
    /// The work-request@1 Request, frozen at the commit.
    #[schema(value_type = Object)]
    pub document: serde_json::Value,
    /// The lines.
    pub lines: Vec<LineAnswer>,
    /// The outcomes received, newest first.
    pub events: Vec<EventAnswer>,
}

/// One line of a request.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct LineAnswer {
    /// `1` … `20`.
    pub line: String,
    /// The requested device.
    pub device: Uuid,
    /// Its number.
    pub number: Option<String>,
    /// Its place at the commit; a reported installation goes there.
    pub place: String,
    /// The field's state of the line.
    pub state: Option<String>,
    /// The day done.
    pub done_on: Option<String>,
    /// What the outcome left for a person.
    pub notes: Vec<NoteAnswer>,
    /// When a person settled the notes.
    pub settled_at: Option<String>,
    /// Who.
    pub settled_by: Option<String>,
}

/// What a line left for a person.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct NoteAnswer {
    /// `plate-differs`, `bauart-unknown`, `number-assumed`, `marking-differs`,
    /// `metrology-concern`, `not-recorded` …
    #[schema(example = "bauart-unknown")]
    pub code: String,
    /// What to do, in German.
    pub text: String,
}

/// One outcome received.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct EventAnswer {
    /// Its CloudEvents `source`.
    pub source: String,
    /// Its CloudEvents `id`.
    pub id: String,
    /// The state it reported.
    pub state: String,
    /// When the field reached it.
    pub at: String,
    /// When nameplate received it.
    pub received_at: String,
}

/// What applying a line again did.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct RetryAnswer {
    /// Facts recorded now.
    pub recorded: usize,
    /// The notes it leaves, by code.
    pub notes: Vec<String>,
}

/// Who settles a line's notes.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettleInput {
    /// Who: 1–64 characters; a signed-in caller is recorded by its `sub` instead.
    #[schema(example = "mk")]
    #[serde(default)]
    pub by: Option<String>,
}

/// A plan's work list: filter and page.
#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct WorkQuery {
    /// States, comma-separated (`ready,sent`); all when empty.
    #[param(example = "completed,partial")]
    pub state: Option<String>,
    /// Continue after this reference (`next` of the page before).
    pub after: Option<String>,
}

fn summary(r: RequestLine) -> RequestSummary {
    RequestSummary {
        reference: r.reference,
        visit: r.visit,
        part: r.part,
        state: r.state.as_str().to_owned(),
        state_label: r.state.label().to_owned(),
        state_at: r.state_at.to_string(),
        earliest: r.earliest.map(|d| d.to_string()),
        due: r.due.map(|d| d.to_string()),
        site: r.site,
        lines_total: r.lines,
        lines_done: r.done,
        open_notes: r.open_notes,
        attempts: r.attempts,
        last_error: r.last_error,
        reason: r.reason,
        work_order: r.work_order,
        cancel_by_hand: r.cancel_by_hand,
    }
}

fn line(l: LineView) -> LineAnswer {
    let (settled_at, settled_by) =
        l.settled.map_or((None, None), |(at, by)| (Some(at.to_string()), Some(by)));
    LineAnswer {
        line: l.line,
        device: l.device,
        number: l.number,
        place: l.place,
        state: l.state.map(|s| s.as_str().to_owned()),
        done_on: l.done_on.map(|d| d.to_string()),
        notes: l.notes.into_iter().map(|n| NoteAnswer { code: n.code, text: n.text }).collect(),
        settled_at,
        settled_by,
    }
}

fn event(e: EventView) -> EventAnswer {
    EventAnswer {
        source: e.source,
        id: e.id,
        state: e.state,
        at: e.at.to_string(),
        received_at: e.received_at.to_string(),
    }
}

fn request(v: RequestView) -> RequestAnswer {
    RequestAnswer {
        summary: summary(v.summary),
        plan: v.plan,
        document: v.document,
        lines: v.lines.into_iter().map(line).collect(),
        events: v.events.into_iter().map(event).collect(),
    }
}

fn failed(e: &Error) -> Problem {
    match e {
        Error::Refused(r) => {
            let status = match r.code {
                "request-unknown" | "line-unknown" | "plan-unknown" => StatusCode::NOT_FOUND,
                "line-nothing-open" | "line-not-completed" => StatusCode::CONFLICT,
                _ => StatusCode::BAD_REQUEST,
            };
            Problem::new(status, r.code, r.message.clone()).on(r.field.clone())
        }
        e @ Error::Db(_) => super::failed(e),
    }
}

fn unknown_request() -> Problem {
    problem(StatusCode::NOT_FOUND, "request-unknown", "Diesen Auftrag gibt es nicht.")
}

fn reply<T: Serialize>(a: Answer<T>) -> Response {
    match a {
        Ok(a) => axum::Json(a).into_response(),
        Err(p) => p.into_response(),
    }
}

/// A committed plan's Aufträge.
pub async fn read_work(api: &super::Api, id: &str, q: &WorkQuery) -> Answer<WorkAnswer> {
    let r = PlanRef::parse(id)
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "plan-unknown", "Diesen Plan gibt es nicht."))?;
    let plan = api
        .store
        .plan(r)
        .await
        .map_err(|e| failed(&e))?
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "plan-unknown", "Diesen Plan gibt es nicht."))?;
    let states = crate::work::states(q.state.as_deref()).map_err(|e| failed(&e))?;
    let w = api.store.plan_work(plan.id, &states, q.after.as_deref()).await.map_err(|e| failed(&e))?;
    Ok(WorkAnswer {
        shadow: api.sending.is_none(),
        endpoint: api.sending.clone(),
        counts: w.counts,
        left_out: w.left_out,
        open_notes: w.open_notes,
        requests: w.requests.into_iter().map(summary).collect(),
        next: w.next,
    })
}

/// One request by its `client_reference`.
pub async fn read_request(api: &super::Api, reference: &str) -> Answer<RequestAnswer> {
    let v = api.store.work_request(reference).await.map_err(|e| failed(&e))?.ok_or_else(unknown_request)?;
    Ok(request(v))
}

/// A committed plan's Aufträge: counts by state and up to 100 requests in plan order.
#[utoipa::path(get, path = "/api/v1/plans/{id}/work", operation_id = "getPlanWork", tag = "work",
    params(("id" = String, Path, description = "The plan's id or number", example = "P-3"), WorkQuery),
    responses(
        (status = 200, description = "The plan's requests", body = WorkAnswer),
        (status = 400, description = "An unknown state (`state-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn plan_work(
    State(api): State<Shared>,
    Path(id): Path<String>,
    Query(q): Query<WorkQuery>,
) -> Response {
    reply(read_work(&api, &id, &q).await)
}

/// One request: the document as sent, its lines with what came back, and the outcomes.
#[utoipa::path(get, path = "/api/v1/work/{reference}", operation_id = "getWorkRequest", tag = "work",
    params(("reference" = String, Path, description = "The `client_reference`", example = "nameplate:plan/P-3/0042")),
    responses(
        (status = 200, description = "The request", body = RequestAnswer),
        (status = 404, description = "No such request (`request-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn get_request(State(api): State<Shared>, Path(reference): Path<String>) -> Response {
    reply(read_request(&api, &reference).await)
}

/// The guards every work write shares: this machine or a signed-in caller, a JSON body of
/// at most 4 KiB.
async fn json<T: serde::de::DeserializeOwned>(headers: &HeaderMap, body: Body) -> Result<T, Problem> {
    if !loopback_host(headers) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich Änderungen nur über diese Maschine an.",
        ));
    }
    if !json_body(headers) {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick application/json.",
        ));
    }
    let Ok(bytes) = axum::body::to_bytes(body, 4096).await else {
        return Err(problem(StatusCode::PAYLOAD_TOO_LARGE, "request-too-large", "Höchstens 4 KiB."));
    };
    serde_json::from_slice(&bytes)
        .map_err(|e| problem(StatusCode::BAD_REQUEST, "body-malformed", &format!("So nicht lesbar: {e}.")))
}

/// A person ends a line's notes: what the field reported is dealt with.
#[utoipa::path(post, path = "/api/v1/work/{reference}/lines/{line}/settle", operation_id = "settleWorkLine", tag = "work",
    params(("reference" = String, Path, description = "The `client_reference`"), ("line" = String, Path, description = "The line, `1` … `20`")),
    request_body = SettleInput,
    responses(
        (status = 200, description = "The request, the line settled", body = RequestAnswer),
        (status = 400, description = "No one named (`sign-invalid`) or a malformed body", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Not this machine and not signed in (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such request or line", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The line has no open notes (`line-nothing-open`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn settle(
    State(api): State<Shared>,
    Path((reference, line)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let answer = async {
        let input: SettleInput = json(&headers, body).await?;
        let caller = headers
            .get(nameplate_service::auth::CALLER_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(64).collect::<String>());
        let by = caller.or(input.by).unwrap_or_default();
        api.store.work_request(&reference).await.map_err(|e| failed(&e))?.ok_or_else(unknown_request)?;
        api.store.settle_line(&reference, &line, &by).await.map_err(|e| failed(&e))?;
        read_request(&api, &reference).await
    };
    reply(answer.await)
}

/// Apply a line again from the newest outcome that completed it, after a person recorded
/// what was missing (a Bauart, say). Records nothing twice.
#[utoipa::path(post, path = "/api/v1/work/{reference}/lines/{line}/retry", operation_id = "retryWorkLine", tag = "work",
    params(("reference" = String, Path, description = "The `client_reference`"), ("line" = String, Path, description = "The line, `1` … `20`")),
    request_body(content = Object, description = "`{}`", content_type = "application/json"),
    responses(
        (status = 200, description = "What applying it again did", body = RetryAnswer),
        (status = 403, description = "Not this machine and not signed in (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such line (`line-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The field has not reported it done (`line-not-completed`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn retry(
    State(api): State<Shared>,
    Path((reference, line)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let answer = async {
        let _: serde_json::Map<String, serde_json::Value> = json(&headers, body).await?;
        let r = api.store.retry_line(&reference, &line).await.map_err(|e| failed(&e))?;
        Ok(RetryAnswer { recorded: r.recorded, notes: r.notes.into_iter().map(|(_, code)| code).collect() })
    };
    reply(answer.await)
}
