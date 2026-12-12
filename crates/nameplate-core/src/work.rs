//! Aufträge: a committed plan's visits as work requests (TMF697 Work Order), and the
//! field's outcomes as facts.
//!
//! A work request has two halves. The asset register sends a [`Request`] per visit; the
//! field-service system answers with outcomes, each an [`Outcome`]. This module builds the
//! first and reads the second, with no I/O and no contract of its own: the service names
//! the contract it speaks, stamps it on what it sends, checks it on what it receives, and
//! freezes, sends, receives and records.
//!
//! What an outcome line reports becomes facts only where nameplate can tell it is right:
//! the removed plate must be the requested device's, the installed device's Bauart must be
//! known. Everything else is a [`Note`] for a person (constitution III); a
//! `metrology_concern` never ends a Frist by itself (constitution IX).

use std::fmt;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::plan::{Month, Reason};
use crate::query::Sparte;
use crate::register::ids::{PlaceKey, Role};
use crate::register::{Content, Fact};

/// The most lines one request carries.
pub const MAX_LINES: usize = 20;
/// The prefix of every reference nameplate makes.
pub const REFERENCE_PREFIX: &str = "nameplate:plan/";
/// The longest text kept from an outcome.
pub const MAX_TEXT: usize = 200;

// ── Requests ─────────────────────────────────────────────────────────────────

/// The `client_reference` of a visit's part: `nameplate:plan/P-7/0042`, `…/0042-2`.
pub fn reference(plan: u32, visit: u32, part: u32, parts: u32) -> String {
    if parts > 1 {
        format!("{REFERENCE_PREFIX}P-{plan}/{visit:04}-{part}")
    } else {
        format!("{REFERENCE_PREFIX}P-{plan}/{visit:04}")
    }
}

/// The contract's medium of an Anlage 7 row.
pub fn medium(row: &str) -> Option<&'static str> {
    Some(match Sparte::of(row)? {
        Sparte::Strom => "electricity",
        Sparte::Gas => "gas",
        Sparte::Wasser => "water",
        Sparte::Waerme => "heat",
    })
}

/// The contract's cause code of a plan's reason.
pub fn cause(reason: Reason) -> &'static str {
    match reason {
        Reason::Turnuswechsel => "eichfrist",
        Reason::Imsys => "rollout",
        Reason::Fernauslesung => "remote-readability",
        Reason::Wartung => "maintenance",
    }
}

/// The year of a plate marking („M19" → 2019).
pub fn marking_year(marking: &str) -> Option<i16> {
    let digits = marking.trim().strip_prefix('M')?;
    if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i16>().ok().map(|y| 2000 + y)
}

/// A member of a committed visit, as the register knows it at the commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The device.
    pub device: Uuid,
    /// The operator's device number.
    pub number: String,
    /// The plate's serial.
    pub serial: String,
    /// The DIN 43863-5 identification number.
    pub din: Option<String>,
    /// The manufacturer's FLAG.
    pub flag: String,
    /// The Bauart's designation.
    pub designation: String,
    /// The Bauart's Anlage 7 row.
    pub row: Option<String>,
    /// The plate marking („M19").
    pub marking: Option<String>,
    /// Where it is installed.
    pub place: PlaceKey,
    /// The place's building.
    pub building: Option<String>,
    /// Its deadline in the plan.
    pub deadline: Option<Date>,
}

/// A committed visit.
#[derive(Debug, Clone, Copy)]
pub struct Visit<'a> {
    /// The plan's number.
    pub plan: u32,
    /// Why.
    pub reason: Reason,
    /// Whether the plan bundles by building.
    pub bundle: bool,
    /// The visit's number.
    pub n: u32,
    /// Its month; a visit that did not fit takes `fallback`.
    pub month: Option<Month>,
    /// The month a visit that did not fit is asked for: the plan's last.
    pub fallback: Month,
    /// Its members, in plan order.
    pub members: &'a [Member],
}

/// The site of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Site {
    /// The building key, or the place key.
    pub id: String,
    /// The MeLo, when every line shares one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metering_point: Option<String>,
}

/// Why the work is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cause {
    /// The contract's code.
    pub code: &'static str,
    /// The plan, `P-7`.
    pub plan: String,
}

/// A device as the register knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    /// The operator's device number.
    pub number: String,
    /// The plate's serial.
    pub serial: String,
    /// The DIN 43863-5 identification number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identification: Option<String>,
    /// The FLAG.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// The Bauart's designation.
    pub model: String,
    /// The year of the marking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marking_year: Option<i16>,
}

/// What to install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Install {
    /// A class the replacement must meet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<&'static str>,
    /// A model (the same type again).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// One device task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequestLine {
    /// `1` … `20`.
    pub id: String,
    /// `exchange` or `inspect`.
    pub kind: &'static str,
    /// `electricity`, `gas`, `water`, `heat`.
    pub medium: &'static str,
    /// The line's MeLo, where it differs from the site's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metering_point: Option<String>,
    /// The device.
    pub device: Device,
    /// What goes in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<Install>,
}

/// A work request: one part of one visit. No address: the register keeps none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Request {
    /// [`reference()`].
    pub client_reference: String,
    /// Where.
    pub site: Site,
    /// Why.
    pub cause: Cause,
    /// The first day the work may be done.
    pub earliest_date: Date,
    /// The last day.
    pub due_date: Date,
    /// The device tasks.
    pub lines: Vec<RequestLine>,
}

