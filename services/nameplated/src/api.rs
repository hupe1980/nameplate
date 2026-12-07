//! The register's API: JSON over HTTP under `/api/v1`, on loopback.
//!
//! The reads answer what the desk and the MCP tools ([`crate::mcp`]) show, through the
//! same functions (`read_*`), so the three cannot disagree. The one write,
//! `POST /api/v1/facts`, records `nameplate.fact/1` facts all or none and is safe to
//! retry: a fact already recorded with the same content changes nothing.
//!
//! Everything that decides — a status, a due day, which device is where on a day as
//! known at a time — is decided here, by the store and the pure core; the desk only
//! renders it (as mako's desk renders its services). Days are ISO strings
//! (`2026-11-02`), instants RFC 3339; the desk formats them. The document in
//! `openapi.json` is generated from these types (`tests/openapi.rs` keeps it current)
//! and the desk's client types from that document.
//!
//! The routes only: the listeners, the probes, the hardening headers with their content
//! security policy (SR-010), the loopback rule (SR-011), the problem+json shape and the
//! desk's per-response nonce are `nameplate-service`'s, shared with every daemon that
//! sits beside the register.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};
use nameplate_core::register::frist::Status;
use nameplate_core::register::ids::PlaceKey;
use nameplate_core::register::{Content, MAX_BATCH, MAX_FACTS, parse_batch};
use nameplate_service::Problem;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use crate::store::{DeviceView, DueQuery, Store};

/// How many years the horizon looks ahead of the Stichtag's year.
pub const YEARS_AHEAD: i16 = 8;

/// Lines per due-list page, at most.
pub const PAGE_MAX: u32 = 200;

/// What the server needs.
#[derive(Debug, Clone)]
pub struct Api {
    /// The register.
    pub store: Store,
    /// A fixed today, for demos and screenshots; else the day in Berlin.
    pub today: Option<Date>,
}

type Shared = Arc<Api>;

/// An answer, or the problem that stands in for it.
pub type Answer<T> = Result<T, Problem>;

/// The API under `/api/v1`; any other `/api/…` path is a problem, not the desk.
pub fn router(api: Api) -> Router {
    Router::new()
        .route("/api/v1/horizon", get(horizon))
        .route("/api/v1/due", get(due))
        .route("/api/v1/devices/{key}", get(device))
        .route("/api/v1/places/{key}", get(place))
        .route("/api/v1/search", get(search))
        .route("/api/v1/facts", post(record_facts))
        .route("/api/v1/events", get(crate::feed::events))
        .route("/api/v1/openapi.json", get(|| async { axum::Json(Doc::openapi()) }))
        .route(
            "/api/{*rest}",
            any(|| async {
                problem(StatusCode::NOT_FOUND, "not-found", "Diese Anfrage kenne ich nicht.").into_response()
            }),
        )
        .with_state(Arc::new(api))
}

fn berlin() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)
}

// ── Answers ──────────────────────────────────────────────────────────────────

fn problem(status: StatusCode, code: &str, detail: &str) -> Problem {
    Problem::new(status, code, detail)
}

fn failed(e: &crate::store::Error) -> Problem {
    match e {
        crate::store::Error::Refused(r) => Problem::refused(r.code, r.message.clone()),
        crate::store::Error::Db(e) => Problem::unavailable(e),
    }
}

fn reply<T: Serialize>(answer: Answer<T>) -> Response {
    match answer {
        Ok(a) => axum::Json(a).into_response(),
        Err(p) => p.into_response(),
    }
}

/// The two dates every answer is as of.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct AsOf {
    /// Today in Berlin (or the server's fixed day).
    #[schema(example = "2026-11-02")]
    pub today: String,
    /// The Stichtag the answer is for.
    #[schema(example = "2026-11-02")]
    pub on: String,
    /// The Kenntnisstand, when the answer is of the past.
    #[schema(example = "2025-06-30T10:00:00Z")]
    pub known_at: Option<String>,
}

/// The Stichtag and the Kenntnisstand of a request.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct Dates {
    /// The Stichtag, the day the answer is for (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-11-02")]
    pub on: Option<String>,
    /// The Kenntnisstand, what the register knew then: RFC 3339, a Berlin wall-clock
    /// time (`2025-06-30T12:00`), or a day (its end in Berlin). Default: now.
    #[param(example = "2025-06-30T12:00:00+02:00")]
    pub known_at: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct Ctx {
    today: Date,
    on: Date,
    known_at: Option<Timestamp>,
}

