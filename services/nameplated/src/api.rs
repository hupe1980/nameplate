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

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nameplate_core::derivation::de;
use nameplate_core::finding::{Check, SubjectKind};
use nameplate_core::import::ErpFrist;
use nameplate_core::query::{Entry, QueryError};
use nameplate_core::register::frist::Status;
use nameplate_core::register::ids::PlaceKey;
use nameplate_core::register::{Content, MAX_BATCH, MAX_FACTS, parse_batch};
use nameplate_service::Problem;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use crate::find::{After, Found};
use crate::import::{self, Profiles, Report};
use crate::store::{DeviceView, Store};

pub mod gateways;
pub mod lots;
pub mod plans;
pub mod proposals;
pub mod work;

/// How many years the horizon looks ahead of the Stichtag's year.
pub const YEARS_AHEAD: i16 = 8;

/// Devices per list page, at most.
pub const PAGE_MAX: u32 = 500;

/// What the server needs.
#[derive(Debug, Clone)]
pub struct Api {
    /// The register.
    pub store: Store,
    /// A fixed today, for demos and screenshots; else the day in Berlin.
    pub today: Option<Date>,
    /// The import profiles: the built-ins and those loaded at start.
    pub profiles: Arc<Profiles>,
    /// The model that makes proposals; none means nameplate proposes nothing.
    pub model: Option<Arc<crate::model::Model>>,
    /// Where requests are sent, as an origin; none means Schattenbetrieb.
    pub sending: Option<String>,
}

impl Api {
    /// The API over `store`, with the built-in profiles and today in Berlin.
    pub fn new(store: Store) -> Self {
        Self { store, today: None, profiles: Arc::new(Profiles::default()), model: None, sending: None }
    }
}

impl Api {
    /// Today in Berlin, or the server's fixed day.
    pub fn today(&self) -> Date {
        self.today.unwrap_or_else(|| Timestamp::now().to_zoned_datetime(berlin()).date())
    }
}

type Shared = Arc<Api>;

/// An answer, or the problem that stands in for it.
pub type Answer<T> = Result<T, Problem>;

/// The API under `/api/v1`; any other `/api/…` path is a problem, not the desk.
pub fn router(api: Api) -> Router {
    Router::new()
        .route("/api/v1/horizon", get(horizon))
        .route("/api/v1/devices", get(devices))
        .route("/api/v1/findings", get(findings))
        .route("/api/v1/devices/{key}", get(device))
        .route("/api/v1/places/{key}", get(place))
        .route("/api/v1/search", get(search))
        .route("/api/v1/facts", post(record_facts))
        .route("/api/v1/profiles", get(profiles))
        .route("/api/v1/imports/preview", post(preview_import))
        .route("/api/v1/imports", post(commit_import))
        .route("/api/v1/plans", get(plans::list).post(plans::create))
        .route("/api/v1/plans/preview", post(plans::preview))
        .route("/api/v1/plans/{id}", get(plans::get_one).put(plans::change).delete(plans::delete))
        .route("/api/v1/plans/{id}/commit", post(plans::commit))
        .route("/api/v1/plans/{id}/withdraw", post(plans::withdraw))
        .route("/api/v1/plans/{id}/work", get(work::plan_work))
        .route("/api/v1/work/{reference}", get(work::get_request))
        .route("/api/v1/work/{reference}/lines/{line}/settle", post(work::settle))
        .route("/api/v1/work/{reference}/lines/{line}/retry", post(work::retry))
        .route("/api/v1/gateways", get(gateways::list))
        .route("/api/v1/lots", get(lots::list))
        .route("/api/v1/lots/{id}", get(lots::get_one))
        .route("/api/v1/lots/{id}/losakte.csv", get(lots::losakte))
        .route("/api/v1/lots/{id}/bescheid", post(lots::bescheid))
        .route("/api/v1/proposals", get(proposals::capabilities))
        .route("/api/v1/proposals/query", post(proposals::query))
        .route("/api/v1/proposals/profile", post(proposals::profile))
        .route("/api/v1/proposals/bauart", post(proposals::bauart))
        .route("/api/v1/proposals/bauart/confirm", post(proposals::confirm_bauart))
        .route("/api/v1/proposals/plate", post(proposals::plate))
        .route("/api/v1/proposals/plate/confirm", post(proposals::confirm_plate))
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

pub(crate) fn failed(e: &crate::store::Error) -> Problem {
    match e {
        crate::store::Error::Refused(r) => Problem::refused(r.code, r.message.clone()),
        crate::store::Error::Db(e) if too_slow(e) => {
            tracing::warn!("query-too-slow");
            Problem::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "query-too-slow",
                "Die Abfrage brauchte länger als zehn Sekunden und wurde abgebrochen. Grenze sie ein, \
                 etwa mit frist:, sparte: oder hersteller:.",
            )
        }
        crate::store::Error::Db(e) => Problem::unavailable(e),
    }
}

