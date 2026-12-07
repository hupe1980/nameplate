//! A device's Eichfrist from its facts: [`crate::eichfrist`], called once per verification.
//!
//! The Bauart gives the period; receipt gives the start (its Eichung, else its proven
//! placing on the market, else its marking). Every later `eichung` is a Nacheichung whose
//! previous end is the previous derivation's last day — or the day of an early end before
//! it, an inference from MessEG § 37 Abs. 2 that the Derivation marks as one. After the
//! last verification, the last application, the last lot extension and the first early
//! end feed the rule.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::device::{Bauart, Device, LotExtension};
use crate::Refusal;
use crate::citations;
use crate::derivation::{Derivation, RULE_VERSION, RuleVersion, Step, de};
use crate::eichfrist::{Case, Eichfrist, Extension, Frist, Marking, Start, derive};

/// The Eichfrist state on a Stichtag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Usable, and not yet in the last two years in which a lot can be saved.
    Valid,
    /// In the Frist's last two calendar years: sampling or exchange must be planned now.
    Expiring,
    /// Past the last usable day.
    Expired,
    /// Ended early (MessEG § 37 Abs. 2).
    EndedEarly,
    /// The Bauart sets no Frist, or no start is known.
    NoFrist,
}

impl Status {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Expiring => "expiring",
            Self::Expired => "expired",
            Self::EndedEarly => "ended-early",
            Self::NoFrist => "no-frist",
        }
    }

    /// The German word.
    pub fn label(self) -> &'static str {
        match self {
            Self::Valid => "gültig",
            Self::Expiring => "läuft ab",
            Self::Expired => "abgelaufen",
            Self::EndedEarly => "vorzeitig beendet",
            Self::NoFrist => "ohne Frist",
        }
    }
}

/// Why a device has no Eichfrist to derive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gap {
    /// The Bauart has neither an Anlage 7 row nor an approval period.
    NoBasis,
    /// Neither an Eichung, a placing on the market nor a marking is known.
    NoStart,
    /// The Bauart is no measuring instrument under the Eichrecht: nothing to derive, nothing missing.
    Exempt,
}

impl Gap {
    /// The wire code.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoBasis => "no-basis",
            Self::NoStart => "no-start",
            Self::Exempt => "exempt",
        }
    }

    /// The code read back.
    pub fn from_code(code: &str) -> Option<Self> {
        [Self::NoBasis, Self::NoStart, Self::Exempt].into_iter().find(|g| g.as_str() == code)
    }

    /// Why there is no Frist, in German.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoBasis => {
                "Die Bauart nennt weder eine Zeile der Anlage 7 noch eine Frist aus ihrer Zulassung."
            }
            Self::NoStart => "Kein Fristbeginn: weder Eichung, Inverkehrbringen noch Kennzeichnung bekannt.",
            Self::Exempt => "Nicht eichpflichtig: die Bauart ist kein Messgerät im Sinne des Eichrechts.",
        }
    }
}

/// A device's derived Eichfrist with its inputs' digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FristState {
    /// The Eichfrist; `None` when there is none to derive.
    pub eichfrist: Option<Eichfrist>,
    /// Why it is what it is.
    pub derivation: Option<Derivation>,
    /// Why there is none.
    pub gap: Option<Gap>,
    /// SHA-256 over the rule's inputs and the rule version, lower-case hex.
    pub digest: String,
    /// The year the current Frist began: marking, Eichung or Inverkehrbringen.
    pub start_year: Option<i16>,
    /// The lot extensions applied to it, in years (what a lot's members must share).
    pub extended: u8,
    /// Their Losnummern, in the order they took effect.
    pub lots: Vec<String>,
}

impl FristState {
    /// The day the device is due: its early end, else its last usable day, else its last day.
    pub fn due(&self) -> Option<Date> {
        let e = self.eichfrist.as_ref()?;
        e.ended_early_on.or(e.usable_through).or(e.last_day)
    }

    /// The state on `d`.
    pub fn status(&self, d: Date) -> Status {
        let Some(e) = &self.eichfrist else { return Status::NoFrist };
        Status::on(d, e.ended_early_on, e.usable_through.or(e.last_day))
    }
}

