//! Can this lot still be saved? Sampling by MessEV § 35 and the GM-VA SPV (07.11.2023).
//!
//! The Eichbehörde decides; nameplate prepares. Given a lot, [`assess`] answers with its
//! Herleitung: the lot's binding end, whether the year spread fits the category, the
//! sample plan (Anhang 2 single or double, Anhang 3 with the LQ the formula allows), the
//! extension, when the application window opens, the latest safe day to begin testing,
//! the best start window, and what each start year would gain.
//!
//! The latest safe test start is an inference from MessEV § 35 Nr. 7 and GM-VA SPV 1 and
//! 7.2: the lot's end, minus the replacement of the whole lot in working days, minus one
//! month of coordination between the authorities, minus the removal-to-test time.

use std::fmt::Write as _;

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use metering::time::holiday::Bundesland;
use metering::vee::eichfrist::{Eichfrist as MFrist, Fristbeginn, Gueltigkeit};
use serde::Serialize;

use crate::derivation::{Derivation, Step, de};
use crate::eichfrist::{check_date, check_year};
use crate::{Refusal, citations};

/// Every lot answer says who decides.
pub const DECISION: &str = "Die Entscheidung trifft die Eichbehörde.";

/// The largest lot the tables cover.
pub const MAX_LOT: u32 = 150_000;
/// The most member years a request may list.
pub const MAX_YEARS: usize = 1_000;
/// How far back the replacement walk goes before it gives up (in working days, about ten years).
const MAX_REPLACEMENT_DAYS: u32 = 2_600;

/// What a lot is made of, as the GM-VA SPV distinguishes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    /// Electricity meters with an induction (Ferraris) element.
    ElectricityInduction,
    /// Electricity meters with an electronic element.
    ElectricityElectronic,
    /// Electronic add-ons.
    Auxiliary,
    /// Gas meters.
    Gas,
    /// Water meters.
    Water,
    /// Heat and cold meters.
    Heat,
    /// Heat sub-assemblies: calculators, wire-wound and long thin-film sensors.
    HeatPart,
}

impl DeviceKind {
    /// Every kind, in this order.
    pub const ALL: [Self; 7] = [
        Self::ElectricityInduction,
        Self::ElectricityElectronic,
        Self::Auxiliary,
        Self::Gas,
        Self::Water,
        Self::Heat,
        Self::HeatPart,
    ];

    /// The code on the wire.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ElectricityInduction => "electricity-induction",
            Self::ElectricityElectronic => "electricity-electronic",
            Self::Auxiliary => "auxiliary",
            Self::Gas => "gas",
            Self::Water => "water",
            Self::Heat => "heat",
            Self::HeatPart => "heat-part",
        }
    }

    /// A German label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ElectricityInduction => "Elektrizitätszähler mit Induktionsmesswerk",
            Self::ElectricityElectronic => "Elektrizitätszähler mit elektronischem Messwerk",
            Self::Auxiliary => "Elektronische Zusatzeinrichtungen",
            Self::Gas => "Gaszähler",
            Self::Water => "Wasserzähler",
            Self::Heat => "Wärmezähler",
            Self::HeatPart => "Wärme-Teilgeräte (Rechenwerke, Temperaturfühler)",
        }
    }

    /// The kind of a code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.code() == code)
    }

    /// The most years the members of a category 4.1 lot may differ (GM-VA SPV 4.1).
    const fn spread_4_1(self, ptb_lot: bool) -> u8 {
        match self {
            Self::ElectricityInduction if ptb_lot => 3,
            Self::ElectricityInduction | Self::ElectricityElectronic | Self::Auxiliary => 2,
            Self::Gas | Self::Water | Self::Heat | Self::HeatPart => 1,
        }
    }

    /// The extension of a category 4.1 lot (GM-VA SPV 4.1).
    const fn extension_4_1(self) -> u8 {
        match self {
            Self::ElectricityInduction | Self::ElectricityElectronic | Self::Auxiliary => 5,
            Self::Gas => 4,
            Self::Water | Self::Heat => 3,
            Self::HeatPart => 6,
        }
    }

    /// Removal to test (GM-VA SPV 7.2): six months or 28 calendar days.
    fn removal_before_tests(self) -> (jiff::Span, &'static str, crate::derivation::Citation) {
        match self {
            Self::ElectricityInduction | Self::ElectricityElectronic => {
                (6.months(), "6 Monate", citations::GMVA_7_2_1)
            }
            Self::Auxiliary => (6.months(), "6 Monate", citations::GMVA_7_2_5),
            Self::Gas | Self::Water => (28.days(), "28 Kalendertage", citations::GMVA_7_2_2),
            Self::Heat | Self::HeatPart => (28.days(), "28 Kalendertage", citations::GMVA_7_2_4),
        }
    }
}

