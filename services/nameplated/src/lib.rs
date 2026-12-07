//! `nameplated` — the register daemon.
//!
//! | Module | Purpose |
//! |---|---|
//! | [`store`] | the register in PostgreSQL: facts, projections, the Frist cache |
//! | [`musterstadt`] | the synthetic estate: generator and bulk load |
//! | [`api`] | the JSON API under `/api/v1`: the reads and the write |
//! | [`mcp`] | the read-only MCP server at `/mcp`, twin of the API's reads |
//! | [`outbox`] | the events: appended with their cause, read as CloudEvents |
//! | [`feed`] | `GET /api/v1/events`: the events as a pull feed |
//! | [`delivery`] | the webhook: every event, in order, signed per Standard Webhooks |

pub mod api;
pub mod delivery;
pub mod feed;
pub mod mcp;
pub mod musterstadt;
pub mod outbox;
pub mod store;