/// The statement ran into its timeout (SQLSTATE 57014, query_canceled): asking again would
/// only wait again.
fn too_slow(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(sqlx::error::DatabaseError::code).is_some_and(|c| c == "57014")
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
        let today = api.today();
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
    /// Of those, the devices with an open visit in a committed plan, aligned with `years`.
    pub planned: Vec<u64>,
    /// Of the overdue, the devices with an open visit in a committed plan.
    pub overdue_planned: u64,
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
    let (h, bauarten, (overdue_planned, planned)) = tokio::try_join!(
        api.store.horizon(ctx.on, last),
        api.store.bauarten(),
        api.store.planned_by_year(ctx.on, last)
    )
    .map_err(|e| failed(&e))?;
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
        planned: years.iter().map(|y| planned.get(y).copied().unwrap_or(0)).collect(),
        overdue_planned,
        devices: h.devices.values().sum(),
        overdue: h.total(None),
        without: h.without.values().sum(),
        peak: peak.map(|(y, n)| Peak { year: *y, devices: *n }),
        due,
    };
    Ok(HorizonAnswer { as_of: ctx.as_of(), years, rows, totals })
}

// ── Devices ──────────────────────────────────────────────────────────────────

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

/// Which devices: a query, a Stichtag, a page.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// The query (`sparte:gas frist:2027 ist:eingebaut`); empty: every device on the books.
    #[param(example = "frist:2027 ist:eingebaut")]
    pub q: Option<String>,
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-11-02")]
    pub on: Option<String>,
    /// The `next_cursor` of the previous page of the same query; absent for the first.
    pub cursor: Option<String>,
    /// At most this many devices (1–500, default 50).
    #[param(example = 50, minimum = 1, maximum = 500)]
    pub limit: Option<u32>,
}

/// One term of a query, as read.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct TermInfo {
    /// The key (`nummer` for a bare word).
    #[schema(example = "frist")]
    pub key: String,
    /// Its values, canonical; any may hold.
    pub values: Vec<String>,
    /// From a leading `-`: none may hold.
    pub negated: bool,
    /// The term as the canonical query writes it.
    #[schema(example = "frist:2027")]
    pub text: String,
    /// The term in German.
    #[schema(example = "Frist 2027")]
    pub label: String,
}

/// A page of devices matching a query.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DeviceList {
    /// As of.
    pub as_of: AsOf,
    /// The query, canonical: put it in a link.
    #[schema(example = "frist:2027 ist:eingebaut")]
    pub query: String,
    /// Its terms, in order.
    pub terms: Vec<TermInfo>,
    /// How many devices match; on the first page only.
    pub total: Option<u64>,
    /// The devices, by due day (none last), then id.
    pub items: Vec<ListItem>,
    /// Pass as `cursor` with the same query for the next page; absent on the last.
    pub next_cursor: Option<String>,
}

/// One device of a list.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ListItem {
    /// The device.
    pub device: Uuid,
    /// Its device number.
    pub number: String,
    /// The manufacturer.
    pub flag: String,
    /// Its Bauart.
    pub bauart: String,
    /// The Anlage 7 row.
    pub row: Option<String>,
    /// The day it is due.
    pub due: Option<String>,
    /// Its state on the Stichtag.
    pub status: DeviceStatus,
    /// Where it is installed on the Stichtag.
    pub place: Option<String>,
    /// In which role.
    pub role: Option<String>,
    /// The codes of its Befunde, gravest first.
    pub findings: Vec<String>,
    /// Its next visit in a committed plan, else its earliest done one.
    pub planned: Option<PlannedVisit>,
}

/// A device's visit in a committed plan.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlannedVisit {
    /// The plan's number.
    #[schema(example = "P-3")]
    pub plan: String,
    /// The visit's month (`YYYY-MM`); absent when it fit no month.
    #[schema(example = "2027-03")]
    pub month: Option<String>,
    /// A removal, Eichung, retirement or disposal was recorded since the commit.
    pub done: bool,
}

impl From<&nameplate_core::query::Planned> for PlannedVisit {
    fn from(p: &nameplate_core::query::Planned) -> Self {
        Self { plan: format!("P-{}", p.plan), month: p.month.map(|m| m.to_string()), done: p.done }
    }
}

/// The visit a list shows: the next open one, else the earliest done one.
fn shown_visit(e: &Entry) -> Option<PlannedVisit> {
    e.next_visit()
        .or_else(|| e.plans.iter().min_by_key(|p| (p.month.is_none(), p.month, p.plan)))
        .map(PlannedVisit::from)
}

fn query_refused(e: &QueryError) -> Problem {
    problem(StatusCode::BAD_REQUEST, QueryError::CODE, &e.message)
        .at(u32::try_from(e.position).unwrap_or(u32::MAX), e.hint.clone())
}