/// The GM-VA SPV device category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// 4.1 mechanical devices and electronic devices in service before 2019.
    K41,
    /// 4.2 new electronic devices without a passed qualification procedure.
    K42,
    /// 4.3 new electronic devices with a passed qualification procedure.
    K43,
}

impl Category {
    /// The category of a code („4.1").
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "4.1" => Some(Self::K41),
            "4.2" => Some(Self::K42),
            "4.3" => Some(Self::K43),
            _ => None,
        }
    }

    /// Its code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::K41 => "4.1",
            Self::K42 => "4.2",
            Self::K43 => "4.3",
        }
    }

    fn citation(self) -> crate::derivation::Citation {
        let [a, b, c] = citations::GMVA_CATEGORY;
        match self {
            Self::K41 => a,
            Self::K42 => b,
            Self::K43 => c,
        }
    }
}

/// Which sampling instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instruction {
    /// Anhang 2 Tabelle 1, single sampling.
    A,
    /// Anhang 2 Tabelle 2, double sampling.
    A2,
    /// Anhang 3, LQ-indexed.
    B,
}

impl Instruction {
    /// The instruction of a code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "A" => Some(Self::A),
            "A2" => Some(Self::A2),
            "B" => Some(Self::B),
            _ => None,
        }
    }
}

/// One stage of a sample plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Stage {
    /// Sample size of this stage.
    pub n: u16,
    /// Cumulative sample size.
    pub cumulative: u16,
    /// Accept with at most this many faulty devices (cumulative).
    pub ac: u16,
    /// Reject with at least this many (cumulative); `None` where the table gives none (Anhang 3).
    pub re: Option<u16>,
}

/// A sample plan from the tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    /// „A", „A2" or „B".
    pub kind: &'static str,
    /// Where it comes from.
    pub table: &'static str,
    /// The table row (its „Nr.").
    pub row: u8,
    /// The lot sizes the row covers.
    pub lot_sizes: [u32; 2],
    /// The stages: one, or two for double sampling.
    pub stages: Vec<Stage>,
    /// For double sampling: the faulty counts after stage 1 that call for stage 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second_stage_if: Option<&'static str>,
    /// Replacement devices allowed in all (8.4).
    pub replacements: u16,
    /// Replacement devices allowed for 8.4 a) to f).
    pub replacements_a_f: u16,
    /// Plan B: the largest faulty share allowed, in percent, two decimals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_percent: Option<String>,
    /// Plan B: the LQ column used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lq: Option<String>,
}

/// Anhang 2 Tabelle 1: (from, to, n, Ac, Re, E, Ex).
const A1: [(u32, u32, u16, u16, u16, u16, u16); 9] = [
    (25, 90, 24, 0, 1, 5, 3),
    (91, 150, 26, 0, 1, 6, 3),
    (151, 280, 28, 0, 1, 6, 3),
    (281, 500, 32, 0, 1, 7, 3),
    (501, 1_200, 50, 1, 2, 10, 3),
    (1_201, 3_200, 80, 3, 4, 16, 5),
    (3_201, 10_000, 125, 5, 6, 25, 8),
    (10_001, 35_000, 200, 10, 11, 40, 12),
    (35_001, 150_000, 315, 18, 19, 63, 19),
];

#[allow(clippy::type_complexity)]
/// Anhang 2 Tabelle 2: (from, to, n per stage, Ac1, Re1, Ac2, Re2, second stage if, E, Ex).
const A2: [(u32, u32, u16, u16, u16, u16, u16, &str, u16, u16); 5] = [
    (25, 1_200, 32, 0, 2, 1, 2, "1", 6, 2),
    (1_201, 3_200, 50, 1, 4, 4, 5, "2–3", 10, 3),
    (3_201, 10_000, 80, 2, 5, 6, 7, "3–4", 16, 5),
    (10_001, 35_000, 125, 5, 9, 12, 13, "6–8", 25, 8),
    (35_001, 150_000, 200, 9, 14, 23, 24, "10–13", 40, 12),
];