impl Status {
    /// The state on `d` of a Frist that ended early on `ended_early_on` or runs through
    /// `last` (the last usable day, else the last day): what a stored Frist answers with.
    pub fn on(d: Date, ended_early_on: Option<Date>, last: Option<Date>) -> Self {
        if ended_early_on.is_some_and(|x| x <= d) {
            return Self::EndedEarly;
        }
        match last {
            None => Self::NoFrist,
            Some(last) if d > last => Self::Expired,
            Some(last) if d.year() >= last.year() - 1 => Self::Expiring,
            Some(_) => Self::Valid,
        }
    }
}

/// The rule's inputs, in a fixed order: what the digest is taken over.
#[derive(Serialize)]
struct Inputs<'a> {
    row: Option<&'static str>,
    approval: Option<(String, &'a str)>,
    verified: Option<String>,
    placed_on_market: Option<String>,
    marking: Option<&'a str>,
    eichungen: Vec<(String, bool)>,
    applications: Vec<(String, Option<String>)>,
    early_ends: Vec<(String, u8)>,
    lot_extensions: Vec<(String, i16, u8)>,
    rule_version: RuleVersion,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    exempt: bool,
}

fn digest(device: &Device, bauart: &Bauart) -> String {
    let id = &device.identity;
    let s = |d: Date| d.to_string();
    let (row, approval) = match &bauart.frist {
        Some(Frist::Row(m)) => (Some(m.as_str()), None),
        Some(Frist::Approval { duration, basis }) => (None, Some((duration.text(), basis.as_str()))),
        None => (None, None),
    };
    let inputs = Inputs {
        row,
        approval,
        verified: id.verified.map(s),
        placed_on_market: id.placed_on_market.map(s),
        marking: id.marking.as_deref(),
        eichungen: device.eichungen.iter().map(|(d, u)| (s(*d), *u)).collect(),
        applications: device.applications.iter().map(|(d, c)| (s(*d), c.map(s))).collect(),
        early_ends: device.early_ends.iter().map(|(d, g)| (s(*d), *g)).collect(),
        lot_extensions: device
            .lot_extensions
            .iter()
            .map(|l| (s(l.effective), l.tests_began, l.years))
            .collect(),
        rule_version: RULE_VERSION,
        exempt: bauart.exempt.is_some(),
    };
    let json = serde_json::to_vec(&inputs).unwrap_or_default();
    Sha256::digest(json).iter().fold(String::with_capacity(64), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn none(gap: Gap, digest: String) -> FristState {
    FristState {
        eichfrist: None,
        derivation: None,
        gap: Some(gap),
        digest,
        start_year: None,
        extended: 0,
        lots: Vec::new(),
    }
}

/// Derive a device's Eichfrist from its facts.
pub fn frist_of(device: &Device, bauart: &Bauart) -> Result<FristState, Refusal> {
    let digest = digest(device, bauart);
    let Some(frist) = bauart.frist.clone() else {
        let gap = if bauart.exempt.is_some() { Gap::Exempt } else { Gap::NoBasis };
        return Ok(none(gap, digest));
    };
    let id = &device.identity;
    let mut eichungen = device.eichungen.clone();
    eichungen.sort();
    let mut since = id.received;
    let mut later = eichungen.as_slice();
    let mut start = match (id.verified, id.placed_on_market, &id.marking) {
        (Some(d), _, _) => Start::Eichung(d),
        (None, Some(d), _) => Start::Inverkehrbringen(d),
        (None, None, Some(m)) => Start::Marking(Marking::parse(m)?),
        // Nothing known from receipt: the first Eichung recorded later starts the Frist,
        // with no earlier Frist for it to follow.
        (None, None, None) => match eichungen.split_first() {
            Some((&(on, _), rest)) => {
                since = on;
                later = rest;
                Start::Eichung(on)
            }
            None => return Ok(none(Gap::NoStart, digest)),
        },
    };

    let mut inferred: Option<Step> = None;
    for &(on, unused) in later {
        let window = |d: Date| since <= d && d <= on;
        let mut case = Case::new(frist.clone(), start.clone());
        case.extensions = extensions(&device.lot_extensions, window);
        let (e, _) = derive(&case)?;
        let early = device.early_ends.iter().filter(|(d, _)| window(*d)).min().copied();
        let previous_end = match (early, e.last_day) {
            (Some((d, ground)), last) if last.is_none_or(|l| d <= l) => {
                inferred = Some(early_end_step(d, ground, on));
                Some(d)
            }
            (_, last) => {
                inferred = None;
                last
            }
        };
        start = match previous_end {
            Some(previous_end) => Start::Nacheichung { on, previous_end, unused },
            None => Start::Eichung(on),
        };
        since = on;
    }

    let after = |d: Date| since <= d;
    let start_year = match &start {
        Start::Marking(m) => m.year,
        Start::Eichung(d) | Start::Inverkehrbringen(d) | Start::Nacheichung { on: d, .. } => d.year(),
    };
    let mut case = Case::new(frist, start);
    case.extensions = extensions(&device.lot_extensions, after);
    case.application = device.applications.iter().filter(|(d, _)| after(*d)).max().copied();
    case.early_end = device.early_ends.iter().filter(|(d, _)| after(*d)).min().copied();
    let (eichfrist, mut derivation) = derive(&case)?;
    if let Some(step) = inferred {
        derivation.steps.insert(0, step);
    }
    let extended = case.extensions.iter().map(|v| v.years).fold(0u8, u8::saturating_add);
    let lots = case.extensions.iter().filter_map(|v| v.lot.clone()).collect();
    Ok(FristState {
        eichfrist: Some(eichfrist),
        derivation: Some(derivation),
        gap: None,
        digest,
        start_year: Some(start_year),
        extended,
        lots,
    })
}

/// The lot decisions in a window, in the order they took effect: a follow-up extends the
/// end the previous one left (GM-VA SPV 1, MessEV § 35 Satz 1).
fn extensions(all: &[LotExtension], keep: impl Fn(Date) -> bool) -> Vec<Extension> {
    let mut v: Vec<&LotExtension> = all.iter().filter(|l| keep(l.effective)).collect();
    v.sort_by_key(|l| (l.effective, l.tests_began));
    // The same decision recorded twice is one decision.
    v.dedup_by_key(|l| (l.tests_began, l.years));
    v.into_iter()
        .map(|l| Extension {
            tests_began: l.tests_began,
            years: l.years,
            bescheid: l.decided,
            lot: l.lot.clone(),
        })
        .collect()
}

fn early_end_step(day: Date, ground: u8, on: Date) -> Step {
    let citation = citations::MESSEG_37_2
        .get(usize::from(ground.saturating_sub(1)))
        .copied()
        .unwrap_or(citations::MESSEG_37_2[0]);
    Step::new(
        citation,
        format!(
            "Die vorige Eichfrist endete vorzeitig am {}; die Nacheichung am {} rechnet ab diesem Tag",
            de(Some(day)),
            de(Some(on))
        ),
        format!("bisheriges Ende {}", de(Some(day))),
    )
    .with("ended_early_on", day.to_string())
    .with("ground", ground.to_string())
    .inferred()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_windows() {
        let st = |last: &str| FristState {
            eichfrist: Some(Eichfrist {
                row: None,
                label: String::new(),
                period: crate::eichfrist::Duration::Years(8).text(),
                last_day: Some(last.parse().unwrap()),
                ended_early_on: None,
                timely: None,
                usable_through: Some(last.parse().unwrap()),
            }),
            derivation: None,
            gap: None,
            digest: String::new(),
            start_year: None,
            extended: 0,
            lots: Vec::new(),
        };
        let on = |s: &str| s.parse::<Date>().unwrap();
        assert_eq!(st("2027-12-31").status(on("2025-12-31")), Status::Valid);
        assert_eq!(st("2027-12-31").status(on("2026-01-01")), Status::Expiring);
        assert_eq!(st("2027-12-31").status(on("2028-01-01")), Status::Expired);
    }
}
