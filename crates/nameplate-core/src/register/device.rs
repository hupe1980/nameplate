//! One device as known at a time: the replay of its facts.
//!
//! [`effective_facts`] applies corrections (the last one recorded wins, `null` retracts);
//! [`Device::replay`] walks the result in date order and refuses what the lifecycle does
//! not allow. The store and the in-memory register both call it, so they cannot differ.

use std::collections::HashMap;

use jiff::civil::Date;
use serde::Serialize;
use uuid::Uuid;

use super::ids::{DinNumber, ExternalId, Flag, PlaceKey, Role};
use super::{ApprovalPeriod, Content, Fact, Subject};
use crate::Refusal;
use crate::derivation::de;
use crate::eichfrist::{Duration, Frist};

/// A Bauart as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bauart {
    /// Its id.
    pub id: Uuid,
    /// The manufacturer.
    pub flag: Flag,
    /// The type designation.
    pub designation: String,
    /// The approval.
    pub approval: Option<String>,
    /// Where its devices' period comes from; `None` when the Bauart sets none.
    pub frist: Option<Frist>,
    /// Why it is no measuring instrument under the Eichrecht, if it is none.
    pub exempt: Option<String>,
}

impl Bauart {
    /// The Bauart a checked `bauart-recorded` content describes.
    pub fn from_content(content: &Content) -> Option<Self> {
        let Content::BauartRecorded { bauart, flag, designation, approval, row, period, exempt } = content
        else {
            return None;
        };
        let frist = match (row, period) {
            (Some(r), _) => crate::eichfrist::row(r).map(|(m, _, _)| Frist::Row(m)),
            (None, Some(ApprovalPeriod { years, months, basis })) => Some(Frist::Approval {
                duration: match (years, months) {
                    (Some(y), _) => Duration::Years(*y),
                    (None, Some(m)) => Duration::Months(*m),
                    (None, None) => return None,
                },
                basis: basis.clone(),
            }),
            (None, None) => None,
        };
        Some(Self {
            id: *bauart,
            flag: Flag::parse(flag, "flag").ok()?,
            designation: designation.clone(),
            approval: approval.clone(),
            frist,
            exempt: exempt.clone(),
        })
    }
}

/// What the device is and how it was received.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Identity {
    /// Its Bauart.
    pub bauart: Uuid,
    /// The manufacturer (the Bauart's).
    pub flag: String,
    /// The serial number.
    pub serial: String,
    /// The operator's device number.
    pub number: String,
    /// The DIN 43863-5 identification number.
    pub din: Option<String>,
    /// The marking on the plate.
    pub marking: Option<String>,
    /// The Eichung before receipt.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub verified: Option<Date>,
    /// The proven placing on the market.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub placed_on_market: Option<Date>,
    /// Ids in other systems.
    pub external_ids: Vec<ExternalId>,
    /// The day of receipt.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub received: Date,
    /// The `device-received` fact, which a correction of the receipt cites.
    #[serde(skip)]
    pub fact: Uuid,
}

/// An installation over `[from, until)` in days.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Installation {
    /// The place.
    pub place: PlaceKey,
    /// The role.
    pub role: Role,
    /// The first day installed.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub from: Date,
    /// The first day no longer installed; `None` while installed.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub until: Option<Date>,
    /// The `installed` fact.
    pub fact: Uuid,
    /// The place's building as that fact stated it (its Anschlussobjekt).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub building: Option<String>,
}

impl Installation {
    /// Whether installed on `d`.
    pub fn on(&self, d: Date) -> bool {
        self.from <= d && self.until.is_none_or(|u| d < u)
    }

    /// Whether two installations share a day.
    pub fn overlaps(&self, o: &Self) -> bool {
        self.from < o.until.unwrap_or(Date::MAX) && o.from < self.until.unwrap_or(Date::MAX)
    }
}

/// A lot extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LotExtension {
    /// The day it took effect.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub effective: Date,
    /// The year the tests began.
    pub tests_began: i16,
    /// The extension in years.
    pub years: u8,
    /// The day of the Bescheid.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub decided: Option<Date>,
    /// The Losnummer.
    pub lot: Option<String>,
}

