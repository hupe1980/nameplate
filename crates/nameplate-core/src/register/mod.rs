//! The register: which device is installed where, as of a day and as known at a time.
//!
//! Everything enters as a [`Fact`]: what happened ([`Content`]), the day it took effect
//! (`effective`, the *Stichtag* axis), when the register learnt it (`recorded_at`, the
//! *Kenntnisstand* axis) and who said so (`source`). Nothing is changed or deleted; a
//! mistake is fixed by a `corrected` fact that names the fact it corrects.
//!
//! A device's state as known at K is the replay of its facts recorded up to K
//! ([`device::Device`]); its Eichfrist is [`crate::eichfrist`] over that replay ([`frist`]). The
//! register in memory ([`Register`]) adds what no single device can see: two devices in
//! one slot, an identity held twice. The store in `nameplated` runs the same replay.
//!
//! ```
//! use nameplate_core::register::{Fact, Register};
//!
//! let mut register = Register::default();
//! for fact in [
//!     r#"{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"doc","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"}"#,
//!     r#"{"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"doc","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}"#,
//! ] {
//!     register.record(Fact::parse(fact)?)?;
//! }
//! let view = register.view(None)?;
//! let frist = view.frist(&"00000000-0000-7000-8000-0000000000a1".parse().unwrap()).unwrap();
//! assert_eq!(frist.eichfrist.as_ref().unwrap().last_day.unwrap().to_string(), "2027-12-31");
//! # Ok::<(), nameplate_core::Refusal>(())
//! ```

pub mod device;
pub mod frist;
pub mod ids;
mod memory;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

pub use memory::{Register, View};

use crate::Refusal;
use crate::rule::visible;
use ids::{DinNumber, ExternalId, Flag, MARK_DATE, MARK_PLACE, PlaceKey, Role, free_text, short_text};

/// The contract a fact is written in.
pub const CONTRACT: &str = "nameplate.fact/1";
/// The largest fact, in bytes.
pub const MAX_FACT: usize = 64 * 1024;
/// The largest batch, in bytes.
pub const MAX_BATCH: usize = 16 * 1024 * 1024;
/// The most facts in one batch.
pub const MAX_FACTS: usize = 10_000;
/// The most external ids per device.
pub const MAX_EXTERNAL_IDS: usize = 16;

/// One thing that happened, as the register learnt it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    /// A UUIDv7 from the caller.
    pub id: Uuid,
    /// When the register learnt it: the Kenntnisstand axis.
    #[serde(serialize_with = "ts_out", deserialize_with = "ts_in")]
    pub recorded_at: Timestamp,
    /// The day it took effect: the Stichtag axis.
    #[serde(serialize_with = "crate::derivation::iso", deserialize_with = "day_in")]
    pub effective: Date,
    /// Who or what said so: a handle, a command, a system — never a name or an address.
    pub source: String,
    /// What happened.
    #[serde(flatten)]
    pub content: Content,
}

