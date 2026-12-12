//! The register for agents: a read-only MCP server at `/mcp`.
//!
//! Each tool is a twin of a REST read and answers through the same `read_*` function
//! ([`crate::api`]), so its structured content is the REST answer, byte for byte, and
//! its declared output schema describes that answer. Beside it goes a short German
//! sentence for a person reading along.
//!
//! **Read-only.** Facts are recorded over REST (`POST /api/v1/facts`) by a person or a
//! program that answers for them; an agent reads.
//!
//! **Stateless.** Streamable HTTP without sessions: every request carries what it needs,
//! a request ends with its answer, and the server's graceful shutdown drains the ones in
//! flight. The revisions offered are the ones rmcp knows.
//!
//! **Loopback or sign-in.** Without sign-in the shell binds loopback only (SR-011) and
//! rmcp's own `Host` allowlist (localhost, 127.0.0.1, ::1) refuses a page that rebinds
//! its name to this machine. A call the sign-in guard let through (it carries the caller
//! header no client can set) is served from any host.

use std::sync::Arc;

use axum::Router;
use rmcp::handler::server::tool::schema_for_output;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::api::{
    self, Answer, Api, Dates, DeviceAnswer, DeviceList, Findings, HorizonAnswer, ListParams, OnParam,
    PlaceAnswer, SearchAnswer,
};

/// The path the server is mounted at.
pub const PATH: &str = "/mcp";

/// A device's key.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeviceArgs {
    /// Any identity of the device: its id, device number, FLAG:serial, DIN 43863-5
    /// number, or owner/kind/id.
    pub key: String,
    /// The Stichtag (YYYY-MM-DD). Default: today in Berlin.
    pub on: Option<String>,
    /// The Kenntnisstand (RFC 3339, Berlin wall-clock time, or a day). Default: now.
    pub known_at: Option<String>,
}

/// A place's key.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlaceArgs {
    /// A MeLo-ID (33 characters) or a site key.
    pub key: String,
    /// The Stichtag (YYYY-MM-DD). Default: today in Berlin.
    pub on: Option<String>,
    /// The Kenntnisstand (RFC 3339, Berlin wall-clock time, or a day). Default: now.
    pub known_at: Option<String>,
}

/// What to look up.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Any identity of a device (id, device number, FLAG:serial, DIN 43863-5 number,
    /// owner/kind/id), or a place's key. Exact, not fuzzy.
    pub q: String,
}

/// A plan's id or number.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlanArgs {
    /// The plan's id, or its number such as `P-3`.
    pub id: String,
}

/// A plan's Aufträge, filtered and paged.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlanWorkArgs {
    /// The plan's id, or its number such as `P-3`.
    pub id: String,
    /// States, comma-separated (`ready,sent`, `completed,partial`); all when absent.
    #[serde(default)]
    pub state: Option<String>,
    /// Continue after this reference (`next` of the page before).
    #[serde(default)]
    pub after: Option<String>,
}

/// One request.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorkRequestArgs {
    /// Its `client_reference`, such as `nameplate:plan/P-3/0042`.
    pub reference: String,
}

/// No arguments.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct NoArgs {}

/// What a lot read needs beyond the register.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LotsArgs {
    /// The Bundesland, for the public holidays: `BW`, `BY`, … `NW`, … `TH`.
    pub land: String,
    /// Exchanges per working day, 1–100,000.
    pub capacity: u32,
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[serde(default)]
    pub on: Option<String>,
}

/// One lot.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LotArgs {
    /// The lot's id, `<bauart>.<year>.<prior>`, as `list_lots` gives it.
    pub id: String,
    /// The Bundesland, for the public holidays.
    pub land: String,
    /// Exchanges per working day, 1–100,000.
    pub capacity: u32,
    /// The Stichtag (`YYYY-MM-DD`; default: today in Berlin).
    #[serde(default)]
    pub on: Option<String>,
    /// The category to assess it in: `4.1`, `4.2` or `4.3` (default: assumed).
    #[serde(default)]
    pub category: Option<String>,
}

/// The register's MCP server.
#[derive(Debug, Clone)]
pub struct Register {
    api: Arc<Api>,
}

