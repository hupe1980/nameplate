//! `/api/v1/plans`: drafts, their schedules, the commit, the withdrawal and the progress.
//!
//! Reading is open like the rest of the API; every write (save, change, delete, commit,
//! withdraw) is taken only from this machine with a JSON body, as facts and imports are
//! (SR-001 of 005). A preview writes nothing.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::plan::{Figures, Month, PlanSettings, Reason, Schedule};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Answer, AsOf, Ctx, Dates, Problem, RuleRef, Shared, json_body, loopback_host, problem};
use crate::plans::{PlanRef, PlanState, StoredPlan, VisitState};
use crate::store::Error;

/// How many open visits a committed plan's answer lists with their devices.
pub const NEXT_LISTED: usize = 50;

/// A plan's settings as sent: what the planner states.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanInput {
    /// What the plan is called: 1–120 characters.
    #[schema(example = "Turnuswechsel Gas 2027")]
    pub title: String,
    /// `turnuswechsel`, `imsys`, `fernauslesung` or `wartung`.
    #[schema(example = "turnuswechsel")]
    pub reason: String,
    /// Which devices: a query in the device list's grammar; the plan visits those installed.
    #[schema(example = "sparte:gas frist:2027")]
    pub scope: String,
    /// The first month a visit may fall in (`YYYY-MM`).
    #[schema(example = "2027-01")]
    pub start: String,
    /// Visits per month, 1–100,000.
    #[schema(example = 400)]
    pub capacity: u32,
    /// A second capacity to compare, 1–100,000.
    #[serde(default)]
    pub compare: Option<u32>,
    /// One visit per building (default true).
    #[serde(default)]
    pub bundle: Option<bool>,
    /// Every device's deadline is at most this day (`YYYY-MM-DD`).
    #[serde(default)]
    pub target: Option<String>,
    /// For `imsys`: the day the notices go out (`YYYY-MM-DD`); MsbG § 37 Abs. 2.
    #[serde(default)]
    pub notice: Option<String>,
}

impl PlanInput {
    fn settings(self) -> Result<PlanSettings, Problem> {
        let bad =
            |code: &str, field: &str, detail: &str| problem(StatusCode::BAD_REQUEST, code, detail).on(field);
        let reason = Reason::parse(&self.reason).ok_or_else(|| {
            bad("plan-reason", "reason", "Der Anlass ist turnuswechsel, imsys, fernauslesung oder wartung.")
        })?;
        let start = Month::parse(&self.start)
            .ok_or_else(|| bad("plan-month", "start", "Der Beginn ist ein Monat, etwa 2027-03."))?;
        let day = |s: Option<String>, field: &str| -> Result<Option<Date>, Problem> {
            match s.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                None => Ok(None),
                Some(s) => s
                    .parse::<Date>()
                    .ok()
                    .filter(|d| (1900..=2200).contains(&d.year()))
                    .map(Some)
                    .ok_or_else(|| bad("date-invalid", field, "Das ist kein Datum (JJJJ-MM-TT).")),
            }
        };
        Ok(PlanSettings {
            title: self.title,
            reason,
            scope: self.scope,
            start,
            capacity: self.capacity,
            compare: self.compare,
            bundle: self.bundle.unwrap_or(true),
            target: day(self.target, "target")?,
            notice: day(self.notice, "notice")?,
        })
    }
}

/// A plan's settings as stored, canonical.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlanSettingsAnswer {
    /// The title.
    pub title: String,
    /// The reason's code.
    pub reason: String,
    /// The reason in German.
    pub reason_label: String,
    /// The scope, canonical.
    pub scope: String,
    /// The first month (`YYYY-MM`).
    pub start: String,
    /// Visits per month.
    pub capacity: u32,
    /// A second capacity to compare.
    pub compare: Option<u32>,
    /// One visit per building.
    pub bundle: bool,
    /// The target day.
    pub target: Option<String>,
    /// The notice day (iMSys).
    pub notice: Option<String>,
}

impl From<&PlanSettings> for PlanSettingsAnswer {
    fn from(s: &PlanSettings) -> Self {
        Self {
            title: s.title.clone(),
            reason: s.reason.as_str().to_owned(),
            reason_label: s.reason.label().to_owned(),
            scope: s.scope.clone(),
            start: s.start.to_string(),
            capacity: s.capacity,
            compare: s.compare,
            bundle: s.bundle,
            target: s.target.map(|d| d.to_string()),
            notice: s.notice.map(|d| d.to_string()),
        }
    }
}