/// What happened, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Content {
    /// A Bauart and the period its devices get.
    BauartRecorded {
        /// Its id.
        bauart: Uuid,
        /// The manufacturer.
        flag: String,
        /// The type designation.
        designation: String,
        /// The approval or certificate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        approval: Option<String>,
        /// The Anlage 7 row („6.3").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row: Option<String>,
        /// A period set by an approval up to 2014, instead of a row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        period: Option<ApprovalPeriod>,
        /// Why the Bauart is no measuring instrument under the Eichrecht (a Steuerbox, a
        /// modem), instead of a row or period: its devices have no Frist and no `no-basis`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exempt: Option<String>,
    },
    /// A device is received; `effective` is the day of receipt.
    DeviceReceived {
        /// Its id.
        device: Uuid,
        /// Its Bauart, which gives the FLAG code.
        bauart: Uuid,
        /// The manufacturer's serial number.
        serial: String,
        /// The operator's device number.
        number: String,
        /// The DIN 43863-5 identification number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        din: Option<String>,
        /// The marking on the plate („M19").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marking: Option<String>,
        /// The day of its Eichung before receipt.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "crate::derivation::iso_opt",
            deserialize_with = "day_opt"
        )]
        verified: Option<Date>,
        /// The proven day of placing on the market.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "crate::derivation::iso_opt",
            deserialize_with = "day_opt"
        )]
        placed_on_market: Option<Date>,
        /// Ids other systems give it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        external_ids: Vec<ExternalId>,
    },
    /// Installed at a place in a role, from `effective` on.
    Installed {
        /// The device.
        device: Uuid,
        /// The place.
        place: PlaceKey,
        /// The role.
        role: Role,
        /// The place's building: an opaque key such as the ERP's Anschlussobjekt, never an
        /// address. Stated, it is the place's building from now on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        building: Option<String>,
    },
    /// Removed; `effective` is the first day no longer installed.
    Removed {
        /// The device.
        device: Uuid,
    },
    /// Verified again after receipt (a Nacheichung).
    Eichung {
        /// The device.
        device: Uuid,
        /// Proven unused for more than a year after the previous end (MessEG § 37 Abs. 1 Satz 3).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unused_over_a_year: bool,
    },
    /// An Eichung applied for (MessEG § 38); `effective` is the day of the application.
    EichungApplied {
        /// The device.
        device: Uuid,
        /// The day of the authority's check, once known.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "crate::derivation::iso_opt",
            deserialize_with = "day_opt"
        )]
        checked: Option<Date>,
    },
    /// The Eichfrist ended early (MessEG § 37 Abs. 2 Satz 1 Nr. 1–5).
    EarlyEnd {
        /// The device.
        device: Uuid,
        /// The ground, 1–5.
        ground: u8,
    },
    /// A lot the device belongs to passed sampling (GM-VA SPV).
    LotExtended {
        /// The device.
        device: Uuid,
        /// The year the tests began.
        tests_began: i16,
        /// The extension in years.
        years: u8,
        /// The day of the Bescheid.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "crate::derivation::iso_opt",
            deserialize_with = "day_opt"
        )]
        decided: Option<Date>,
        /// The Losnummer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lot: Option<String>,
    },
    /// Taken out of service for good.
    Retired {
        /// The device.
        device: Uuid,
    },
    /// Disposed of; its device number is free again.
    Disposed {
        /// The device.
        device: Uuid,
    },
    /// A recorded fact was wrong: replace its content, or retract it (`replacement: null`).
    Corrected {
        /// The original fact (never a correction).
        corrects: Uuid,
        /// The content it should have had, of the same kind; `null` retracts it.
        replacement: Option<Box<Content>>,
    },
}

/// A period set by an approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalPeriod {
    /// Whole years.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub years: Option<u8>,
    /// Whole months.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<u8>,
    /// The approval it comes from.
    pub basis: String,
}

/// What a fact is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A Bauart.
    Bauart(Uuid),
    /// A device.
    Device(Uuid),
    /// Another fact (a correction).
    Fact(Uuid),
}