impl Ctx {
    fn new(api: &Api, d: &Dates) -> Answer<Self> {
        let today = api.today.unwrap_or_else(|| Timestamp::now().to_zoned_datetime(berlin()).date());
        let on = match d.on.as_deref().filter(|s| !s.is_empty()) {
            None => today,
            Some(s) => {
                s.parse::<Date>().ok().filter(|d| (1900..=2200).contains(&d.year())).ok_or_else(|| {
                    problem(
                        StatusCode::BAD_REQUEST,
                        "date-invalid",
                        "Der Stichtag ist kein Datum (JJJJ-MM-TT).",
                    )
                })?
            }
        };
        let known_at = match d.known_at.as_deref().filter(|s| !s.is_empty()) {
            None => None,
            Some(s) => Some(known_at(s).ok_or_else(|| {
                problem(StatusCode::BAD_REQUEST, "date-invalid", "Der Kenntnisstand ist kein Zeitpunkt.")
            })?),
        };
        Ok(Self { today, on, known_at })
    }

    fn as_of(&self) -> AsOf {
        AsOf {
            today: self.today.to_string(),
            on: self.on.to_string(),
            known_at: self.known_at.map(|k| k.to_string()),
        }
    }
}

/// A Kenntnisstand: a timestamp, a Berlin wall-clock time, or a day (its end in Berlin).
pub fn known_at(s: &str) -> Option<Timestamp> {
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t);
    }
    // A bare day first: jiff also reads it as a civil time at midnight, which would
    // hide everything recorded that day.
    if !s.contains('T')
        && let Ok(d) = s.parse::<Date>()
    {
        return berlin().to_timestamp(d.at(23, 59, 59, 0)).ok();
    }
    let dt = s.parse::<jiff::civil::DateTime>().ok()?;
    berlin().to_timestamp(dt).ok()
}

fn iso(d: Option<Date>) -> Option<String> {
    d.map(|d| d.to_string())
}

// ── Horizon ──────────────────────────────────────────────────────────────────

/// When each Bauart's Fristen end.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct HorizonAnswer {
    /// As of.
    pub as_of: AsOf,
    /// The years shown, from the Stichtag's on.
    pub years: Vec<i16>,
    /// One row per Bauart with devices on the books.
    pub rows: Vec<HorizonRow>,
    /// The column sums.
    pub totals: HorizonTotals,
}

/// One Bauart's wave.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct HorizonRow {
    /// The Bauart.
    pub bauart: Uuid,
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
    /// The Anlage 7 row.
    pub row: Option<String>,
    /// Devices on the books.
    pub devices: u64,
    /// Overdue on the Stichtag.
    pub overdue: u64,
    /// Without a Frist.
    pub without: u64,
    /// Devices due per year, aligned with `years`.
    pub due: Vec<u64>,
}

/// The column sums and the largest wave.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct HorizonTotals {
    /// Devices on the books.
    pub devices: u64,
    /// Overdue on the Stichtag.
    pub overdue: u64,
    /// Without a Frist.
    pub without: u64,
    /// Devices due per year, aligned with `years`.
    pub due: Vec<u64>,
    /// The year with the most devices due, and how many.
    pub peak: Option<Peak>,
}

/// A year and its count.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Peak {
    /// The year.
    pub year: i16,
    /// Devices due then.
    pub devices: u64,
}

/// How many devices fall due per Bauart and year.
///
/// One row per Bauart with devices on the books: how many are overdue on the Stichtag,
/// how many have no Frist, and how many fall due in each of the Stichtag's year and the
/// eight years after it. The totals name the peak year.
#[utoipa::path(get, path = "/api/v1/horizon", operation_id = "getHorizon", params(Dates), tag = "register",
    responses(
        (status = 200, description = "The horizon on the Stichtag", body = HorizonAnswer),
        (status = 400, description = "A date is malformed (`date-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn horizon(State(api): State<Shared>, Query(d): Query<Dates>) -> Response {
    reply(read_horizon(&api, &d).await)
}

/// The horizon on the Stichtag of `d`.
pub async fn read_horizon(api: &Api, d: &Dates) -> Answer<HorizonAnswer> {
    let ctx = Ctx::new(api, d)?;
    let last = ctx.on.year() + YEARS_AHEAD;
    let (h, bauarten) =
        tokio::try_join!(api.store.horizon(ctx.on, last), api.store.bauarten()).map_err(|e| failed(&e))?;
    let years: Vec<i16> = (ctx.on.year()..=last).collect();
    let rows: Vec<HorizonRow> = bauarten
        .iter()
        .filter(|b| b.devices > 0)
        .map(|b| HorizonRow {
            bauart: b.id,
            flag: b.flag.clone(),
            designation: b.designation.clone(),
            row: b.row.clone(),
            devices: b.devices,
            overdue: h.overdue.get(&b.id).copied().unwrap_or(0),
            without: h.without.get(&b.id).copied().unwrap_or(0),
            due: years.iter().map(|y| h.cells.get(&(b.id, *y)).copied().unwrap_or(0)).collect(),
        })
        .collect();
    let due: Vec<u64> = years.iter().map(|y| h.total(Some(*y))).collect();
    let peak =
        years.iter().zip(&due).filter(|(_, n)| **n > 0).max_by_key(|(y, n)| (**n, std::cmp::Reverse(**y)));
    let totals = HorizonTotals {
        devices: h.devices.values().sum(),
        overdue: h.total(None),
        without: h.without.values().sum(),
        peak: peak.map(|(y, n)| Peak { year: *y, devices: *n }),
        due,
    };
    Ok(HorizonAnswer { as_of: ctx.as_of(), years, rows, totals })
}

// ── Due ──────────────────────────────────────────────────────────────────────

/// A device's state on a day.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceStatus {
    /// Valid beyond next year.
    Valid,
    /// Ends this year or next.
    Expiring,
    /// Past its last day.
    Expired,
    /// Ended early.
    EndedEarly,
    /// No Frist.
    NoFrist,
}

