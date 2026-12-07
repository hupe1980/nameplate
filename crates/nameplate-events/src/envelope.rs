//! The CloudEvents 1.0 envelope, on [`cloudevents_kit`]: built by the register, opened
//! by a receiver.
//!
//! The register sends structured mode, one event per JSON object
//! (`application/cloudevents+json`), with `datacontenttype: application/json` and the
//! type's `dataschema`. A receiver opens the body with [`open`], which checks the
//! envelope, finds the type in the catalogue, insists on the catalogue's `dataschema`
//! and decodes `data` into its payload type.
//!
//! ```
//! use nameplate_events::envelope::{self, Payload};
//! use nameplate_events::FACT_RECORDED;
//!
//! let fact = r#"{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"doc","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"}"#;
//! let event = envelope::event(
//!     &FACT_RECORDED,
//!     "0193a6f0-0000-7000-8000-000000000001",
//!     "bauart/00000000-0000-7000-8000-00000000000b",
//!     "2024-01-02T08:00:00Z",
//!     fact,
//! )?;
//! let body = envelope::to_json(&event);
//!
//! let (opened, payload) = envelope::open(&body).expect("a register event");
//! assert_eq!(opened.id(), "0193a6f0-0000-7000-8000-000000000001");
//! let Payload::FactRecorded(f) = payload else { panic!("a fact") };
//! assert_eq!(f.content.kind(), "bauart-recorded");
//! # Ok::<(), cloudevents_kit::Refusal>(())
//! ```

use core::fmt;

use cloudevents_kit::Data;
pub use cloudevents_kit::{self, Event, Refusal};

use crate::payload::{FactRecorded, FristChanged};
use crate::{EventType, FACT_RECORDED, FRIST_CHANGED, SOURCE};

/// The media type of one event in structured mode.
pub const CONTENT_TYPE: &str = "application/cloudevents+json";

/// The `datacontenttype` of every register event.
pub const DATA_CONTENT_TYPE: &str = "application/json";

/// An event of type `ty` with `data` (JSON text), checked by `cloudevents-kit`.
///
/// `time` is RFC 3339; `subject` is `device/<uuid>` or `bauart/<uuid>`.
pub fn event(ty: &EventType, id: &str, subject: &str, time: &str, data: &str) -> Result<Event, Refusal> {
    Event::builder(id, SOURCE, ty.kind)
        .subject(subject)
        .time(time)
        .datacontenttype(DATA_CONTENT_TYPE)
        .dataschema(ty.dataschema)
        .data(Data::json_text(data)?)
        .build()
}

/// The event as one JSON object: the structured-mode body.
pub fn to_json(event: &Event) -> Vec<u8> {
    cloudevents_kit::json::to_vec(event)
}

/// What a register event carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// The `data` of [`FACT_RECORDED`].
    FactRecorded(Box<FactRecorded>),
    /// The `data` of [`FRIST_CHANGED`].
    FristChanged(Box<FristChanged>),
}

/// Why a body is not a register event this crate can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// Not a valid CloudEvent.
    Envelope(Refusal),
    /// A type the catalogue does not hold.
    UnknownType(String),
    /// The `dataschema` is not the catalogue's for this type.
    Dataschema(Option<String>),
    /// `data` does not decode as the type's payload.
    Data(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Envelope(r) => write!(f, "not a CloudEvent: {r}"),
            Self::UnknownType(t) => write!(f, "not a register event type: {t}"),
            Self::Dataschema(s) => write!(f, "unexpected dataschema: {}", s.as_deref().unwrap_or("none")),
            Self::Data(e) => write!(f, "data does not match the type: {e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// Open a structured-mode body: the event and its decoded payload.
pub fn open(body: &[u8]) -> Result<(Event, Payload), OpenError> {
    let event = cloudevents_kit::json::from_slice(body).map_err(OpenError::Envelope)?;
    let ty = crate::find(event.ty()).ok_or_else(|| OpenError::UnknownType(event.ty().to_owned()))?;
    if event.dataschema() != Some(ty.dataschema) {
        return Err(OpenError::Dataschema(event.dataschema().map(str::to_owned)));
    }
    let bytes = event.data().map_or(&b"null"[..], cloudevents_kit::Data::as_bytes);
    let payload = if ty == &FACT_RECORDED {
        Payload::FactRecorded(Box::new(
            serde_json::from_slice(bytes).map_err(|e| OpenError::Data(e.to_string()))?,
        ))
    } else if ty == &FRIST_CHANGED {
        Payload::FristChanged(Box::new(
            serde_json::from_slice(bytes).map_err(|e| OpenError::Data(e.to_string()))?,
        ))
    } else {
        return Err(OpenError::UnknownType(event.ty().to_owned()));
    };
    Ok((event, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACT: &str = r#"{"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"doc","kind":"removed","device":"00000000-0000-7000-8000-0000000000a1"}"#;

    fn sample() -> Event {
        event(
            &FACT_RECORDED,
            "0193a6f0-0000-7000-8000-000000000002",
            "device/00000000-0000-7000-8000-0000000000a1",
            "2024-01-02T08:01:00Z",
            FACT,
        )
        .unwrap()
    }

    #[test]
    fn the_envelope_carries_every_attribute_a_receiver_routes_by() {
        let v: serde_json::Value = serde_json::from_slice(&to_json(&sample())).unwrap();
        assert_eq!(v["specversion"], "1.0");
        assert_eq!(v["source"], SOURCE);
        assert_eq!(v["type"], "de.nameplate.fact.recorded");
        assert_eq!(v["datacontenttype"], "application/json");
        assert_eq!(v["dataschema"], FACT_RECORDED.dataschema);
        assert_eq!(v["subject"], "device/00000000-0000-7000-8000-0000000000a1");
        assert_eq!(v["time"], "2024-01-02T08:01:00Z");
        assert_eq!(v["data"]["kind"], "removed", "data is JSON, not a string");
    }

    #[test]
    fn open_refuses_what_is_not_a_register_event() {
        let body = to_json(&sample());
        assert!(open(&body).is_ok());
        let foreign =
            String::from_utf8(body.clone()).unwrap().replace("de.nameplate.fact.recorded", "com.example.x");
        assert!(matches!(open(foreign.as_bytes()), Err(OpenError::UnknownType(_))));
        let v1 = String::from_utf8(body.clone()).unwrap().replace("/v1/", "/v2/");
        assert!(matches!(open(v1.as_bytes()), Err(OpenError::Dataschema(_))));
        let wrong = event(&FRIST_CHANGED, "1", "device/x", "2024-01-02T08:01:00Z", FACT).unwrap();
        assert!(matches!(open(&to_json(&wrong)), Err(OpenError::Data(_))));
        assert!(matches!(open(b"{}"), Err(OpenError::Envelope(_))));
    }
}
