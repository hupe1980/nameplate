//! `/api/v1/gateways`: the gateways imsys operates, beside the register (spec 009).
//!
//! Read-only like the rest of the register. A row is imsys's latest state for one gateway,
//! the device that carries its identification, and the meters it hears with where the
//! register has them; `checks` are the gateway Befunde that hold on the Stichtag.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nameplate_core::finding::Check;
use nameplate_core::query::GatewayOps;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{Answer, AsOf, Ctx, Dates, Shared, failed, problem, reply};
use crate::gateway::Row;

/// The filters, in the order the desk shows them.
pub const FILTERS: [&str; 5] = ["all", "unknown", "certificate", "silent", "foreign"];

/// Which gateways.
#[derive(Debug, Default, Clone, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct GatewayParams {
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[param(example = "2026-12-12")]
    pub on: Option<String>,
    /// `all` (default), `unknown` (no device carries it), `certificate` (ends within 90
    /// days or has ended), `silent` (no contact for over 14 days), `foreign` (hears a meter
    /// installed elsewhere).
    #[param(example = "certificate")]
    pub filter: Option<String>,
}

/// A device, briefly.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct DeviceRef {
    /// Its id.
    pub id: Uuid,
    /// The operator's device number.
    pub number: String,
}

/// A meter a gateway hears.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct HeardMeter {
    /// FLAG and serial, as the gateway names it.
    #[schema(example = "EMH12345678")]
    pub identification: String,
    /// When the gateway last received it.
    pub last_seen: String,
    /// The device with that FLAG and serial.
    pub device: Option<DeviceRef>,
    /// Where the register has it installed on the Stichtag.
    pub place: Option<String>,
    /// Installed at another building than the gateway (another place when either has none).
    pub elsewhere: bool,
}

/// One gateway as imsys last reported it.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct GatewayRow {
    /// imsys's key: the wake-up recipient, 18 hex digits.
    #[schema(example = "0e5453540000000001")]
    pub recipient: String,
    /// The DIN 43863-5 identification as imsys gives it.
    #[schema(example = "ETST0000000001")]
    pub identification: String,
    /// The device that carries it; none: „Gateway unbekannt“.
    pub device: Option<DeviceRef>,
    /// Where that device is installed on the Stichtag.
    pub place: Option<String>,
    /// False once imsys retired it.
    pub active: bool,
    /// The inventory revision kept.
    pub revision: i64,
    /// The TR-03109-1 edition: `1.1` or `2.0`.
    pub tr_edition: String,
    /// When its TLS certificate ends (RFC 3339).
    pub certificate_expires: String,
    /// When it last answered.
    pub last_contact: Option<String>,
    /// When imsys last read its state.
    pub read_at: Option<String>,
    /// Its manufacturer.
    pub manufacturer: Option<String>,
    /// Its firmware.
    pub firmware: Option<String>,
    /// Its firmware update process.
    pub firmware_update: Option<String>,
    /// Whether it considers its clock valid.
    pub clock_synchronized: Option<bool>,
    /// When nameplate received this state.
    pub received_at: String,
    /// The meters it hears.
    pub meters: Vec<HeardMeter>,
    /// The gateway Befunde that hold on the Stichtag, gravest first.
    pub checks: Vec<String>,
}

/// How many gateways each filter shows.
#[derive(Debug, Default, Clone, Serialize, ToSchema, JsonSchema)]
pub struct GatewayCounts {
    /// Every gateway kept.
    pub all: u64,
    /// Active, no device carries it.
    pub unknown: u64,
    /// Certificate ends within 90 days or has ended.
    pub certificate: u64,
    /// No contact for over 14 days.
    pub silent: u64,
    /// Hears a meter installed elsewhere.
    pub foreign: u64,
}

/// The gateways on a Stichtag.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct GatewayList {
    /// As of.
    pub as_of: AsOf,
    /// The filter applied.
    pub filter: String,
    /// The gateways, by identification.
    pub items: Vec<GatewayRow>,
    /// How many each filter shows.
    pub counts: GatewayCounts,
}

fn berlin(t: Timestamp) -> Date {
    t.to_zoned_datetime(TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)).date()
}

/// The state as the checks read it: only for a gateway a device carries.
pub fn ops(r: &Row) -> Option<GatewayOps> {
    r.device.as_ref()?;
    let foreign = r.meters.iter().any(|m| m.elsewhere(r.place.as_ref()));
    Some(GatewayOps {
        certificate_expires: berlin(r.state.certificate_expires),
        last_contact: r.state.last_contact.map(berlin),
        foreign_since: foreign.then(|| berlin(r.received_at)),
        active: r.state.active,
    })
}