impl From<Status> for DeviceStatus {
    fn from(s: Status) -> Self {
        match s {
            Status::Valid => Self::Valid,
            Status::Expiring => Self::Expiring,
            Status::Expired => Self::Expired,
            Status::EndedEarly => Self::EndedEarly,
            Status::NoFrist => Self::NoFrist,
        }
    }
}

/// Which devices.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct DueParams {
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-11-02")]
    pub on: Option<String>,
    /// Due in this year (from the Stichtag on). Without `year` and `overdue`: the twelve
    /// months from the Stichtag.
    #[param(example = 2027)]
    pub year: Option<i16>,
    /// Only what is overdue on the Stichtag (`year` is then ignored).
    #[param(example = false)]
    pub overdue: Option<bool>,
    /// Only devices of this Bauart.
    #[param(example = "00000000-0000-7000-8000-00000000000b")]
    pub bauart: Option<Uuid>,
    /// Also devices in stock, not only installed ones.
    #[param(example = false)]
    pub stock: Option<bool>,
    /// The `next_cursor` of the previous page; absent for the first.
    pub cursor: Option<String>,
    /// At most this many lines (1–200, default 50).
    #[param(example = 50, minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
}

/// A page of the due list.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DuePage {
    /// As of.
    pub as_of: AsOf,
    /// Due from this day.
    pub from: Option<String>,
    /// Due through this day.
    pub until: String,
    /// The lines, by due day.
    pub items: Vec<DueItem>,
    /// Pass as `cursor` for the next page; absent on the last.
    pub next_cursor: Option<String>,
}

/// One device on the due list.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DueItem {
    /// The device.
    pub device: Uuid,
    /// Its device number.
    pub number: String,
    /// Its Bauart.
    pub bauart: String,
    /// The day it is due.
    pub due: String,
    /// Its state on the Stichtag.
    pub status: DeviceStatus,
    /// Where it is installed on the Stichtag.
    pub place: Option<String>,
    /// In which role.
    pub role: Option<String>,
}

/// The devices that fall due, by due day, a page at a time.
///
/// The twelve months from the Stichtag, a year, or what is overdue; installed devices
/// unless `stock`. Page with `cursor` = the previous page's `next_cursor`.
#[utoipa::path(get, path = "/api/v1/due", operation_id = "listDue", params(DueParams), tag = "register",
    responses(
        (status = 200, description = "A page of the due list", body = DuePage),
        (status = 400, description = "A date or the cursor is malformed (`date-invalid`, `cursor-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn due(State(api): State<Shared>, Query(p): Query<DueParams>) -> Response {
    reply(read_due(&api, &p).await)
}

/// A page of the due list.
pub async fn read_due(api: &Api, p: &DueParams) -> Answer<DuePage> {
    let ctx = Ctx::new(api, &Dates { on: p.on.clone(), known_at: None })?;
    let year = p.year.filter(|y| (1900..=2200).contains(y));
    let (from, until) = match (p.overdue.unwrap_or(false), year) {
        (true, _) => (None, ctx.on.yesterday().unwrap_or(ctx.on)),
        (false, Some(y)) => {
            (Some(Date::new(y, 1, 1).unwrap_or(ctx.on).max(ctx.on)), Date::new(y, 12, 31).unwrap_or(ctx.on))
        }
        (false, None) => (Some(ctx.on), ctx.on.saturating_add(1.year())),
    };
    let after = match p.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(a) => match a
            .split_once('_')
            .and_then(|(d, id)| Some((d.parse::<Date>().ok()?, id.parse::<Uuid>().ok()?)))
        {
            Some(x) => Some(x),
            None => {
                return Err(problem(
                    StatusCode::BAD_REQUEST,
                    "cursor-invalid",
                    "Diese Seite gibt es nicht mehr; fang oben an.",
                ));
            }
        },
    };
    let limit = p.limit.unwrap_or(50).clamp(1, PAGE_MAX);
    let q = DueQuery {
        on: ctx.on,
        from,
        until,
        installed: !p.stock.unwrap_or(false),
        bauart: p.bauart,
        after,
        limit,
    };
    let rows = api.store.due(&q).await.map_err(|e| failed(&e))?;
    let next_cursor = (rows.len() == limit as usize)
        .then(|| rows.last())
        .flatten()
        .map(|l| format!("{}_{}", l.due, l.device));
    let items = rows
        .into_iter()
        .map(|r| DueItem {
            device: r.device,
            number: r.number,
            bauart: r.designation,
            due: r.due.to_string(),
            status: r.status.into(),
            role: r.place.as_ref().map(|p| p.1.as_str().to_owned()),
            place: r.place.map(|p| p.0),
        })
        .collect();
    Ok(DuePage { as_of: ctx.as_of(), from: iso(from), until: until.to_string(), items, next_cursor })
}

