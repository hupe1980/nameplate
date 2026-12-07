//! The CloudEvents catalogue of the nameplate asset register.
//!
//! For a receiver of `de.nameplate.*` events (an ERP, a work-order system, a data
//! warehouse) as much as for the register itself. With default features the crate has
//! no dependencies and no `std`: the catalogue only. `serde` adds the payload types
//! ([`payload`]), `envelope` the CloudEvents 1.0 envelope a sender builds and a
//! receiver opens ([`envelope`], on `cloudevents-kit`).
//!
//! ```
//! use nameplate_events::{FACT_RECORDED, find};
//!
//! let ty = find("de.nameplate.fact.recorded").expect("in the catalogue");
//! assert_eq!(ty, &FACT_RECORDED);
//! assert_eq!(
//!     ty.dataschema,
//!     "https://hupe1980.github.io/nameplate/schemas/events/v1/de.nameplate.fact.recorded.json"
//! );
//! assert!(find("de.nameplate.device.invented").is_none());
//! ```
//!
//! # The catalogue
//!
//! Two types, each for a question a receiver cannot answer otherwise:
//!
//! | Type | `subject` | `data` | When |
//! |---|---|---|---|
//! | `de.nameplate.fact.recorded` | `device/<uuid>` or `bauart/<uuid>` | the fact, as `nameplate.fact/1` | every fact the register records, corrections included |
//! | `de.nameplate.frist.changed` | `device/<uuid>` | [`payload::FristChanged`] | a device's due day, last day or status changed: after a fact, or a re-derivation that was applied |
//!
//! `fact.recorded` is the complete history: a receiver that keeps every one can rebuild
//! the register. `frist.changed` is the one consequence a planner acts on, derived by
//! the register so no receiver has to run the Eichfrist rule itself; a fact that does
//! not move a Frist (an installation, a removal) sends none.
//!
//! # Conventions
//!
//! - `de.nameplate.<entity>.<fact>`, lower case, `-` inside a segment; the last segment
//!   a past participle: an event is a fact, not a command. [`is_own_type`] checks it.
//! - `dataschema` is the published JSON Schema, its major version in the path
//!   ([`SCHEMA_BASE`]). A breaking change to `data` is a new type, never a new meaning
//!   of an old one.
//! - `source` is [`SOURCE`]; `id` is a UUIDv7, unique per event, and the receiver's
//!   deduplication key (it is also the Standard Webhooks `webhook-id`).
//! - No event names a person: the register holds devices, places and Bauarten only.
//!
//! # Delivery
//!
//! The register writes each event in the transaction that records what it reports (a
//! transactional outbox), so an event exists exactly when its cause was committed. It
//! serves them as a pull feed (`GET /api/v1/events`) and, when configured, pushes them
//! one by one, in order and at least once, as Standard Webhooks.
#![cfg_attr(not(feature = "serde"), no_std)]
#![forbid(unsafe_code)]

#[cfg(feature = "envelope")]
pub mod envelope;
#[cfg(feature = "serde")]
pub mod payload;

/// The prefix of every event type the register emits, ending with a dot.
pub const TYPE_PREFIX: &str = "de.nameplate.";

/// The base of the register's event schemas, as a literal for `concat!`.
macro_rules! schema_base {
    () => {
        "https://hupe1980.github.io/nameplate/schemas/events/v1/"
    };
}

/// Where the register publishes its event schemas, major version in the path; a type's
/// schema is `<type>.json` under it.
pub const SCHEMA_BASE: &str = schema_base!();

/// The `source` of every event the register emits.
pub const SOURCE: &str = "urn:nameplate:register";

/// One event type of the register.
#[derive(Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct EventType {
    /// The `type` attribute.
    pub kind: &'static str,
    /// The `dataschema` attribute: the JSON Schema `data` follows.
    pub dataschema: &'static str,
}

/// Every fact the register records, corrections included: `data` is the fact as
/// `nameplate.fact/1`, `subject` `device/<uuid>` or `bauart/<uuid>` (for a correction,
/// the subject of the fact it corrects), `time` the fact's `recorded_at`.
pub const FACT_RECORDED: EventType = EventType {
    kind: "de.nameplate.fact.recorded",
    dataschema: concat!(schema_base!(), "de.nameplate.fact.recorded.json"),
};

/// A device's derived Frist changed its due day, last day or status: `data` is
/// [`payload::FristChanged`], `subject` `device/<uuid>`.
pub const FRIST_CHANGED: EventType = EventType {
    kind: "de.nameplate.frist.changed",
    dataschema: concat!(schema_base!(), "de.nameplate.frist.changed.json"),
};

/// Every type the register emits.
pub const CATALOGUE: [&EventType; 2] = [&FACT_RECORDED, &FRIST_CHANGED];

/// The catalogue entry for a `type` attribute.
pub fn find(kind: &str) -> Option<&'static EventType> {
    CATALOGUE.into_iter().find(|t| t.kind == kind)
}

/// The `subject` prefix of an event about a device: `device/<uuid>`.
pub const SUBJECT_DEVICE: &str = "device/";
/// The `subject` prefix of an event about a Bauart: `bauart/<uuid>`.
pub const SUBJECT_BAUART: &str = "bauart/";

/// Whether `ty` is one of the register's own event types: the prefix followed by at
/// least one non-empty, dot-separated segment of lower-case ASCII letters, digits or `-`.
pub fn is_own_type(ty: &str) -> bool {
    let Some(rest) = ty.strip_prefix(TYPE_PREFIX) else {
        return false;
    };
    !rest.is_empty()
        && rest.split('.').all(|seg| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_types() {
        assert!(is_own_type("de.nameplate.device.installed"));
        assert!(is_own_type("de.nameplate.lot.sampled"));
        for no in ["de.nameplate.", "de.nameplate", "de.nameplate..x", "de.nameplate.Device", "de.mako.x", ""]
        {
            assert!(!is_own_type(no), "{no}");
        }
    }

    #[test]
    fn every_entry_is_an_own_type_with_its_schema_beside_it() {
        for t in CATALOGUE {
            assert!(is_own_type(t.kind), "{}", t.kind);
            assert_eq!(
                t.dataschema.strip_prefix(SCHEMA_BASE).and_then(|s| s.strip_suffix(".json")),
                Some(t.kind)
            );
            assert_eq!(find(t.kind), Some(t));
        }
    }
}