/// Anhang 3: the LQ columns in hundredths of a percent.
const LQ: [u16; 7] = [169, 200, 231, 270, 315, 364, 417];
/// Anhang 3 lot-size rows.
const B_ROWS: [(u32, u32); 9] = [
    (51, 90),
    (91, 150),
    (151, 280),
    (281, 500),
    (501, 1_200),
    (1_201, 3_200),
    (3_201, 10_000),
    (10_001, 35_000),
    (35_001, 150_000),
];
/// Anhang 3 Tabelle B Teil 1 and 2: per row, per LQ column, (n, Ac, E, Ex).
const B: [[(u16, u16, u16, u16); 7]; 9] = [
    [
        (52, 0, 11, 4),
        (50, 0, 10, 3),
        (50, 0, 10, 3),
        (47, 0, 10, 3),
        (44, 0, 9, 3),
        (38, 0, 8, 3),
        (37, 0, 8, 3),
    ],
    [
        (81, 0, 16, 5),
        (80, 0, 16, 5),
        (70, 0, 14, 5),
        (65, 0, 13, 4),
        (55, 0, 11, 4),
        (48, 0, 10, 3),
        (46, 0, 10, 3),
    ],
    [
        (103, 0, 21, 7),
        (95, 0, 19, 6),
        (83, 0, 17, 6),
        (72, 0, 15, 5),
        (65, 0, 13, 4),
        (56, 0, 12, 4),
        (49, 0, 10, 3),
    ],
    [
        (118, 0, 24, 8),
        (105, 0, 21, 7),
        (88, 0, 18, 6),
        (80, 0, 16, 5),
        (80, 0, 16, 5),
        (59, 0, 12, 4),
        (52, 0, 11, 4),
    ],
    [
        (128, 0, 26, 8),
        (125, 0, 25, 8),
        (110, 0, 22, 7),
        (95, 0, 19, 6),
        (125, 1, 25, 8),
        (103, 1, 21, 7),
        (90, 1, 18, 6),
    ],
    [
        (150, 0, 30, 9),
        (200, 1, 40, 12),
        (164, 1, 33, 10),
        (141, 1, 29, 9),
        (125, 1, 25, 8),
        (125, 1, 25, 8),
        (125, 2, 25, 8),
    ],
    [
        (227, 1, 46, 14),
        (200, 1, 40, 12),
        (200, 1, 40, 12),
        (200, 2, 40, 12),
        (200, 3, 40, 12),
        (200, 3, 40, 12),
        (200, 4, 40, 12),
    ],
    [
        (315, 2, 63, 19),
        (315, 3, 63, 19),
        (315, 3, 63, 19),
        (315, 4, 63, 19),
        (315, 5, 63, 19),
        (315, 7, 63, 19),
        (315, 8, 63, 19),
    ],
    [
        (500, 4, 100, 30),
        (500, 5, 100, 30),
        (500, 7, 100, 30),
        (500, 8, 100, 30),
        (500, 10, 100, 30),
        (500, 13, 100, 30),
        (500, 15, 100, 30),
    ],
];

fn hundredths(h: u32) -> String {
    format!("{}.{:02}", h / 100, h % 100)
}

