//! The Eichfrist of one device, with its Herleitung.
//!
//! The date comes from `metering` ([`metering::vee::eichfrist::Gueltigkeit`]); this
//! module reads the inputs a person has (a marking from the plate, a day of Eichung, a
//! lot decision), asks `metering`, and writes down why, step by step.
//!
//! ```
//! use nameplate_core::eichfrist::{derive, Case, Frist, Marking, Start};
//! use metering::vee::eichfrist::Messgeraet;
//!
//! let case = Case::new(
//!     Frist::Row(Messgeraet::ElektronischerZaehler),
//!     Start::Marking(Marking::parse("M19")?),
//! );
//! let (frist, derivation) = derive(&case)?;
//! assert_eq!(frist.last_day.map(|d| d.to_string()), Some("2027-12-31".into()));
//! assert_eq!(derivation.value, frist.last_day);
//! # Ok::<(), nameplate_core::Refusal>(())
//! ```

use std::fmt::Write as _;

use jiff::ToSpan;
use jiff::civil::Date;
use metering::time::calendar::DayBoundary;
use metering::vee::eichfrist::{
    Beginn, Beginnregel, Eichfrist as MFrist, EichfristError, Endregel, Fristbeginn, Gueltigkeit, Messgeraet,
};
use serde::Serialize;

use crate::derivation::{Derivation, Step, de};
use crate::{Refusal, citations};

/// The years the rule accepts, inclusive.
pub const YEARS: std::ops::RangeInclusive<i16> = 1900..=2200;

/// A marking read from a plate: „M18", „DE-M18", „18" or „2018".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marking {
    /// The year it stands for.
    pub year: i16,
    /// How it was read, as a German phrase.
    pub reading: &'static str,
    /// The century was inferred (a bare two-digit year).
    pub inferred: bool,
    /// The marking as given.
    pub raw: String,
}

impl Marking {
    /// Read a marking. `M` and `DE-M` markings exist since 2006 and 2015 (MessEV § 14), so
    /// their two digits are 20xx; a bare two-digit year (an old Hauptstempel) is read as
    /// 1950–2049.
    pub fn parse(raw: &str) -> Result<Self, Refusal> {
        let s: String = raw.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
        let digits = |t: &str| t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit());
        let two = |t: &str| t.parse::<i16>().unwrap_or(0);
        let (year, reading, inferred) = if let Some(t) = s.strip_prefix("DE-M").filter(|t| digits(t)) {
            (2000 + two(t), "nationale Kennzeichnung „DE-M“ mit den letzten zwei Ziffern des Jahres", false)
        } else if let Some(t) = s.strip_prefix('M').filter(|t| digits(t)) {
            (2000 + two(t), "Metrologie-Kennzeichnung „M“ mit den letzten zwei Ziffern des Jahres", false)
        } else if digits(&s) {
            let yy = two(&s);
            (
                if yy >= 50 { 1900 + yy } else { 2000 + yy },
                "zweistellige Jahreszahl, Jahrhundert geschlossen (1950–2049)",
                true,
            )
        } else if s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) {
            (two_or_four(&s), "vierstellige Jahreszahl", false)
        } else {
            return Err(Refusal::new(
                "marking-unreadable",
                "start.marking",
                format!(
                    "„{}“ ist keine lesbare Kennzeichnung. Erwartet: M19, DE-M19, 19 oder 2019.",
                    crate::rule::visible(raw)
                ),
            ));
        };
        check_year(year, "start.marking")?;
        Ok(Self { year, reading, inferred, raw: raw.trim().to_owned() })
    }
}

fn two_or_four(s: &str) -> i16 {
    s.parse().unwrap_or(0)
}

/// Refuse a year outside [`YEARS`].
pub(crate) fn check_year(year: i16, field: &str) -> Result<(), Refusal> {
    if YEARS.contains(&year) {
        Ok(())
    } else {
        Err(Refusal::new(
            "year-out-of-range",
            field,
            format!("Das Jahr {year} liegt außerhalb von 1900–2200."),
        ))
    }
}