impl Content {
    /// The kind, as on the wire.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::BauartRecorded { .. } => "bauart-recorded",
            Self::DeviceReceived { .. } => "device-received",
            Self::Installed { .. } => "installed",
            Self::Removed { .. } => "removed",
            Self::Eichung { .. } => "eichung",
            Self::EichungApplied { .. } => "eichung-applied",
            Self::EarlyEnd { .. } => "early-end",
            Self::LotExtended { .. } => "lot-extended",
            Self::Retired { .. } => "retired",
            Self::Disposed { .. } => "disposed",
            Self::Corrected { .. } => "corrected",
        }
    }

    /// What it is about.
    pub fn subject(&self) -> Subject {
        match self {
            Self::BauartRecorded { bauart, .. } => Subject::Bauart(*bauart),
            Self::DeviceReceived { device, .. }
            | Self::Installed { device, .. }
            | Self::Removed { device }
            | Self::Eichung { device, .. }
            | Self::EichungApplied { device, .. }
            | Self::EarlyEnd { device, .. }
            | Self::LotExtended { device, .. }
            | Self::Retired { device }
            | Self::Disposed { device } => Subject::Device(*device),
            Self::Corrected { corrects, .. } => Subject::Fact(*corrects),
        }
    }

    /// Check every field and bring it to canonical form; `prefix` precedes field names.
    pub(crate) fn check(&mut self, prefix: &str) -> Result<(), Refusal> {
        let f = |name: &str| format!("{prefix}{name}");
        match self {
            Self::BauartRecorded { flag, designation, approval, row, period, exempt, .. } => {
                *flag = Flag::parse(flag, &f("flag"))?.to_string();
                *designation = free_text(designation, 64, &f("designation"), "Typ")?;
                if let Some(a) = approval {
                    *a = free_text(a, 64, &f("approval"), "Zulassung")?;
                }
                check_period(row.as_deref(), period.as_mut(), &f)?;
                if let Some(x) = exempt {
                    if row.is_some() || period.is_some() {
                        return Err(Refusal::new(
                            "bauart-period",
                            &f("exempt"),
                            "Eine nicht eichpflichtige Bauart hat weder eine Zeile der Anlage 7 noch eine Frist.",
                        ));
                    }
                    *x = free_text(x, 64, &f("exempt"), "Grund")?;
                }
            }
            Self::DeviceReceived { serial, number, din, marking, external_ids, .. } => {
                *serial = short_text(serial, 32, "serial-malformed", &f("serial"), "Seriennummer")?;
                *number = short_text(number, 32, "number-malformed", &f("number"), "Gerätenummer")?;
                if let Some(d) = din {
                    *d = DinNumber::parse(d, &f("din"))?.to_string();
                }
                if let Some(m) = marking {
                    *m = crate::eichfrist::Marking::parse(m)
                        .map_err(|mut r| {
                            r.field = f("marking");
                            r
                        })?
                        .raw;
                }
                if external_ids.len() > MAX_EXTERNAL_IDS {
                    return Err(Refusal::new(
                        "fact-malformed",
                        &f("external_ids"),
                        format!("Höchstens {MAX_EXTERNAL_IDS} externe Ids je Gerät."),
                    ));
                }
                for (i, e) in external_ids.iter_mut().enumerate() {
                    e.check(&f(&format!("external_ids.{i}")))?;
                }
                external_ids.sort();
                external_ids.dedup();
            }
            Self::Installed { place, building, .. } => {
                if let Some(b) = building {
                    *b = building_key(b, &f("building"))?;
                }
                if let PlaceKey::Site(s) = place {
                    *place = PlaceKey::parse(s, &f("place.site"))?;
                    if matches!(place, PlaceKey::Melo(_)) {
                        return Err(Refusal::new(
                            "place-malformed",
                            &f("place.site"),
                            "Eine MeLo-ID gehört in „melo“, nicht in „site“.",
                        ));
                    }
                }
            }
            Self::EarlyEnd { ground, .. } if !(1..=5).contains(ground) => {
                return Err(Refusal::new(
                    "ground-unknown",
                    &f("ground"),
                    "Der Grund muss eine Nummer von 1 bis 5 sein (MessEG § 37 Abs. 2).",
                ));
            }
            Self::LotExtended { tests_began, years, lot, .. } => {
                crate::eichfrist::check_year(*tests_began, &f("tests_began"))?;
                if !(1..=20).contains(years) {
                    return Err(Refusal::new(
                        "fact-malformed",
                        &f("years"),
                        "Eine Verlängerung hat 1 bis 20 Jahre.",
                    ));
                }
                if let Some(l) = lot {
                    *l = short_text(l, 64, "fact-malformed", &f("lot"), "Losnummer")?;
                }
            }
            Self::Corrected { replacement: Some(r), .. } => {
                if matches!(**r, Self::Corrected { .. }) {
                    return Err(Refusal::new(
                        "correction-kind",
                        "replacement.kind",
                        "Eine Korrektur ersetzt einen Fakt, nicht eine Korrektur.",
                    ));
                }
                r.check("replacement.")?;
            }
            _ => {}
        }
        Ok(())
    }

    fn dates(&self, out: &mut Vec<(&'static str, Date)>) {
        match self {
            Self::DeviceReceived { verified, placed_on_market, .. } => {
                out.extend(verified.map(|d| ("verified", d)));
                out.extend(placed_on_market.map(|d| ("placed_on_market", d)));
            }
            Self::EichungApplied { checked, .. } => out.extend(checked.map(|d| ("checked", d))),
            Self::LotExtended { decided, .. } => out.extend(decided.map(|d| ("decided", d))),
            Self::Corrected { replacement: Some(r), .. } => r.dates(out),
            _ => {}
        }
    }
}