/// The figures of a schedule or a scenario.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct FiguresAnswer {
    /// What it is, in German.
    pub label: String,
    /// One visit per building.
    pub bundle: bool,
    /// Visits per month.
    pub capacity: u32,
    /// Devices.
    pub members: u32,
    /// Visits.
    pub visits: u32,
    /// Months with a visit.
    pub months_used: u32,
    /// Devices whose visit's month ends after their deadline.
    pub late: u32,
    /// Visits that fit no month of 120.
    pub unfit: u32,
    /// The most days a device's visit falls after its deadline.
    pub largest_risk_days: Option<i32>,
}

impl From<&Figures> for FiguresAnswer {
    fn from(f: &Figures) -> Self {
        Self {
            label: f.label.clone(),
            bundle: f.bundle,
            capacity: f.capacity,
            members: f.members,
            visits: f.visits,
            months_used: f.months_used,
            late: f.late,
            unfit: f.unfit,
            largest_risk_days: f.largest_risk_days,
        }
    }
}

/// A month of a schedule.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct MonthLoad {
    /// The month (`YYYY-MM`).
    pub month: String,
    /// In German: „März 2027".
    pub label: String,
    /// Visits.
    pub visits: u32,
    /// Devices.
    pub devices: u32,
    /// Devices late in it.
    pub late: u32,
}

/// A device whose visit falls after its deadline.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct LateDevice {
    /// The device.
    pub device: Uuid,
    /// Its number.
    pub number: String,
    /// Its deadline: its due day, or the target day when earlier.
    pub deadline: String,
    /// Its visit's month; absent when the visit fit no month.
    pub month: Option<String>,
    /// Days from the deadline to the month's end.
    pub risk_days: Option<i32>,
}

/// A schedule: where the visits fall, what is late, and the scenarios.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ScheduleAnswer {
    /// As of.
    pub as_of: AsOf,
    /// The plan's own figures.
    pub figures: FiguresAnswer,
    /// The first month a visit may fall in (`YYYY-MM`).
    pub earliest: String,
    /// Every month with a visit.
    pub months: Vec<MonthLoad>,
    /// The late devices, gravest first (at most 50).
    pub late_members: Vec<LateDevice>,
    /// The plan's setting, the other bundling, and the second capacity when given.
    pub scenarios: Vec<FiguresAnswer>,
    /// The rule the schedule follows beyond the Fristen (MsbG § 37 Abs. 2 for iMSys).
    pub rule: Option<RuleRef>,
}

fn schedule_answer(as_of: AsOf, s: &Schedule) -> ScheduleAnswer {
    ScheduleAnswer {
        as_of,
        figures: (&s.figures).into(),
        earliest: s.earliest.to_string(),
        months: s
            .months
            .iter()
            .map(|l| MonthLoad {
                month: l.month.to_string(),
                label: l.month.label(),
                visits: l.visits,
                devices: l.devices,
                late: l.late,
            })
            .collect(),
        late_members: s
            .late_members
            .iter()
            .map(|l| LateDevice {
                device: l.device,
                number: l.number.clone(),
                deadline: l.deadline.to_string(),
                month: l.month.map(|m| m.to_string()),
                risk_days: l.risk_days,
            })
            .collect(),
        scenarios: s.scenarios.iter().map(FiguresAnswer::from).collect(),
        rule: s.rule.map(|c| RuleRef { reference: c.reference.to_owned(), wording: c.wording.to_owned() }),
    }
}

/// A month of a committed plan: its visits and how far they are.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Wave {
    /// The month (`YYYY-MM`); absent for the visits that fit no month.
    pub month: Option<String>,
    /// In German.
    pub label: String,
    /// Visits.
    pub visits: u32,
    /// Devices.
    pub devices: u32,
    /// Visits done.
    pub done: u32,
    /// Visits whose month ends after their deadline.
    pub late: u32,
}

/// Open visits at a month's end: as planned, and as the facts say.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct BurndownPoint {
    /// The month (`YYYY-MM`).
    pub month: String,
    /// Open by plan: the visits of later months.
    pub planned: u32,
    /// Open by the facts recorded by the month's end; absent for months not begun.
    pub open: Option<u32>,
}