/// Refuse a date outside [`YEARS`].
pub(crate) fn check_date(d: Date, field: &str) -> Result<Date, Refusal> {
    check_year(d.year(), field).map(|()| d)
}

/// A period of whole years or months.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duration {
    /// Whole years.
    Years(u8),
    /// Whole months.
    Months(u8),
}

impl Duration {
    /// The period in German: „1 Jahr", „8 Jahre", „6 Monate".
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Years(1) => "1 Jahr".into(),
            Self::Years(n) => format!("{n} Jahre"),
            Self::Months(1) => "1 Monat".into(),
            Self::Months(n) => format!("{n} Monate"),
        }
    }
    fn at_least_a_year(self) -> bool {
        match self {
            Self::Years(_) => true,
            Self::Months(n) => n >= 12,
        }
    }
}

/// Where the period comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frist {
    /// An Anlage 7 row.
    Row(Messgeraet),
    /// A period set by a PTB Bauartzulassung up to 31.12.2014 (MessEV § 34 Abs. 1 Nr. 2),
    /// with its reference.
    Approval {
        /// The period.
        duration: Duration,
        /// The approval it comes from.
        basis: String,
    },
}

/// The Anlage 7 row of a code such as „6.3", with its name (`metering`'s, in the
/// row's own words) and quote.
pub fn row(code: &str) -> Option<(Messgeraet, &'static str, crate::derivation::Citation)> {
    citations::ANLAGE_7.iter().find(|(m, _)| m.as_str() == code).map(|(m, z)| (*m, m.name(), *z))
}

fn row_of(m: Messgeraet) -> Option<(&'static str, crate::derivation::Citation)> {
    citations::ANLAGE_7.iter().find(|(k, _)| *k == m).map(|(k, z)| (k.name(), *z))
}

/// How the period starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Only the marking is known.
    Marking(Marking),
    /// The day of Eichung.
    Eichung(Date),
    /// The proven day of placing on the market.
    Inverkehrbringen(Date),
    /// A re-verification.
    Nacheichung {
        /// The day of the new Eichung.
        on: Date,
        /// The last day of the previous Eichfrist.
        previous_end: Date,
        /// Proven unused for more than a year after that end.
        unused: bool,
    },
}

/// A lot decision that extended the device's Eichfrist (GM-VA SPV 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    /// The year the tests began.
    pub tests_began: i16,
    /// The extension in years.
    pub years: u8,
    /// The day of the Bescheid, if known.
    pub bescheid: Option<Date>,
    /// The Losnummer, if known.
    pub lot: Option<String>,
}

/// Everything known about one device's Eichfrist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// The period.
    pub frist: Frist,
    /// The start.
    pub start: Start,
    /// An early end: the day and the ground (MessEG § 37 Abs. 2 Nr. 1–5).
    pub early_end: Option<(Date, u8)>,
    /// An application for Eichung: the day, and the day of the authority's check.
    pub application: Option<(Date, Option<Date>)>,
    /// Lot decisions, in the order they were made; a follow-up extends the previous one.
    pub extensions: Vec<Extension>,
}

impl Case {
    /// A case with a period and a start only.
    #[must_use]
    pub fn new(frist: Frist, start: Start) -> Self {
        Self { frist, start, early_end: None, application: None, extensions: Vec::new() }
    }
}

/// The derived Eichfrist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Eichfrist {
    /// The Anlage 7 row, if the period came from one.
    pub row: Option<&'static str>,
    /// What the device is, in German.
    pub label: String,
    /// The period, in German („8 Jahre", „nicht befristet").
    pub period: String,
    /// The last day by MessEV § 34 or the lot decision; `None` when not limited.
    #[serde(rename = "last_day", serialize_with = "crate::derivation::iso_opt")]
    pub last_day: Option<Date>,
    /// The day the Eichfrist ended early (MessEG § 37 Abs. 2).
    #[serde(rename = "ended_early_on", serialize_with = "crate::derivation::iso_opt")]
    pub ended_early_on: Option<Date>,
    /// Whether an application was timely under MessEG § 38 Satz 1; `None` without one.
    #[serde(rename = "timely_application")]
    pub timely: Option<bool>,
    /// The last day the device may be used; `None` when no end is set.
    #[serde(rename = "usable_through", serialize_with = "crate::derivation::iso_opt")]
    pub usable_through: Option<Date>,
}