/// Where a device is in its life on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lifecycle {
    /// Received, not installed.
    InStock,
    /// Installed.
    Installed,
    /// Out of service for good.
    Retired,
    /// Disposed of.
    Disposed,
}

impl Lifecycle {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InStock => "in-stock",
            Self::Installed => "installed",
            Self::Retired => "retired",
            Self::Disposed => "disposed",
        }
    }

    /// The German word.
    pub fn label(self) -> &'static str {
        match self {
            Self::InStock => "auf Lager",
            Self::Installed => "eingebaut",
            Self::Retired => "ausgesondert",
            Self::Disposed => "entsorgt",
        }
    }
}

/// One device as known at a time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    /// Its id.
    pub id: Uuid,
    /// What it is.
    pub identity: Identity,
    /// Where it was and is installed, in date order.
    pub installations: Vec<Installation>,
    /// Re-verifications after receipt: the day, and „unused for over a year".
    pub eichungen: Vec<(Date, bool)>,
    /// Applications: the day, and the day of the check.
    pub applications: Vec<(Date, Option<Date>)>,
    /// Early ends: the day and the ground.
    pub early_ends: Vec<(Date, u8)>,
    /// Lot extensions.
    pub lot_extensions: Vec<LotExtension>,
    /// The day it was retired.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub retired: Option<Date>,
    /// The day it was disposed of.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub disposed: Option<Date>,
}

fn refuse(code: &'static str, field: &str, message: String) -> Refusal {
    Refusal::new(code, field, message)
}

impl Device {
    /// The lifecycle on `d`; `None` before receipt.
    pub fn lifecycle(&self, d: Date) -> Option<Lifecycle> {
        if d < self.identity.received {
            None
        } else if self.disposed.is_some_and(|x| x <= d) {
            Some(Lifecycle::Disposed)
        } else if self.retired.is_some_and(|x| x <= d) {
            Some(Lifecycle::Retired)
        } else if self.installations.iter().any(|i| i.on(d)) {
            Some(Lifecycle::Installed)
        } else {
            Some(Lifecycle::InStock)
        }
    }

    /// The installation on `d`.
    pub fn installation_on(&self, d: Date) -> Option<&Installation> {
        self.installations.iter().find(|i| i.on(d))
    }