/// A request and the devices its lines name, in line order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The part, from 1.
    pub part: u32,
    /// The document.
    pub request: Request,
    /// `(line id, device)`.
    pub lines: Vec<(String, Uuid)>,
}

/// A visit's requests, and the members left out because their Bauart has no Anlage 7
/// row (no medium the contract knows).
pub fn requests(visit: &Visit<'_>) -> (Vec<Built>, Vec<Uuid>) {
    let (members, left_out): (Vec<&Member>, Vec<&Member>) =
        visit.members.iter().partition(|m| m.row.as_deref().and_then(medium).is_some());
    let left_out = left_out.iter().map(|m| m.device).collect();
    let chunks: Vec<&[&Member]> = members.chunks(MAX_LINES).collect();
    let parts = u32::try_from(chunks.len()).unwrap_or(u32::MAX);
    let month = visit.month.unwrap_or(visit.fallback);
    let built = chunks
        .iter()
        .zip(1u32..)
        .map(|(chunk, part)| {
            let request = request(visit, chunk, month, reference(visit.plan, visit.n, part, parts));
            let lines =
                request.lines.iter().map(|l| l.id.clone()).zip(chunk.iter().map(|m| m.device)).collect();
            Built { part, request, lines }
        })
        .collect();
    (built, left_out)
}

fn melo(place: &PlaceKey) -> Option<String> {
    match place {
        PlaceKey::Melo(m) => Some(m.to_string()),
        PlaceKey::Site(_) => None,
    }
}

fn request(visit: &Visit<'_>, members: &[&Member], month: Month, client_reference: String) -> Request {
    let first = members.first().copied();
    let building = first.and_then(|m| m.building.clone()).filter(|_| visit.bundle);
    let site_id = building.unwrap_or_else(|| first.map(|m| m.place.to_string()).unwrap_or_default());
    let melos: Vec<Option<String>> = members.iter().map(|m| melo(&m.place)).collect();
    let shared = melos.first().cloned().flatten().filter(|f| melos.iter().all(|m| m.as_deref() == Some(f)));
    let kind = if visit.reason == Reason::Wartung { "inspect" } else { "exchange" };
    let install = |m: &Member| match visit.reason {
        Reason::Wartung => None,
        Reason::Imsys => Some(Install { class: Some("iMSys"), model: None }),
        Reason::Fernauslesung => Some(Install { class: Some("fernauslesbar"), model: None }),
        Reason::Turnuswechsel => Some(Install { class: None, model: Some(m.designation.clone()) }),
    };
    let lines = members
        .iter()
        .zip(melos)
        .enumerate()
        .map(|(i, (m, own))| RequestLine {
            id: (i + 1).to_string(),
            kind,
            medium: m.row.as_deref().and_then(medium).unwrap_or("electricity"),
            metering_point: own.filter(|o| shared.as_deref() != Some(o)),
            device: Device {
                number: m.number.clone(),
                serial: m.serial.clone(),
                identification: m.din.clone(),
                manufacturer: Some(m.flag.clone())
                    .filter(|f| f.len() == 3 && f.bytes().all(|b| b.is_ascii_uppercase())),
                model: m.designation.clone(),
                marking_year: m.marking.as_deref().and_then(marking_year),
            },
            install: install(m),
        })
        .collect();
    let due = members.iter().filter_map(|m| m.deadline).min().unwrap_or_else(|| month.last());
    Request {
        client_reference,
        site: Site { id: site_id, metering_point: shared },
        cause: Cause { code: cause(visit.reason), plan: format!("P-{}", visit.plan) },
        earliest_date: month.first(),
        due_date: due,
        lines,
    }
}

// ── Outcomes ─────────────────────────────────────────────────────────────────

/// TMF697 `WorkOrderStateType`, and nameplate's own `ready`, `sent`, `withdrawn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Built, not yet sent (nameplate's).
    Ready,
    /// The endpoint took it (nameplate's).
    Sent,
    /// Withdrawn before it was sent (nameplate's).
    Withdrawn,
    /// Received and checked for form.
    Acknowledged,
    /// Refused before work began.
    Rejected,
    /// Waiting.
    Pending,
    /// Held.
    Held,
    /// Being carried out.
    InProgress,
    /// Finished, every line done.
    Completed,
    /// Finished, some lines done and some failed.
    Partial,
    /// Finished, every line failed.
    Failed,
    /// Withdrawn by the requester.
    Cancelled,
}

impl State {
    /// Every state.
    pub const ALL: [Self; 12] = [
        Self::Ready,
        Self::Sent,
        Self::Withdrawn,
        Self::Acknowledged,
        Self::Rejected,
        Self::Pending,
        Self::Held,
        Self::InProgress,
        Self::Completed,
        Self::Partial,
        Self::Failed,
        Self::Cancelled,
    ];

