//! The installed base of a utility: which device is installed where, and what is due.
//!
//! This release holds the rule every due date stands on: the **Eichfrist** of a device
//! with its **Herleitung** — each step citing and quoting its paragraph — and the
//! **Stichprobe** arithmetic a planner needs to save a lot before its end.
//!
//! | Module | Answers |
//! |---|---|
//! | [`eichfrist`] | When does this device's Eichfrist end, and why? (MessEV § 34, Anlage 7, MessEG §§ 37, 38) |
//! | [`stichprobe`] | Can this lot still be saved by sampling, by when, and with which plan? (MessEV § 35, GM-VA SPV) |
//! | [`rule`] | The same questions as JSON (`nameplate.rule/1`), answered byte for byte alike by the command line and the browser module |
//! | [`derivation`] | The trace every answer carries |
//! | [`query`] | Which devices? One grammar for every surface (`sparte:gas frist:2027 ist:eingebaut`) |
//! | [`finding`] | What must someone act on? The Befunde, derived and ranked by consequence |
//!
//! The date of an Eichfrist is computed by [`metering`]'s rule; nameplate reads the
//! inputs a person has, asks it, and explains the answer. The rule has no clock: „today"
//! is always an input. It reads no file, environment or network, and never panics.
//!
//! ```
//! let answer = nameplate_core::rule::answer(r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M19"}}"#);
//! assert!(answer.contains(r#""last_day":"2027-12-31""#));
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)
)]

pub mod citations;
pub mod derivation;
pub mod eichfrist;
pub mod finding;
pub mod import;
pub mod lose;
pub mod plan;
pub mod proposal;
pub mod query;
pub mod register;
pub mod rule;
pub mod stichprobe;

pub use rule::Refusal;

/// The platform's name, as it appears in event types and configuration.
pub const PLATFORM: &str = "nameplate";