fn query_digest(q: &str) -> String {
    use sha2::Digest as _;
    use std::fmt::Write as _;
    sha2::Sha256::digest(q.as_bytes()).iter().take(4).fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn cursor_invalid() -> Problem {
    problem(
        StatusCode::BAD_REQUEST,
        "cursor-invalid",
        "Diese Seite gehört zu einer anderen Abfrage; fang oben an.",
    )
}

/// Where a cursor continues: `<due|none>_<device>.<query digest>`.
fn read_cursor(c: &str, query: &str) -> Answer<After> {
    let (pos, digest) = c.rsplit_once('.').ok_or_else(cursor_invalid)?;
    if digest != query_digest(query) {
        return Err(cursor_invalid());
    }
    let (due, id) = pos.split_once('_').ok_or_else(cursor_invalid)?;
    let due = match due {
        "none" => None,
        d => Some(d.parse::<Date>().map_err(|_| cursor_invalid())?),
    };
    Ok((due, id.parse::<Uuid>().map_err(|_| cursor_invalid())?))
}

fn write_cursor(e: &Entry, query: &str) -> String {
    let due = e.due.map_or_else(|| "none".to_owned(), |d| d.to_string());
    format!("{due}_{}.{}", e.id, query_digest(query))
}

fn item(f: Found, on: Date) -> ListItem {
    let e = f.entry;
    ListItem {
        device: e.id,
        number: e.number.clone(),
        flag: e.flag.clone(),
        bauart: e.designation.clone(),
        row: e.row.clone(),
        due: iso(e.due),
        status: e.status(on).into(),
        findings: Check::of(&e, on).iter().map(|c| c.code().to_owned()).collect(),
        role: f.role.map(|r| r.as_str().to_owned()),
        planned: shown_visit(&e),
        place: e.place,
    }
}

/// The devices matching a query, by due day, a page at a time.
///
/// One grammar for the desk's address, this API, `nameplated find` and MCP: terms are
/// and, comma-separated values or, a leading `-` negates, a bare word is a device number
/// or serial, `*` stands for any run of characters. Keys: `frist`, `status`, `ist`,
/// `sparte`, `zeile`, `hersteller`, `bauart`, `platz`, `befund`. The total comes with the
/// first page; page with `cursor` = the previous page's `next_cursor` and the same query.
#[utoipa::path(get, path = "/api/v1/devices", operation_id = "listDevices", params(ListParams), tag = "register",
    responses(
        (status = 200, description = "A page of the devices matching the query", body = DeviceList),
        (status = 400, description = "The query, a date or the cursor is malformed (`query-invalid` with `position` and `hint`, `date-invalid`, `cursor-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer in time (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn devices(State(api): State<Shared>, Query(p): Query<ListParams>) -> Response {
    reply(read_devices(&api, &p).await)
}

/// A page of the devices matching a query.
pub async fn read_devices(api: &Api, p: &ListParams) -> Answer<DeviceList> {
    let ctx = Ctx::new(api, &Dates { on: p.on.clone(), known_at: None })?;
    let q = nameplate_core::query::Query::parse(p.q.as_deref().unwrap_or_default())
        .map_err(|e| query_refused(&e))?;
    let text = q.text();
    let after = match p.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => Some(read_cursor(c, &text)?),
    };
    let limit = p.limit.unwrap_or(50).clamp(1, PAGE_MAX);
    let rows = api.store.matching(&q, ctx.on, after, limit).await.map_err(|e| failed(&e))?;
    let total = match after {
        None if rows.len() < limit as usize => Some(rows.len() as u64),
        None => Some(api.store.count(&q, ctx.on).await.map_err(|e| failed(&e))?),
        Some(_) => None,
    };
    let next_cursor =
        (rows.len() == limit as usize).then(|| rows.last()).flatten().map(|l| write_cursor(&l.entry, &text));
    let terms = q
        .terms
        .iter()
        .map(|t| TermInfo {
            key: t.key.as_str().to_owned(),
            values: t.values.iter().map(nameplate_core::query::Value::text).collect(),
            negated: t.negated,
            text: t.text(),
            label: t.label(),
        })
        .collect();
    let items = rows.into_iter().map(|f| item(f, ctx.on)).collect();
    Ok(DeviceList { as_of: ctx.as_of(), query: text, terms, total, items, next_cursor })
}

// ── Befunde ──────────────────────────────────────────────────────────────────

/// A paragraph, quoted.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct RuleRef {
    /// The short citation.
    #[schema(example = "MessEG § 37 Abs. 1 Satz 1 Nr. 1")]
    pub reference: String,
    /// The sentence, verbatim.
    pub wording: String,
}

/// One subject of a check: a device, for `no-basis` a Bauart, for `gateway-unknown` a gateway.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct FindingSubject {
    /// The device, for a check about devices.
    pub device: Option<Uuid>,
    /// The Bauart, for `no-basis`.
    pub bauart: Option<Uuid>,
    /// The gateway's identification as imsys reports it, for `gateway-unknown`.
    #[schema(example = "ETST0000000001")]
    pub gateway: Option<String>,
    /// What it is, in German: the device number and Bauart, or the Bauart.
    pub label: String,
    /// The first day the check held for it.
    pub since: Option<String>,
    /// What the check saw, in German: the due day, the ERP's claim, the devices.
    pub detail: String,
}