/// A tool's answer: the REST answer as structured content, a German sentence first in
/// the text. A refusal the REST route answers with a 4xx is a tool error naming its
/// code, which an agent can act on; a 5xx is a protocol error that says no more than
/// the REST problem does.
fn answer<T: Serialize>(
    a: Answer<T>,
    summary: impl FnOnce(&T) -> String,
) -> Result<CallToolResult, ErrorData> {
    match a {
        Ok(value) => {
            let text = summary(&value);
            let json =
                serde_json::to_value(&value).map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
            let mut result = CallToolResult::structured(json);
            result.content.insert(0, ContentBlock::text(text));
            Ok(result)
        }
        Err(p) if p.status >= 500 => {
            Err(ErrorData::internal_error(format!("{}: {}", p.code, p.detail), None))
        }
        Err(p) => {
            let at = p.position.map_or_else(String::new, |n| format!(" (Stelle {n})"));
            Ok(CallToolResult::error(vec![ContentBlock::text(format!("{}{at}: {}", p.code, p.detail))]))
        }
    }
}

fn dates(on: Option<String>, known_at: Option<String>) -> Dates {
    Dates { on, known_at }
}

fn known(a: &api::AsOf) -> String {
    a.known_at.as_ref().map_or_else(String::new, |k| format!(", Kenntnisstand {k}"))
}

#[tool_router]
impl Register {
    /// A server over the register.
    pub fn new(api: Arc<Api>) -> Self {
        Self { api }
    }

