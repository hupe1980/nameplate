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

pub mod api;
mod bulk;
pub mod delivery;
pub mod feed;
pub mod find;
pub mod import;
pub mod mcp;
pub mod musterstadt;
pub mod outbox;
pub mod plans;
pub mod store;
