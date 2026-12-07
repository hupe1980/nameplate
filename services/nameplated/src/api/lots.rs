//! `/api/v1/lots`: candidate lots, one lot as a countdown, its Losakte, and the Bescheid.
//!
//! Reading is open like the rest of the API. The Bescheid writes facts and is taken only
//! from this machine with a JSON body, as facts and imports are (SR-001 of 006). Every
//! answer says who decides: „Die Entscheidung trifft die Eichbehörde."

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use jiff::civil::Date;

use nameplate_core::lose::{self, Assessed, Bundesland, Inputs, LotId, UNCHECKED};
use nameplate_core::stichprobe::{Category, DECISION, Verdict};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{Answer, AsOf, Ctx, Dates, Problem, Shared, json_body, loopback_host, problem};
use crate::lots::{Bescheid, LotDetail, LotGroup};
use crate::store::Error;

/// The most exchanges per working day a request may state.
pub const MAX_CAPACITY: u32 = 100_000;

/// What a lot read needs beyond the register.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct LotParams {
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-11-02")]
    pub on: Option<String>,
    /// The Bundesland, for the public holidays: `BW`, `BY`, … `NW`, … `TH`.
    #[param(example = "NW")]
    pub land: Option<String>,
    /// Exchanges per working day, 1–100,000.
    #[param(example = 60)]
    pub capacity: Option<u32>,
    /// One lot only: the category to assess it in, `4.1`, `4.2` or `4.3` (default: assumed).
    #[param(example = "4.3")]
    pub category: Option<String>,
}

struct Read {
    ctx: Ctx,
    inputs: Inputs,
    land: String,
}

fn bad(code: &str, field: &str, detail: &str) -> Problem {
    problem(StatusCode::BAD_REQUEST, code, detail).on(field)
}

fn read(api: &super::Api, p: &LotParams) -> Answer<Read> {
    let ctx = Ctx::new(api, &Dates { on: p.on.clone(), known_at: None })?;
    let land = p.land.as_deref().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| {
        bad(
            "land-missing",
            "land",
            "Nenn das Bundesland, etwa land=NW: seine Feiertage zählen nicht als Arbeitstage.",
        )
    })?;
    let state: Bundesland = land.to_uppercase().parse().map_err(|_| {
        bad("land-unknown", "land", "Das ist kein Bundesland. Erwartet: BW, BY, BE, … NW, … TH.")
    })?;
    let capacity = p.capacity.ok_or_else(|| {
        bad("capacity-missing", "capacity", "Nenn die Wechsel pro Arbeitstag, etwa capacity=60.")
    })?;
    if !(1..=MAX_CAPACITY).contains(&capacity) {
        return Err(bad(
            "capacity-invalid",
            "capacity",
            "Die Wechsel pro Arbeitstag liegen zwischen 1 und 100.000.",
        ));
    }
    Ok(Read { inputs: Inputs { capacity, state, on: ctx.on }, land: land.to_uppercase(), ctx })
}

fn lot_id(s: &str) -> Answer<LotId> {
    s.parse().map_err(|r: nameplate_core::Refusal| bad(r.code, "id", &r.message))
}

fn lots_failed(e: &Error) -> Problem {
    match e {
        Error::Refused(r) => {
            let status = match r.code {
                "lot-unknown" => StatusCode::NOT_FOUND,
                "lot-changed" => StatusCode::CONFLICT,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            Problem::new(status, r.code, r.message.clone()).on(r.field.clone())
        }
        e @ Error::Db(_) => super::failed(e),
    }
}

/// The best start window and what it extends to.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct BestStart {
    /// First day.
    #[schema(example = "2027-01-04")]
    pub from: String,
    /// Last day: the latest safe start.
    #[schema(example = "2027-02-09")]
    pub to: String,
    /// The extended last day when tests begin in that window.
    #[schema(example = "2032-12-31")]
    pub extended_to: String,
}