// ── Device ───────────────────────────────────────────────────────────────────

/// One device on a Stichtag as known at a Kenntnisstand.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DeviceAnswer {
    /// As of.
    pub as_of: AsOf,
    /// Its id.
    pub id: Uuid,
    /// The operator's device number.
    pub number: String,
    /// The serial number.
    pub serial: String,
    /// The DIN 43863-5 identification number.
    pub din: Option<String>,
    /// The marking on the plate.
    pub marking: Option<String>,
    /// Ids in other systems, `owner/kind/id`.
    pub external_ids: Vec<String>,
    /// Its Bauart.
    pub bauart: BauartRef,
    /// Where it is in its life on the Stichtag; absent before receipt.
    pub lifecycle: Option<String>,
    /// Where it is installed on the Stichtag.
    pub installed: Option<Installed>,
    /// The day of receipt.
    pub received: String,
    /// The day it was retired.
    pub retired: Option<String>,
    /// The day it was disposed of.
    pub disposed: Option<String>,
    /// Its Eichfrist and why.
    pub frist: FristAnswer,
    /// Whether the stored Frist equals this derivation (only for now).
    pub cache_matches: Option<bool>,
    /// What happened, in record order, corrections beside what they correct.
    pub history: Vec<HistoryEntry>,
}

/// A Bauart, briefly.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct BauartRef {
    /// Its id.
    pub id: Uuid,
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
}

/// An installation on the Stichtag.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Installed {
    /// The place's key.
    pub place: String,
    /// `melo` or `site`.
    pub kind: String,
    /// The role.
    pub role: String,
    /// Installed since.
    pub since: String,
}

/// The Eichfrist, and the steps that give it.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct FristAnswer {
    /// The state on the Stichtag.
    pub status: DeviceStatus,
    /// The day it is due.
    pub due: Option<String>,
    /// The last day of the Eichfrist.
    pub last_day: Option<String>,
    /// The last usable day, when an application keeps it in use.
    pub usable_through: Option<String>,
    /// The early end.
    pub ended_early_on: Option<String>,
    /// The period („8 Jahre").
    pub period: Option<String>,
    /// The Anlage 7 row.
    pub row: Option<String>,
    /// The result in one German sentence.
    pub summary: Option<String>,
    /// Why there is none, in German.
    pub reason: Option<String>,
    /// The steps, in order.
    pub steps: Vec<StepAnswer>,
    /// SHA-256 of the inputs and the rule version.
    pub digest: String,
}

/// One step of the Herleitung.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct StepAnswer {
    /// What the step did.
    pub text: String,
    /// Its result („8 Jahre", „31.12.2027").
    pub result: String,
    /// The paragraph.
    pub rule: String,
    /// Its wording.
    pub quote: String,
    /// The step rests on an inference, not on the wording alone.
    pub inference: bool,
}

/// One fact in a device's history.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct HistoryEntry {
    /// The fact.
    pub fact: Uuid,
    /// Its kind.
    pub kind: String,
    /// The day it took effect.
    pub effective: String,
    /// When it was recorded.
    pub recorded_at: String,
    /// Who or what said so.
    pub source: String,
    /// Its content as recorded (`nameplate.fact/1` without the envelope).
    #[schema(value_type = Object)]
    #[schemars(with = "serde_json::Map<String, serde_json::Value>")]
    pub content: serde_json::Value,
    /// The last correction of it, if any.
    pub correction: Option<CorrectionEntry>,
}

/// A correction.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct CorrectionEntry {
    /// The correcting fact.
    pub fact: Uuid,
    /// When it was recorded.
    pub recorded_at: String,
    /// Who or what said so.
    pub source: String,
    /// The content that replaces the original; absent when retracted.
    #[schema(value_type = Option<Object>)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub replacement: Option<serde_json::Value>,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