    #[tool(
        description = "How many meters fall due per Bauart (device type) and year: one row per Bauart with devices on the books, with how many are overdue on the Stichtag, how many have no Eichfrist, and how many fall due in each of the Stichtag's year and the eight years after; the totals name the peak year. Twin of GET /api/v1/horizon.",
        annotations(title = "Eichfrist horizon", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<HorizonAnswer>()
    )]
    async fn horizon(&self, Parameters(d): Parameters<Dates>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_horizon(&self.api, &d).await, |h| {
            let peak = h.totals.peak.as_ref().map_or_else(String::new, |p| {
                format!("; die größte Welle ist {} mit {} Geräten", p.year, p.devices)
            });
            format!(
                "Stichtag {}{}: {} Geräte, {} überfällig, {} ohne Eichfrist{peak}.",
                h.as_of.on,
                known(&h.as_of),
                h.totals.devices,
                h.totals.overdue,
                h.totals.without
            )
        })
    }

    #[tool(
        description = "The meters matching a query, by due day (none last), one page at a time. The query grammar: terms separated by spaces must all hold; `key:a,b` means a or b; a leading `-` negates a term; a bare word is a device number or serial; `*` stands for any run of characters. Keys: `frist:` (2027, 2027..2029, ..2027, 31.12.2027, 12m = within 12 months of the Stichtag, keine), `status:` (gültig, läuft-ab, abgelaufen, vorzeitig, ohne-frist), `ist:` (eingebaut, lager), `sparte:` (strom, gas, wasser, wärme), `zeile:` (Anlage 7 row, 5.6 covers 5.6.x), `hersteller:` (FLAG), `bauart:` (designation), `platz:` (MeLo-ID or site key), `befund:` (überfällig, vorzeitig, zertifikat-abgelaufen, stumm, erp, ohne-beginn, ohne-grundlage, auftrag, gateway-unbekannt, fremder-zähler, bald, nach-frist, lager, zertifikat-endet), `plan:` (P-3, ja, nein), `los:` (a lot id). Example: `befund:überfällig sparte:gas`. The total comes with the first page; page with `cursor` = `next_cursor` and the same `q`. A malformed query is refused with its position. Twin of GET /api/v1/devices.",
        annotations(title = "Find devices", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<DeviceList>()
    )]
    async fn find_devices(&self, Parameters(p): Parameters<ListParams>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_devices(&self.api, &p).await, |d| {
            let total = d.total.map_or_else(String::new, |t| format!(" von {t}"));
            let more = if d.next_cursor.is_some() { "; es gibt weitere Seiten" } else { "" };
            let query =
                if d.query.is_empty() { "alle Geräte im Bestand".to_owned() } else { d.query.clone() };
            format!("{}{total} Geräte für „{query}“, Stichtag {}{more}.", d.items.len(), d.as_of.on)
        })
    }

    #[tool(
        description = "What someone must act on: the Befunde on the Stichtag, derived from the register and never stored. Every check, gravest first: installed after the Eichfrist ran out (`überfällig`), installed after an early end (`vorzeitig`), a gateway whose TLS certificate has ended and cannot connect (`zertifikat-abgelaufen`), a gateway silent for over 14 days (`stumm`), the ERP states another Frist (`erp`), no Fristbeginn known (`ohne-beginn`), a Bauart without a basis for a Frist (`ohne-grundlage`), a field report to look at (`auftrag`), a gateway imsys operates that the register lacks (`gateway-unbekannt`), a gateway hears a meter installed elsewhere (`fremder-zähler`), installed and due within six months (`bald`), its next visit in a committed plan falls after its due day (`nach-frist`), in stock after its Frist (`lager`), a gateway certificate ending within 90 days (`zertifikat-endet`); each with the rule it cites, its first action, counts and the oldest subjects. List a check's devices with `find_devices` and its `query`. Twin of GET /api/v1/findings.",
        annotations(title = "Befunde", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<Findings>()
    )]
    async fn list_findings(&self, Parameters(p): Parameters<OnParam>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_findings(&self.api, &p).await, |f| {
            let found: Vec<String> = f
                .checks
                .iter()
                .filter(|c| c.subjects > 0)
                .map(|c| format!("{} {}", c.subjects, c.title))
                .collect();
            if found.is_empty() {
                format!("Stichtag {}: keine Befunde.", f.as_of.on)
            } else {
                format!("Stichtag {}: {}.", f.as_of.on, found.join("; "))
            }
        })
    }

    #[tool(
        description = "The smart-meter gateways imsys operates, beside the register: per gateway its latest state (active, TR-03109-1 edition, TLS certificate end, last contact, firmware, clock), the device that carries its DIN 43863-5 identification and where it is installed, the wM-Bus meters it hears with where the register has each (`elsewhere` when another building), and the gateway Befunde that hold. `filter`: all, unknown (no device carries it), certificate (ends within 90 days or has ended), silent (no contact for over 14 days), foreign (hears a meter installed elsewhere); `counts` gives each. Twin of GET /api/v1/gateways.",
        annotations(title = "Gateways", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::gateways::GatewayList>()
    )]
    async fn list_gateways(
        &self,
        Parameters(p): Parameters<api::gateways::GatewayParams>,
    ) -> Result<CallToolResult, ErrorData> {
        answer(api::gateways::read_gateways(&self.api, &p).await, |g| {
            let c = &g.counts;
            format!(
                "Stichtag {}: {} Gateways, {} unbekannt, {} Zertifikat, {} stumm, {} mit fremdem Zähler.",
                g.as_of.on, c.all, c.unknown, c.certificate, c.silent, c.foreign
            )
        })
    }

    #[tool(
        description = "One meter by any of its keys, on the Stichtag as known at the Kenntnisstand: identity, Bauart, where it is installed, its Eichfrist (status, due day, last day) with the step-by-step Herleitung citing MessEV, and its full fact history with corrections. Twin of GET /api/v1/devices/{key}.",
        annotations(title = "Device", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<DeviceAnswer>()
    )]
    async fn device(&self, Parameters(p): Parameters<DeviceArgs>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_device(&self.api, &p.key, &dates(p.on, p.known_at)).await, |d| {
            let frist = d.frist.summary.as_deref().or(d.frist.reason.as_deref()).unwrap_or("keine Eichfrist");
            let place = d
                .installed
                .as_ref()
                .map_or_else(|| "nicht eingebaut".to_owned(), |i| format!("eingebaut in {}", i.place));
            format!(
                "Gerät {} ({} {}), {place}, Stichtag {}{}: {frist}",
                d.number,
                d.bauart.flag,
                d.bauart.designation,
                d.as_of.on,
                known(&d.as_of)
            )
        })
    }

    #[tool(
        description = "One place, a Messlokation (MeLo-ID) or a site key, on the Stichtag as known at the Kenntnisstand: which meters are installed there in which role, and every installation it ever had. A well-formed key with nothing ever installed answers with empty lists. Twin of GET /api/v1/places/{key}.",
        annotations(title = "Place", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<PlaceAnswer>()
    )]
    async fn place(&self, Parameters(p): Parameters<PlaceArgs>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_place(&self.api, &p.key, &dates(p.on, p.known_at)).await, |a| {
            format!(
                "{}: am {} {} Geräte eingebaut, {} Einbauten insgesamt{}.",
                a.place,
                a.as_of.on,
                a.now.len(),
                a.history.len(),
                known(&a.as_of)
            )
        })
    }

    #[tool(
        description = "Every plan (Plan): drafts, committed and withdrawn, with each committed plan's devices, visits and visits done. A plan turns due devices into monthly visits against a capacity, one visit per building when bundled. Read-only: plans are made and committed on the desk or over REST. Twin of GET /api/v1/plans.",
        annotations(title = "Pläne", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::plans::PlanList>()
    )]
    async fn list_plans(&self, Parameters(_): Parameters<NoArgs>) -> Result<CallToolResult, ErrorData> {
        answer(api::plans::read_plans(&self.api).await, |l| {
            let committed = l.items.iter().filter(|i| i.state == "committed").count();
            format!("{} Pläne, davon {committed} festgeschrieben.", l.items.len())
        })
    }

    #[tool(
        description = "One plan by id or number (`P-3`): its settings; a draft with its schedule today (months against the capacity, devices whose visit falls after their Frist, scenarios bundled against separate); a committed plan with its waves by month, a burndown of open visits, and the next open visits with their devices. List a plan's devices with `find_devices` and `plan:P-3`. Twin of GET /api/v1/plans/{id}.",
        annotations(title = "Plan", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::plans::PlanAnswer>()
    )]
    async fn get_plan(&self, Parameters(p): Parameters<PlanArgs>) -> Result<CallToolResult, ErrorData> {
        answer(api::plans::read_plan(&self.api, &p.id).await, |a| {
            let name = a.number.clone().unwrap_or_else(|| "Entwurf".to_owned());
            match (&a.schedule, &a.progress) {
                (Some(s), _) => format!(
                    "{name} „{}“: {} Geräte in {} Besuchen über {} Monate, {} nach Frist.",
                    a.settings.title,
                    s.figures.members,
                    s.figures.visits,
                    s.figures.months_used,
                    s.figures.late
                ),
                (_, Some(p)) => format!(
                    "{name} „{}“ ({}): {} von {} Besuchen erledigt.",
                    a.settings.title, a.state, p.done, p.visits
                ),
                _ => format!("{name} „{}“: kein Zeitplan.", a.settings.title),
            }
        })
    }

    #[tool(
        description = "A committed plan's Aufträge: its visits as work-request@1 Requests for the field (at most 20 lines each), counts by state, lines with open notes, and up to 100 requests in plan order with state, window, site, lines done and the field's work order. `shadow` true: nothing is sent, the requests are only built. Filter with `state` (`ready`, `sent`, `completed`, `partial`, `failed`, `rejected` …). Twin of GET /api/v1/plans/{id}/work.",
        annotations(title = "Aufträge", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::work::WorkAnswer>()
    )]
    async fn plan_work(&self, Parameters(p): Parameters<PlanWorkArgs>) -> Result<CallToolResult, ErrorData> {
        let q = api::work::WorkQuery { state: p.state, after: p.after };
        answer(api::work::read_work(&self.api, &p.id, &q).await, |w| {
            let total: i64 = w.counts.values().sum();
            let by: Vec<String> = w.counts.iter().map(|(s, n)| format!("{n} {s}")).collect();
            format!(
                "{total} Aufträge ({}){}; {} Zeilen mit offenen Hinweisen.",
                by.join(", "),
                if w.shadow { ", Schattenbetrieb: nichts wird gesendet" } else { "" },
                w.open_notes
            )
        })
    }

    #[tool(
        description = "One work request by its client_reference (`nameplate:plan/P-3/0042`): the work-request@1 document as frozen at the commit, each line with its device, the field's state, the day done and the notes left for a person (plate differs, Bauart unknown, metrology concern …), and the outcomes received. Twin of GET /api/v1/work/{reference}.",
        annotations(title = "Auftrag", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::work::RequestAnswer>()
    )]
    async fn work_request(
        &self,
        Parameters(p): Parameters<WorkRequestArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        answer(api::work::read_request(&self.api, &p.reference).await, |r| {
            let notes: usize =
                r.lines.iter().filter(|l| !l.notes.is_empty() && l.settled_at.is_none()).count();
            format!(
                "{} ({}): {} von {} Zeilen erledigt, {notes} mit offenen Hinweisen.",
                r.summary.reference, r.summary.state_label, r.summary.lines_done, r.summary.lines_total
            )
        })
    }

    #[tool(
        description = "Candidate lots for a Stichprobe (GM-VA SPV): the installed devices of one Bauart whose Frist ends in the same year after the same extensions, each with its verdict, latest safe test start (days left), best start window and sample size, the latest safe start first. Needs the Bundesland (holidays) and exchanges per working day. The decision is the Eichbehörde's. Twin of GET /api/v1/lots.",
        annotations(title = "Lose", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::lots::LotList>()
    )]
    async fn list_lots(&self, Parameters(p): Parameters<LotsArgs>) -> Result<CallToolResult, ErrorData> {
        let params =
            api::lots::LotParams { on: p.on, land: Some(p.land), capacity: Some(p.capacity), category: None };
        answer(api::lots::read_lots(&self.api, &params).await, |l| {
            let first = l.lots.first().map_or_else(String::new, |x| {
                format!(
                    " Zuerst {} {} bis {}: {}, sicherer Prüfbeginn {}.",
                    x.flag,
                    x.designation,
                    x.last_day,
                    x.verdict_text,
                    x.safe_start.as_deref().unwrap_or("—")
                )
            });
            format!("{} Lose.{first} {}", l.lots.len(), l.decision)
        })
    }

    #[tool(
        description = "One lot as a countdown: latest safe test start, best start window and the extension per start year, the sample plan, the category (assumed or named), homogeneity checked and not checkable, prior Losnummern, and the Herleitung with every rule quoted. List its devices with `find_devices` and `los:<id>`. Twin of GET /api/v1/lots/{id}.",
        annotations(title = "Los", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<api::lots::LotAnswer>()
    )]
    async fn get_lot(&self, Parameters(p): Parameters<LotArgs>) -> Result<CallToolResult, ErrorData> {
        let params = api::lots::LotParams {
            on: p.on,
            land: Some(p.land),
            capacity: Some(p.capacity),
            category: p.category,
        };
        answer(api::lots::read_lot(&self.api, &p.id, &params).await, |a| {
            format!(
                "{} {}, {} Geräte, Fristende {}: {}; sicherer Prüfbeginn {}. {}",
                a.lot.flag,
                a.lot.designation,
                a.lot.size,
                a.lot.last_day,
                a.lot.verdict_text,
                a.lot.safe_start.as_deref().unwrap_or("—"),
                a.decision
            )
        })
    }

    #[tool(
        description = "What a key names: a meter (any identity) or a place (a MeLo-ID or site key that has had something installed), or nothing. Exact lookup, not fuzzy; a device wins over a place. Use the result with `device` or `place`. Twin of GET /api/v1/search.",
        annotations(title = "Search", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<SearchAnswer>()
    )]
    async fn search(&self, Parameters(p): Parameters<SearchArgs>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_search(&self.api, &p.q).await, |s| match (&s.device, &s.place) {
            (Some(d), _) => format!("Das ist das Gerät {d}."),
            (None, Some(p)) => format!("Das ist der Platz {p}."),
            (None, None) => "Zu diesem Schlüssel habe ich nichts gefunden.".to_owned(),
        })
    }
}

