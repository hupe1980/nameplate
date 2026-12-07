//! Structured logs to stderr.
//!
//! `NAMEPLATE_LOG` is the filter (`info` when unset; `nameplated=debug,sqlx=warn`
//! works), `NAMEPLATE_LOG_FORMAT` is `json` or `text`. Without a format the logs are
//! text on a terminal and JSON otherwise, so a person reads them and a collector
//! parses them without either configuring anything. Stdout stays the command's
//! answer: a log line never lands in a pipe that expected JSON.

use std::io::IsTerminal as _;

use tracing_subscriber::EnvFilter;

use crate::health::Identity;

/// Start logging, once per process; a second call changes nothing.
pub fn init(identity: Identity) {
    let filter = EnvFilter::try_from_env(crate::env_var("log")).unwrap_or_else(|_| EnvFilter::new("info"));
    let json = match std::env::var(crate::env_var("log-format")).as_deref() {
        Ok("json") => true,
        Ok("text") => false,
        _ => !std::io::stderr().is_terminal(),
    };
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr);
    let installed = if json {
        builder.json().flatten_event(true).with_current_span(false).try_init()
    } else {
        builder.with_ansi(std::io::stderr().is_terminal()).try_init()
    };
    if installed.is_ok() {
        tracing::info!(service = identity.name, version = identity.version, "started");
    }
}
