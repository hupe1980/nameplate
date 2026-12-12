//! `nameplated` — the register daemon.
//!
//! | Module | Purpose |
//! |---|---|
//! | [`store`] | the register in PostgreSQL: facts, projections, the Frist cache |
//! | [`musterstadt`] | the synthetic estate: generator and bulk load |
//! | [`find`] | queries and Befunde in SQL: the twin of the core's grammar and checks |
//! | [`import`] | the import: an ERP export previewed against the register, then committed |
//! | [`api`] | the JSON API under `/api/v1`: the reads and the write |
//! | [`mcp`] | the read-only MCP server at `/mcp`, twin of the API's reads |
//! | [`outbox`] | the events: appended with their cause, read as CloudEvents |
//! | [`feed`] | `GET /api/v1/events`: the events as a pull feed |
//! | [`delivery`] | the webhook: every event, in order, signed per Standard Webhooks |
//! | [`model`] | the model at the edges: the configured provider behind a gate |
//! | [`proposals`] | what a model proposes, asked and judged per kind |
//! | [`evals`] | the eval sets, their reference stand-in and the scorer |
//! | [`contract`] | the stack's contract `work-request@1`: its name, dataschema and checks |
//! | [`work`], [`work_send`] | a plan's visits as work requests, sent to the field |
//! | [`hooks`] | the hooks listener: [`work_hook`] (the field's outcomes), [`gateway_hook`] (imsys) |
//! | [`gateway`] | the gateways' operating state from imsys, beside the register |

pub mod api;
mod bulk;
pub mod confirm;
pub mod contract;
pub mod delivery;
pub mod evals;
pub mod feed;
pub mod find;
pub mod gateway;
pub mod gateway_hook;
pub mod hooks;
pub mod import;
pub mod lots;
pub mod mcp;
pub mod model;
pub mod musterstadt;
pub mod outbox;
pub mod plans;
pub mod proposals;
pub mod store;
pub mod work;
pub mod work_hook;
pub mod work_send;
