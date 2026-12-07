//! Lose: candidate lots from the register, and the Losakte.
//!
//! A candidate lot is the installed devices of one Bauart whose running Frist ends in the
//! same year after the same lot extensions (GM-VA SPV 5: one approval and type; equal end
//! and prior extensions make the period and tᵢ equal). The register knows nothing about
//! revision, software version or measuring range; [`UNCHECKED`] names them as the planner's
//! check. The answer is [`stichprobe::assess`]'s; the decision is the Eichbehörde's.

use std::fmt;
use std::str::FromStr;

use jiff::civil::Date;
pub use metering::time::holiday::Bundesland;
use serde::Serialize;
use uuid::Uuid;

use crate::Refusal;
use crate::derivation::Derivation;
use crate::stichprobe::{self, Category, DeviceKind, Lot, LotAssessment};

/// What nameplate cannot check for homogeneity: not in the register (GM-VA SPV 5).
pub const UNCHECKED: [&str; 5] =
    ["Revision", "Softwareversion", "Messbereich", "Fehlergrenzen", "Prüfpunkte"];

/// The GM-VA device kind of an Anlage 7 row, if nameplate has a Stichprobe for it.
#[must_use]
pub fn kind(row: &str) -> Option<DeviceKind> {
    Some(match row {
        "6.1" | "6.2" => DeviceKind::ElectricityInduction,
        "6.3" | "6.4" | "6.5" => DeviceKind::ElectricityElectronic,
        "5.5.1" | "5.5.2" => DeviceKind::Water,
        // 5.6.6 and 5.6.7 have no Eichfrist to extend.
        "5.6.1" | "5.6.2" | "5.6.3" | "5.6.4" | "5.6.5" | "5.6.8" => DeviceKind::Gas,
        "7.1" | "7.2" => DeviceKind::Heat,
        _ => return None,
    })
}

/// The Eichfrist of an Anlage 7 row in whole years, if it has one.
#[must_use]
pub fn period_years(row: &str) -> Option<u8> {
    let (m, ..) = crate::eichfrist::row(row)?;
    match m.eichfrist() {
        metering::vee::eichfrist::Eichfrist::Jahre(n) => Some(n),
        _ => None,
    }
}

/// The category nameplate assumes for a lot, and why (GM-VA SPV 4). 4.1 holds mechanical
/// devices and electronic ones in service before 2019; a later electronic lot is 4.2
/// unless a passed qualification procedure (4.3) is known, which the register does not
/// record.
#[must_use]
pub fn category(kind: DeviceKind, earliest: i16) -> (Category, &'static str) {
    let electronic = matches!(kind, DeviceKind::ElectricityElectronic | DeviceKind::Heat);
    if electronic && earliest >= 2019 {
        (
            Category::K42,
            "angenommen: elektronisch seit 2019, kein bestandenes Qualifizierungsverfahren erfasst",
        )
    } else if electronic {
        (Category::K41, "angenommen: elektronisch, vor 2019 in Verkehr")
    } else {
        (Category::K41, "angenommen: mechanisches Messwerk")
    }
}

/// The candidate lot a device belongs to whenever it is installed: its Bauart has a
/// Stichprobe, its Frist runs to a last day and did not end early. On a Stichtag it is a
/// member if installed then and the lot's year is not past.
#[must_use]
pub fn lot_of(
    bauart: Uuid,
    row: Option<&str>,
    last_day: Option<Date>,
    ended_early: bool,
    extended: u8,
) -> Option<LotId> {
    if ended_early || kind(row?).is_none() {
        return None;
    }
    Some(LotId { bauart, year: last_day?.year(), prior: extended })
}

/// The Anlage 7 rows that form lots, for a store's filter.
pub const ROWS: [&str; 15] = [
    "6.1", "6.2", "6.3", "6.4", "6.5", "5.5.1", "5.5.2", "5.6.1", "5.6.2", "5.6.3", "5.6.4", "5.6.5",
    "5.6.8", "7.1", "7.2",
];