fn lq_text(h: u16) -> String {
    let s = hundredths(u32::from(h));
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Plan A single sampling for a lot size.
#[must_use]
pub fn plan_a(size: u32) -> Option<Plan> {
    A1.iter().enumerate().find(|(_, r)| (r.0..=r.1).contains(&size)).map(|(i, r)| Plan {
        kind: "A",
        table: "GM-VA SPV Anhang 2 Tabelle 1",
        row: u8::try_from(i + 1).unwrap_or(0),
        lot_sizes: [r.0, r.1],
        stages: vec![Stage { n: r.2, cumulative: r.2, ac: r.3, re: Some(r.4) }],
        second_stage_if: None,
        replacements: r.5,
        replacements_a_f: r.6,
        p_percent: None,
        lq: None,
    })
}

/// Plan A double sampling for a lot size.
#[must_use]
pub fn plan_a2(size: u32) -> Option<Plan> {
    A2.iter().enumerate().find(|(_, r)| (r.0..=r.1).contains(&size)).map(|(i, r)| Plan {
        kind: "A2",
        table: "GM-VA SPV Anhang 2 Tabelle 2",
        row: u8::try_from(i + 1).unwrap_or(0),
        lot_sizes: [r.0, r.1],
        stages: vec![
            Stage { n: r.2, cumulative: r.2, ac: r.3, re: Some(r.4) },
            Stage { n: r.2, cumulative: r.2.saturating_mul(2), ac: r.5, re: Some(r.6) },
        ],
        second_stage_if: Some(r.7),
        replacements: r.8,
        replacements_a_f: r.9,
        p_percent: None,
        lq: None,
    })
}

/// The largest faulty share allowed at test time, p = 5 · (tᵢ − 1) / (tᵢ + T) percent,
/// in hundredths of a percent rounded half up; `None` when tᵢ < 2.
#[must_use]
pub fn p_hundredths(t_i: u32, t: u32) -> Option<u32> {
    let a = 1_000u32.checked_mul(t_i.checked_sub(1).filter(|&x| x > 0)?)?;
    let b = t_i.checked_add(t)?;
    // 500 · (tᵢ − 1) / (tᵢ + T), half up: (1000 · (tᵢ − 1) + (tᵢ + T)) / (2 · (tᵢ + T)).
    Some(a.checked_add(b)? / b.checked_mul(2)?)
}

/// Plan B for a lot size, the Eichfrist with all prior extensions tᵢ and the extension T.
/// `Err(None)` without a row for the size; `Err(Some(p))` when no LQ column lies below p.
#[allow(clippy::many_single_char_names)]
pub fn plan_b(size: u32, t_i: u32, t: u32) -> Result<Plan, Option<u32>> {
    let (i, row) = B_ROWS.iter().enumerate().find(|(_, r)| (r.0..=r.1).contains(&size)).ok_or(None)?;
    let p = p_hundredths(t_i, t).ok_or(None)?;
    // LQ < p ⟺ h · (tᵢ + T) < 500 · (tᵢ − 1), exact.
    let right = 500u64 * u64::from(t_i.saturating_sub(1));
    let (j, h) = LQ
        .iter()
        .enumerate()
        .rev()
        .find(|(_, h)| u64::from(**h) * u64::from(t_i + t) < right)
        .ok_or(Some(p))?;
    let values = B.get(i).and_then(|r| r.get(j)).copied().ok_or(None)?;
    Ok(Plan {
        kind: "B",
        table: if j < 4 {
            "GM-VA SPV Anhang 3 Tabelle B Teil 1"
        } else {
            "GM-VA SPV Anhang 3 Tabelle B Teil 2"
        },
        row: u8::try_from(i + 1).unwrap_or(0),
        lot_sizes: [row.0, row.1],
        stages: vec![Stage { n: values.0, cumulative: values.0, ac: values.1, re: None }],
        second_stage_if: None,
        replacements: values.2,
        replacements_a_f: values.3,
        p_percent: Some(hundredths(p)),
        lq: Some(lq_text(*h)),
    })
}

/// A lot as the planner describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot {
    /// What it is made of.
    pub kind: DeviceKind,
    /// Its category.
    pub category: Category,
    /// How many devices.
    pub size: u32,
    /// The marking or verification years of its members.
    pub years: Vec<i16>,
    /// The Eichfrist in years (Anlage 7).
    pub eichfrist_years: u8,
    /// The sum of all prior extensions in years.
    pub previously_extended: u8,
    /// The lot's current last day; required after a prior extension.
    pub last_day: Option<Date>,
    /// The instruction; default A, and B for category 4.2.
    pub instruction: Option<Instruction>,
    /// Category 4.3: half instead of the full Eichfrist.
    pub half: bool,
    /// A Ferraris lot formed under the PTB-Mitteilungen procedures (spread 3).
    pub ptb_lot: bool,
    /// Replacements per working day.
    pub capacity: u32,
    /// Where it is installed, for the public holidays.
    pub state: Bundesland,
    /// The day the question is asked, if the answer should judge it.
    pub stichtag: Option<Date>,
}

/// Whether the lot can be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Sampling can still start in time.
    Savable,
    /// The latest safe start lies before the day asked.
    TooLate,
    /// The latest safe start lies before the application window opens.
    NotSavable,
    /// The lot cannot be sampled (size or spread).
    NotSampleable,
}

impl Verdict {
    /// Its code on the wire.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Savable => "savable",
            Self::TooLate => "too-late",
            Self::NotSavable => "not-savable",
            Self::NotSampleable => "not-sampleable",
        }
    }

    /// The verdict in German.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Savable => "rettbar",
            Self::TooLate => "zu spät: der sichere Prüfbeginn ist verstrichen, Tauschplan nötig",
            Self::NotSavable => {
                "nicht rettbar: Ersatz dauert länger als das Antragsfenster, Tauschplan nötig"
            }
            Self::NotSampleable => "nicht stichprobenfähig: Tauschplan nötig",
        }
    }
}

/// The year spread check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Spread {
    /// Years allowed.
    pub allowed: u8,
    /// Years found (max − min).
    pub actual: i32,
    /// Within the limit.
    pub ok: bool,
    /// The members' years that break it.
    pub outside: Vec<i16>,
}

/// One start year and what it gains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartYear {
    /// Tests begin in this year.
    pub year: i16,
    /// The extended last day.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub extended_to: Date,
}

/// A window of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Window {
    /// First day.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub from: Date,
    /// Last day.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub to: Date,
}