/// One check with its Befunde on the Stichtag.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct FindingCheck {
    /// The stable code.
    #[schema(example = "expired-installed")]
    pub code: String,
    /// The word after `befund:` in a query.
    #[schema(example = "überfällig")]
    pub word: String,
    /// 1 for the gravest.
    pub rank: u8,
    /// `illegal` (a use against MessEG § 37), `operation` (a gateway does not work), `data`
    /// (a fact is missing) or `deadline`.
    #[schema(example = "illegal")]
    pub severity: String,
    /// What it finds, in German.
    pub title: String,
    /// The rule that makes it a Befund.
    pub rule: RuleRef,
    /// The first thing to do, in German.
    pub action: String,
    /// The query that lists its devices.
    #[schema(example = "befund:überfällig")]
    pub query: String,
    /// `device`, `bauart` or `gateway`.
    pub subject: String,
    /// How many subjects.
    pub subjects: u64,
    /// How many devices.
    pub devices: u64,
    /// The first day it held for any of them.
    pub since: Option<String>,
    /// The oldest subjects, at most three.
    pub oldest: Vec<FindingSubject>,
}

/// The Befunde on a Stichtag: every check, gravest first, also those that find nothing.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Findings {
    /// As of.
    pub as_of: AsOf,
    /// Subjects over all checks.
    pub total: u64,
    /// Every check, by rank.
    pub checks: Vec<FindingCheck>,
}

/// The Befunde on a Stichtag.
///
/// Derived from the register when asked, never stored: a Befund disappears with its cause,
/// and no one can close or edit one. Every check is listed, gravest first, with its rule,
/// first action, counts, the day the oldest began and up to three of the oldest subjects;
/// `query` lists its devices with `GET /api/v1/devices`.
#[utoipa::path(get, path = "/api/v1/findings", operation_id = "listFindings", params(OnParam), tag = "register",
    responses(
        (status = 200, description = "Every check with its Befunde", body = Findings),
        (status = 400, description = "The Stichtag is malformed (`date-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer in time (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn findings(State(api): State<Shared>, Query(p): Query<OnParam>) -> Response {
    reply(read_findings(&api, &p).await)
}

/// The Stichtag alone.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct OnParam {
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-11-02")]
    pub on: Option<String>,
}

fn detail(c: Check, e: &Entry) -> String {
    let due = || e.due.map_or_else(|| "ohne Frist".to_owned(), |d| format!("fällig {}", de(Some(d))));
    match c {
        Check::ExpiredInstalled | Check::DueSoon => {
            format!("{}, eingebaut in {}", due(), e.place.as_deref().unwrap_or("?"))
        }
        Check::EndedEarlyInstalled => {
            format!(
                "vorzeitig beendet am {}, eingebaut in {}",
                de(e.ended_early_on),
                e.place.as_deref().unwrap_or("?")
            )
        }
        Check::ErpDiffers => {
            let erp = match e.erp {
                Some((ErpFrist::Day(d), _)) => de(Some(d)),
                Some((ErpFrist::Year(y), _)) => y.to_string(),
                None => String::new(),
            };
            format!(
                "ERP: {erp} · Herleitung: {}",
                e.due.map_or_else(|| "keine Frist".to_owned(), |d| de(Some(d)))
            )
        }
        Check::NoStart | Check::NoBasis => format!("erhalten am {}", de(Some(e.received))),
        Check::Auftrag => format!("Rückmeldung seit {}", de(e.work_note)),
        Check::PlanLate => match e.next_visit() {
            Some(v) => format!(
                "{} · P-{} besucht {}",
                due(),
                v.plan,
                v.month.map_or_else(|| "in keinem Monat".to_owned(), |m| format!("im {}", m.label()))
            ),
            None => due(),
        },
        Check::ExpiredInStock => match e.ended_early_on {
            Some(d) => format!("im Lager, vorzeitig beendet am {}", de(Some(d))),
            None => format!("im Lager, abgelaufen am {}", de(e.last)),
        },
        Check::GatewayCertificateEnded => {
            format!("Zertifikat abgelaufen am {}", de(e.gateway.map(|g| g.certificate_expires)))
        }
        Check::GatewayCertificateEnds => {
            format!("Zertifikat endet am {}", de(e.gateway.map(|g| g.certificate_expires)))
        }
        Check::GatewaySilent => format!("letzter Kontakt am {}", de(e.gateway.and_then(|g| g.last_contact))),
        Check::GatewayForeignMeter => format!(
            "Gateway in {} hört einen Zähler, der anderswo eingebaut ist",
            e.place.as_deref().unwrap_or("?")
        ),
        Check::GatewayUnknown => String::new(),
    }
}

/// A foreign meter's Befund names both places: the gateway's and each meter's (FR-020).
async fn foreign_detail(api: &Api, on: Date, gateway: Uuid) -> Result<Option<String>, Problem> {
    let rows = api.store.gateways(on, Some(gateway)).await.map_err(|e| failed(&e))?;
    Ok(rows.first().map(|g| {
        let at = |p: Option<&(String, Option<String>)>| p.map_or("?", |(p, _)| p.as_str()).to_owned();
        let foreign: Vec<String> = g
            .meters
            .iter()
            .filter(|m| m.elsewhere(g.place.as_ref()))
            .map(|m| format!("{}{} (eingebaut in {})", m.heard.flag, m.heard.serial, at(m.place.as_ref())))
            .collect();
        format!("Gateway in {} hört {}", at(g.place.as_ref()), foreign.join(", "))
    }))
}