fn check_period(
    row: Option<&str>,
    period: Option<&mut ApprovalPeriod>,
    f: &impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let refuse = |field: &str, message: String| Err(Refusal::new("bauart-period", &f(field), message));
    match (row, period) {
        (Some(_), Some(_)) => refuse(
            "period",
            "Entweder eine Zeile der Anlage 7 oder eine Frist aus der Zulassung, nicht beides.".into(),
        ),
        (Some(r), None) if crate::eichfrist::row(r).is_none() => refuse(
            "row",
            format!("Die Zeile „{}“ führt nameplate nicht (siehe `nameplate anlage7`).", visible(r)),
        ),
        (None, Some(p)) => {
            p.basis = free_text(&p.basis, 64, &f("period.basis"), "Grundlage")?;
            match (p.years, p.months) {
                (Some(1..), None) | (None, Some(1..)) => Ok(()),
                _ => {
                    refuse("period", "Die Frist braucht entweder Jahre oder Monate, größer als null.".into())
                }
            }
        }
        _ => Ok(()),
    }
}

impl Fact {
    /// Parse one fact (`nameplate.fact/1`), checked and in canonical form.
    pub fn parse(json: &str) -> Result<Self, Refusal> {
        if json.len() > MAX_FACT {
            return Err(Refusal::new(
                "request-too-large",
                "",
                format!("Ein Fakt hat höchstens {} KiB.", MAX_FACT / 1024),
            ));
        }
        let mut fact: Self = serde_json::from_str(json).map_err(|e| decode_refusal(&e))?;
        fact.check()?;
        Ok(fact)
    }

    fn check(&mut self) -> Result<(), Refusal> {
        self.source = free_text(&self.source, 64, "source", "Quelle")?;
        crate::eichfrist::check_date(self.effective, "effective").map_err(date_code)?;
        if !(-2_208_988_800..7_289_654_400).contains(&self.recorded_at.as_second()) {
            return Err(Refusal::new(
                "date-invalid",
                "recorded_at",
                "Die Zeit liegt außerhalb von 1900–2200.",
            ));
        }
        self.content.check("")?;
        let mut dates = Vec::new();
        self.content.dates(&mut dates);
        for (name, d) in dates {
            crate::eichfrist::check_date(d, name).map_err(date_code)?;
        }
        Ok(())
    }