struct KeyParam {
    /// Any identity of the device: its id, device number, `FLAG:serial`, DIN 43863-5
    /// number, or `owner/kind/id`.
    #[allow(dead_code)]
    #[param(example = "Z-1")]
    key: String,
}

/// One device on the Stichtag as known at the Kenntnisstand: identity, Bauart, where it
/// is installed, its Eichfrist with the Herleitung, and its history.
#[utoipa::path(get, path = "/api/v1/devices/{key}", operation_id = "getDevice", params(KeyParam, Dates), tag = "register",
    responses(
        (status = 200, description = "The device", body = DeviceAnswer),
        (status = 400, description = "A date is malformed (`date-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No device has this key (`device-unknown`), or none was recorded yet at the Kenntnisstand (`device-unknown-then`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn device(State(api): State<Shared>, Path(key): Path<String>, Query(d): Query<Dates>) -> Response {
    reply(read_device(&api, &key, &d).await)
}

/// One device by any of its keys.
pub async fn read_device(api: &Api, key: &str, d: &Dates) -> Answer<DeviceAnswer> {
    let ctx = Ctx::new(api, d)?;
    let id = match key.parse::<Uuid>() {
        Ok(id) => Some(id),
        Err(_) => api.store.find(key).await.map_err(|e| failed(&e))?,
    };
    let view = match id {
        Some(id) => api.store.device(id, ctx.known_at).await.map_err(|e| failed(&e))?,
        None => None,
    };
    match view {
        Some(v) => Ok(device_answer(&ctx, &v)),
        None if ctx.known_at.is_some() => Err(problem(
            StatusCode::NOT_FOUND,
            "device-unknown-then",
            "Zu diesem Kenntnisstand war das Gerät noch nicht erfasst.",
        )),
        None => Err(problem(
            StatusCode::NOT_FOUND,
            "device-unknown",
            "Zu diesem Schlüssel ist kein Gerät erfasst.",
        )),
    }
}

fn content_json(c: &Content) -> serde_json::Value {
    serde_json::to_value(c).unwrap_or_default()
}

fn device_answer(ctx: &Ctx, v: &DeviceView) -> DeviceAnswer {
    let d = &v.device;
    let i = &d.identity;
    let e = v.frist.eichfrist.as_ref();
    let mut latest: std::collections::HashMap<Uuid, &nameplate_core::register::Fact> =
        std::collections::HashMap::new();
    for f in &v.facts {
        if let Content::Corrected { corrects, .. } = &f.content {
            latest.insert(*corrects, f);
        }
    }
    let history = v
        .facts
        .iter()
        .filter(|f| !matches!(f.content, Content::Corrected { .. }))
        .map(|f| HistoryEntry {
            fact: f.id,
            kind: f.content.kind().to_owned(),
            effective: f.effective.to_string(),
            recorded_at: f.recorded_at.to_string(),
            source: f.source.clone(),
            content: content_json(&f.content),
            correction: latest.get(&f.id).map(|c| CorrectionEntry {
                fact: c.id,
                recorded_at: c.recorded_at.to_string(),
                source: c.source.clone(),
                replacement: match &c.content {
                    Content::Corrected { replacement: Some(r), .. } => Some(content_json(r)),
                    _ => None,
                },
            }),
        })
        .collect();
    DeviceAnswer {
        as_of: ctx.as_of(),
        id: d.id,
        number: i.number.clone(),
        serial: i.serial.clone(),
        din: i.din.clone(),
        marking: i.marking.clone(),
        external_ids: i.external_ids.iter().map(|x| format!("{}/{}/{}", x.owner, x.kind, x.id)).collect(),
        bauart: BauartRef {
            id: v.bauart.id,
            flag: v.bauart.flag.to_string(),
            designation: v.bauart.designation.clone(),
        },
        lifecycle: d.lifecycle(ctx.on).map(|l| l.as_str().to_owned()),
        installed: d.installation_on(ctx.on).map(|x| Installed {
            place: x.place.to_string(),
            kind: match x.place {
                PlaceKey::Melo(_) => "melo".into(),
                PlaceKey::Site(_) => "site".into(),
            },
            role: x.role.as_str().to_owned(),
            since: x.from.to_string(),
        }),
        received: i.received.to_string(),
        retired: iso(d.retired),
        disposed: iso(d.disposed),
        frist: FristAnswer {
            status: v.frist.status(ctx.on).into(),
            due: iso(v.frist.due()),
            last_day: iso(e.and_then(|e| e.last_day)),
            usable_through: iso(e.and_then(|e| e.usable_through)),
            ended_early_on: iso(e.and_then(|e| e.ended_early_on)),
            period: e.map(|e| e.period.clone()),
            row: e.and_then(|e| e.row).map(str::to_owned),
            summary: v.frist.derivation.as_ref().map(|d| d.summary.clone()),
            reason: v.frist.reason.clone(),
            steps: v
                .frist
                .derivation
                .as_ref()
                .map(|d| {
                    d.steps
                        .iter()
                        .map(|s| StepAnswer {
                            text: s.text.clone(),
                            result: s.result.clone(),
                            rule: s.citation.reference.to_owned(),
                            quote: s.citation.wording.to_owned(),
                            inference: s.inference,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            digest: v.frist.digest.clone(),
        },
        cache_matches: v.cached.as_ref().map(|c| c.digest == v.frist.digest),
        history,
    }
}

// ── Place ────────────────────────────────────────────────────────────────────

/// A place on a Stichtag as known at a Kenntnisstand.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlaceAnswer {
    /// As of.
    pub as_of: AsOf,
    /// The key.
    pub place: String,
    /// `melo` or `site`.
    pub kind: String,
    /// What is installed on the Stichtag.
    pub now: Vec<Slot>,
    /// Everything that was installed here, newest first.
    pub history: Vec<Slot>,
}

/// A device in a role over a span of days.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Slot {
    /// The role.
    pub role: String,
    /// The device.
    pub device: Uuid,
    /// Its device number.
    pub number: String,
    /// The first day installed.
    pub from: String,
    /// The first day no longer installed; absent while installed.
    pub until: Option<String>,
}

/// One place — a Messlokation or a site — on the Stichtag as known at the
/// Kenntnisstand: what is installed there and everything that ever was.
///
/// A well-formed key with nothing ever installed answers with empty lists, not 404.
#[utoipa::path(get, path = "/api/v1/places/{key}", operation_id = "getPlace",
    params(("key" = String, Path, description = "A MeLo-ID (33 characters) or a site key", example = "DE0001234567890123456789012345678"), Dates), tag = "register",
    responses(
        (status = 200, description = "The place", body = PlaceAnswer),
        (status = 400, description = "The key or a date is malformed (`place-malformed`, `date-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn place(State(api): State<Shared>, Path(key): Path<String>, Query(d): Query<Dates>) -> Response {
    reply(read_place(&api, &key, &d).await)
}

/// One place by its key.
pub async fn read_place(api: &Api, key: &str, d: &Dates) -> Answer<PlaceAnswer> {
    let ctx = Ctx::new(api, d)?;
    let Ok(place) = PlaceKey::parse(key, "place") else {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "place-malformed",
            "Das ist weder eine MeLo-ID noch ein Standort.",
        ));
    };
    let history = api.store.place_history(&place, ctx.known_at).await.map_err(|e| failed(&e))?;
    let slot = |(role, device, number, from, until): &(
        nameplate_core::register::ids::Role,
        Uuid,
        String,
        Date,
        Option<Date>,
    )| Slot {
        role: role.as_str().to_owned(),
        device: *device,
        number: number.clone(),
        from: from.to_string(),
        until: iso(*until),
    };
    let now = history
        .iter()
        .filter(|(_, _, _, f, u)| *f <= ctx.on && u.is_none_or(|u| ctx.on < u))
        .map(slot)
        .collect();
    Ok(PlaceAnswer {
        as_of: ctx.as_of(),
        kind: match place {
            PlaceKey::Melo(_) => "melo".into(),
            PlaceKey::Site(_) => "site".into(),
        },
        place: place.to_string(),
        now,
        history: history.iter().map(slot).collect(),
    })
}

// ── Search ───────────────────────────────────────────────────────────────────

/// What a key names.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct SearchAnswer {
    /// A device with this identity.
    pub device: Option<Uuid>,
    /// A place with this key that has had something installed.
    pub place: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct SearchParams {
    /// Any identity of a device (id, device number, `FLAG:serial`, DIN 43863-5 number,
    /// `owner/kind/id`), or a place's key.
    #[param(example = "Z-1")]
    q: String,
}

/// What a key names: a device, a place, or nothing.
///
/// Exact, not fuzzy: the key is looked up as each kind of identity. A device wins over
/// a place; a place counts only when something was ever installed there.
#[utoipa::path(get, path = "/api/v1/search", operation_id = "search", params(SearchParams), tag = "register",
    responses(
        (status = 200, description = "What the key names; both absent when nothing", body = SearchAnswer),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn search(State(api): State<Shared>, Query(p): Query<SearchParams>) -> Response {
    reply(read_search(&api, &p.q).await)
}

/// What `q` names.
pub async fn read_search(api: &Api, q: &str) -> Answer<SearchAnswer> {
    let q = q.trim();
    if q.is_empty() || q.len() > 128 {
        return Ok(SearchAnswer { device: None, place: None });
    }
    let device = api.store.find(q).await.map_err(|e| failed(&e))?;
    let mut place = None;
    if device.is_none()
        && let Ok(key) = PlaceKey::parse(q, "q")
        && !api.store.place_history(&key, None).await.map_err(|e| failed(&e))?.is_empty()
    {
        place = Some(key.to_string());
    }
    Ok(SearchAnswer { device, place })
}

// ── Facts ────────────────────────────────────────────────────────────────────

/// `nameplate.fact/1`: one fact, or an array of at most 10,000 (16 MiB at most).
pub struct FactBatch;

impl utoipa::PartialSchema for FactBatch {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        use utoipa::openapi::schema::{ArrayBuilder, ObjectBuilder, OneOfBuilder, Type};
        let fact = || {
            ObjectBuilder::new()
                .schema_type(Type::Object)
                .description(Some(
                    "One fact: `id` (a UUIDv7 the caller makes), `recorded_at` (RFC 3339), `effective` \
                     (YYYY-MM-DD), `source`, `kind`, and the fields of its kind.",
                ))
                .required("id")
                .required("recorded_at")
                .required("effective")
                .required("source")
                .required("kind")
        };
        OneOfBuilder::new()
            .item(fact())
            .item(ArrayBuilder::new().items(fact()).max_items(Some(MAX_FACTS)))
            .description(Some("`nameplate.fact/1`: one fact, or an array of at most 10,000."))
            .into()
    }
}

impl ToSchema for FactBatch {}

/// What a write did.
#[derive(Debug, Serialize, ToSchema)]
pub struct Recorded {
    /// Facts recorded now.
    #[schema(example = 2)]
    pub recorded: usize,
    /// Facts that were already recorded with the same content: left as they were.
    #[schema(example = 0)]
    pub already_recorded: usize,
}

/// A refused fact: a problem that names which fact of the batch, and which field.
#[derive(Debug, Serialize, ToSchema)]
pub struct FactProblem {
    /// The HTTP status (422).
    #[schema(example = 422)]
    pub status: u16,
    /// The stable reason code.
    #[schema(example = "device-known")]
    pub code: String,
    /// What is wrong, in German.
    #[schema(example = "Ein Gerät dieses Herstellers mit dieser Seriennummer ist schon erfasst.")]
    pub detail: String,
    /// The index of the refused fact in the batch (0 for a single fact).
    #[schema(example = 1)]
    pub index: usize,
    /// The field, dotted; empty when the fact as a whole.
    #[schema(example = "serial")]
    pub field: String,
}

impl IntoResponse for FactProblem {
    fn into_response(self) -> Response {
        let mut r = (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(self)).into_response();
        r.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static(nameplate_service::problem::MEDIA_TYPE),
        );
        r
    }
}

fn refused(index: usize, r: &nameplate_core::Refusal) -> Response {
    FactProblem {
        status: 422,
        code: r.code.to_owned(),
        detail: r.message.clone(),
        index,
        field: r.field.clone(),
    }
    .into_response()
}

/// The `Host` names this machine (or is absent): a page that rebinds its own name to
/// 127.0.0.1 cannot write.
fn loopback_host(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST) else { return true };
    let Ok(host) = host.to_str() else { return false };
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(n, _)| n),
    };
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn json_body(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
}