/// The Befunde on the Stichtag of `p`.
pub async fn read_findings(api: &Api, p: &OnParam) -> Answer<Findings> {
    let ctx = Ctx::new(api, &Dates { on: p.on.clone(), known_at: None })?;
    let tally = api.store.tally(ctx.on).await.map_err(|e| failed(&e))?;
    // The oldest devices of every check in one lookup.
    let ids: Vec<Uuid> =
        tally.iter().filter(|t| t.check != Check::NoBasis).flat_map(|t| t.oldest.clone()).collect();
    let lines: HashMap<Uuid, Found> = api
        .store
        .entries(&ids, ctx.on)
        .await
        .map_err(|e| failed(&e))?
        .into_iter()
        .map(|f| (f.entry.id, f))
        .collect();
    let mut checks = Vec::with_capacity(tally.len());
    for t in tally {
        let c = t.check;
        let oldest = match (t.subjects, c) {
            (0, _) => Vec::new(),
            (_, Check::GatewayUnknown) => t
                .gateways
                .iter()
                .map(|g| FindingSubject {
                    device: None,
                    bauart: None,
                    gateway: Some(g.clone()),
                    label: format!("Gateway {g}"),
                    since: iso(t.since),
                    detail: "von imsys betrieben, im Register nicht vorhanden".to_owned(),
                })
                .collect(),
            (_, Check::NoBasis) => api
                .store
                .bauarten_without_basis(ctx.on, 3)
                .await
                .map_err(|e| failed(&e))?
                .into_iter()
                .map(|b| FindingSubject {
                    device: None,
                    bauart: Some(b.id),
                    gateway: None,
                    label: format!("{} {}", b.flag, b.designation),
                    since: iso(b.since),
                    detail: format!("{} Geräte im Bestand", b.devices),
                })
                .collect(),
            _ => {
                let mut out = Vec::new();
                for f in t.oldest.iter().filter_map(|id| lines.get(id)) {
                    let d = if c == Check::GatewayForeignMeter {
                        foreign_detail(api, ctx.on, f.entry.id).await?
                    } else {
                        None
                    };
                    let d = d.unwrap_or_else(|| detail(c, &f.entry));
                    out.push(FindingSubject {
                        device: Some(f.entry.id),
                        bauart: None,
                        gateway: None,
                        label: format!("{} · {} {}", f.entry.number, f.entry.flag, f.entry.designation),
                        since: iso(c.since(&f.entry, ctx.on)),
                        detail: d,
                    });
                }
                out
            }
        };
        let rule = c.rule();
        checks.push(FindingCheck {
            code: c.code().to_owned(),
            word: c.word().to_owned(),
            rank: c.rank(),
            severity: c.severity().as_str().to_owned(),
            title: c.title().to_owned(),
            rule: RuleRef { reference: rule.reference.to_owned(), wording: rule.wording.to_owned() },
            action: c.action().to_owned(),
            query: format!("befund:{}", c.word()),
            subject: match c.subject() {
                SubjectKind::Device => "device",
                SubjectKind::Bauart => "bauart",
                SubjectKind::Gateway => "gateway",
            }
            .to_owned(),
            subjects: t.subjects,
            devices: t.devices,
            since: iso(t.since),
            oldest,
        });
    }
    Ok(Findings { as_of: ctx.as_of(), total: checks.iter().map(|c| c.subjects).sum(), checks })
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
    /// Its Befunde on the Stichtag, gravest first.
    pub findings: Vec<DeviceFinding>,
    /// Its visits in committed plans, by plan number (only for now).
    pub plans: Vec<DevicePlanVisit>,
    /// The candidate lot it is a member of on the Stichtag (`/api/v1/lots/{id}`).
    #[schema(example = "0190a0f0-0000-7000-8000-00000000000b.2027.0")]
    pub lot: Option<String>,
    /// What happened, in record order, corrections beside what they correct.
    pub history: Vec<HistoryEntry>,
    /// For a gateway imsys operates, its latest state (only for now).
    pub operation: Option<gateways::GatewayRow>,
}

/// A device's visit in a committed plan, with the plan.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DevicePlanVisit {
    /// The plan.
    pub id: Uuid,
    /// Its number.
    #[schema(example = "P-3")]
    pub plan: String,
    /// Its title.
    pub title: String,
    /// The visit: `building:<key>` or the place.
    pub visit: String,
    /// The visit's month (`YYYY-MM`); absent when it fit no month.
    pub month: Option<String>,
    /// A removal, Eichung, retirement or disposal was recorded since the commit.
    pub done: bool,
}

impl From<&crate::plans::DevicePlan> for DevicePlanVisit {
    fn from(p: &crate::plans::DevicePlan) -> Self {
        Self {
            id: p.id,
            plan: format!("P-{}", p.planned.plan),
            title: p.title.clone(),
            visit: p.key.clone(),
            month: p.planned.month.map(|m| m.to_string()),
            done: p.planned.done,
        }
    }
}