/// A device of a committed visit.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct VisitDevice {
    /// The device.
    pub device: Uuid,
    /// Its number.
    pub number: String,
    /// Its deadline at the commit.
    pub deadline: Option<String>,
    /// A removal, Eichung, retirement or disposal was recorded since the commit.
    pub done: bool,
}

/// A committed visit.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct VisitAnswer {
    /// 1-based in schedule order.
    pub n: i32,
    /// `building:<key>` or the place key.
    pub key: String,
    /// The month (`YYYY-MM`); absent when it fit no month.
    pub month: Option<String>,
    /// The earliest deadline of its devices.
    pub deadline: Option<String>,
    /// Every device done.
    pub done: bool,
    /// Its devices.
    pub devices: Vec<VisitDevice>,
}

/// How far a committed plan is, from the facts recorded since its commit.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Progress {
    /// Devices.
    pub members: u32,
    /// Devices done.
    pub done_members: u32,
    /// Visits.
    pub visits: u32,
    /// Visits done.
    pub done: u32,
    /// The months, in order; the visits that fit none last.
    pub waves: Vec<Wave>,
    /// Open visits at each month's end.
    pub burndown: Vec<BurndownPoint>,
    /// The next open visits in schedule order, with their devices (at most 50).
    pub next: Vec<VisitAnswer>,
}

/// A plan: its settings, where it stands, and its schedule (a draft) or its progress.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlanAnswer {
    /// As of.
    pub as_of: AsOf,
    /// Its id.
    pub id: Uuid,
    /// `P-<n>` from the commit on.
    pub number: Option<String>,
    /// `draft`, `committed` or `withdrawn`.
    pub state: String,
    /// What the planner stated.
    pub settings: PlanSettingsAnswer,
    /// When the settings last changed.
    pub changed_at: String,
    /// When it was committed.
    pub committed_at: Option<String>,
    /// Who committed it.
    pub committed_by: Option<String>,
    /// When it was withdrawn.
    pub withdrawn_at: Option<String>,
    /// Who withdrew it.
    pub withdrawn_by: Option<String>,
    /// Why.
    pub withdrawn_why: Option<String>,
    /// A draft's schedule today; absent when its scope no longer reads (see `problem`).
    pub schedule: Option<ScheduleAnswer>,
    /// Why a draft has no schedule today: its scope is refused or matches too much.
    pub problem: Option<DraftProblem>,
    /// A committed or withdrawn plan's progress.
    pub progress: Option<Progress>,
}

/// Why a draft has no schedule today.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct DraftProblem {
    /// The refusal's code.
    #[schema(example = "plan-too-large")]
    pub code: String,
    /// What is wrong, in German.
    pub detail: String,
    /// The setting it is about.
    pub field: Option<String>,
}

/// One plan of the list.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlanItem {
    /// Its id.
    pub id: Uuid,
    /// `P-<n>` from the commit on.
    pub number: Option<String>,
    /// The title.
    pub title: String,
    /// The reason in German.
    pub reason: String,
    /// `draft`, `committed` or `withdrawn`.
    pub state: String,
    /// The first month (`YYYY-MM`).
    pub start: String,
    /// Devices, when committed.
    pub members: Option<u32>,
    /// Visits, when committed.
    pub visits: Option<u32>,
    /// Visits done, when committed.
    pub done: Option<u32>,
    /// When the settings last changed.
    pub changed_at: String,
    /// When it was committed.
    pub committed_at: Option<String>,
    /// Who committed it.
    pub committed_by: Option<String>,
}

/// Every plan.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlanList {
    /// As of.
    pub as_of: AsOf,
    /// Drafts first, then committed by number descending, then withdrawn.
    pub items: Vec<PlanItem>,
}

/// Who commits.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommitBody {
    /// The planner's sign: 1–16 characters.
    #[schema(example = "mk")]
    pub by: String,
}

/// Who withdraws, and why.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WithdrawBody {
    /// The planner's sign: 1–16 characters.
    #[schema(example = "mk")]
    pub by: String,
    /// Why: 1–500 characters.
    #[schema(example = "Lieferung der Zähler verschoben")]
    pub why: String,
}

/// The status a store refusal of a plan answers with.
fn plan_failed(e: &Error) -> Problem {
    match e {
        Error::Refused(r) => {
            let status = match r.code {
                "plan-unknown" => StatusCode::NOT_FOUND,
                "plan-committed" | "plan-not-committed" => StatusCode::CONFLICT,
                "plan-empty" | "plan-start-past" | "plan-too-large" => StatusCode::UNPROCESSABLE_ENTITY,
                _ => StatusCode::BAD_REQUEST,
            };
            Problem::new(status, r.code, r.message.clone()).on(r.field.clone())
        }
        e @ Error::Db(_) => super::failed(e),
    }
}