fn too_large() -> Response {
    Problem::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        "request-too-large",
        format!("Höchstens {} MiB und {MAX_FACTS} Fakten je Aufruf.", MAX_BATCH >> 20),
    )
    .into_response()
}

/// Record facts, all or none.
///
/// The body is `nameplate.fact/1`: one fact or an array of at most 10,000 (16 MiB).
/// Either every fact is recorded or none is; a refusal names the index of the first
/// refused fact and its field.
///
/// **Safe to retry.** A fact whose `id` is already recorded with the same content is
/// left as it is and counted in `already_recorded`, so a batch sent again after a lost
/// answer changes nothing (200 when nothing was new). The same `id` with other content
/// is refused (`fact-known`).
///
/// Loopback only, without sign-in: the request's `Host` must name this machine, and the
/// `application/json` content type keeps a browser on another origin from posting
/// without a preflight the server never grants.
#[utoipa::path(post, path = "/api/v1/facts", operation_id = "recordFacts", tag = "facts",
    request_body(content = FactBatch, content_type = "application/json",
        examples(
            ("fact" = (summary = "One fact: a Bauart", value = json!({
                "id": "0190a0f0-0000-7000-8000-000000000001", "recorded_at": "2026-11-02T08:00:00Z",
                "effective": "2026-11-02", "source": "erp", "kind": "bauart-recorded",
                "bauart": "0190a0f0-0000-7000-8000-00000000000b", "flag": "EMH", "designation": "eHZ", "row": "6.3"
            }))),
            ("batch" = (summary = "A Bauart and a device of it, all or none", value = json!([
                {"id": "0190a0f0-0000-7000-8000-000000000001", "recorded_at": "2026-11-02T08:00:00Z",
                 "effective": "2026-11-02", "source": "erp", "kind": "bauart-recorded",
                 "bauart": "0190a0f0-0000-7000-8000-00000000000b", "flag": "EMH", "designation": "eHZ", "row": "6.3"},
                {"id": "0190a0f0-0000-7000-8000-000000000002", "recorded_at": "2026-11-02T08:01:00Z",
                 "effective": "2026-11-02", "source": "erp", "kind": "device-received",
                 "device": "0190a0f0-0000-7000-8000-0000000000a1", "bauart": "0190a0f0-0000-7000-8000-00000000000b",
                 "serial": "12345678", "number": "Z-1", "marking": "M26"}
            ])))
        )),
    responses(
        (status = 201, description = "Recorded; facts already recorded with the same content are counted, not recorded again", body = Recorded),
        (status = 200, description = "Nothing was new: every fact was already recorded with the same content", body = Recorded),
        (status = 400, description = "The body is not UTF-8 JSON (`body-malformed`)", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "More than 16 MiB or 10,000 facts (`request-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `application/json` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "A fact is malformed or the register refuses it; nothing was recorded", body = FactProblem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`); nothing was recorded, send again", body = Problem, content_type = "application/problem+json")))]