/// One candidate lot.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct LotLine {
    /// Its id, `<bauart>.<year>.<prior>`.
    #[schema(example = "0190a0f0-0000-7000-8000-00000000000b.2027.0")]
    pub id: String,
    /// The Bauart.
    pub bauart: Uuid,
    /// The manufacturer.
    #[schema(example = "EMH")]
    pub flag: String,
    /// The type designation.
    #[schema(example = "eHZ")]
    pub designation: String,
    /// The approval.
    pub approval: Option<String>,
    /// The Anlage 7 row.
    #[schema(example = "6.1")]
    pub row: String,
    /// The GM-VA device kind, in German.
    #[schema(example = "Elektrizitätszähler mit Induktionsmesswerk")]
    pub kind: String,
    /// The members' last day.
    #[schema(example = "2027-12-31")]
    pub last_day: String,
    /// Members on the Stichtag.
    #[schema(example = 4812)]
    pub size: u32,
    /// Their start years.
    pub years: Vec<i16>,
    /// Lot extensions already applied, in years.
    pub prior_years: u8,
    /// `4.1`, `4.2` or `4.3`.
    #[schema(example = "4.1")]
    pub category: String,
    /// Why, when nameplate assumed it.
    pub category_assumed: Option<String>,
    /// `savable`, `too-late`, `not-savable`, `not-sampleable`; absent over 150,000 members.
    #[schema(example = "savable")]
    pub verdict: Option<String>,
    /// The verdict in German.
    #[schema(example = "rettbar")]
    pub verdict_text: String,
    /// The latest safe day to begin testing; absent when the lot cannot be sampled.
    #[schema(example = "2027-02-09")]
    pub safe_start: Option<String>,
    /// Days from the Stichtag to it; negative when past.
    #[schema(example = 99)]
    pub days_left: Option<i32>,
    /// The best start window.
    pub best: Option<BestStart>,
    /// Devices in the first sample.
    #[schema(example = 125)]
    pub sample: Option<u16>,
    /// The query for its members.
    #[schema(example = "los:0190a0f0-0000-7000-8000-00000000000b.2027.0")]
    pub query: String,
}

/// Every candidate lot.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct LotList {
    /// As of.
    pub as_of: AsOf,
    /// Who decides.
    #[schema(example = "Die Entscheidung trifft die Eichbehörde.")]
    pub decision: &'static str,
    /// The Bundesland used.
    pub land: String,
    /// Exchanges per working day used.
    pub capacity: u32,
    /// The lots: savable ones first by their latest safe start, then the rest likewise.
    pub lots: Vec<LotLine>,
    /// Installed devices with a running Frist that form no lot: their Anlage 7 row has no
    /// Stichprobe in nameplate, or their Bauart names none.
    pub without: u64,
}

/// What nameplate checked for homogeneity, and what it cannot.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Homogeneity {
    /// The checks made, each with its answer.
    pub checked: Vec<HomogeneityCheck>,
    /// What the register does not hold: the planner's check (GM-VA SPV 5).
    pub unchecked: Vec<&'static str>,
    /// Of its Bauart, year and prior extensions: devices in stock on the Stichtag, left out.
    pub in_stock: u64,
    /// Of its Bauart and year: devices whose Frist ended early, left out.
    pub ended_early: u64,
}

/// One homogeneity check.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct HomogeneityCheck {
    /// What was checked.
    #[schema(example = "Bauart und Zulassung")]
    pub label: &'static str,
    /// Whether it holds.
    pub ok: bool,
    /// The answer in German.
    #[schema(example = "alle EMH eHZ")]
    pub detail: String,
}