    /// The wire word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Sent => "sent",
            Self::Withdrawn => "withdrawn",
            Self::Acknowledged => "acknowledged",
            Self::Rejected => "rejected",
            Self::Pending => "pending",
            Self::Held => "held",
            Self::InProgress => "inProgress",
            Self::Completed => "completed",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// The state for a wire word.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// In German, for the desk and the command line.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "bereit",
            Self::Sent => "gesendet",
            Self::Withdrawn => "zurückgezogen",
            Self::Acknowledged => "angenommen",
            Self::Rejected => "abgelehnt",
            Self::Pending => "wartet",
            Self::Held => "angehalten",
            Self::InProgress => "in Arbeit",
            Self::Completed => "erledigt",
            Self::Partial => "teilweise erledigt",
            Self::Failed => "gescheitert",
            Self::Cancelled => "storniert",
        }
    }

    /// Nothing follows it.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Withdrawn
                | Self::Rejected
                | Self::Completed
                | Self::Partial
                | Self::Failed
                | Self::Cancelled
        )
    }

    /// Whether an outcome in state `to` at `to_at` replaces the current state `self` reached
    /// at `at` (SR-002): never from a terminal state, never with an older time.
    pub fn yields_to(self, at: Option<Timestamp>, to: Self, to_at: Timestamp) -> bool {
        !self.is_terminal() && at.is_none_or(|a| to_at >= a) && to != self
    }

    fn is_outcome(self) -> bool {
        !matches!(self, Self::Ready | Self::Sent | Self::Withdrawn)
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The field's own id for the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkOrder {
    /// Its id.
    pub id: String,
}

/// Why a state was reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhyState {
    /// The contract's code.
    pub code: String,
    /// A sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Where the code comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codelist: Option<String>,
}

/// A reading; validated, never kept (SR-009).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    /// OBIS code.
    pub obis: String,
    /// An exact decimal.
    pub value: String,
    /// The unit.
    pub unit: String,
    /// When.
    pub at: String,
}

/// A device as found on its plate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found {
    /// The operator's device number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The plate's serial.
    pub serial: String,
    /// The DIN 43863-5 identification number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identification: Option<String>,
    /// The FLAG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// The type designation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// The year of the marking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking_year: Option<i16>,
    /// Readings: checked, then dropped.
    #[serde(default, skip_serializing)]
    pub readings: Vec<Reading>,
    /// Whether the seals were intact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seals_intact: Option<bool>,
}

/// A capture the field keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// What it shows.
    pub kind: String,
    /// Where the field serves it.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `sha256:…`.
    pub digest: String,
}

/// A broken seal or an intervention.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Concern {
    /// `seal-broken`, `intervention-visible`, `other`.
    pub code: String,
}

/// One line's outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeLine {
    /// The request's line id.
    pub id: String,
    /// Its state.
    pub state: State,
    /// The day it was done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_on: Option<Date>,
    /// The device taken out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Found>,
    /// The device put in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<Found>,
    /// Captures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
    /// A metrology concern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrology_concern: Option<Concern>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<WhyState>,
}

/// The `data` of an outcome event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    /// The contract the sender names; the receiving service checks it.
    pub profile: String,
    /// The request's reference.
    pub client_reference: String,
    /// The field's work order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_order: Option<WorkOrder>,
    /// The state of the whole.
    pub state: State,
    /// Each line's outcome.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<OutcomeLine>,
    /// The firm, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firm: Option<String>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<WhyState>,
    /// When the field reached the state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Timestamp>,
    /// The producer's extensions: accepted, not kept.
    #[serde(default, skip_serializing)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Why an outcome is not one nameplate takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    /// Where, as a JSON Pointer.
    pub path: String,
    /// What, in German.
    pub message: String,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for Invalid {}

const REASON_CODES: [&str; 8] = [
    "request.invalid",
    "request.refused",
    "access.denied",
    "device.not-found",
    "device.mismatch",
    "market.pending",
    "withdrawn",
    "other",
];
const LINE_STATES: [State; 8] = [
    State::Acknowledged,
    State::Rejected,
    State::Pending,
    State::Held,
    State::InProgress,
    State::Completed,
    State::Failed,
    State::Cancelled,
];
const UNITS: [&str; 7] = ["kWh", "MWh", "m3", "Wh", "kvarh", "GJ", "MJ"];
const EVIDENCE: [&str; 4] = ["plate-photo", "seal-photo", "reading-photo", "shipping-label"];
const CONCERNS: [&str; 3] = ["seal-broken", "intervention-visible", "other"];

fn bad(path: impl Into<String>, message: impl Into<String>) -> Invalid {
    Invalid { path: path.into(), message: message.into() }
}

fn text(path: &str, s: &str, max: usize) -> Result<(), Invalid> {
    if s.trim().is_empty() || s.chars().count() > max {
        return Err(bad(path, format!("leer oder länger als {max} Zeichen")));
    }
    Ok(())
}

fn printable_ascii(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| (b' '..=b'~').contains(&b)) && s.trim() == s
}

/// Whether `s` is a DIN 43863-5 identification number as written on the wire: 14
/// characters, upper case, the production block `00`–`FE` in hex (§ 2.3).
pub fn is_identification(s: &str) -> bool {
    crate::register::ids::DinNumber::parse(s, "identification").is_ok_and(|d| d.to_string() == s)
}

fn decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = s.split_once('.').map_or((s, None), |(i, f)| (i, Some(f)));
    s.len() <= 32
        && !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && (int == "0" || !int.starts_with('0'))
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

fn obis(s: &str) -> bool {
    let n = |p: &str| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit());
    let (main, tail) = s.split_once('*').map_or((s, None), |(m, t)| (m, Some(t)));
    let Some((a, rest)) = main.split_once('-') else { return false };
    let Some((b, rest)) = rest.split_once(':') else { return false };
    let parts: Vec<&str> = rest.split('.').collect();
    n(a) && n(b) && parts.len() == 3 && parts.iter().all(|p| n(p)) && tail.is_none_or(n)
}