/// A scope refused by the grammar, with its position and hint.
fn scope_refused(e: &nameplate_core::plan::PlanError) -> Problem {
    let p = problem(StatusCode::BAD_REQUEST, e.code, &e.message).on(e.field);
    match e.position {
        Some(at) => p.at(u32::try_from(at).unwrap_or(u32::MAX), e.hint.clone()),
        None => p,
    }
}

fn id_of(s: &str) -> Result<PlanRef, Problem> {
    PlanRef::parse(s)
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "plan-unknown", "Diesen Plan gibt es nicht."))
}

fn ts(t: Timestamp) -> String {
    t.to_string()
}

fn now(api: &super::Api) -> Answer<Ctx> {
    Ctx::new(api, &Dates::default())
}

/// The guards every plan write shares: this machine, a JSON body of at most 64 KiB.
async fn json<T: serde::de::DeserializeOwned>(headers: &HeaderMap, body: Body) -> Result<T, Problem> {
    if !loopback_host(headers) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich Pläne nur über diese Maschine an.",
        ));
    }
    if !json_body(headers) {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick den Plan als application/json.",
        ));
    }
    body_json(body).await
}

async fn body_json<T: serde::de::DeserializeOwned>(body: Body) -> Result<T, Problem> {
    let Ok(bytes) = axum::body::to_bytes(body, 64 * 1024).await else {
        return Err(problem(StatusCode::PAYLOAD_TOO_LARGE, "request-too-large", "Höchstens 64 KiB je Plan."));
    };
    serde_json::from_slice(&bytes).map_err(|e| {
        // serde's text names the field and what it expected; it echoes no value.
        problem(StatusCode::BAD_REQUEST, "body-malformed", &format!("Der Plan ist so nicht lesbar: {e}."))
    })
}

fn reply<T: Serialize>(status: StatusCode, a: Answer<T>) -> Response {
    match a {
        Ok(a) => (status, axum::Json(a)).into_response(),
        Err(p) => p.into_response(),
    }
}