/// One lot as a countdown.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct LotAnswer {
    /// As of.
    pub as_of: AsOf,
    /// Who decides.
    #[schema(example = "Die Entscheidung trifft die Eichbehörde.")]
    pub decision: &'static str,
    /// The Bundesland used.
    pub land: String,
    /// Exchanges per working day used.
    pub capacity: u32,
    /// Its line.
    pub lot: LotLine,
    /// The Stichprobe's full answer (`stichprobe` of `nameplate.rule/1`); absent over 150,000.
    #[schema(value_type = Option<Object>)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub assessment: Option<serde_json::Value>,
    /// Its Herleitung.
    #[schema(value_type = Option<Object>)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub derivation: Option<serde_json::Value>,
    /// Homogeneity.
    pub homogeneity: Homogeneity,
    /// The Losnummern of its members' prior extensions.
    pub prior_lots: Vec<String>,
}

fn line(g: &LotGroup, a: &Assessed, on: Date) -> LotLine {
    let id = g.group.id;
    let assessment = a.answer.as_ref().map(|(x, _)| x);
    // A lot that cannot be sampled has no countdown, only its exchange.
    let safe = assessment.filter(|x| x.verdict != Verdict::NotSampleable).and_then(|x| x.safe_start);
    let best = assessment.and_then(|x| {
        let w = x.best_window?;
        let to = x.by_start_year.iter().find(|s| s.year == w.from.year())?.extended_to;
        Some(BestStart { from: w.from.to_string(), to: w.to.to_string(), extended_to: to.to_string() })
    });
    LotLine {
        id: id.to_string(),
        bauart: id.bauart,
        flag: g.flag.clone(),
        designation: g.designation.clone(),
        approval: g.approval.clone(),
        row: g.group.row.clone(),
        kind: lose::kind(&g.group.row).map(|k| k.label().to_owned()).unwrap_or_default(),
        last_day: g.group.last_day.to_string(),
        size: g.group.size,
        years: g.group.years.clone(),
        prior_years: id.prior,
        category: a.category.code().to_owned(),
        category_assumed: a.category_reason.map(str::to_owned),
        verdict: assessment.map(|x| x.verdict.code().to_owned()),
        verdict_text: assessment.map_or_else(
            || {
                format!(
                    "zu groß für die Tabellen (über {} Geräte): teilen",
                    thousands(nameplate_core::stichprobe::MAX_LOT)
                )
            },
            |x| x.verdict.text().to_owned(),
        ),
        safe_start: safe.map(|d| d.to_string()),
        days_left: safe.and_then(|d| (d - on).get_days().into()),
        best,
        sample: assessment.and_then(|x| x.plan.as_ref()).and_then(|p| p.stages.first()).map(|s| s.n),
        query: format!("los:{id}"),
    }
}

fn assess(g: &LotGroup, category: Option<Category>, i: Inputs) -> Answer<Assessed> {
    lose::assess(&g.group, category, i).map_err(|r| Problem::refused(r.code, r.message).on(r.field))
}