fn calendar() -> Refusal {
    Refusal::new("calendar", "", "Ein Datum verlässt den unterstützten Kalender.")
}

/// Derive a device's Eichfrist and its Herleitung.
#[allow(clippy::too_many_lines)]
pub fn derive(case: &Case) -> Result<(Eichfrist, Derivation), Refusal> {
    let mut steps = Vec::new();

    // 1. The period.
    let (row, label, duration) = match &case.frist {
        Frist::Row(m) => {
            let (label, citation) = row_of(*m).ok_or_else(|| {
                Refusal::new("unknown-row", "row", format!("Die Zeile {m} führt nameplate nicht."))
            })?;
            let duration = match m.eichfrist() {
                MFrist::Jahre(n) => Some(Duration::Years(n)),
                MFrist::Monate(n) => Some(Duration::Months(n)),
                MFrist::Unbefristet => None,
            };
            let result = duration.map_or_else(|| "nicht befristet".to_owned(), Duration::text);
            let mut s =
                Step::new(citation, format!("{label}: Anlage 7 Nr. {m}"), result).with("row", m.as_str());
            if *m == Messgeraet::Gaszaehler {
                // Q-2: electronic household gas meters without a diaphragm are 5.6.1 by inference.
                s = s.inferred();
            }
            steps.push(s);
            (Some(m.as_str()), label.to_owned(), duration)
        }
        Frist::Approval { duration, basis } => {
            if matches!(duration, Duration::Years(0) | Duration::Months(0)) {
                return Err(Refusal::new(
                    "period-zero",
                    "period",
                    "Eine Eichfrist von null ist nicht möglich.",
                ));
            }
            steps.push(
                Step::new(citations::MESSEV_34_1_NR2, "Eichfrist aus der Bauartzulassung", duration.text())
                    .with("basis", basis.clone()),
            );
            (None, format!("Bauart nach {basis}"), Some(*duration))
        }
    };

    let mut result = Eichfrist {
        row,
        label,
        period: duration.map_or_else(|| "nicht befristet".to_owned(), Duration::text),
        last_day: None,
        ended_early_on: None,
        timely: None,
        usable_through: None,
    };

    let mfrist = match duration {
        Some(Duration::Years(n)) => MFrist::Jahre(n),
        Some(Duration::Months(n)) => MFrist::Monate(n),
        None => MFrist::Unbefristet,
    };

    // 2. The start: the inputs are nameplate's, the sentence that fixes it metering's.
    let start = start(case, &mut steps)?;

    // 3. The end, from metering.
    let mut g = Gueltigkeit::new(mfrist, start).map_err(|e| match e {
        EichfristError::DisuseTooShort { bisheriges_ende: previous_end } => Refusal::new(
            "disuse-too-short",
            "start.reverified.unused_over_a_year",
            format!(
                "Ungenutzt „länger als ein Jahr“ verlangt eine Eichung mehr als ein Jahr nach dem {}.",
                de(Some(previous_end))
            ),
        ),
        EichfristError::MarkingYearAmbiguous { months } => Refusal::new(
            "marking-year-ambiguous",
            "start.marking",
            format!(
                "Bei einer Frist von {months} Monaten verschiebt der Tag das Ende um ein Jahr; die Kennzeichnung allein reicht nicht. Bitte den Tag des Inverkehrbringens angeben."
            ),
        ),
        EichfristError::ZeroPeriod => {
            Refusal::new("period-zero", "period", "Eine Eichfrist von null ist nicht möglich.")
        }
        _ => calendar(),
    })?;
    let event = match g.start() {
        Some(beginn) => {
            steps.push(start_step(&case.start, beginn)?);
            Some(beginn.event_day)
        }
        None => None,
    };

    if let (Some(duration), Some(last), Some(event)) = (duration, g.last_day(), event) {
        let span = match duration {
            Duration::Years(n) => i64::from(n).years(),
            Duration::Months(n) => i64::from(n).months(),
        };
        let arithmetic = event.checked_add(span).map_err(|_| calendar())?;
        let fits = if duration.at_least_a_year() {
            arithmetic.year() == last.year()
        } else {
            arithmetic.year() == last.year() && arithmetic.month() == last.month()
        };
        if !fits {
            return Err(Refusal::new(
                "rule-disagreement",
                "",
                format!(
                    "Herleitung ({}) und metering ({}) stimmen nicht überein. Bitte melden.",
                    de(Some(arithmetic)),
                    de(Some(last))
                ),
            ));
        }
        // The end rule is metering's; nameplate only quotes it.
        let (citation, rule) = match g.end_rule() {
            Some(Endregel::Monatsende) => {
                (citations::MESSEV_34_3_1, "endet mit dem Ablauf dieses Kalendermonats")
            }
            _ => (citations::MESSEV_34_2_1, "endet erst mit dem Ende dieses Jahres"),
        };
        debug_assert_eq!(
            g.end_rule().map(Endregel::citation),
            Some(citation.reference),
            "the quoted sentence is metering's"
        );
        let arithmetic_text = match &case.start {
            Start::Marking(_) if duration.at_least_a_year() => {
                format!("im Jahr {}", arithmetic.year())
            }
            _ => format!("am {}", de(Some(arithmetic))),
        };
        steps.push(
            Step::new(citation, format!("Rechnerisches Ende {arithmetic_text} (BGB §§ 187 Abs. 1, 188 Abs. 2); die Eichfrist {rule}"), de(Some(last)))
                .with("arithmetic_end", arithmetic.to_string())
                .on(last),
        );
    }
    result.last_day = g.last_day();

    // 4. Lot decisions, each extending the end the previous one left.
    for v in &case.extensions {
        let Some(last) = g.last_day() else {
            return Err(Refusal::new(
                "extension-invalid",
                "extensions",
                "Ein nicht befristetes Gerät kann nicht verlängert werden.",
            ));
        };
        check_year(v.tests_began, "extensions.tests_began")?;
        if v.years == 0 || v.tests_began > last.year() {
            return Err(Refusal::new(
                "extension-invalid",
                "extensions",
                format!(
                    "Eine Verlängerung braucht mindestens ein Jahr und einen Prüfbeginn spätestens im Jahr {}.",
                    last.year()
                ),
            ));
        }
        // GM-VA SPV: the years count from the end of the year the tests began. metering
        // records it as the authority's extension (MessEV § 35 Satz 1): end rule and the § 38
        // deadline follow the new end.
        let new =
            Date::new(v.tests_began.saturating_add(i16::from(v.years)), 12, 31).map_err(|_| calendar())?;
        g = g.with_extension(new).map_err(|e| match e {
            EichfristError::ExtensionNotLater { last_day } => Refusal::new(
                "extension-invalid",
                "extensions",
                format!(
                    "Die Verlängerung bis {} endet nicht nach der Eichfrist ({}).",
                    de(Some(new)),
                    de(Some(last_day))
                ),
            ),
            _ => calendar(),
        })?;
        let mut s = Step::new(
            citations::GMVA_1_EXTENSION,
            format!(
                "Los bestanden, Prüfungen begonnen {}: +{} Jahre ab Ende {}",
                v.tests_began, v.years, v.tests_began
            ),
            de(Some(new)),
        )
        .with("tests_began", v.tests_began.to_string())
        .with("years", v.years.to_string());
        if let Some(b) = v.bescheid {
            s = s.with("decided", b.to_string());
        }
        if let Some(l) = &v.lot {
            s = s.with("lot", l.clone());
        }
        steps.push(s.on(new));
        result.last_day = Some(new);
    }

    // 5. An application (MessEG § 38 Satz 1).
    if let Some((applied, checked)) = case.application {
        let applied = check_date(applied, "application.applied")?;
        if result.last_day.is_some() {
            let check = match checked {
                Some(d) => Some(check_date(d, "application.checked")?),
                None => None,
            };
            let check_ts = match check {
                Some(d) => Some(DayBoundary::Strom.day(d).ok_or_else(calendar)?.start()),
                None => None,
            };
            g = g.with_application(applied, check_ts);
            // MessEG § 38 Satz 1: metering decides timeliness (ten weeks before the last day).
            let latest = g.latest_application_day().ok_or_else(calendar)?;
            let timely = g.application_timely().unwrap_or(false);
            result.timely = Some(timely);
            let text = format!(
                "Eichung beantragt am {}; spätestens rechtzeitig am {} (zehn Wochen vor Ablauf)",
                de(Some(applied)),
                de(Some(latest))
            );
            let res = match (timely, check) {
                (false, _) => "zu spät: keine Wirkung".to_owned(),
                (true, Some(c)) => format!("gilt bis zur Prüfung am {} als geeicht", de(Some(c))),
                (true, None) => "gilt bis zur behördlichen Prüfung als geeicht".to_owned(),
            };
            let mut s = Step::new(citations::MESSEG_38_1, text, res).with("applied", applied.to_string());
            if let Some(c) = check {
                s = s.with("checked", c.to_string());
            }
            steps.push(s);
        }
    }

    // 6. An early end (MessEG § 37 Abs. 2).
    if let Some((on, ground)) = case.early_end {
        let on = check_date(on, "early_end.on")?;
        let citation = usize::from(ground)
            .checked_sub(1)
            .and_then(|i| citations::MESSEG_37_2.get(i))
            .copied()
            .ok_or_else(|| {
                Refusal::new(
                    "ground-unknown",
                    "early_end.ground",
                    "Der Grund muss eine Nummer von 1 bis 5 sein (MessEG § 37 Abs. 2).",
                )
            })?;
        let start = DayBoundary::Strom.day(on).ok_or_else(calendar)?.start();
        let before = g.end();
        g = g.ended_early(start);
        let effective = before.is_none_or(|e| start < e);
        let s = Step::new(
            citation,
            format!("Vorzeitiges Ende festgestellt am {}", de(Some(on))),
            if effective {
                format!("endet vorzeitig am {}", de(Some(on)))
            } else {
                "nach dem Ende: ändert nichts".to_owned()
            },
        )
        .with("on", on.to_string())
        .with("ground", ground.to_string());
        if effective {
            result.ended_early_on = Some(on);
            steps.push(s.on(on));
        } else {
            steps.push(s);
        }
    }

    result.usable_through = match g.end() {
        Some(end) => {
            let before = end.checked_sub(jiff::SignedDuration::from_secs(1)).map_err(|_| calendar())?;
            DayBoundary::Strom.day_of(before)
        }
        None => None,
    };

    let summary = summary(&result);
    let h = Derivation::from_steps(steps, summary);
    Ok((result, h))
}