/// A lot's key: Bauart, year of the last day, prior extension years. Written
/// `<bauart>.<year>.<prior>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LotId {
    /// The Bauart.
    pub bauart: Uuid,
    /// The year the members' Frist ends.
    pub year: i16,
    /// The lot extensions already applied, in years.
    pub prior: u8,
}

impl fmt::Display for LotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.bauart, self.year, self.prior)
    }
}

impl FromStr for LotId {
    type Err = Refusal;

    fn from_str(s: &str) -> Result<Self, Refusal> {
        let bad =
            || Refusal::new("lot-id-malformed", "id", "Ein Los heißt <Bauart>.<Jahr>.<Vorverlängerung>.");
        let mut parts = s.split('.');
        let (Some(b), Some(y), Some(p), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad());
        };
        let bauart = Uuid::parse_str(b).map_err(|_| bad())?;
        let year: i16 = y.parse().map_err(|_| bad())?;
        let prior: u8 = p.parse().map_err(|_| bad())?;
        if !(1900..=9999).contains(&year) || y.len() != 4 || p != prior.to_string() {
            return Err(bad());
        }
        Ok(Self { bauart, year, prior })
    }
}

impl Serialize for LotId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// What the register says about one candidate lot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Its key.
    pub id: LotId,
    /// The Anlage 7 row of its Bauart.
    pub row: String,
    /// The period in whole years.
    pub period_years: u8,
    /// Its members' last day.
    pub last_day: Date,
    /// How many members.
    pub size: u32,
    /// The members' start years, each once.
    pub years: Vec<i16>,
}

/// The inputs of a read that are not in the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inputs {
    /// Exchanges per working day.
    pub capacity: u32,
    /// Where the lot is installed, for the public holidays.
    pub state: Bundesland,
    /// The Stichtag.
    pub on: Date,
}

/// A lot's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessed {
    /// The category used.
    pub category: Category,
    /// Why, when it was assumed; `None` when the request named it.
    pub category_reason: Option<&'static str>,
    /// The assessment and its Herleitung; `None` over [`stichprobe::MAX_LOT`] members.
    pub answer: Option<(LotAssessment, Derivation)>,
}

/// Assess a group with the Stichprobe rule; `category` overrides the assumed one.
pub fn assess(g: &Group, category: Option<Category>, i: Inputs) -> Result<Assessed, Refusal> {
    let kind = kind(&g.row).ok_or_else(|| {
        Refusal::new(
            "lot-kind",
            "row",
            format!("Für Anlage 7 Nr. {} kennt nameplate keine Stichprobe.", g.row),
        )
    })?;
    let earliest = g.years.iter().copied().min().unwrap_or(g.id.year);
    let (category, category_reason) = category.map_or_else(
        || {
            let (c, why) = self::category(kind, earliest);
            (c, Some(why))
        },
        |c| (c, None),
    );
    if g.size > stichprobe::MAX_LOT {
        return Ok(Assessed { category, category_reason, answer: None });
    }
    let lot = Lot {
        kind,
        category,
        size: g.size,
        years: g.years.clone(),
        eichfrist_years: g.period_years,
        previously_extended: g.id.prior,
        last_day: Some(g.last_day),
        instruction: None,
        half: false,
        ptb_lot: false,
        capacity: i.capacity,
        state: i.state,
        stichtag: Some(i.on),
    };
    let answer = stichprobe::assess(&lot)?;
    Ok(Assessed { category, category_reason, answer: Some(answer) })
}

/// One member as the Losakte lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AkteRow {
    /// The operator's device number.
    pub number: String,
    /// The serial number.
    pub serial: String,
    /// The manufacturer's FLAG.
    pub flag: String,
    /// The type.
    pub designation: String,
    /// The approval.
    pub approval: Option<String>,
    /// The year its Frist began.
    pub year: Option<i16>,
    /// Its last day.
    pub last_day: Date,
    /// Prior lot extensions in years.
    pub extended: u8,
    /// Their Losnummern.
    pub lots: Vec<String>,
    /// Its place: MeLo or place key.
    pub place: String,
}