/// The answer for a lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LotAssessment {
    /// Who decides.
    pub decision: &'static str,
    /// The verdict.
    pub verdict: Verdict,
    /// The lot's binding last day (its earliest member).
    #[serde(serialize_with = "crate::derivation::iso")]
    pub last_day: Date,
    /// The year spread.
    pub spread: Spread,
    /// The sample plan, if the lot can be sampled.
    pub plan: Option<Plan>,
    /// The extension in years.
    pub extension_years: u8,
    /// The first day an application may be made.
    #[serde(serialize_with = "crate::derivation::iso")]
    pub window_opens: Date,
    /// Working days to replace the whole lot.
    pub replacement_days: u32,
    /// The day replacement of the whole lot would have to begin.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub replacement_starts: Option<Date>,
    /// The latest safe day to begin testing.
    #[serde(serialize_with = "crate::derivation::iso_opt")]
    pub safe_start: Option<Date>,
    /// The best days to begin testing.
    pub best_window: Option<Window>,
    /// Each possible start year and its extended end.
    pub by_start_year: Vec<StartYear>,
}

fn years(n: i32) -> String {
    if n == 1 { "1 Jahr".to_owned() } else { format!("{n} Jahre") }
}

fn calendar() -> Refusal {
    Refusal::new("calendar", "", "Ein Datum verlässt den unterstützten Kalender.")
}

fn working_day(d: Date, state: Bundesland) -> bool {
    !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday) && !state.is_holiday(d)
}