/// One Befund of a device.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DeviceFinding {
    /// The check's code.
    #[schema(example = "expired-installed")]
    pub code: String,
    /// The word after `befund:`.
    pub word: String,
    /// `illegal`, `data` or `deadline`.
    pub severity: String,
    /// What it finds, in German.
    pub title: String,
    /// The rule that makes it a Befund.
    pub rule: RuleRef,
    /// The first thing to do, in German.
    pub action: String,
    /// The first day it held.
    pub since: Option<String>,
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
        Some(v) => {
            // The ERP's claim is current; a view of the past is judged without it.
            let (claim, plans, note, gateway) = match ctx.known_at {
                None => (
                    api.store.claim(v.device.id).await.map_err(|e| failed(&e))?,
                    api.store.device_plans(v.device.id).await.map_err(|e| failed(&e))?,
                    api.store.work_note(v.device.id).await.map_err(|e| failed(&e))?,
                    api.store
                        .gateways(ctx.on, Some(v.device.id))
                        .await
                        .map_err(|e| failed(&e))?
                        .into_iter()
                        .next(),
                ),
                Some(_) => (None, Vec::new(), None, None),
            };
            let mut answer =
                device_answer(&ctx, &v, claim, &plans, note, gateway.as_ref().and_then(gateways::ops));
            answer.operation = gateway.map(|g| gateways::row(&g, ctx.on));
            Ok(answer)
        }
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

fn device_findings(entry: &Entry, on: Date) -> Vec<DeviceFinding> {
    Check::of(entry, on)
        .into_iter()
        .map(|c| DeviceFinding {
            code: c.code().to_owned(),
            word: c.word().to_owned(),
            severity: c.severity().as_str().to_owned(),
            title: c.title().to_owned(),
            rule: RuleRef { reference: c.rule().reference.to_owned(), wording: c.rule().wording.to_owned() },
            action: c.action().to_owned(),
            since: iso(c.since(entry, on)),
        })
        .collect()
}

/// A device's facts, each with its newest correction.
fn history(v: &DeviceView) -> Vec<HistoryEntry> {
    let mut latest: std::collections::HashMap<Uuid, &nameplate_core::register::Fact> =
        std::collections::HashMap::new();
    for f in &v.facts {
        if let Content::Corrected { corrects, .. } = &f.content {
            latest.insert(*corrects, f);
        }
    }
    v.facts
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
        .collect()
}

fn device_answer(
    ctx: &Ctx,
    v: &DeviceView,
    claim: Option<(ErpFrist, Date)>,
    plans: &[crate::plans::DevicePlan],
    work_note: Option<Date>,
    gateway: Option<nameplate_core::query::GatewayOps>,
) -> DeviceAnswer {
    let entry = Entry {
        erp: claim,
        plans: plans.iter().map(|p| p.planned).collect(),
        work_note,
        gateway,
        ..Entry::of(&v.device, &v.bauart, Some(&v.frist), ctx.on)
    };
    let findings = device_findings(&entry, ctx.on);
    let d = &v.device;
    let i = &d.identity;
    let e = v.frist.eichfrist.as_ref();
    let history = history(v);
    DeviceAnswer {
        operation: None,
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
        plans: plans.iter().map(DevicePlanVisit::from).collect(),
        lot: entry.lot.filter(|l| entry.installed() && l.year >= ctx.on.year()).map(|l| l.to_string()),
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
            reason: v.frist.gap.map(|g| g.reason().to_owned()),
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
        findings,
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
    /// The house the place is in (its Anschlussobjekt), as last stated; a plan bundles by it.
    pub building: Option<String>,
    /// The other places in that house, by key (at most 100).
    pub neighbours: Vec<String>,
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
    let (building, neighbours) = api.store.house(&place).await.map_err(|e| failed(&e))?;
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
        building,
        neighbours,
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

/// A signed-in caller (the guard set the header, a client cannot), or the `Host` names this
/// machine (or is absent): a page that rebinds its own name to 127.0.0.1 cannot write.
pub(crate) fn loopback_host(headers: &HeaderMap) -> bool {
    if headers.contains_key(nameplate_service::auth::CALLER_HEADER) {
        return true;
    }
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

// ── Imports ────────────────────────────────────────────────────────────────

/// A profile as the desk lists it.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ProfileInfo {
    /// Its name, as `profile=` takes it.
    #[schema(example = "sap-isu")]
    pub name: String,
    /// What it reads.
    #[schema(example = "SAP IS-U: Equipment-Liste (EQUI/EGERH)")]
    pub title: String,
    /// `utf-8` or `windows-1252`.
    #[schema(example = "windows-1252")]
    pub encoding: String,
    /// The delimiter.
    #[schema(example = ";")]
    pub delimiter: String,
    /// The fields it reads, in the column list's order.
    pub fields: Vec<ProfileField>,
    /// SHA-256 of its text.
    pub digest: String,
}

/// One field of a profile.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ProfileField {
    /// The field.
    #[schema(example = "number")]
    pub field: &'static str,
    /// Its German label.
    #[schema(example = "Gerätenummer")]
    pub label: &'static str,
    /// The column it is read from; absent for a fixed value.
    #[schema(example = "EQUNR")]
    pub column: Option<String>,
    /// The fixed value, when the profile sets one.
    pub value: Option<String>,
    /// The code table its values pass through.
    pub codes: Option<String>,
    /// Every file must carry it.
    pub required: bool,
}

/// The import profiles this server offers.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ProfileList {
    /// Built-ins first, then those of `NAMEPLATE_PROFILE_DIR`.
    pub profiles: Vec<ProfileInfo>,
}