async fn record_facts(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    if !loopback_host(&headers) {
        return problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich Fakten nur über diese Maschine an.",
        )
        .into_response();
    }
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick die Fakten als application/json.",
        )
        .into_response();
    }
    let length = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if length.is_some_and(|n| n > MAX_BATCH) {
        return too_large();
    }
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BATCH).await else {
        return too_large();
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return problem(StatusCode::BAD_REQUEST, "body-malformed", "Der Text ist kein UTF-8.")
            .into_response();
    };
    if serde_json::from_str::<serde::de::IgnoredAny>(text).is_err() {
        return problem(StatusCode::BAD_REQUEST, "body-malformed", "Der Text ist kein JSON.").into_response();
    }
    let facts = match parse_batch(text) {
        Ok(f) => f,
        Err((_, r)) if r.code == "request-too-large" => return too_large(),
        Err((i, r)) => return refused(i, &r),
    };
    match api.store.record(&facts).await {
        Ok(new) => {
            let status = if new > 0 { StatusCode::CREATED } else { StatusCode::OK };
            (status, axum::Json(Recorded { recorded: new, already_recorded: facts.len() - new }))
                .into_response()
        }
        Err((i, crate::store::Error::Refused(r))) => refused(i, &r),
        Err((_, crate::store::Error::Db(e))) => Problem::unavailable(&e).into_response(),
    }
}