/// Assess a lot.
#[allow(clippy::too_many_lines)]
pub fn assess(lot: &Lot) -> Result<(LotAssessment, Derivation), Refusal> {
    check(lot)?;
    let mut steps = Vec::new();
    let earliest = lot
        .years
        .iter()
        .copied()
        .min()
        .ok_or_else(|| Refusal::new("years-empty", "years", "Das Los braucht mindestens ein Jahr."))?;
    let latest_start = lot.years.iter().copied().max().unwrap_or(earliest);

    // 1. The binding end: the earliest member.
    let last = match lot.last_day {
        Some(d) => d,
        None => {
            Gueltigkeit::new(MFrist::Jahre(lot.eichfrist_years), Fristbeginn::Kennzeichnungsjahr(earliest))
                .ok()
                .and_then(|g| g.last_day())
                .ok_or_else(calendar)?
        }
    };
    let text = if lot.last_day.is_some() {
        format!("Eichfrist des Loses endet am {} (angegeben)", de(Some(last)))
    } else {
        format!(
            "Frühestes Jahr im Los {earliest} + {} Jahre; das Los ist an sein frühestes Mitglied gebunden",
            lot.eichfrist_years
        )
    };
    steps.push(
        Step::new(citations::GMVA_1_RESPECTIVE, text, de(Some(last)))
            .with("earliest_year", earliest.to_string())
            .with("period_years", lot.eichfrist_years.to_string()),
    );

    // 2. Year spread.
    let permitted = match lot.category {
        Category::K41 => lot.kind.spread_4_1(lot.ptb_lot),
        Category::K42 => 0,
        Category::K43 => 1,
    };
    let limit = earliest.saturating_add(i16::from(permitted));
    let mut beyond: Vec<i16> = lot.years.iter().copied().filter(|j| *j > limit).collect();
    beyond.sort_unstable();
    beyond.dedup();
    let spread = Spread {
        allowed: permitted,
        actual: i32::from(latest_start) - i32::from(earliest),
        ok: beyond.is_empty(),
        outside: beyond.clone(),
    };
    steps.push(
        Step::new(
            lot.category.citation(),
            format!(
                "Kategorie {}, {}: höchstens {} Unterschied der Jahresangaben",
                lot.category.code(),
                lot.kind.label(),
                years(i32::from(permitted))
            ),
            if spread.ok {
                format!("{}: passt", years(spread.actual))
            } else {
                format!(
                    "{}: zu viel, außerhalb: {}",
                    years(spread.actual),
                    beyond.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
                )
            },
        )
        .with("category", lot.category.code())
        .with("years", format!("{earliest}–{latest_start}")),
    );

    // 3. Extension.
    let extension = match lot.category {
        Category::K41 => lot.kind.extension_4_1(),
        Category::K42 => 2,
        Category::K43 if lot.half => lot.eichfrist_years.div_ceil(2),
        Category::K43 => lot.eichfrist_years,
    };
    steps.push(
        Step::new(
            citations::GMVA_4,
            format!("Verlängerung in Kategorie {}", lot.category.code()),
            format!("{extension} Jahre"),
        )
        .with("extension_years", extension.to_string()),
    );

    // 4. Size and plan.
    let instruction = lot.instruction.unwrap_or(if lot.category == Category::K42 {
        Instruction::B
    } else {
        Instruction::A
    });
    let t_i = u32::from(lot.eichfrist_years) + u32::from(lot.previously_extended);
    let plan = if lot.size <= 50 {
        steps.push(
            Step::new(citations::GMVA_LOS_50, format!("Losumfang {}", lot.size), "keine Stichprobe möglich")
                .with("size", lot.size.to_string())
                .inferred(),
        );
        None
    } else {
        match instruction {
            Instruction::A => plan_a(lot.size).inspect(|p| {
                steps.push(plan_step(citations::GMVA_ANNEX_2_T1, p, lot.size));
            }),
            Instruction::A2 => plan_a2(lot.size).inspect(|p| {
                steps.push(plan_step(citations::GMVA_ANNEX_2_T2, p, lot.size));
            }),
            Instruction::B => match plan_b(lot.size, t_i, u32::from(extension)) {
                Ok(p) => {
                    steps.push(
                        plan_step(citations::GMVA_ANNEX_3_LQ, &p, lot.size)
                            .with("t_i", t_i.to_string())
                            .with("T", extension.to_string()),
                    );
                    Some(p)
                }
                Err(p) => {
                    let msg = p.map_or_else(
                        || "keine Zeile in Anhang 3".to_owned(),
                        |p| format!("p = {} %: keine LQ-Spalte darunter", hundredths(p)),
                    );
                    steps.push(
                        Step::new(citations::GMVA_ANNEX_3_LQ, "Stichprobenanweisung B", msg)
                            .with("t_i", t_i.to_string()),
                    );
                    None
                }
            },
        }
    };

    // 5. The application window.
    let expiry = last.tomorrow().map_err(|_| calendar())?;
    let window = expiry.checked_sub(2.years()).map_err(|_| calendar())?;
    steps.push(
        Step::new(
            citations::MESSEV_35_APPLICATION,
            "Antrag frühestens zwei Jahre vor Ablauf",
            de(Some(window)),
        )
        .with("last_day", last.to_string()),
    );

    // 6. Replacement of the whole lot, counted back in working days.
    let day_count = lot.size.div_ceil(lot.capacity);
    let mut replacement_start = None;
    if day_count <= MAX_REPLACEMENT_DAYS {
        let mut d = last;
        let mut counted = 0;
        loop {
            if working_day(d, lot.state) {
                counted += 1;
                if counted == day_count {
                    replacement_start = Some(d);
                    break;
                }
            }
            d = d.yesterday().map_err(|_| calendar())?;
        }
    }
    steps.push(
        Step::new(
            citations::MESSEV_35_NR7,
            format!(
                "Ersatz des ganzen Loses: {} Zähler bei {} pro Arbeitstag = {day_count} Arbeitstage ({})",
                lot.size,
                lot.capacity,
                lot.state.name()
            ),
            replacement_start
                .map_or_else(|| "länger als zehn Jahre".to_owned(), |d| format!("ab {}", de(Some(d)))),
        )
        .with("size", lot.size.to_string())
        .with("capacity_per_day", lot.capacity.to_string())
        .with("state", lot.state.as_str())
        .inferred(),
    );

    // 7. Coordination and removal to test → latest safe start.
    let (removal, removal_text, removal_citation) = lot.kind.removal_before_tests();
    let safe = match replacement_start {
        Some(e) => {
            let after_coordination = e.checked_sub(1.month()).map_err(|_| calendar())?;
            steps.push(Step::new(
                citations::GMVA_1_COORDINATION,
                "Abstimmung der Behörden: bis zu einem Monat",
                format!("bis {}", de(Some(after_coordination))),
            ));
            let s = after_coordination.checked_sub(removal).map_err(|_| calendar())?;
            steps.push(
                Step::new(
                    removal_citation,
                    format!("Ausbau bis Prüfung: {removal_text} angesetzt"),
                    de(Some(s)),
                )
                .with("removal_to_test", removal_text)
                .on(s)
                .inferred(),
            );
            Some(s)
        }
        None => None,
    };

    // 8. Verdict, best window, start years.
    let verdict = if !spread.ok || plan.is_none() {
        Verdict::NotSampleable
    } else {
        match safe {
            Some(s) if s < window => Verdict::NotSavable,
            None => Verdict::NotSavable,
            Some(s) if lot.stichtag.is_some_and(|t| t > s) => Verdict::TooLate,
            Some(_) => Verdict::Savable,
        }
    };
    let mut best = None;
    let mut start_years = Vec::new();
    if verdict == Verdict::Savable
        && let Some(s) = safe
    {
        let year_start = Date::new(s.year(), 1, 1).map_err(|_| calendar())?;
        let mut from_day = year_start.max(window);
        if let Some(t) = lot.stichtag {
            from_day = from_day.max(t);
        }
        best = Some(Window { from: from_day, to: s });
        let first_one = lot.stichtag.map_or(window.year(), |t| t.year().max(window.year()));
        for year in first_one..=s.year() {
            let until =
                Date::new(year.saturating_add(i16::from(extension)), 12, 31).map_err(|_| calendar())?;
            start_years.push(StartYear { year, extended_to: until });
        }
        let listing = start_years
            .iter()
            .map(|j| format!("Beginn {} → bis {}", j.year, de(Some(j.extended_to))))
            .collect::<Vec<_>>()
            .join("; ");
        steps.push(Step::new(
            citations::GMVA_1_EXTENSION,
            format!("Bester Prüfbeginn {}–{}", de(Some(from_day)), de(Some(s))),
            listing,
        ));
    }
    steps.push(Step::new(citations::GMVA_1_BESCHEID, DECISION, verdict.text()));

    let summary = match (verdict, safe) {
        (Verdict::Savable, Some(s)) => {
            format!("Spätester sicherer Prüfbeginn: {}. {DECISION}", de(Some(s)))
        }
        _ => format!("Das Los ist {}. {DECISION}", verdict.text()),
    };
    let h = if verdict == Verdict::NotSampleable {
        Derivation::without_value(steps, summary)
    } else {
        Derivation::from_steps(steps, summary)
    };
    Ok((
        LotAssessment {
            decision: DECISION,
            verdict,
            last_day: last,
            spread,
            plan,
            extension_years: extension,
            window_opens: window,
            replacement_days: day_count,
            replacement_starts: replacement_start,
            safe_start: safe,
            best_window: best,
            by_start_year: start_years,
        },
        h,
    ))
}