fn summary(e: &Eichfrist) -> String {
    if let Some(on) = e.ended_early_on {
        return format!("Die Eichfrist endete vorzeitig am {}.", de(Some(on)));
    }
    let Some(last) = e.last_day else {
        // The label is a noun phrase, often several devices: no verb agrees with every one.
        return format!("Keine Eichfrist für „{}“ (Anlage 7).", e.label);
    };
    let mut s = format!("Die Eichfrist endet am {}.", de(Some(last)));
    if e.timely == Some(true) {
        match e.usable_through {
            Some(until) if until > last => {
                let _ = write!(
                    s,
                    " Wegen des rechtzeitigen Antrags gilt das Gerät bis {} als geeicht.",
                    de(Some(until))
                );
            }
            None => s.push_str(
                " Wegen des rechtzeitigen Antrags gilt das Gerät bis zur behördlichen Prüfung als geeicht.",
            ),
            _ => {}
        }
    }
    s
}

/// The `metering` start of the case, after the marking's reading (MessEV § 14) when the
/// start is a marking.
fn start(case: &Case, steps: &mut Vec<Step>) -> Result<Fristbeginn, Refusal> {
    Ok(match &case.start {
        Start::Marking(k) => {
            check_year(k.year, "start.marking")?;
            let mut parse = Step::new(
                citations::MESSEV_14,
                format!("Kennzeichnung „{}“: {}", k.raw, k.reading),
                k.year.to_string(),
            )
            .with("marking", k.raw.clone());
            if k.inferred {
                parse = parse.inferred();
            }
            steps.push(parse);
            Fristbeginn::Kennzeichnungsjahr(k.year)
        }
        Start::Eichung(d) => Fristbeginn::Eichung(check_date(*d, "start.verified")?),
        Start::Inverkehrbringen(d) => {
            Fristbeginn::Inverkehrbringen(check_date(*d, "start.placed_on_market")?)
        }
        Start::Nacheichung { on, previous_end, unused } => Fristbeginn::Nacheichung {
            eichung: check_date(*on, "start.reverified.on")?,
            bisheriges_ende: check_date(*previous_end, "start.reverified.previous_last_day")?,
            ungenutzt: *unused,
        },
    })
}