/// Every candidate lot on the Stichtag.
///
/// A candidate lot is the installed devices on the books of one Bauart whose running Frist
/// ends in the same year after the same lot extensions. Each is assessed by the Stichprobe
/// rule (GM-VA SPV) with the Bundesland's holidays and the stated exchanges per working
/// day; savable lots come first, by their latest safe start. The category is assumed unless a lot's page
/// names another. Die Entscheidung trifft die Eichbehörde.
#[utoipa::path(get, path = "/api/v1/lots", operation_id = "listLots", tag = "lots", params(LotParams),
    responses(
        (status = 200, description = "Every candidate lot", body = LotList),
        (status = 400, description = "`land` or `capacity` missing or wrong, or a date malformed (`land-missing`, `land-unknown`, `capacity-missing`, `capacity-invalid`, `date-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`, `query-too-slow`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn list(State(api): State<Shared>, Query(p): Query<LotParams>) -> Response {
    super::reply(read_lots(&api, &p).await)
}

/// Every candidate lot.
pub async fn read_lots(api: &super::Api, p: &LotParams) -> Answer<LotList> {
    let r = read(api, p)?;
    let groups = api.store.lot_groups(r.ctx.on).await.map_err(|e| lots_failed(&e))?;
    let mut lots = Vec::with_capacity(groups.lots.len());
    for g in &groups.lots {
        lots.push(line(g, &assess(g, None, r.inputs)?, r.ctx.on));
    }
    // What can still be saved first, by its latest safe start; then what needs an exchange.
    let key =
        |l: &LotLine| (l.verdict.as_deref() != Some("savable"), l.safe_start.is_none(), l.safe_start.clone());
    lots.sort_by(|a, b| (key(a), &a.last_day, &a.id).cmp(&(key(b), &b.last_day, &b.id)));
    Ok(LotList {
        as_of: r.ctx.as_of(),
        decision: DECISION,
        land: r.land,
        capacity: r.inputs.capacity,
        lots,
        without: groups.without,
    })
}

/// One lot: its countdown, best window, sample plan, homogeneity and Herleitung.
#[utoipa::path(get, path = "/api/v1/lots/{id}", operation_id = "getLot", tag = "lots",
    params(("id" = String, Path, description = "The lot's id, `<bauart>.<year>.<prior>`"), LotParams),
    responses(
        (status = 200, description = "The lot", body = LotAnswer),
        (status = 400, description = "The id, `land`, `capacity` or `category` is wrong (`lot-id-malformed`, `land-missing`, `land-unknown`, `capacity-missing`, `capacity-invalid`, `category-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No member on the Stichtag (`lot-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn get_one(
    State(api): State<Shared>,
    Path(id): Path<String>,
    Query(p): Query<LotParams>,
) -> Response {
    super::reply(read_lot(&api, &id, &p).await)
}

fn unknown_lot() -> Problem {
    Problem::not_found("lot-unknown", "Dieses Los hat am Stichtag keine Geräte.")
}

/// One lot.
pub async fn read_lot(api: &super::Api, id: &str, p: &LotParams) -> Answer<LotAnswer> {
    let id = lot_id(id)?;
    let r = read(api, p)?;
    let category = match p.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(c) => Some(
            Category::from_code(c)
                .ok_or_else(|| bad("category-unknown", "category", "Die Kategorie ist 4.1, 4.2 oder 4.3."))?,
        ),
    };
    let (g, detail) =
        api.store.lot_group(id, r.ctx.on).await.map_err(|e| lots_failed(&e))?.ok_or_else(unknown_lot)?;
    let a = assess(&g, category, r.inputs)?;
    let (assessment, derivation) = match &a.answer {
        Some((x, h)) => (serde_json::to_value(x).ok(), serde_json::to_value(h).ok()),
        None => (None, None),
    };
    Ok(LotAnswer {
        as_of: r.ctx.as_of(),
        decision: DECISION,
        land: r.land,
        capacity: r.inputs.capacity,
        homogeneity: homogeneity(&g, &a, &detail),
        prior_lots: detail.prior_lots.clone(),
        lot: line(&g, &a, r.ctx.on),
        assessment,
        derivation,
    })
}

fn homogeneity(g: &LotGroup, a: &Assessed, d: &LotDetail) -> Homogeneity {
    let spread = a.answer.as_ref().map(|(x, _)| &x.spread);
    let years = |v: &[i16]| v.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    let prior = g.group.id.prior;
    let allowed = |n: u8| match n {
        0 => "alle aus einem Jahr".to_owned(),
        1 => "höchstens 1 Jahr auseinander".to_owned(),
        n => format!("höchstens {n} Jahre auseinander"),
    };
    Homogeneity {
        checked: vec![
            HomogeneityCheck {
                label: "Bauart und Zulassung",
                ok: true,
                detail: format!(
                    "alle {} {}{}",
                    g.flag,
                    g.designation,
                    g.approval.as_deref().map(|z| format!(", Zulassung {z}")).unwrap_or_default()
                ),
            },
            HomogeneityCheck {
                label: "Fristende",
                ok: true,
                detail: format!("alle {}", nameplate_core::derivation::de(Some(g.group.last_day))),
            },
            HomogeneityCheck {
                label: "Frühere Verlängerungen",
                ok: true,
                detail: if prior == 0 { "keine".to_owned() } else { format!("alle {prior} Jahre") },
            },
            HomogeneityCheck {
                label: "Jahresspreizung",
                ok: spread.is_none_or(|s| s.ok),
                detail: match spread {
                    Some(s) if s.ok => format!("{} ({})", years(&g.group.years), allowed(s.allowed)),
                    Some(s) => format!(
                        "{}: außerhalb {} ({})",
                        years(&g.group.years),
                        years(&s.outside),
                        allowed(s.allowed)
                    ),
                    None => years(&g.group.years),
                },
            },
        ],
        unchecked: UNCHECKED.to_vec(),
        in_stock: d.in_stock,
        ended_early: d.ended_early,
    }
}

/// A lot's members as the Prüfstelle wants them: the Losakte.
///
/// CSV with `;`, UTF-8 with a byte-order mark and CRLF; one row per member, by serial
/// number; only the columns the application needs (no building, no external ids). A cell
/// that begins like a formula is prefixed with `'`.
#[utoipa::path(get, path = "/api/v1/lots/{id}/losakte.csv", operation_id = "getLosakte", tag = "lots",
    params(("id" = String, Path, description = "The lot's id"), Dates),
    responses(
        (status = 200, description = "The Losakte", content_type = "text/csv"),
        (status = 400, description = "The id is malformed (`lot-id-malformed`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No member on the Stichtag (`lot-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn losakte(
    State(api): State<Shared>,
    Path(id): Path<String>,
    Query(d): Query<Dates>,
) -> Response {
    match read_losakte(&api, &id, &d).await {
        Ok((name, csv)) => {
            let mut r = csv.into_response();
            let h = r.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
            if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
                h.insert(header::CONTENT_DISPOSITION, v);
            }
            r
        }
        Err(p) => p.into_response(),
    }
}

/// The Losakte's file name and text.
pub async fn read_losakte(api: &super::Api, id: &str, d: &Dates) -> Answer<(String, String)> {
    let id = lot_id(id)?;
    let ctx = Ctx::new(api, &Dates { on: d.on.clone(), known_at: None })?;
    let mut rows = api.store.lot_members(id, ctx.on).await.map_err(|e| lots_failed(&e))?;
    if rows.is_empty() {
        return Err(unknown_lot());
    }
    let short = id.bauart.simple().to_string();
    let name = format!("losakte-{}-{}-{}.csv", &short[..8], id.year, id.prior);
    Ok((name, lose::losakte(&mut rows)))
}

/// A Bescheid as entered.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BescheidInput {
    /// The day of the decision (`YYYY-MM-DD`); the facts take effect then.
    #[schema(example = "2027-03-15")]
    pub decided: String,
    /// The year the tests began.
    #[schema(example = 2027)]
    pub tests_began: i16,
    /// The extension in years, 1–20.
    #[schema(example = 5)]
    pub years: u8,
    /// The Losnummer, up to 64 characters.
    #[serde(default)]
    #[schema(example = "MS-2027-001")]
    pub losnummer: Option<String>,
    /// How many members the page showed; another count now is refused (`lot-changed`).
    #[schema(example = 4812)]
    pub members: u64,
    /// The planner's sign, 1–16 characters.
    #[schema(example = "hp")]
    pub by: String,
    /// The Stichtag the members were read on (default: today).
    #[serde(default)]
    pub on: Option<String>,
}