    /// The fact as one line of JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

fn date_code(mut r: Refusal) -> Refusal {
    r.code = "date-invalid";
    r
}

/// Parse a batch: one fact or an array of at most [`MAX_FACTS`]. A refusal carries the
/// index of the fact refused.
pub fn parse_batch(json: &str) -> Result<Vec<Fact>, (usize, Refusal)> {
    if json.len() > MAX_BATCH {
        return Err((
            0,
            Refusal::new("request-too-large", "", format!("Höchstens {} MiB je Aufruf.", MAX_BATCH >> 20)),
        ));
    }
    match serde_json::from_str(json).map_err(|e| (0, decode_refusal(&e)))? {
        serde_json::Value::Array(values) => {
            if values.len() > MAX_FACTS {
                return Err((
                    0,
                    Refusal::new("request-too-large", "", format!("Höchstens {MAX_FACTS} Fakten je Aufruf.")),
                ));
            }
            values
                .into_iter()
                .enumerate()
                .map(|(i, v)| Fact::parse(&v.to_string()).map_err(|r| (i, r)))
                .collect()
        }
        v => Fact::parse(&v.to_string()).map(|f| vec![f]).map_err(|r| (0, r)),
    }
}

/// A decoding error as a refusal, naming the field where serde does.
fn decode_refusal(e: &serde_json::Error) -> Refusal {
    let text = e.to_string();
    let quoted = |s: &str| s.split('`').nth(1).map(str::to_owned).unwrap_or_default();
    if text.starts_with(MARK_PLACE) {
        return Refusal::new(
            "place-malformed",
            "place.melo",
            "Keine gültige MeLo-ID (33 Zeichen: Land, sechs Ziffern Netzbetreiber, 25 Zeichen).",
        );
    }
    if let Some(rest) = text.strip_prefix(MARK_DATE) {
        let value = rest.split('„').nth(1).and_then(|r| r.split('“').next()).unwrap_or_default();
        return Refusal::new(
            "date-invalid",
            "",
            format!("„{}“ ist kein Datum (JJJJ-MM-TT) oder keine Zeit nach RFC 3339.", visible(value)),
        );
    }
    let (field, message) = if text.starts_with("unknown field") {
        let field = quoted(&text);
        let message = format!("Das Feld „{}“ gibt es hier nicht.", visible(&field));
        (field, message)
    } else if text.starts_with("missing field") {
        let field = quoted(&text);
        let message = format!("Das Feld „{field}“ fehlt.");
        (field, message)
    } else if text.starts_with("unknown variant") {
        ("kind".to_owned(), format!("Die Art „{}“ gibt es nicht.", visible(&quoted(&text))))
    } else {
        (
            String::new(),
            format!("Kein gültiger Fakt: {}.", visible(text.split(" at line").next().unwrap_or_default())),
        )
    };
    Refusal::new("fact-malformed", &field, message)
}

fn day_in<'de, D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
    let s = String::deserialize(d)?;
    s.parse().map_err(|_| serde::de::Error::custom(format!("{MARK_DATE} „{s}“")))
}

fn day_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Date>, D::Error> {
    day_in(d).map(Some)
}