    /// Replay a device's effective facts (see [`effective_facts`]).
    ///
    /// Facts are taken in date order; on one day, receipt first, then removals, then the
    /// rest, then retirement — so a device can move from one place to another on one day.
    #[allow(clippy::too_many_lines)]
    pub fn replay<'a>(
        id: Uuid,
        facts: &[Fact],
        bauart: impl Fn(Uuid) -> Option<&'a Bauart>,
    ) -> Result<Self, Refusal> {
        let rank = |f: &Fact| match f.content {
            Content::DeviceReceived { .. } => 0,
            Content::Removed { .. } => 1,
            Content::Retired { .. } | Content::Disposed { .. } => 3,
            _ => 2,
        };
        let mut sorted: Vec<&Fact> = facts.iter().collect();
        sorted.sort_by_key(|f| (f.effective, rank(f), f.recorded_at, f.id));

        let Some((first, rest)) = sorted.split_first() else {
            return Err(refuse("device-unknown", "device", format!("Das Gerät {id} ist nicht erfasst.")));
        };
        let Content::DeviceReceived {
            bauart: b,
            serial,
            number,
            din,
            marking,
            verified,
            placed_on_market,
            external_ids,
            ..
        } = &first.content
        else {
            return Err(match sorted.iter().find(|f| matches!(f.content, Content::DeviceReceived { .. })) {
                Some(r) => refuse(
                    "before-receipt",
                    "effective",
                    format!(
                        "„{}“ am {} liegt vor dem Erhalt des Geräts am {}.",
                        first.content.kind(),
                        de(Some(first.effective)),
                        de(Some(r.effective))
                    ),
                ),
                None => refuse("device-unknown", "device", format!("Das Gerät {id} ist nicht erfasst.")),
            });
        };
        let ba = bauart(*b).ok_or_else(|| {
            refuse("bauart-unknown", "bauart", format!("Die Bauart {b} ist nicht erfasst."))
        })?;
        if let Some(d) = din {
            let d = DinNumber::parse(d, "din")?;
            let serial_fits = !serial.bytes().all(|c| c.is_ascii_digit())
                || serial.parse::<u64>().ok() == Some(u64::from(d.number));
            if d.flag != ba.flag || !serial_fits {
                return Err(refuse(
                    "identification-mismatch",
                    "din",
                    format!(
                        "Die Identifikationsnummer {d} passt nicht zu Hersteller {} und Seriennummer {serial}.",
                        ba.flag
                    ),
                ));
            }
        }
        let mut dev = Self {
            id,
            identity: Identity {
                bauart: *b,
                flag: ba.flag.to_string(),
                serial: serial.clone(),
                number: number.clone(),
                din: din.clone(),
                marking: marking.clone(),
                verified: *verified,
                placed_on_market: *placed_on_market,
                external_ids: external_ids.clone(),
                received: first.effective,
                fact: first.id,
            },
            installations: Vec::new(),
            eichungen: Vec::new(),
            applications: Vec::new(),
            early_ends: Vec::new(),
            lot_extensions: Vec::new(),
            retired: None,
            disposed: None,
        };

        let mut open: Option<Installation> = None;
        for (i, f) in rest.iter().enumerate() {
            if let Some(d) = dev.disposed {
                return Err(refuse(
                    "device-disposed",
                    "effective",
                    format!(
                        "Das Gerät wurde am {} entsorgt; „{}“ ist danach nicht möglich.",
                        de(Some(d)),
                        f.content.kind()
                    ),
                ));
            }
            match &f.content {
                Content::DeviceReceived { .. } => {
                    return Err(refuse(
                        "device-known",
                        "device",
                        format!("Das Gerät {id} ist schon erfasst."),
                    ));
                }
                Content::Installed { place, role, building, .. } => {
                    if let Some(r) = dev.retired {
                        return Err(refuse(
                            "device-retired",
                            "effective",
                            format!(
                                "Das Gerät wurde am {} ausgesondert und kann nicht eingebaut werden.",
                                de(Some(r))
                            ),
                        ));
                    }
                    if let Some(o) = &open {
                        return Err(refuse(
                            "device-in-two-places",
                            "place",
                            format!(
                                "Das Gerät ist seit dem {} bei {} eingebaut; erst ausbauen.",
                                de(Some(o.from)),
                                o.place
                            ),
                        ));
                    }
                    open = Some(Installation {
                        place: place.clone(),
                        role: *role,
                        from: f.effective,
                        until: None,
                        fact: f.id,
                        building: building.clone(),
                    });
                }
                Content::Removed { .. } => {
                    if let Some(mut o) = open.take() {
                        o.until = Some(f.effective);
                        dev.installations.push(o);
                    } else {
                        // A removal recorded after an installation it is dated before.
                        let target = rest.iter().skip(i + 1).find(|n| {
                            matches!(n.content, Content::Installed { .. })
                                && (n.recorded_at, n.id) < (f.recorded_at, f.id)
                        });
                        return Err(match target {
                            Some(n) => refuse(
                                "removal-before-installation",
                                "effective",
                                format!(
                                    "Der Ausbau am {} liegt nicht nach dem Einbau am {}.",
                                    de(Some(f.effective)),
                                    de(Some(n.effective))
                                ),
                            ),
                            None => refuse(
                                "not-installed",
                                "effective",
                                format!("Das Gerät ist am {} nicht eingebaut.", de(Some(f.effective))),
                            ),
                        });
                    }
                }
                Content::Eichung { unused_over_a_year, .. } => {
                    dev.eichungen.push((f.effective, *unused_over_a_year));
                }
                Content::EichungApplied { checked, .. } => dev.applications.push((f.effective, *checked)),
                Content::EarlyEnd { ground, .. } => dev.early_ends.push((f.effective, *ground)),
                Content::LotExtended { tests_began, years, decided, lot, .. } => {
                    dev.lot_extensions.push(LotExtension {
                        effective: f.effective,
                        tests_began: *tests_began,
                        years: *years,
                        decided: *decided,
                        lot: lot.clone(),
                    });
                }
                Content::Retired { .. } | Content::Disposed { .. } => {
                    if let Some(o) = &open {
                        return Err(refuse(
                            "still-installed",
                            "effective",
                            format!(
                                "Das Gerät ist seit dem {} bei {} eingebaut; erst ausbauen.",
                                de(Some(o.from)),
                                o.place
                            ),
                        ));
                    }
                    if matches!(f.content, Content::Disposed { .. }) {
                        dev.disposed = Some(f.effective);
                        dev.retired.get_or_insert(f.effective);
                    } else if let Some(r) = dev.retired {
                        return Err(refuse(
                            "device-retired",
                            "effective",
                            format!("Das Gerät wurde schon am {} ausgesondert.", de(Some(r))),
                        ));
                    } else {
                        dev.retired = Some(f.effective);
                    }
                }
                Content::BauartRecorded { .. } | Content::Corrected { .. } => {}
            }
        }
        dev.installations.extend(open);
        Ok(dev)
    }
}