fn plan_step(citation: crate::derivation::Citation, p: &Plan, size: u32) -> Step {
    let stages = p
        .stages
        .iter()
        .map(|s| match s.re {
            Some(re) => format!("n {} (kum. {}), Ac {}, Re {re}", s.n, s.cumulative, s.ac),
            None => format!("n {}, Ac {}", s.n, s.ac),
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let mut text = format!("{}, Nr. {} ({}–{})", p.table, p.row, p.lot_sizes[0], p.lot_sizes[1]);
    if let (Some(pp), Some(lq)) = (&p.p_percent, &p.lq) {
        let _ = write!(text, ": p = {pp} %, LQ {lq}");
    }
    Step::new(citation, text, format!("{stages} · Ersatz {}/{}", p.replacements, p.replacements_a_f))
        .with("size", size.to_string())
}

fn check(lot: &Lot) -> Result<(), Refusal> {
    if lot.years.is_empty() {
        return Err(Refusal::new("years-empty", "years", "Das Los braucht mindestens ein Jahr."));
    }
    if lot.years.len() > MAX_YEARS {
        return Err(Refusal::new("years-too-many", "years", format!("Höchstens {MAX_YEARS} Jahresangaben.")));
    }
    for j in &lot.years {
        check_year(*j, "years")?;
    }
    if lot.size == 0 {
        return Err(Refusal::new("size-zero", "size", "Ein Los braucht mindestens ein Gerät."));
    }
    if lot.size > MAX_LOT {
        return Err(Refusal::new(
            "lot-too-large",
            "size",
            format!("Die Tabellen reichen bis {MAX_LOT} Geräte."),
        ));
    }
    if lot.capacity == 0 {
        return Err(Refusal::new(
            "capacity-zero",
            "capacity_per_day",
            "Die Kapazität muss mindestens 1 Wechsel pro Arbeitstag sein.",
        ));
    }
    if lot.eichfrist_years == 0 {
        return Err(Refusal::new(
            "period-zero",
            "period_years",
            "Eine Eichfrist von null ist nicht möglich.",
        ));
    }
    if lot.previously_extended > 0 && lot.last_day.is_none() {
        return Err(Refusal::new(
            "last-day-required",
            "last_day",
            "Nach einer früheren Verlängerung braucht das Los sein aktuelles Fristende.",
        ));
    }
    if let Some(d) = lot.last_day {
        check_date(d, "last_day")?;
    }
    if let Some(d) = lot.stichtag {
        check_date(d, "as_of")?;
    }
    if lot.category == Category::K42 && matches!(lot.instruction, Some(Instruction::A | Instruction::A2)) {
        return Err(Refusal::new(
            "plan-not-allowed",
            "plan",
            "Kategorie 4.2 prüft nach Stichprobenanweisung B (Anhang 3).",
        ));
    }
    if lot.half && lot.category != Category::K43 {
        return Err(Refusal::new(
            "half-only-4-3",
            "extension",
            "Die halbe Eichfrist gibt es nur in Kategorie 4.3.",
        ));
    }
    if lot.kind == DeviceKind::ElectricityInduction && lot.category != Category::K41 {
        return Err(Refusal::new(
            "category-device",
            "category",
            "Induktionszähler gehören zu Kategorie 4.1.",
        ));
    }
    if lot.ptb_lot && lot.kind != DeviceKind::ElectricityInduction {
        return Err(Refusal::new(
            "category-device",
            "ptb_lot",
            "PTB-Mitteilungen-Lose gibt es nur für Induktionszähler.",
        ));
    }
    Ok(())
}

/// A federal lot number (GM-VA SPV Anhang 7), „E19 00057 03-01".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Losnummer {
    /// E, G, W, K or Z.
    pub device: char,
    /// What the letter means.
    pub device_label: &'static str,
    /// The year the lot was first sampled.
    pub first_year: i16,
    /// Merged from several lots.
    pub merged: bool,
    /// The lot's number in that year.
    pub number: u16,
    /// The year of the last verification or marking (the earliest in the lot).
    pub year: i16,
    /// How many sampling procedures the lot has had.
    pub round: u8,
}

fn century(yy: i16) -> i16 {
    if yy >= 50 { 1900 + yy } else { 2000 + yy }
}

impl std::str::FromStr for Losnummer {
    type Err = Refusal;

    fn from_str(raw: &str) -> Result<Self, Refusal> {
        let wrong = || {
            Refusal::new(
                "losnummer-malformed",
                "value",
                format!("„{}“ ist keine Losnummer. Erwartet: E19 00057 03-01.", crate::rule::visible(raw)),
            )
        };
        let s = raw.trim().to_uppercase();
        let b = s.as_bytes();
        if b.len() != 15 || b.get(3) != Some(&b' ') || b.get(9) != Some(&b' ') || b.get(12) != Some(&b'-') {
            return Err(wrong());
        }
        let digits_of = |r: std::ops::Range<usize>| -> Option<u16> {
            let t = s.get(r)?;
            t.bytes().all(|c| c.is_ascii_digit()).then(|| t.parse().ok()).flatten()
        };
        let device = char::from(*b.first().ok_or_else(wrong)?);
        let device_label = match device {
            'E' => "Messgeräte für Elektrizität",
            'G' => "Messgeräte für Gas",
            'W' => "Messgeräte für Wasser",
            'K' => "Messgeräte für Wärme",
            'Z' => "Zusatzeinrichtungen",
            _ => return Err(wrong()),
        };
        let merged = match b.get(4) {
            Some(b'Z') => true,
            Some(b'0') => false,
            _ => return Err(wrong()),
        };
        let first = digits_of(1..3).ok_or_else(wrong)?;
        let number = digits_of(5..9).ok_or_else(wrong)?;
        let year = digits_of(10..12).ok_or_else(wrong)?;
        let round = digits_of(13..15).ok_or_else(wrong)?;
        if number == 0 || round == 0 {
            return Err(wrong());
        }
        Ok(Self {
            device,
            device_label,
            first_year: century(i16::try_from(first).map_err(|_| wrong())?),
            merged,
            number,
            year: century(i16::try_from(year).map_err(|_| wrong())?),
            round: u8::try_from(round).map_err(|_| wrong())?,
        })
    }
}

impl std::fmt::Display for Losnummer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{:02} {}{:04} {:02}-{:02}",
            self.device,
            self.first_year.rem_euclid(100),
            if self.merged { 'Z' } else { '0' },
            self.number,
            self.year.rem_euclid(100),
            self.round
        )
    }
}

/// A Losnummer with its Herleitung.
pub fn losnummer(raw: &str) -> Result<(Losnummer, Derivation), Refusal> {
    let l: Losnummer = raw.parse()?;
    let s = Step::new(
        citations::GMVA_ANNEX_7,
        format!(
            "{}: {}, erstmals geprüft {}, {}, Nr. {}, Jahr {}, {}. Stichprobenprüfung",
            l,
            l.device_label,
            l.first_year,
            if l.merged { "zusammengefasst" } else { "nicht zusammengefasst" },
            l.number,
            l.year,
            l.round
        ),
        l.to_string(),
    )
    .with("value", raw.trim())
    .inferred();
    let summary = format!("Los Nr. {} von {}, {}. Stichprobenprüfung.", l.number, l.first_year, l.round);
    Ok((l, Derivation::without_value(vec![s], summary)))
}