/// The API's document.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "nameplate register API",
        description = "The asset register for meters: devices, places and their Eichfrist, derived from \
            recorded facts. Every read is for a Stichtag (`on`, default today in Berlin) and, if given, a \
            Kenntnisstand (`known_at`, what the register knew then). Days are `YYYY-MM-DD`, instants RFC 3339. \
            A refusal is RFC 9457 `application/problem+json` with a stable `code` and a German `detail`.\n\n\
            Without sign-in the server listens on loopback only. The same reads are MCP tools at `/mcp`.",
        license(name = "MIT OR Apache-2.0", identifier = "MIT OR Apache-2.0")
    ),
    servers((url = "http://127.0.0.1:8080", description = "The default loopback address")),
    paths(horizon, due, device, place, search, record_facts, crate::feed::events),
    components(schemas(Problem)),
    tags(
        (name = "register", description = "The register on a Stichtag as known at a Kenntnisstand: read-only"),
        (name = "facts", description = "Recording facts, all or none, safe to retry"),
        (name = "events", description = "What the register emits, as CloudEvents 1.0: `de.nameplate.fact.recorded` for every \
            recorded fact, `de.nameplate.frist.changed` when a device's due day, last day or status moved. Read here as a \
            feed, or pushed as Standard Webhooks when `NAMEPLATE_WEBHOOK_URL` is set.")
    ),
    modifiers(&NoContact)
)]
pub struct Doc;

/// The document names no person: utoipa would take the crate's authors as its contact.
struct NoContact;

impl utoipa::Modify for NoContact {
    fn modify(&self, doc: &mut utoipa::openapi::OpenApi) {
        doc.info.contact = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kenntnisstand_reads_three_ways() {
        let t = known_at("2024-03-01T12:00").unwrap();
        assert_eq!(t.to_string(), "2024-03-01T11:00:00Z");
        assert_eq!(known_at("2024-03-01T11:00:00Z"), Some(t));
        assert_eq!(known_at("2024-03-01").unwrap().to_string(), "2024-03-01T22:59:59Z");
        assert_eq!(known_at("<script>"), None);
    }
}