fn profile_info(p: &nameplate_core::import::Profile) -> ProfileInfo {
    use nameplate_core::import::profile::{Field, Source};
    let fields = Field::ALL
        .into_iter()
        .filter_map(|f| {
            let source = p.fields.get(&f)?;
            let (column, value, codes, optional) = match source {
                Source::Column { column, codes, optional, .. } => {
                    (Some(column.clone()), None, codes.clone(), *optional)
                }
                Source::Value(v) => (None, Some(v.clone()), None, false),
            };
            Some(ProfileField {
                field: f.as_str(),
                label: f.label(),
                column,
                value,
                codes,
                required: Field::REQUIRED.contains(&f) && !optional,
            })
        })
        .collect();
    ProfileInfo {
        name: p.name.clone(),
        title: p.title.clone(),
        encoding: p.encoding.as_str().to_owned(),
        delimiter: char::from(p.delimiter).to_string(),
        fields,
        digest: p.digest.clone(),
    }
}

/// List the import profiles.
#[utoipa::path(get, path = "/api/v1/profiles", operation_id = "listProfiles", tag = "imports",
    responses((status = 200, description = "The profiles", body = ProfileList)))]
async fn profiles(State(api): State<Shared>) -> Response {
    axum::Json(ProfileList { profiles: api.profiles.all().iter().map(profile_info).collect() })
        .into_response()
}

/// Which profile reads the file.
#[derive(Debug, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct PreviewParams {
    /// A profile's name from `GET /api/v1/profiles` (default `standard`).
    #[param(example = "sap-isu")]
    pub profile: Option<String>,
}

/// Which profile, against which state, by whom.
#[derive(Debug, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct CommitParams {
    /// A profile's name from `GET /api/v1/profiles` (default `standard`).
    #[param(example = "sap-isu")]
    pub profile: Option<String>,
    /// The preview's `basis`: when a fact was recorded since, the commit is refused.
    #[param(example = "2026-12-07T08:00:00.000000Z")]
    pub basis: Option<String>,
    /// Who commits: a handle of 1–64 characters, recorded with the import.
    #[param(example = "mk")]
    pub by: Option<String>,
}

/// The guards every import shares: this machine, a CSV body, at most 64 MiB.
async fn csv_body(headers: &HeaderMap, body: Body) -> Result<axum::body::Bytes, Response> {
    use nameplate_core::import::read::MAX_FILE;
    if !loopback_host(headers) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich Dateien nur über diese Maschine an.",
        )
        .into_response());
    }
    let csv = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("text/csv"));
    if !csv {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick die Datei als text/csv.",
        )
        .into_response());
    }
    let file_too_large = || {
        Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request-too-large",
            format!("Höchstens {} MiB je Datei.", MAX_FILE >> 20),
        )
        .into_response()
    };
    let length = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if length.is_some_and(|n| n > MAX_FILE) {
        return Err(file_too_large());
    }
    axum::body::to_bytes(body, MAX_FILE).await.map_err(|_| file_too_large())
}

fn import_profile(api: &Api, name: Option<&str>) -> Result<nameplate_core::import::Profile, Response> {
    let name = name.unwrap_or("standard");
    api.profiles.get(name).cloned().ok_or_else(|| {
        let r = import::unknown_profile(name, &api.profiles);
        Problem::refused(r.code, r.message).into_response()
    })
}

