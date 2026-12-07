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
//! **Loopback.** The shell binds loopback only (SR-011) and hardens every response;
//! rmcp's own `Host` allowlist (localhost, 127.0.0.1, ::1) refuses a page that rebinds
//! its name to this machine.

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
    self, Answer, Api, Dates, DeviceAnswer, DuePage, DueParams, HorizonAnswer, PlaceAnswer, SearchAnswer,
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
        Err(p) => Ok(CallToolResult::error(vec![ContentBlock::text(format!("{}: {}", p.code, p.detail))])),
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
        description = "The meters that fall due, by due day, one page at a time: the twelve months from the Stichtag, or a given `year`, or what is `overdue`; installed devices unless `stock`; optionally one `bauart`. Page with `cursor` = the previous page's `next_cursor` (absent on the last page). Twin of GET /api/v1/due.",
        annotations(title = "Due list", read_only_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<DuePage>()
    )]
    async fn due(&self, Parameters(p): Parameters<DueParams>) -> Result<CallToolResult, ErrorData> {
        answer(api::read_due(&self.api, &p).await, |d| {
            let from = d.from.as_ref().map_or_else(|| "überfällig".to_owned(), |f| format!("vom {f}"));
            let more = if d.next_cursor.is_some() { "; es gibt weitere Seiten" } else { "" };
            format!(
                "{} Geräte fällig ({from} bis {}), Stichtag {}{more}.",
                d.items.len(),
                d.until,
                d.as_of.on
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
                 what the register knew then). Start with `search` for a key, `horizon` for the overview, \
                 `due` for the work list; `device` explains a Frist step by step.",
            )
    }
}

/// The MCP server at [`PATH`], stateless, under the shell's hardening.
pub fn router(api: Api) -> Router {
    let register = Register::new(Arc::new(api));
    let service: StreamableHttpService<Register, NeverSessionManager> = StreamableHttpService::new(
        move || Ok(register.clone()),
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default().with_legacy_session_mode(false).with_json_response(true),
    );
    Router::new().route_service(PATH, service)
}