/// What a Bescheid recorded.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct BescheidRecorded {
    /// `lot-extended` facts recorded, one per member.
    #[schema(example = 4812)]
    pub recorded: usize,
    /// The source every fact carries.
    #[schema(example = "bescheid:hp")]
    pub source: String,
}

/// Enter the Bescheid once: one `lot-extended` fact per member, all or none.
///
/// Every member's Fristende moves by the same rule as for a single fact, and the lot
/// leaves the list. Refused as `lot-changed` when the lot's members changed since the page
/// was read. Loopback only, with a JSON body, like facts and imports.
#[utoipa::path(post, path = "/api/v1/lots/{id}/bescheid", operation_id = "recordBescheid", tag = "lots",
    params(("id" = String, Path, description = "The lot's id")),
    request_body = BescheidInput,
    responses(
        (status = 201, description = "Recorded", body = BescheidRecorded),
        (status = 400, description = "A field is wrong (`sign-invalid`, `date-invalid`, `lot-id-malformed`, `body-malformed`)", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "The `Host` does not name this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No member on the Stichtag (`lot-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The members changed since they were read (`lot-changed`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "The body is not `application/json` (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The register refuses the extension (`fact-malformed`, `extension-invalid`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn bescheid(
    State(api): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    match record(&api, &id, &headers, body).await {
        Ok(r) => (StatusCode::CREATED, axum::Json(r)).into_response(),
        Err(p) => p.into_response(),
    }
}

async fn record(api: &super::Api, id: &str, headers: &HeaderMap, body: Body) -> Answer<BescheidRecorded> {
    if !loopback_host(headers) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung nehme ich einen Bescheid nur über diese Maschine an.",
        ));
    }
    if !json_body(headers) {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick den Bescheid als application/json.",
        ));
    }
    let Ok(bytes) = axum::body::to_bytes(body, 16 * 1024).await else {
        return Err(problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request-too-large",
            "Höchstens 16 KiB je Bescheid.",
        ));
    };
    let b: BescheidInput = serde_json::from_slice(&bytes).map_err(|e| {
        problem(StatusCode::BAD_REQUEST, "body-malformed", &format!("Der Bescheid ist so nicht lesbar: {e}."))
    })?;
    let id = lot_id(id)?;
    let by = nameplate_core::plan::sign(&b.by).map_err(|e| bad(e.code, e.field, &e.message))?;
    let decided =
        b.decided.trim().parse::<Date>().ok().filter(|d| (1900..=2200).contains(&d.year())).ok_or_else(
            || bad("date-invalid", "decided", "Der Tag des Bescheids ist kein Datum (JJJJ-MM-TT)."),
        )?;
    let ctx = Ctx::new(api, &Dates { on: b.on.clone(), known_at: None })?;
    let bescheid = Bescheid {
        decided,
        tests_began: b.tests_began,
        years: b.years,
        lot: b.losnummer.map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()),
        members: b.members,
        by: by.clone(),
    };
    let recorded = api.store.record_bescheid(id, ctx.on, &bescheid).await.map_err(|e| lots_failed(&e))?;
    Ok(BescheidRecorded { recorded, source: format!("bescheid:{by}") })
}

/// A count as German text: 150000 → „150.000".
fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nameplate_core::lose::Group;

    // [006-lose/SR-006]
    #[test]
    fn a_lot_beyond_the_tables_is_listed_unassessed_with_its_reason() {
        let on = Date::constant(2026, 11, 2);
        let g = LotGroup {
            group: Group {
                id: LotId { bauart: Uuid::nil(), year: 2027, prior: 0 },
                row: "6.1".into(),
                period_years: 16,
                last_day: Date::constant(2027, 12, 31),
                size: nameplate_core::stichprobe::MAX_LOT + 1,
                years: vec![2011],
            },
            flag: "EMH".into(),
            designation: "C114".into(),
            approval: None,
        };
        let a = assess(&g, None, Inputs { capacity: 60, state: Bundesland::Nw, on }).unwrap();
        let l = line(&g, &a, on);
        assert_eq!((l.verdict, l.safe_start, l.sample), (None, None, None));
        assert!(l.best.is_none());
        assert_eq!(l.verdict_text, "zu groß für die Tabellen (über 150.000 Geräte): teilen");
    }
}