fn found(path: &str, f: &Found) -> Result<(), Invalid> {
    if let Some(n) = &f.number {
        text(&format!("{path}/number"), n, 64)?;
    }
    text(&format!("{path}/serial"), &f.serial, 64)?;
    if let Some(i) = &f.identification
        && !is_identification(i)
    {
        return Err(bad(format!("{path}/identification"), "keine Identifikationsnummer nach DIN 43863-5"));
    }
    if let Some(m) = &f.manufacturer
        && !(m.len() == 3 && m.bytes().all(|b| b.is_ascii_uppercase()))
    {
        return Err(bad(format!("{path}/manufacturer"), "kein FLAG-Kürzel aus drei Großbuchstaben"));
    }
    if let Some(m) = &f.model {
        text(&format!("{path}/model"), m, 128)?;
    }
    if let Some(a) = &f.approval {
        text(&format!("{path}/approval"), a, 64)?;
    }
    if let Some(y) = f.marking_year
        && !(1900..=2100).contains(&y)
    {
        return Err(bad(format!("{path}/marking_year"), "kein Jahr zwischen 1900 und 2100"));
    }
    for (i, r) in f.readings.iter().enumerate() {
        let p = format!("{path}/readings/{i}");
        if !obis(&r.obis) || !decimal(&r.value) || !UNITS.contains(&r.unit.as_str()) || !r.at.ends_with('Z') {
            return Err(bad(
                p,
                "kein Zählerstand nach dem Vertrag (OBIS, Dezimalzahl als Text, Einheit, UTC)",
            ));
        }
        r.at.parse::<Timestamp>().map_err(|_| bad(format!("{path}/readings/{i}/at"), "kein Zeitpunkt"))?;
    }
    Ok(())
}

fn why(path: &str, w: &WhyState) -> Result<(), Invalid> {
    if !REASON_CODES.contains(&w.code.as_str()) {
        return Err(bad(format!("{path}/code"), "kein Grund des Vertrags"));
    }
    if let Some(t) = &w.text {
        text(&format!("{path}/text"), t, MAX_TEXT)?;
    }
    if let Some(c) = &w.codelist {
        text(&format!("{path}/codelist"), c, 64)?;
    }
    Ok(())
}

impl Outcome {
    /// Read an outcome and check the rules of a work order's outcome; the profile is the
    /// receiving service's to check.
    pub fn parse(data: &[u8]) -> Result<Self, Invalid> {
        let o: Self = serde_json::from_slice(data)
            .map_err(|e| bad("", format!("kein Arbeitsauftrag nach TMF697: {e}")))?;
        o.validate()?;
        Ok(o)
    }

    /// The rules serde cannot state (SR-010).
    pub fn validate(&self) -> Result<(), Invalid> {
        if !printable_ascii(&self.profile) {
            return Err(bad("/profile", "kein Profilname"));
        }
        if !printable_ascii(&self.client_reference) {
            return Err(bad("/client_reference", "keine Referenz (1–128 druckbare ASCII-Zeichen)"));
        }
        if !self.state.is_outcome() {
            return Err(bad("/state", "kein Zustand nach TMF697"));
        }
        if let Some(w) = &self.work_order {
            text("/work_order/id", &w.id, 128)?;
        }
        if let Some(f) = &self.firm {
            text("/firm", f, 128)?;
        }
        if let Some(r) = &self.reason {
            why("/reason", r)?;
        }
        if matches!(
            self.state,
            State::Rejected | State::Failed | State::Partial | State::Cancelled | State::Held
        ) && self.reason.is_none()
        {
            return Err(bad("/reason", "fehlt für diesen Zustand"));
        }
        if matches!(self.state, State::Completed | State::Partial) && self.lines.is_empty() {
            return Err(bad("/lines", "fehlt für einen abgeschlossenen Auftrag"));
        }
        if self.lines.len() > MAX_LINES {
            return Err(bad("/lines", format!("mehr als {MAX_LINES} Zeilen")));
        }
        for (i, l) in self.lines.iter().enumerate() {
            let p = format!("/lines/{i}");
            text(&format!("{p}/id"), &l.id, 64)?;
            if !LINE_STATES.contains(&l.state) {
                return Err(bad(format!("{p}/state"), "kein Zustand einer Zeile"));
            }
            if l.state == State::Completed && l.done_on.is_none() {
                return Err(bad(format!("{p}/done_on"), "fehlt für eine erledigte Zeile"));
            }
            if matches!(l.state, State::Rejected | State::Failed | State::Held | State::Cancelled)
                && l.reason.is_none()
            {
                return Err(bad(format!("{p}/reason"), "fehlt für diesen Zustand"));
            }
            if let Some(r) = &l.reason {
                why(&format!("{p}/reason"), r)?;
            }
            if let Some(f) = &l.removed {
                found(&format!("{p}/removed"), f)?;
            }
            if let Some(f) = &l.installed {
                found(&format!("{p}/installed"), f)?;
            }
            for (j, e) in l.evidence.iter().enumerate() {
                let digest = e.digest.strip_prefix("sha256:").unwrap_or_default();
                if !EVIDENCE.contains(&e.kind.as_str())
                    || e.reference.len() > 512
                    || !e.reference.contains(':')
                    || digest.len() != 64
                    || !digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(bad(format!("{p}/evidence/{j}"), "kein Beleg nach dem Vertrag"));
                }
            }
            if let Some(c) = &l.metrology_concern
                && !CONCERNS.contains(&c.code.as_str())
            {
                return Err(bad(format!("{p}/metrology_concern/code"), "kein Hinweis des Vertrags"));
            }
        }
        Ok(())
    }

    /// The outcome as nameplate keeps it: without readings and extensions (SR-009), every
    /// text without control characters (SR-010).
    pub fn kept(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        clean(&mut v);
        v
    }

    /// The reason as one line for a person: „access.denied: Niemand zu Hause".
    pub fn reason_text(&self) -> Option<String> {
        self.reason.as_ref().map(why_text)
    }
}