/// The gateway Befunde for a row on `on`.
pub fn checks(r: &Row, on: Date) -> Vec<Check> {
    match ops(r) {
        Some(g) => Check::of_gateway(g, on),
        None if r.state.active => vec![Check::GatewayUnknown],
        None => Vec::new(),
    }
}

/// A row for the API.
pub fn row(r: &Row, on: Date) -> GatewayRow {
    let read = r.state.read.as_ref();
    GatewayRow {
        recipient: r.state.recipient.clone(),
        identification: r.state.identification.clone(),
        device: r.device.as_ref().map(|(id, number)| DeviceRef { id: *id, number: number.clone() }),
        place: r.place.as_ref().map(|(p, _)| p.clone()),
        active: r.state.active,
        revision: r.state.revision,
        tr_edition: r.state.tr_edition.clone(),
        certificate_expires: r.state.certificate_expires.to_string(),
        last_contact: r.state.last_contact.map(|t| t.to_string()),
        read_at: read.map(|x| x.read_at.to_string()),
        manufacturer: read.map(|x| x.manufacturer.clone()),
        firmware: read.map(|x| x.firmware.clone()),
        firmware_update: read.map(|x| x.firmware_update.clone()),
        clock_synchronized: read.map(|x| x.clock_synchronized),
        received_at: r.received_at.to_string(),
        meters: r
            .meters
            .iter()
            .map(|m| HeardMeter {
                identification: format!("{}{}", m.heard.flag, m.heard.serial),
                last_seen: m.heard.last_seen.to_string(),
                device: m.device.as_ref().map(|(id, number)| DeviceRef { id: *id, number: number.clone() }),
                place: m.place.as_ref().map(|(p, _)| p.clone()),
                elsewhere: m.elsewhere(r.place.as_ref()),
            })
            .collect(),
        checks: checks(r, on).iter().map(|c| c.code().to_owned()).collect(),
    }
}

fn shows(filter: &str, c: &[Check]) -> bool {
    match filter {
        "unknown" => c.contains(&Check::GatewayUnknown),
        "certificate" => {
            c.iter().any(|c| matches!(c, Check::GatewayCertificateEnded | Check::GatewayCertificateEnds))
        }
        "silent" => c.contains(&Check::GatewaySilent),
        "foreign" => c.contains(&Check::GatewayForeignMeter),
        _ => true,
    }
}

/// The gateways on the Stichtag of `p`, filtered.
pub async fn read_gateways(api: &super::Api, p: &GatewayParams) -> Answer<GatewayList> {
    let ctx = Ctx::new(api, &Dates { on: p.on.clone(), known_at: None })?;
    let filter = p.filter.as_deref().filter(|f| !f.is_empty()).unwrap_or("all");
    if !FILTERS.contains(&filter) {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "filter-unknown",
            "Diesen Filter kenne ich nicht. Erwartet: all, unknown, certificate, silent oder foreign.",
        )
        .on("filter"));
    }
    let rows = api.store.gateways(ctx.on, None).await.map_err(|e| failed(&e))?;
    let mut counts = GatewayCounts::default();
    let mut items = Vec::new();
    for r in &rows {
        let c = checks(r, ctx.on);
        counts.all += 1;
        for (f, n) in [
            ("unknown", &mut counts.unknown),
            ("certificate", &mut counts.certificate),
            ("silent", &mut counts.silent),
            ("foreign", &mut counts.foreign),
        ] {
            if shows(f, &c) {
                *n += 1;
            }
        }
        if shows(filter, &c) {
            items.push(row(r, ctx.on));
        }
    }
    Ok(GatewayList { as_of: ctx.as_of(), filter: filter.to_owned(), items, counts })
}

/// The gateways imsys operates, beside the register.
///
/// imsys's latest state per gateway, the device that carries its identification, and the
/// meters it hears with where the register has them. `checks` are the gateway Befunde on the
/// Stichtag; `counts` say how many each filter shows.
#[utoipa::path(get, path = "/api/v1/gateways", operation_id = "listGateways", params(GatewayParams), tag = "register",
    responses(
        (status = 200, description = "The gateways", body = GatewayList),
        (status = 400, description = "A malformed Stichtag (`date-invalid`) or filter (`filter-unknown`)", body = super::Problem, content_type = "application/problem+json"),
        (status = 503, description = "The database did not answer (`store-unavailable`)", body = super::Problem, content_type = "application/problem+json")))]
pub(super) async fn list(State(api): State<Shared>, Query(p): Query<GatewayParams>) -> Response {
    reply(read_gateways(&api, &p).await)
}