fn import_failed(e: &crate::store::Error) -> Response {
    match e {
        crate::store::Error::Refused(r) => {
            let status = match r.code {
                "register-changed" => StatusCode::CONFLICT,
                "file-too-large" => StatusCode::PAYLOAD_TOO_LARGE,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            Problem::new(status, r.code, r.message.clone()).into_response()
        }
        crate::store::Error::Db(e) => Problem::unavailable(e).into_response(),
    }
}

/// Preview an import: what a commit of this file would change. Writes nothing.
///
/// The body is the ERP's export as it is (`text/csv`, UTF-8 or the profile's encoding, at
/// most 64 MiB and 1,000,000 rows). The answer counts the rows by class (new, changed,
/// moved, removed, unchanged, refused), lists the new Bauarten, the refusals grouped by
/// code and value, the changes field by field, and compares the ERP's Eichfrist with
/// nameplate's. Send `basis` back with the commit.
///
/// Loopback only, as recording facts: `text/csv` keeps a page on another origin from
/// posting without a preflight.
#[utoipa::path(post, path = "/api/v1/imports/preview", operation_id = "previewImport", tag = "imports",
    params(PreviewParams),
    request_body(content = String, content_type = "text/csv",
        example = json!("flag;designation;serial;number;place;installed\nEMH;eHZ;12345678;Z-1;DE00056266802AO6G56M11SN51G21M24S;2026-03-01\n")),
    responses(
        (status = 200, description = "What a commit would change", body = Report),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "More than 64 MiB (`request-too-large`, `file-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `text/csv` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The profile is unknown or the file unreadable (`profile-unknown`, `encoding-invalid`, `header-missing`, `column-missing`, …)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
async fn preview_import(
    State(api): State<Shared>,
    Query(q): Query<PreviewParams>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let bytes = match csv_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let profile = match import_profile(&api, q.profile.as_deref()) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let today = api.today.unwrap_or_else(|| Timestamp::now().to_zoned_datetime(berlin()).date());
    match import::preview(&api.store, &profile, &bytes, today).await {
        Ok(report) => axum::Json(report).into_response(),
        Err(e) => import_failed(&e),
    }
}

/// Commit an import: everything the preview showed, as one change set, or nothing.
///
/// Every fact carries the source `import:<id>`; the import is recorded with the file's
/// and the profile's digest and who committed it. Refused rows are left out, never
/// half-recorded. The same file committed again records nothing.
#[utoipa::path(post, path = "/api/v1/imports", operation_id = "commitImport", tag = "imports",
    params(CommitParams),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 201, description = "Committed; `import` names it", body = Report),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "A fact was recorded since the preview's `basis` (`register-changed`); nothing was recorded", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "More than 64 MiB (`request-too-large`, `file-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `text/csv` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The profile is unknown, the handle invalid or the file unreadable; nothing was recorded", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`); nothing was recorded", body = Problem, content_type = "application/problem+json")))]
async fn commit_import(
    State(api): State<Shared>,
    Query(q): Query<CommitParams>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let bytes = match csv_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let profile = match import_profile(&api, q.profile.as_deref()) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let today = api.today.unwrap_or_else(|| Timestamp::now().to_zoned_datetime(berlin()).date());
    let by = q.by.as_deref().unwrap_or_default();
    match import::commit(&api.store, &profile, &bytes, today, q.basis.as_deref(), by).await {
        Ok(report) => (StatusCode::CREATED, axum::Json(report)).into_response(),
        Err(e) => import_failed(&e),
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
            Without sign-in the server listens on loopback only. With sign-in every call carries an RFC 9068 \
            access token (`Authorization: Bearer`): scope `nameplate:read` reads, `nameplate:write` also writes; \
            the metadata is at `/.well-known/oauth-protected-resource` (RFC 9728). The same reads are MCP tools at `/mcp`.",
        license(name = "MIT OR Apache-2.0", identifier = "MIT OR Apache-2.0")
    ),
    servers((url = "http://127.0.0.1:8080", description = "The default loopback address")),
    paths(horizon, devices, findings, device, place, search, record_facts, profiles, preview_import, commit_import,
          plans::list, plans::preview, plans::create, plans::get_one, plans::change, plans::delete, plans::commit,
          plans::withdraw, work::plan_work, work::get_request, work::settle, work::retry, gateways::list, lots::list, lots::get_one, lots::losakte, lots::bescheid, proposals::capabilities, proposals::query, proposals::profile, proposals::bauart,
          proposals::confirm_bauart, proposals::plate, proposals::confirm_plate, crate::feed::events),
    components(schemas(Problem)),
    tags(
        (name = "register", description = "The register on a Stichtag as known at a Kenntnisstand: read-only"),
        (name = "facts", description = "Recording facts, all or none, safe to retry"),
        (name = "imports", description = "An ERP export read through a profile, previewed against the \
            register, then committed as one change set. A preview writes nothing; the same file twice records nothing."),
        (name = "plans", description = "Pläne: what is due, turned into monthly visits against a capacity, one visit \
            per building when bundled. A draft and a preview write nothing to the register; a commit freezes the \
            schedule, which is then only withdrawn, never changed. Plans are work product, never facts."),
        (name = "work", description = "Aufträge: a committed plan's visits as work-request@1 Requests, at most 20 \
            lines each, frozen with the commit. Sent to `NAMEPLATE_WORK_URL` when set, else built and shown only \
            (Schattenbetrieb). Outcomes come back signed on the hooks listener and become facts; what cannot be \
            recorded is a note for a person, settled here."),
        (name = "lots", description = "Lose: candidate lots from the register, each assessed by the Stichprobe rule \
            (GM-VA SPV) as a countdown to its latest safe start, its Losakte, and the Bescheid entered once as \
            `lot-extended` facts. Die Entscheidung trifft die Eichbehörde."),
        (name = "proposals", description = "KI-Vorschläge: a model proposes, a deterministic judge checks, a person \
            commits. Only with `NAMEPLATE_MODEL`; without one every proposal is 501 `model-unconfigured` and nameplate \
            is complete. Nothing is recorded but the two confirmations, each one `corrected` fact with the source \
            `ai:<kind>:<model>:<handle>`. Every answer is marked as generated."),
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