fn ts_in<'de, D: Deserializer<'de>>(d: D) -> Result<Timestamp, D::Error> {
    let s = String::deserialize(d)?;
    s.parse().map_err(|_| serde::de::Error::custom(format!("{MARK_DATE} „{s}“")))
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn ts_out<S: Serializer>(t: &Timestamp, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(t)
}

/// The longest building key.
pub const MAX_BUILDING: usize = 64;

/// A building key: 1–64 letters, digits and `-_./`. An address does not fit through: it
/// has spaces, and nameplate keeps no addresses.
pub fn building_key(s: &str, field: &str) -> Result<String, Refusal> {
    let ok = (1..=MAX_BUILDING).contains(&s.chars().count())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok {
        Ok(s.to_owned())
    } else {
        Err(Refusal::new(
            "building-malformed",
            field,
            format!(
                "Ein Gebäude ist ein Schlüssel aus 1 bis {MAX_BUILDING} Buchstaben, Ziffern und -_./, etwa die Nummer des Anschlussobjekts; keine Anschrift."
            ),
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = r#""id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00+01:00","effective":"2024-01-02","source":"test""#;
    const DEVICE: &str = r#""device":"00000000-0000-7000-8000-0000000000a1""#;

    fn parse(rest: &str) -> Result<Fact, Refusal> {
        Fact::parse(&format!("{{{HEAD},{rest}}}"))
    }

    #[test]
    fn decodes_and_normalises() {
        let f = parse(r#""kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"emh","designation":" eHZ ","row":"6.3""#).unwrap();
        assert!(
            matches!(&f.content, Content::BauartRecorded { flag, designation, .. } if flag == "EMH" && designation == "eHZ")
        );
        assert_eq!(Fact::parse(&f.to_json()).unwrap(), f);
    }

    #[test]
    fn refuses_with_codes() {
        let cases = [
            (format!(r#""kind":"removed",{DEVICE},"name":"Erika""#), "fact-malformed", "name"),
            (format!(r#""kind":"installed",{DEVICE},"place":{{"melo":"DE1"}},"role":"meter""#), "place-malformed", "place.melo"),
            (format!(r#""kind":"installed",{DEVICE},"place":{{"site":""}},"role":"meter""#), "place-malformed", "place.site"),
            (format!(r#""kind":"installed",{DEVICE},"place":{{"site":"WS-7"}},"role":"meter","building":"Hauptstraße 5""#), "building-malformed", "building"),
            (format!(r#""kind":"installed",{DEVICE},"place":{{"site":"WS-7"}},"role":"meter","building":"""#), "building-malformed", "building"),
            (format!(r#""kind":"early-end",{DEVICE},"ground":6"#), "ground-unknown", "ground"),
            (format!(r#""kind":"eichung-applied",{DEVICE},"checked":"2024-02-30""#), "date-invalid", ""),
            (format!(r#""kind":"secret",{DEVICE}"#), "fact-malformed", "kind"),
            (format!(r#""kind":"device-received",{DEVICE},"bauart":"00000000-0000-7000-8000-00000000000b","serial":"1","number":"Z","marking":"Mxx""#), "marking-unreadable", "marking"),
            (r#""kind":"corrected","corrects":"00000000-0000-7000-8000-000000000001","replacement":{"kind":"corrected","corrects":"00000000-0000-7000-8000-000000000001","replacement":null}"#.to_owned(), "correction-kind", "replacement.kind"),
        ];
        for (rest, code, field) in cases {
            let r = parse(&rest).unwrap_err();
            assert_eq!((r.code, r.field.as_str()), (code, field), "{rest}: {}", r.message);
        }
        let late = HEAD.replace("\"2024-01-02\"", "\"2300-01-02\"");
        let r = Fact::parse(&format!(r#"{{{late},"kind":"removed",{DEVICE}}}"#)).unwrap_err();
        assert_eq!((r.code, r.field.as_str()), ("date-invalid", "effective"));
    }

    #[test]
    fn batches() {
        let one = format!(r#"{{{HEAD},"kind":"removed",{DEVICE}}}"#);
        assert_eq!(parse_batch(&format!("[{one},{one}]")).unwrap().len(), 2);
        let (i, r) = parse_batch(&format!(r#"[{one},{{"kind":"x"}}]"#)).unwrap_err();
        assert_eq!((i, r.code), (1, "fact-malformed"));
        assert_eq!(parse_batch(&" ".repeat(MAX_BATCH + 1)).unwrap_err().1.code, "request-too-large");
    }

    #[test]
    fn an_exempt_bauart_has_a_reason_and_nothing_else() {
        let fact = |extra: &str| {
            Fact::parse(&format!(
                r#"{{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2026-11-02T08:00:00Z","effective":"2026-11-02","source":"t","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-000000000002","flag":"XMC","designation":"Steuerbox S1"{extra}}}"#
            ))
        };
        let f = fact(r#","exempt":"  Steuerbox, kein Messgerät ""#).unwrap();
        let b = crate::register::device::Bauart::from_content(&f.content).unwrap();
        assert_eq!(b.exempt.as_deref(), Some("Steuerbox, kein Messgerät"));
        assert!(b.frist.is_none());
        let both = fact(r#","exempt":"Steuerbox","row":"6.3""#).unwrap_err();
        assert_eq!((both.code, both.field.as_str()), ("bauart-period", "exempt"));
    }
}