/// A reason as one line, control characters removed.
pub fn why_text(w: &WhyState) -> String {
    let t = w.text.as_deref().map(sanitize).map(|t| format!(": {t}")).unwrap_or_default();
    format!("{}{t}", w.code)
}

/// Control characters replaced by spaces, bounded to [`MAX_TEXT`] characters.
pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect()
}

fn clean(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) => *s = sanitize(s),
        serde_json::Value::Array(a) => a.iter_mut().for_each(clean),
        serde_json::Value::Object(o) => o.values_mut().for_each(clean),
        _ => {}
    }
}

// ── Applying a line ──────────────────────────────────────────────────────────

/// What a line left for a person (FR-019).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The code.
    pub code: String,
    /// What, in German.
    pub text: String,
}

impl Note {
    fn new(code: &str, text: impl Into<String>) -> Self {
        Self { code: code.to_owned(), text: sanitize(&text.into()) }
    }
}

/// The codes a [`Note`] carries.
pub const NOTE_CODES: [&str; 7] = [
    "plate-differs",
    "bauart-unknown",
    "number-assumed",
    "metrology-concern",
    "marking-differs",
    "line-unknown",
    "not-recorded",
];

/// The requested device as the register knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requested {
    /// The device.
    pub device: Uuid,
    /// Its serial.
    pub serial: String,
    /// Its DIN number.
    pub din: Option<String>,
    /// Its FLAG.
    pub flag: String,
    /// Its marking.
    pub marking: Option<String>,
    /// The line's place.
    pub place: PlaceKey,
    /// The device's role there at the commit; its replacement takes the same role.
    pub role: Role,
    /// The place's building.
    pub building: Option<String>,
}

/// What the register holds that an installed plate is matched against.
pub trait Register {
    /// Bauarten with this approval.
    fn by_approval(&self, approval: &str) -> Vec<Uuid>;
    /// Bauarten with this FLAG and designation.
    fn by_designation(&self, flag: &str, designation: &str) -> Vec<Uuid>;
    /// A device by FLAG and serial.
    fn device(&self, flag: &str, serial: &str) -> Option<Uuid>;
    /// Whether a device number is taken by a device on the books.
    fn number_taken(&self, number: &str) -> bool;
}

/// What one completed line becomes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    /// Facts, in the order they are recorded.
    pub facts: Vec<Fact>,
    /// Notes for a person.
    pub notes: Vec<Note>,
}

/// A fact id that is the same for the same request, line and role (R6): UUID version 8
/// from SHA-256.
pub fn fact_id(reference: &str, line: &str, role: &str) -> Uuid {
    let hash = Sha256::digest(format!("work/{reference}/{line}/{role}").as_bytes());
    let mut b = [0u8; 16];
    b.iter_mut().zip(hash.iter()).for_each(|(d, s)| *d = *s);
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_uppercase).collect()
}

/// Whether a reported plate is the requested device (R7).
pub fn plate_matches(r: &Requested, f: &Found) -> bool {
    let flag_ok = f.manufacturer.as_deref().is_none_or(|m| m == r.flag);
    let by_din = matches!((&f.identification, &r.din), (Some(a), Some(b)) if norm(a) == norm(b));
    flag_ok && (by_din || norm(&f.serial) == norm(&r.serial))
}

