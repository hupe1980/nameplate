//! The `data` of each event type, as serde types.
//!
//! Days are ISO dates (`2027-12-31`), ids UUIDs. An absent value is `null`, never a
//! missing key: every field is always there.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use nameplate_core::register::frist::Status;

/// The `data` of [`crate::FACT_RECORDED`]: the fact as recorded, in `nameplate.fact/1`.
pub type FactRecorded = nameplate_core::register::Fact;

/// The `data` of [`crate::FRIST_CHANGED`]: a device's Frist before and after.
///
/// ```
/// use nameplate_events::payload::{Cause, FristChanged};
///
/// let data = r#"{"device":"00000000-0000-7000-8000-0000000000a1","number":"Z-1","on":"2026-12-07",
///   "before":{"due":"2027-12-31","last_day":"2027-12-31","status":"expiring"},
///   "after":{"due":"2031-12-31","last_day":"2031-12-31","status":"valid"},
///   "rule_version":{"nameplate":"0.0.1","metering":"0.32","MessEG":"2024-10-23","MessEV":"2024-12-11","GM-VA SPV":"2023-11-07"},
///   "cause":{"kind":"fact","fact":"00000000-0000-7000-8000-000000000007"}}"#;
/// let changed: FristChanged = serde_json::from_str(data)?;
/// assert!(changed.later());
/// assert!(matches!(changed.cause, Cause::Fact { .. }));
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FristChanged {
    /// The device.
    pub device: Uuid,
    /// Its device number (the operator's).
    pub number: String,
    /// The day both statuses are as of: the day of the change in Europe/Berlin.
    pub on: Date,
    /// The Frist before; `null` when the device had none derived yet (it was received).
    pub before: Option<Frist>,
    /// The Frist after; `null` when the device left the books (its receipt was retracted).
    pub after: Option<Frist>,
    /// The rule version `after` was derived under.
    pub rule_version: RuleVersion,
    /// What changed it.
    pub cause: Cause,
}

impl FristChanged {
    /// Whether the device is now due earlier than before.
    pub fn earlier(&self) -> bool {
        matches!((self.due_before(), self.due_after()), (Some(b), Some(a)) if a < b)
    }

    /// Whether the device is now due later than before.
    pub fn later(&self) -> bool {
        matches!((self.due_before(), self.due_after()), (Some(b), Some(a)) if a > b)
    }

    fn due_before(&self) -> Option<Date> {
        self.before.as_ref().and_then(|f| f.due)
    }

    fn due_after(&self) -> Option<Date> {
        self.after.as_ref().and_then(|f| f.due)
    }
}

/// A device's Frist as a planner reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frist {
    /// The day the device is due: the early end, else the last usable day, else the last
    /// day of the Eichfrist; `null` without a Frist.
    pub due: Option<Date>,
    /// The last day of the Eichfrist; `null` without one.
    pub last_day: Option<Date>,
    /// The state on the event's `on`.
    pub status: Status,
}

/// Which code and which texts derived a Frist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleVersion {
    /// The nameplate release.
    pub nameplate: String,
    /// The `metering` release whose Eichfrist rule computed the § 34 dates.
    pub metering: String,
    /// MessEG as last amended.
    #[serde(rename = "MessEG")]
    pub messeg: String,
    /// MessEV as last amended.
    #[serde(rename = "MessEV")]
    pub messev: String,
    /// GM-VA SPV as of.
    #[serde(rename = "GM-VA SPV")]
    pub gm_va_spv: String,
}

impl From<nameplate_core::derivation::RuleVersion> for RuleVersion {
    fn from(v: nameplate_core::derivation::RuleVersion) -> Self {
        Self {
            nameplate: v.nameplate.to_owned(),
            metering: v.metering.to_owned(),
            messeg: v.messeg.to_owned(),
            messev: v.messev.to_owned(),
            gm_va_spv: v.gm_va_spv.to_owned(),
        }
    }
}

/// What changed a Frist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Cause {
    /// A recorded fact; its own `fact.recorded` event comes first.
    Fact {
        /// The fact's id.
        fact: Uuid,
    },
    /// A re-derivation under a new rule version, applied by the operator.
    Rederive,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_round_trips_with_every_key_present() {
        let c = FristChanged {
            device: Uuid::from_u128(1),
            number: "Z-1".into(),
            on: Date::constant(2026, 12, 7),
            before: None,
            after: Some(Frist { due: None, last_day: None, status: Status::NoFrist }),
            rule_version: nameplate_core::derivation::RULE_VERSION.into(),
            cause: Cause::Rederive,
        };
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["before"], serde_json::Value::Null);
        assert_eq!(json["after"]["due"], serde_json::Value::Null);
        assert_eq!(json["after"]["status"], "no-frist");
        assert_eq!(json["cause"], serde_json::json!({"kind": "rederive"}));
        assert_eq!(json["on"], "2026-12-07");
        assert_eq!(serde_json::from_value::<FristChanged>(json).unwrap(), c);
        assert!(!c.earlier() && !c.later());
    }
}