// The macro writes the trait's async methods; some have nothing to await.
#[allow(clippy::unused_async_trait_impl)]
#[tool_handler]
impl ServerHandler for Register {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("nameplated", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "nameplate: the asset register for German utility meters and their Eichfrist (the legal \
                 calibration deadline under MessEV), derived from recorded facts. Read-only. Every answer is \
                 for a Stichtag (`on`, default today in Berlin) and optionally a Kenntnisstand (`known_at`, \
                 what the register knew then). Start with `list_findings` for what needs acting on, `search` \
                 for a key, `horizon` for the overview, `find_devices` for a list by query; `device` explains a \
                 Frist step by step; `list_plans` and `get_plan` show the plans of visits, `plan_work` and `work_request` their Aufträge for the field; `list_lots` and `get_lot` the lots a \
                 Stichprobe could save.",
            )
    }
}

/// The MCP server at [`PATH`], stateless, under the shell's hardening.
pub fn router(api: Api) -> Router {
    use tower::ServiceExt as _;
    let register = Register::new(Arc::new(api));
    let config =
        StreamableHttpServerConfig::default().with_legacy_session_mode(false).with_json_response(true);
    let service = |config: StreamableHttpServerConfig| {
        let register = register.clone();
        StreamableHttpService::<Register, NeverSessionManager>::new(
            move || Ok(register.clone()),
            Arc::new(NeverSessionManager::default()),
            config,
        )
    };
    let (local, signed_in) = (service(config.clone()), service(config.disable_allowed_hosts()));
    Router::new().route(
        PATH,
        axum::routing::any(move |req: axum::extract::Request| async move {
            let r = if req.headers().contains_key(nameplate_service::auth::CALLER_HEADER) {
                signed_in.oneshot(req).await
            } else {
                local.oneshot(req).await
            };
            match r {
                Ok(r) => r.map(axum::body::Body::new),
                Err(never) => match never {},
            }
        }),
    )
}