/// The start step: the sentence metering applied, said with the case's own days.
fn start_step(start: &Start, beginn: Beginn) -> Result<Step, Refusal> {
    let day = de(Some(beginn.event_day));
    let (citation, text) = match (beginn.rule, start) {
        (Beginnregel::Kennzeichnungsjahr, Start::Marking(k)) => {
            (citations::MESSEV_34_2_2, format!("In Verkehr gebracht im Jahr {} vermutet", k.year))
        }
        (Beginnregel::KennzeichnungsjahrEnde, Start::Marking(k)) => {
            (citations::MESSEV_34_3_2, format!("In Verkehr gebracht zum Ende des Jahres {} vermutet", k.year))
        }
        (Beginnregel::Eichung, Start::Eichung(d)) => {
            (citations::MESSEV_34_1_2, format!("Geeicht am {}", de(Some(*d))))
        }
        (Beginnregel::Inverkehrbringen, Start::Inverkehrbringen(d)) => {
            (citations::MESSEG_37_1_2, format!("In Verkehr gebracht am {} (nachgewiesen)", de(Some(*d))))
        }
        (Beginnregel::Eichung, Start::Nacheichung { on, .. }) => {
            (citations::MESSEV_34_1_2, format!("Nachgeeicht am {}, vor Ablauf der Eichfrist", de(Some(*on))))
        }
        (Beginnregel::AblaufVorausgegangen, Start::Nacheichung { on, previous_end, .. }) => (
            citations::MESSEV_34_1_3,
            format!(
                "Nachgeeicht am {}, nach Ablauf der Eichfrist am {}",
                de(Some(*on)),
                de(Some(*previous_end))
            ),
        ),
        (Beginnregel::Nichtverwendung, Start::Nacheichung { on, .. }) => (
            citations::MESSEV_34_1_4,
            format!("Nachgeeicht am {} nach mehr als einem Jahr nachweislich ohne Verwendung", de(Some(*on))),
        ),
        (rule, _) => {
            return Err(Refusal::new(
                "rule-disagreement",
                "",
                format!(
                    "metering beginnt die Frist nach {} ({}), der Fall passt nicht dazu. Bitte melden.",
                    rule.name(),
                    rule.citation()
                ),
            ));
        }
    };
    debug_assert_eq!(citation.reference, beginn.rule.citation(), "the quoted sentence is metering's");
    let result = match start {
        Start::Marking(k) if beginn.rule == Beginnregel::Kennzeichnungsjahr => {
            format!("Fristbeginn {}", k.year)
        }
        _ => format!("Fristbeginn {day}"),
    };
    let mut step = Step::new(citation, text, result)
        .with("start_rule", beginn.rule.citation())
        .with("event_day", beginn.event_day.to_string());
    step = match start {
        Start::Marking(k) => step.with("year", k.year.to_string()),
        Start::Eichung(d) => step.with("verified", d.to_string()),
        Start::Inverkehrbringen(d) => step.with("placed_on_market", d.to_string()),
        Start::Nacheichung { on, previous_end, unused } => {
            let s = step
                .with("reverified", on.to_string())
                .with("previous_last_day", previous_end.to_string())
                .with("unused_over_a_year", unused.to_string());
            // „nachweislich": the evidence is the operator's; nameplate takes it as given.
            if *unused { s.inferred() } else { s }
        }
    };
    Ok(step)
}