/// Apply corrections: each original fact with the content of its last correction (by
/// record time), or dropped when that correction retracts it. A replacement takes the
/// correction's `effective` day. Pass the facts recorded up to the Kenntnisstand.
pub fn effective_facts<'a>(facts: impl IntoIterator<Item = &'a Fact>) -> Vec<Fact> {
    let mut originals: Vec<&Fact> = Vec::new();
    let mut latest: HashMap<Uuid, &Fact> = HashMap::new();
    for f in facts {
        if let Content::Corrected { corrects, .. } = &f.content {
            let e = latest.entry(*corrects).or_insert(f);
            if (f.recorded_at, f.id) > (e.recorded_at, e.id) {
                *e = f;
            }
        } else {
            originals.push(f);
        }
    }
    originals.sort_by_key(|f| (f.recorded_at, f.id));
    originals
        .into_iter()
        .filter_map(|o| match latest.get(&o.id).map(|c| (&c.content, c.effective)) {
            None => Some(o.clone()),
            Some((Content::Corrected { replacement: Some(r), .. }, effective)) => {
                Some(Fact { content: (**r).clone(), effective, ..o.clone() })
            }
            Some(_) => None,
        })
        .collect()
}

/// Check a correction against the fact it names: an original, same kind, same subject.
pub fn check_correction(original: Option<&Fact>, correction: &Fact) -> Result<(), Refusal> {
    let Content::Corrected { corrects, replacement } = &correction.content else { return Ok(()) };
    let original = original.filter(|o| !matches!(o.content, Content::Corrected { .. })).ok_or_else(|| {
        refuse(
            "correction-unknown",
            "corrects",
            format!("Der Fakt {corrects} ist nicht erfasst oder selbst eine Korrektur; korrigiert wird immer das Original."),
        )
    })?;
    if let Some(r) = replacement {
        if r.kind() != original.content.kind() {
            return Err(refuse(
                "correction-kind",
                "replacement.kind",
                format!("Die Korrektur muss „{}“ bleiben, nicht „{}“.", original.content.kind(), r.kind()),
            ));
        }
        if r.subject() != original.content.subject() {
            return Err(refuse(
                "correction-kind",
                "replacement",
                "Eine Korrektur ändert den Inhalt, nicht worum es geht (Gerät oder Bauart).".into(),
            ));
        }
    }
    Ok(())
}

/// The device or Bauart a fact touches, following a correction to its original.
pub fn subject_of(f: &Fact, original: impl Fn(Uuid) -> Option<Subject>) -> Option<Subject> {
    match f.content.subject() {
        Subject::Fact(id) => original(id),
        s => Some(s),
    }
}