/// A completed line's facts and notes. `at` is the record time of the first fact; each
/// later one is a microsecond after. The caller records them all or none.
#[allow(clippy::too_many_lines)]
pub fn apply(
    reference: &str,
    requested: &Requested,
    line: &OutcomeLine,
    register: &impl Register,
    at: Timestamp,
) -> Applied {
    let mut out = Applied::default();
    if let Some(c) = &line.metrology_concern {
        out.notes.push(Note::new(
            "metrology-concern",
            format!(
                "Das Feld meldet „{}“ (MessEG § 37 Abs. 2). Die Eichfrist ändert sich erst, wenn jemand das vorzeitige Ende erfasst.",
                c.code
            ),
        ));
    }
    if line.state != State::Completed {
        return out;
    }
    let Some(day) = line.done_on else { return out };
    let source = format!("work:{reference}");
    let mut tick = 0i64;
    let mut fact = |role: &str, content: Content| {
        let recorded_at = at.saturating_add(jiff::SignedDuration::from_micros(tick)).unwrap_or(at);
        tick += 1;
        Fact {
            id: fact_id(reference, &line.id, role),
            recorded_at,
            effective: day,
            source: source.clone(),
            content,
        }
    };
    if let Some(removed) = &line.removed {
        if plate_matches(requested, removed) {
            if let (Some(y), Some(m)) =
                (removed.marking_year, requested.marking.as_deref().and_then(marking_year))
                && y != m
            {
                out.notes.push(Note::new(
                    "marking-differs",
                    format!("Kennzeichnung laut Feld {y}, im Register {m}."),
                ));
            }
            out.facts.push(fact("removed", Content::Removed { device: requested.device }));
        } else {
            out.notes.push(Note::new(
                "plate-differs",
                format!(
                    "Ausgebaut gemeldet: {} {}; angefragt: {} {}. Nichts erfasst.",
                    removed.manufacturer.as_deref().unwrap_or("?"),
                    removed.identification.as_deref().unwrap_or(&removed.serial),
                    requested.flag,
                    requested.din.as_deref().unwrap_or(&requested.serial)
                ),
            ));
            return out;
        }
    }
    let Some(installed) = &line.installed else { return out };
    let flag = installed.manufacturer.clone().unwrap_or_else(|| requested.flag.clone());
    let device = if let Some(known) = register.device(&flag, &installed.serial) {
        known
    } else {
        let mut bauarten = installed.approval.as_deref().map(|a| register.by_approval(a)).unwrap_or_default();
        if bauarten.is_empty()
            && let Some(m) = &installed.model
        {
            bauarten = register.by_designation(&flag, m);
        }
        let [bauart] = bauarten[..] else {
            out.notes.push(Note::new(
                "bauart-unknown",
                format!(
                    "Eingebaut: {flag} {} (Zulassung {}). Diese Bauart ist {}. Bauart erfassen, dann die Zeile erneut anwenden.",
                    installed.model.as_deref().unwrap_or("ohne Typ"),
                    installed.approval.as_deref().unwrap_or("–"),
                    if bauarten.is_empty() { "nicht erfasst" } else { "mehrdeutig" }
                ),
            ));
            return out;
        };
        let number = match &installed.number {
            Some(n) if !register.number_taken(n) => n.clone(),
            given => {
                let assumed = format!("{flag}-{}", installed.serial);
                out.notes.push(Note::new(
                    "number-assumed",
                    match given {
                        Some(n) => {
                            format!("Die Gerätenummer {n} ist vergeben; erfasst als {assumed}. Bitte prüfen.")
                        }
                        None => format!("Ohne Gerätenummer gemeldet; erfasst als {assumed}. Bitte prüfen."),
                    },
                ));
                assumed
            }
        };
        let id = fact_id(reference, &line.id, "device");
        out.facts.push(fact(
            "received",
            Content::DeviceReceived {
                device: id,
                bauart,
                serial: installed.serial.clone(),
                number,
                din: installed.identification.clone(),
                marking: installed.marking_year.map(|y| format!("M{:02}", y.rem_euclid(100))),
                verified: None,
                placed_on_market: None,
                external_ids: Vec::new(),
            },
        ));
        id
    };
    out.facts.push(fact(
        "installed",
        Content::Installed {
            device,
            place: requested.place.clone(),
            role: requested.role,
            building: requested.building.clone(),
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn member(
        n: u32,
        place: &str,
        building: Option<&str>,
        row: Option<&str>,
        deadline: Option<&str>,
    ) -> Member {
        Member {
            device: Uuid::from_u128(u128::from(n)),
            number: format!("Z-{n}"),
            serial: format!("{n:08}"),
            din: Some(format!("1EMH00{n:08}")),
            flag: "EMH".into(),
            designation: "eHZ".into(),
            row: row.map(str::to_owned),
            marking: Some("M19".into()),
            place: PlaceKey::parse(place, "place").unwrap(),
            building: building.map(str::to_owned),
            deadline: deadline.map(|d| d.parse().unwrap()),
        }
    }

    const MELO_A: &str = "DE0001234567890000000000000012345";
    const MELO_B: &str = "DE0001234567890000000000000067890";

    fn visit(members: &[Member], reason: Reason) -> Visit<'_> {
        Visit {
            plan: 7,
            reason,
            bundle: true,
            n: 42,
            month: Month::parse("2027-03"),
            fallback: Month::parse("2028-12").unwrap(),
            members,
        }
    }

    #[test]
    fn a_bundled_visit_names_the_building_and_each_line_its_own_place() {
        let ms = [
            member(1, MELO_A, Some("AO-7"), Some("6.1"), Some("2027-12-31")),
            member(2, MELO_B, Some("AO-7"), Some("5.5.1"), Some("2028-06-30")),
        ];
        let (built, left) = requests(&visit(&ms, Reason::Turnuswechsel));
        assert_eq!(left, Vec::<Uuid>::new());
        let [b] = &built[..] else { panic!("one request") };
        let r = &b.request;
        assert_eq!(r.client_reference, "nameplate:plan/P-7/0042");
        assert_eq!(r.site, Site { id: "AO-7".into(), metering_point: None });
        assert_eq!(r.cause, Cause { code: "eichfrist", plan: "P-7".into() });
        assert_eq!(r.earliest_date.to_string(), "2027-03-01");
        assert_eq!(r.due_date.to_string(), "2027-12-31");
        assert_eq!(r.lines[0].metering_point.as_deref(), Some(MELO_A));
        assert_eq!(r.lines[1].metering_point.as_deref(), Some(MELO_B));
        assert_eq!((r.lines[0].medium, r.lines[1].medium), ("electricity", "water"));
        assert_eq!(r.lines[0].install, Some(Install { class: None, model: Some("eHZ".into()) }));
        assert_eq!(r.lines[0].device.marking_year, Some(2019));
        let json = serde_json::to_value(r).unwrap();
        assert!(json["site"].get("address").is_none(), "no address, ever");
    }

    #[test]
    fn one_melo_goes_on_the_site_and_an_inspection_installs_nothing() {
        let ms = [member(1, MELO_A, None, Some("6.1"), None)];
        let (built, _) = requests(&visit(&ms, Reason::Wartung));
        let r = &built[0].request;
        assert_eq!(r.site, Site { id: MELO_A.into(), metering_point: Some(MELO_A.into()) });
        assert_eq!(r.lines[0].metering_point, None);
        assert_eq!((r.lines[0].kind, r.lines[0].install.as_ref()), ("inspect", None));
        assert_eq!(r.due_date.to_string(), "2027-03-31", "no deadline: the month's last day");
        assert_eq!(r.cause.code, "maintenance");
    }

    #[test]
    fn imsys_installs_the_class_and_large_visits_split_into_parts() {
        let ms: Vec<Member> = (1..=45).map(|n| member(n, MELO_A, Some("AO-1"), Some("6.1"), None)).collect();
        let (built, _) = requests(&visit(&ms, Reason::Imsys));
        let sizes: Vec<usize> = built.iter().map(|b| b.request.lines.len()).collect();
        assert_eq!(sizes, [20, 20, 5]);
        let refs: Vec<&str> = built.iter().map(|b| b.request.client_reference.as_str()).collect();
        assert_eq!(
            refs,
            ["nameplate:plan/P-7/0042-1", "nameplate:plan/P-7/0042-2", "nameplate:plan/P-7/0042-3"]
        );
        assert_eq!(built[0].request.lines[0].install, Some(Install { class: Some("iMSys"), model: None }));
        assert_eq!(built[0].request.cause.code, "rollout");
        assert_eq!(built[2].lines[4].1, Uuid::from_u128(45));
    }

    #[test]
    fn a_member_without_a_row_is_left_out_and_an_unfit_visit_takes_the_fallback() {
        let ms = [member(1, MELO_A, None, None, None), member(2, MELO_A, None, Some("6.1"), None)];
        let mut v = visit(&ms, Reason::Turnuswechsel);
        v.month = None;
        let (built, left) = requests(&v);
        assert_eq!(left, [Uuid::from_u128(1)]);
        assert_eq!(built[0].request.lines.len(), 1);
        assert_eq!(built[0].request.earliest_date.to_string(), "2028-12-01");
    }

    #[test]
    fn states_move_only_forward() {
        let t = |s: &str| s.parse::<Timestamp>().unwrap();
        assert!(State::Sent.yields_to(None, State::InProgress, t("2027-03-01T08:00:00Z")));
        assert!(!State::Completed.yields_to(None, State::InProgress, t("2027-03-01T08:00:00Z")));
        assert!(!State::InProgress.yields_to(
            Some(t("2027-03-02T08:00:00Z")),
            State::Acknowledged,
            t("2027-03-01T08:00:00Z")
        ));
        assert_eq!(State::parse("inProgress"), Some(State::InProgress));
    }

    /// An outcome of two exchanged lines, the second with a broken seal.
    const EXAMPLE: &str = r#"{"profile": "test@1", "client_reference": "nameplate:plan/P-7/0042",
      "work_order": {"id": "job-2026-11873"}, "state": "completed", "firm": "firm-1",
      "at": "2027-03-04T09:30:00Z", "lines": [
      {"id": "1", "state": "completed", "done_on": "2027-03-04",
       "removed": {"number": "Z-100233", "serial": "12345678", "identification": "1EMH0012345678",
                   "manufacturer": "EMH", "marking_year": 2019, "seals_intact": true,
                   "readings": [{"obis": "1-0:1.8.0", "value": "18342.7", "unit": "kWh", "at": "2027-03-04T08:41:00Z"}]},
       "installed": {"serial": "60098765", "identification": "1ESY1160098765", "manufacturer": "ESY",
                     "approval": "DE-16-MI003-PTB012", "marking_year": 2026}},
      {"id": "2", "state": "completed", "done_on": "2027-03-04",
       "removed": {"serial": "71234567", "manufacturer": "ITF", "marking_year": 2020, "seals_intact": false},
       "installed": {"serial": "71998877", "manufacturer": "ITF", "marking_year": 2026},
       "metrology_concern": {"code": "seal-broken"}}]}"#;

    #[test]
    fn an_outcome_reads_and_is_kept_without_readings() {
        let o = Outcome::parse(EXAMPLE.as_bytes()).unwrap();
        assert_eq!(o.state, State::Completed);
        assert_eq!(o.lines.len(), 2);
        let kept = o.kept().to_string();
        assert!(!kept.contains("readings") && !kept.contains("18342.7"), "{kept}");
    }

    #[test]
    fn the_outcome_rules_hold() {
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["state"] = "failed".into();
        assert_eq!(Outcome::parse(v.to_string().as_bytes()).unwrap_err().path, "/reason");
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["lines"][0].as_object_mut().unwrap().remove("done_on");
        assert_eq!(Outcome::parse(v.to_string().as_bytes()).unwrap_err().path, "/lines/0/done_on");
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["lines"][0]["removed"]["readings"][0]["value"] = "1.5e3".into();
        assert!(Outcome::parse(v.to_string().as_bytes()).is_err());
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["surprise"] = 1.into();
        assert!(Outcome::parse(v.to_string().as_bytes()).is_err(), "closed");
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["state"] = "ready".into();
        assert_eq!(Outcome::parse(v.to_string().as_bytes()).unwrap_err().path, "/state");
        let mut v: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        v["lines"][0]["installed"]["identification"] = "1ESY1Ff0098765".into();
        assert_eq!(
            Outcome::parse(v.to_string().as_bytes()).unwrap_err().path,
            "/lines/0/installed/identification",
            "lower case is not the wire form"
        );
    }

    #[test]
    fn control_characters_never_reach_a_kept_text() {
        let w = WhyState { code: "other".into(), text: Some("a\u{1b}[31mb\nc".into()), codelist: None };
        assert_eq!(why_text(&w), "other: a [31mb c");
    }

    #[derive(Default)]
    struct Reg {
        approvals: HashMap<String, Vec<Uuid>>,
        devices: HashMap<(String, String), Uuid>,
        numbers: Vec<String>,
    }

    impl Register for Reg {
        fn by_approval(&self, a: &str) -> Vec<Uuid> {
            self.approvals.get(a).cloned().unwrap_or_default()
        }
        fn by_designation(&self, _: &str, _: &str) -> Vec<Uuid> {
            Vec::new()
        }
        fn device(&self, f: &str, s: &str) -> Option<Uuid> {
            self.devices.get(&(f.to_owned(), s.to_owned())).copied()
        }
        fn number_taken(&self, n: &str) -> bool {
            self.numbers.iter().any(|x| x == n)
        }
    }

    fn requested() -> Requested {
        Requested {
            device: Uuid::from_u128(1),
            serial: "12345678".into(),
            din: Some("1EMH0012345678".into()),
            flag: "EMH".into(),
            marking: Some("M19".into()),
            place: PlaceKey::parse(MELO_A, "p").unwrap(),
            role: Role::Meter,
            building: Some("AO-7".into()),
        }
    }

    fn line0() -> OutcomeLine {
        Outcome::parse(EXAMPLE.as_bytes()).unwrap().lines[0].clone()
    }

    fn at() -> Timestamp {
        "2027-03-04T10:00:00Z".parse().unwrap()
    }

    #[test]
    fn a_completed_exchange_is_removed_received_and_installed() {
        let mut reg = Reg::default();
        reg.approvals.insert("DE-16-MI003-PTB012".into(), vec![Uuid::from_u128(99)]);
        let a = apply("nameplate:plan/P-7/0042", &requested(), &line0(), &reg, at());
        assert!(a.notes.iter().all(|n| n.code == "number-assumed"), "{:?}", a.notes);
        let kinds: Vec<&str> = a.facts.iter().map(|f| f.content.kind()).collect();
        assert_eq!(kinds, ["removed", "device-received", "installed"]);
        assert!(a.facts.iter().all(|f| f.source == "work:nameplate:plan/P-7/0042"));
        assert!(a.facts.iter().all(|f| f.effective.to_string() == "2027-03-04"));
        assert!(a.facts.windows(2).all(|w| w[0].recorded_at < w[1].recorded_at));
        let again = apply("nameplate:plan/P-7/0042", &requested(), &line0(), &reg, at());
        assert_eq!(
            a.facts.iter().map(|f| f.id).collect::<Vec<_>>(),
            again.facts.iter().map(|f| f.id).collect::<Vec<_>>(),
            "the same line gives the same ids"
        );
        let Content::DeviceReceived { number, marking, .. } = &a.facts[1].content else { panic!() };
        assert_eq!((number.as_str(), marking.as_deref()), ("ESY-60098765", Some("M26")));
    }

    #[test]
    fn a_plate_that_differs_records_nothing() {
        let mut line = line0();
        line.removed.as_mut().unwrap().serial = "99999999".into();
        line.removed.as_mut().unwrap().identification = None;
        let a = apply("r", &requested(), &line, &Reg::default(), at());
        assert_eq!(a.facts, []);
        assert_eq!(a.notes[0].code, "plate-differs");
    }

    #[test]
    fn an_unknown_bauart_removes_but_does_not_install() {
        let a = apply("r", &requested(), &line0(), &Reg::default(), at());
        let kinds: Vec<&str> = a.facts.iter().map(|f| f.content.kind()).collect();
        assert_eq!(kinds, ["removed"]);
        assert_eq!(a.notes[0].code, "bauart-unknown");
    }

    #[test]
    fn a_known_new_device_is_only_installed() {
        let mut reg = Reg::default();
        reg.devices.insert(("ESY".into(), "60098765".into()), Uuid::from_u128(5));
        let a = apply("r", &requested(), &line0(), &reg, at());
        let kinds: Vec<&str> = a.facts.iter().map(|f| f.content.kind()).collect();
        assert_eq!(kinds, ["removed", "installed"]);
        assert_eq!(a.notes, []);
    }

    #[test]
    fn a_concern_is_a_note_never_an_early_end() {
        let mut line = line0();
        line.metrology_concern = Some(Concern { code: "seal-broken".into() });
        line.state = State::InProgress;
        let a = apply("r", &requested(), &line, &Reg::default(), at());
        assert_eq!(a.facts, []);
        assert_eq!(a.notes[0].code, "metrology-concern");
        let mut reg = Reg::default();
        reg.approvals.insert("DE-16-MI003-PTB012".into(), vec![Uuid::from_u128(99)]);
        let mut line = line0();
        line.metrology_concern = Some(Concern { code: "seal-broken".into() });
        let a = apply("r", &requested(), &line, &reg, at());
        assert!(a.facts.iter().all(|f| f.content.kind() != "early-end"));
    }

    #[test]
    fn the_marking_year_and_identification() {
        assert_eq!(marking_year("M19"), Some(2019));
        assert_eq!(marking_year("19"), None);
        assert!(is_identification("1EMH0012345678"));
        assert!(!is_identification("1EMH001234567"));
        assert!(is_identification("ETST0A12345678"), "block 10 is 0A");
        assert!(!is_identification("1EMHFF12345678"), "FF is not a block");
        assert!(!is_identification("etst0a12345678"), "the wire form is upper case");
        assert!(!is_identification("1 EMH 00 12345678"), "the wire form has no spaces");
        assert_eq!(fact_id("a", "1", "removed").get_version_num(), 8);
    }
}