/// The Losakte's columns, in order: only what the Prüfstelle needs.
pub const AKTE_COLUMNS: [&str; 10] = [
    "Gerätenummer",
    "Seriennummer",
    "Hersteller",
    "Typ",
    "Zulassung",
    "Jahr",
    "Fristende",
    "Vorverlängerung (Jahre)",
    "frühere Lose",
    "Messlokation/Platz",
];

/// A cell, quoted for `;` CSV and kept from being read as a formula (OWASP CSV injection).
fn cell(out: &mut String, v: &str) {
    let guard = v.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let needs_quotes = guard || v.contains([';', '"', '\n', '\r']);
    if needs_quotes {
        out.push('"');
    }
    if guard {
        out.push('\'');
    }
    for c in v.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    if needs_quotes {
        out.push('"');
    }
}

/// The Losakte: CSV with `;`, UTF-8 with a byte-order mark and CRLF, one row per member
/// sorted by serial number.
#[must_use]
pub fn losakte(rows: &mut [AkteRow]) -> String {
    rows.sort_by(|a, b| (&a.flag, &a.serial).cmp(&(&b.flag, &b.serial)));
    let mut out = String::from('\u{feff}');
    out.push_str(&AKTE_COLUMNS.join(";"));
    out.push_str("\r\n");
    for r in rows.iter() {
        let year = r.year.map(|y| y.to_string()).unwrap_or_default();
        let last = crate::derivation::de(Some(r.last_day));
        let fields = [
            r.number.as_str(),
            r.serial.as_str(),
            r.flag.as_str(),
            r.designation.as_str(),
            r.approval.as_deref().unwrap_or(""),
            year.as_str(),
            last.as_str(),
            &r.extended.to_string(),
            &r.lots.join(", "),
            r.place.as_str(),
        ];
        for (i, f) in fields.iter().enumerate() {
            if i > 0 {
                out.push(';');
            }
            cell(&mut out, f);
        }
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn group(row: &str, size: u32, years: &[i16], last: Date, prior: u8) -> Group {
        Group {
            id: LotId { bauart: Uuid::nil(), year: last.year(), prior },
            row: row.into(),
            period_years: 16,
            last_day: last,
            size,
            years: years.to_vec(),
        }
    }

    fn inputs() -> Inputs {
        Inputs { capacity: 60, state: Bundesland::Nw, on: date(2026, 11, 2) }
    }

    #[test]
    fn rows_map_to_kinds_and_others_have_none() {
        assert_eq!(kind("6.1"), Some(DeviceKind::ElectricityInduction));
        assert_eq!(kind("6.3"), Some(DeviceKind::ElectricityElectronic));
        assert_eq!(kind("5.5.1"), Some(DeviceKind::Water));
        assert_eq!(kind("5.6.2"), Some(DeviceKind::Gas));
        assert_eq!(kind("7.1"), Some(DeviceKind::Heat));
        for none in ["6.6", "6.8", "5.6.6", "5.6.7", "5.6.9", "5.5.3", "10.1", "7.3", ""] {
            assert_eq!(kind(none), None, "{none}");
        }
    }

    // [006-lose/SR-005]
    #[test]
    fn the_category_is_assumed_and_said_so() {
        assert_eq!(category(DeviceKind::ElectricityElectronic, 2020).0, Category::K42);
        assert_eq!(category(DeviceKind::ElectricityElectronic, 2018).0, Category::K41);
        assert_eq!(category(DeviceKind::Gas, 2022).0, Category::K41);
        let a = assess(&group("6.3", 600, &[2020], date(2028, 12, 31), 0), None, inputs()).unwrap();
        assert_eq!(a.category, Category::K42);
        assert!(a.category_reason.unwrap().starts_with("angenommen"));
        let named = assess(&group("6.3", 600, &[2020], date(2028, 12, 31), 0), Some(Category::K43), inputs())
            .unwrap();
        assert_eq!((named.category, named.category_reason), (Category::K43, None));
    }

    // [006-lose/SR-005]
    #[test]
    fn a_lot_is_assessed_exactly_as_the_stichprobe_rule() {
        let g = group("6.1", 4812, &[2011], date(2027, 12, 31), 0);
        let a = assess(&g, None, inputs()).unwrap().answer.unwrap();
        let lot = Lot {
            kind: DeviceKind::ElectricityInduction,
            category: Category::K41,
            size: 4812,
            years: vec![2011],
            eichfrist_years: 16,
            previously_extended: 0,
            last_day: Some(date(2027, 12, 31)),
            instruction: None,
            half: false,
            ptb_lot: false,
            capacity: 60,
            state: Bundesland::Nw,
            stichtag: Some(date(2026, 11, 2)),
        };
        assert_eq!(a, stichprobe::assess(&lot).unwrap());
        assert_eq!(a.0.decision, stichprobe::DECISION);
    }

    // [006-lose/SR-006]
    #[test]
    fn a_lot_beyond_the_tables_is_not_assessed() {
        let g = group("6.1", stichprobe::MAX_LOT + 1, &[2011], date(2027, 12, 31), 0);
        assert!(assess(&g, None, inputs()).unwrap().answer.is_none());
    }

    #[test]
    fn every_lot_row_has_a_kind_and_a_period() {
        assert!(ROWS.iter().all(|r| kind(r).is_some() && period_years(r).is_some()), "{ROWS:?}");
        assert_eq!(period_years("6.1"), Some(16));
        let n = ["6.1", "6.2", "6.3", "6.4", "6.5", "5.5.1", "5.5.2", "7.1", "7.2"].len() + 6;
        assert_eq!(ROWS.len(), n);
    }

    #[test]
    fn lot_ids_round_trip_and_refuse_the_rest() {
        let id = LotId { bauart: Uuid::nil(), year: 2027, prior: 5 };
        assert_eq!(id.to_string().parse::<LotId>().unwrap(), id);
        for bad in [
            "",
            "x.2027.0",
            "00000000-0000-0000-0000-000000000000.27.0",
            "00000000-0000-0000-0000-000000000000.2027.05",
            "00000000-0000-0000-0000-000000000000.2027.0.1",
        ] {
            assert_eq!(bad.parse::<LotId>().unwrap_err().code, "lot-id-malformed", "{bad}");
        }
    }

    fn member(serial: &str) -> AkteRow {
        AkteRow {
            number: "Z-1".into(),
            serial: serial.into(),
            flag: "EMH".into(),
            designation: "eHZ".into(),
            approval: Some("PTB-1;2".into()),
            year: Some(2011),
            last_day: date(2027, 12, 31),
            extended: 5,
            lots: vec!["MS-2021-007".into()],
            place: "DE0001".into(),
        }
    }

    // [006-lose/SR-004]
    #[test]
    fn the_losakte_keeps_formulas_out_and_its_columns_fixed() {
        let mut rows = vec![member("=HYPERLINK(1)"), member("123"), member("@SUM(A1)"), member("-1")];
        let csv = losakte(&mut rows);
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(lines[0], AKTE_COLUMNS.join(";"));
        assert_eq!(lines.len(), 6, "header, four rows, trailing empty");
        assert!(csv.contains("\"'=HYPERLINK(1)\""));
        assert!(csv.contains("\"'@SUM(A1)\""));
        assert!(csv.contains("\"'-1\""));
        assert!(csv.contains("\"PTB-1;2\""), "a delimiter is quoted");
        assert!(lines[1].contains(";31.12.2027;5;MS-2021-007;DE0001"));
        for l in &lines[1..5] {
            assert_eq!(l.matches(';').count() - usize::from(l.contains("PTB-1;2")), 9);
        }
    }
}