/// Every plan: drafts, committed and withdrawn, with each committed plan's progress.
#[utoipa::path(get, path = "/api/v1/plans", operation_id = "listPlans", tag = "plans",
    responses(
        (status = 200, description = "Every plan", body = PlanList),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn list(State(api): State<Shared>) -> Response {
    reply(StatusCode::OK, read_plans(&api).await)
}

/// Every plan.
pub async fn read_plans(api: &super::Api) -> Answer<PlanList> {
    let ctx = now(api)?;
    let lines = api.store.plans().await.map_err(|e| plan_failed(&e))?;
    Ok(PlanList {
        as_of: ctx.as_of(),
        items: lines
            .into_iter()
            .map(|l| PlanItem {
                id: l.plan.id,
                number: l.plan.label(),
                title: l.plan.settings.title.clone(),
                reason: l.plan.settings.reason.label().to_owned(),
                state: l.plan.state.as_str().to_owned(),
                start: l.plan.settings.start.to_string(),
                members: l.counts.map(|c| c.0),
                visits: l.counts.map(|c| c.1),
                done: l.counts.map(|c| c.2),
                changed_at: ts(l.plan.changed_at),
                committed_at: l.plan.committed.as_ref().map(|c| ts(c.0)),
                committed_by: l.plan.committed.map(|c| c.1),
            })
            .collect(),
    })
}

/// What a plan with these settings would schedule today. Writes nothing.
///
/// The scope is a query in the device list's grammar; the plan visits the devices it names
/// that are installed today. The answer is the schedule: months against the capacity, late
/// devices with their risk days, and the scenarios side by side.
#[utoipa::path(post, path = "/api/v1/plans/preview", operation_id = "previewPlan", tag = "plans",
    request_body = PlanInput,
    responses(
        (status = 200, description = "The schedule", body = ScheduleAnswer),
        (status = 400, description = "A setting is refused (`plan-title`, `plan-reason`, `plan-month`, `plan-capacity`, `plan-notice-missing`, `date-invalid`, `query-invalid` with `position` and `hint`, `body-malformed`); `field` names it", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `application/json` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The scope names more than 250,000 installed devices (`plan-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer in time (`store-unavailable`, `query-too-slow`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn preview(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick den Plan als application/json.",
        )
        .into_response();
    }
    let input = match body_json::<PlanInput>(body).await {
        Ok(i) => i,
        Err(p) => return p.into_response(),
    };
    reply(StatusCode::OK, read_preview(&api, input).await)
}

/// The schedule of `input` today.
pub async fn read_preview(api: &super::Api, input: PlanInput) -> Answer<ScheduleAnswer> {
    let ctx = now(api)?;
    let (settings, query) = input.settings()?.validate().map_err(|e| scope_refused(&e))?;
    let members = api.store.plan_members(&query, ctx.today).await.map_err(|e| plan_failed(&e))?;
    let s = nameplate_core::plan::schedule(&settings, &members).map_err(|e| {
        let mut p = scope_refused(&e);
        p.status = StatusCode::UNPROCESSABLE_ENTITY.as_u16();
        p
    })?;
    Ok(schedule_answer(ctx.as_of(), &s))
}

/// Save a draft. Loopback only.
#[utoipa::path(post, path = "/api/v1/plans", operation_id = "createPlan", tag = "plans",
    request_body = PlanInput,
    responses(
        (status = 201, description = "The draft, with its schedule today", body = PlanAnswer),
        (status = 400, description = "A setting is refused; `field` names it", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `application/json` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn create(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    let answer = async {
        let input: PlanInput = json(&headers, body).await?;
        save(&api, input).await
    };
    reply(StatusCode::CREATED, answer.await)
}

/// Save `input` as a new draft.
pub async fn save(api: &super::Api, input: PlanInput) -> Answer<PlanAnswer> {
    let settings = input.settings()?;
    settings.clone().validate().map_err(|e| scope_refused(&e))?;
    let p = api.store.save_plan(None, settings).await.map_err(|e| plan_failed(&e))?;
    plan_answer(api, p).await
}

/// Commit the draft `id` today, signed `by`.
pub async fn commit_by(api: &super::Api, id: &str, by: &str) -> Answer<PlanAnswer> {
    let r = id_of(id)?;
    let ctx = now(api)?;
    let p = api.store.commit_plan(r, by, ctx.today).await.map_err(|e| plan_failed(&e))?;
    plan_answer(api, p).await
}

/// Withdraw the committed plan `id`, signed `by`, because `why`.
pub async fn withdraw_by(api: &super::Api, id: &str, by: &str, why: &str) -> Answer<PlanAnswer> {
    let r = id_of(id)?;
    let p = api.store.withdraw_plan(r, by, why).await.map_err(|e| plan_failed(&e))?;
    plan_answer(api, p).await
}

/// One plan, by id or number (`P-3`): a draft with its schedule today, a committed or
/// withdrawn plan with its progress from the facts recorded since the commit.
#[utoipa::path(get, path = "/api/v1/plans/{id}", operation_id = "getPlan", tag = "plans",
    params(("id" = String, Path, description = "The plan's id or number", example = "P-3")),
    responses(
        (status = 200, description = "The plan", body = PlanAnswer),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer in time (`store-unavailable`, `query-too-slow`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn get_one(State(api): State<Shared>, Path(id): Path<String>) -> Response {
    reply(StatusCode::OK, read_plan(&api, &id).await)
}

/// One plan by id or number.
pub async fn read_plan(api: &super::Api, id: &str) -> Answer<PlanAnswer> {
    let r = id_of(id)?;
    let p = api
        .store
        .plan(r)
        .await
        .map_err(|e| plan_failed(&e))?
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "plan-unknown", "Diesen Plan gibt es nicht."))?;
    plan_answer(api, p).await
}

/// Change a draft. Loopback only; a committed plan is not changed.
#[utoipa::path(put, path = "/api/v1/plans/{id}", operation_id = "changePlan", tag = "plans",
    params(("id" = String, Path, description = "The plan's id or number")),
    request_body = PlanInput,
    responses(
        (status = 200, description = "The draft, with its schedule today", body = PlanAnswer),
        (status = 400, description = "A setting is refused; `field` names it", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The plan is committed (`plan-committed`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn change(
    State(api): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let answer = async {
        let input: PlanInput = json(&headers, body).await?;
        let r = id_of(&id)?;
        let have =
            api.store.plan(r).await.map_err(|e| plan_failed(&e))?.ok_or_else(|| {
                problem(StatusCode::NOT_FOUND, "plan-unknown", "Diesen Plan gibt es nicht.")
            })?;
        let settings = input.settings()?;
        settings.clone().validate().map_err(|e| scope_refused(&e))?;
        if have.state != PlanState::Draft {
            return Err(problem(
                StatusCode::CONFLICT,
                "plan-committed",
                "Der Plan ist festgeschrieben und wird nicht mehr geändert. Zieh ihn zurück und leg einen neuen an.",
            ));
        }
        let p = api.store.save_plan(Some(have.id), settings).await.map_err(|e| plan_failed(&e))?;
        plan_answer(&api, p).await
    };
    reply(StatusCode::OK, answer.await)
}

/// Delete a draft. Loopback only; a committed plan is withdrawn, never deleted.
#[utoipa::path(delete, path = "/api/v1/plans/{id}", operation_id = "deletePlan", tag = "plans",
    params(("id" = String, Path, description = "The plan's id or number")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The plan is committed (`plan-committed`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn delete(
    State(api): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !loopback_host(&headers) {
        return problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich Pläne nur über diese Maschine an.",
        )
        .into_response();
    }
    let r = match id_of(&id) {
        Ok(r) => r,
        Err(p) => return p.into_response(),
    };
    match api.store.delete_plan(r).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => plan_failed(&e).into_response(),
    }
}

/// Commit a draft: its schedule today frozen into visits by month, with a number, the
/// sign and the time. Loopback only. From then on the plan is never changed, only withdrawn.
#[utoipa::path(post, path = "/api/v1/plans/{id}/commit", operation_id = "commitPlan", tag = "plans",
    params(("id" = String, Path, description = "The plan's id")),
    request_body = CommitBody,
    responses(
        (status = 200, description = "The committed plan", body = PlanAnswer),
        (status = 400, description = "The sign is refused (`sign-invalid`) or a setting no longer reads", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The plan is committed already (`plan-committed`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Nothing to visit (`plan-empty`), the start has passed (`plan-start-past`), or too many devices (`plan-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer in time (`store-unavailable`, `query-too-slow`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn commit(
    State(api): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let answer = async {
        let b: CommitBody = json(&headers, body).await?;
        commit_by(&api, &id, &b.by).await
    };
    reply(StatusCode::OK, answer.await)
}

/// Withdraw a committed plan, with sign and reason. Loopback only. Its visits stay as
/// they were; its devices are no longer `geplant`.
#[utoipa::path(post, path = "/api/v1/plans/{id}/withdraw", operation_id = "withdrawPlan", tag = "plans",
    params(("id" = String, Path, description = "The plan's id or number")),
    request_body = WithdrawBody,
    responses(
        (status = 200, description = "The withdrawn plan", body = PlanAnswer),
        (status = 400, description = "The sign or reason is refused (`sign-invalid`, `plan-why`)", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such plan (`plan-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The plan is not committed (`plan-not-committed`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn withdraw(
    State(api): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let answer = async {
        let b: WithdrawBody = json(&headers, body).await?;
        withdraw_by(&api, &id, &b.by, &b.why).await
    };
    reply(StatusCode::OK, answer.await)
}

/// A plan's answer: a draft with its schedule today, else its progress.
async fn plan_answer(api: &super::Api, p: StoredPlan) -> Answer<PlanAnswer> {
    let ctx = now(api)?;
    let (mut schedule, mut problem_now, mut progress) = (None, None, None);
    if p.state == PlanState::Draft {
        match api.store.preview_plan(p.settings.clone(), ctx.today).await {
            Ok((_, s)) => schedule = Some(schedule_answer(ctx.as_of(), &s)),
            Err(Error::Refused(r)) => {
                problem_now =
                    Some(DraftProblem { code: r.code.to_owned(), detail: r.message, field: Some(r.field) });
            }
            Err(e) => return Err(plan_failed(&e)),
        }
    } else {
        progress = Some(progress_of(api, &p, ctx.today).await?);
    }
    Ok(PlanAnswer {
        as_of: ctx.as_of(),
        id: p.id,
        number: p.label(),
        state: p.state.as_str().to_owned(),
        settings: (&p.settings).into(),
        changed_at: ts(p.changed_at),
        committed_at: p.committed.as_ref().map(|c| ts(c.0)),
        committed_by: p.committed.as_ref().map(|c| c.1.clone()),
        withdrawn_at: p.withdrawn.as_ref().map(|w| ts(w.0)),
        withdrawn_by: p.withdrawn.as_ref().map(|w| w.1.clone()),
        withdrawn_why: p.withdrawn.as_ref().map(|w| w.2.clone()),
        schedule,
        problem: problem_now,
        progress,
    })
}

/// The last instant of a month, in Berlin.
fn month_end(m: Month) -> Timestamp {
    let next = m.plus(1).first();
    super::berlin().to_timestamp(next.at(0, 0, 0, 0)).unwrap_or(Timestamp::MAX)
}

async fn progress_of(api: &super::Api, p: &StoredPlan, today: Date) -> Answer<Progress> {
    let visits = api.store.plan_visits(p.id).await.map_err(|e| plan_failed(&e))?;
    let mut waves: Vec<Wave> = Vec::new();
    for v in &visits {
        let late = u32::from(v.deadline.is_some_and(|d| v.month.is_none_or(|m| m.last() > d)));
        let done = u32::from(v.done_at.is_some());
        match waves.last_mut() {
            Some(w) if w.month == v.month.map(|m| m.to_string()) => {
                w.visits += 1;
                w.devices += v.devices;
                w.done += done;
                w.late += late;
            }
            _ => waves.push(Wave {
                month: v.month.map(|m| m.to_string()),
                label: v.month.map_or_else(|| "ohne Monat".to_owned(), Month::label),
                visits: 1,
                devices: v.devices,
                done,
                late,
            }),
        }
    }
    // Visits come in schedule order; a month may recur after an unfit one, so merge.
    waves.sort_by_key(|w| (w.month.is_none(), w.month.clone()));
    waves.dedup_by(|b, a| {
        if a.month == b.month {
            a.visits += b.visits;
            a.devices += b.devices;
            a.done += b.done;
            a.late += b.late;
            true
        } else {
            false
        }
    });
    let burndown = burndown(&visits, Month::of(today));
    let open: Vec<i32> =
        visits.iter().filter(|v| v.done_at.is_none()).take(NEXT_LISTED).map(|v| v.n).collect();
    let members = api.store.plan_members_of(p.id, &open).await.map_err(|e| plan_failed(&e))?;
    let next = visits
        .iter()
        .filter(|v| open.contains(&v.n))
        .map(|v| VisitAnswer {
            n: v.n,
            key: v.key.clone(),
            month: v.month.map(|m| m.to_string()),
            deadline: v.deadline.map(|d| d.to_string()),
            done: v.done_at.is_some(),
            devices: members
                .iter()
                .filter(|m| m.visit == v.n)
                .map(|m| VisitDevice {
                    device: m.device,
                    number: m.number.clone(),
                    deadline: m.deadline.map(|d| d.to_string()),
                    done: m.done_at.is_some(),
                })
                .collect(),
        })
        .collect();
    Ok(Progress {
        members: visits.iter().map(|v| v.devices).sum(),
        done_members: visits.iter().map(|v| v.done_devices).sum(),
        visits: u32::try_from(visits.len()).unwrap_or(u32::MAX),
        done: u32::try_from(visits.iter().filter(|v| v.done_at.is_some()).count()).unwrap_or(u32::MAX),
        waves,
        burndown,
        next,
    })
}

/// Open visits at each month's end, from the first planned month through the last (or
/// through this month, when later): by plan, and by the facts for the months begun.
fn burndown(visits: &[VisitState], this: Month) -> Vec<BurndownPoint> {
    let months: Vec<Month> = visits.iter().filter_map(|v| v.month).collect();
    let (Some(first), Some(last)) = (months.iter().min(), months.iter().max()) else { return Vec::new() };
    let last = (*last).max(this.min(first.plus(nameplate_core::plan::MAX_MONTHS)));
    let total = u32::try_from(visits.len()).unwrap_or(u32::MAX);
    let mut out = Vec::new();
    let mut m = *first;
    while m <= last {
        let scheduled = u32::try_from(months.iter().filter(|x| **x <= m).count()).unwrap_or(0);
        let end = month_end(m);
        let open = (m <= this).then(|| {
            u32::try_from(visits.iter().filter(|v| v.done_at.is_none_or(|d| d >= end)).count()).unwrap_or(0)
        });
        out.push(BurndownPoint { month: m.to_string(), planned: total - scheduled, open });
        m = m.plus(1);
    }
    out
}
