//! Befunde: what someone must act on, derived from the register and never typed.
//!
//! A [`Check`] holds or does not for an [`Entry`] on a Stichtag. A Befund is a check that
//! holds for a subject; its identity is (check, subject), and it disappears with its cause.
//! The checks are ordered by consequence: an illegal use first, a deadline last.

use jiff::ToSpan;
use jiff::civil::Date;
use serde::Serialize;

use crate::citations;
use crate::derivation::Citation;
use crate::import::ErpFrist;
use crate::query::Entry;
use crate::register::frist::{Gap, Status};

/// How many months before its due day an installed device is a Befund.
pub const LEAD_MONTHS: i8 = 6;

/// What a Befund is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SubjectKind {
    /// One device.
    Device,
    /// A Bauart and its devices.
    Bauart,
}

/// How grave a check is: what it means to leave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// A meter in use against MessEG § 37: an offence today.
    Illegal,
    /// The register cannot vouch for a Frist until a fact is added.
    Data,
    /// Not wrong yet: act before the day.
    Deadline,
}

impl Severity {
    /// The wire word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Illegal => "illegal",
            Self::Data => "data",
            Self::Deadline => "deadline",
        }
    }

    /// The German word.
    pub fn label(self) -> &'static str {
        match self {
            Self::Illegal => "unzulässig",
            Self::Data => "Daten fehlen",
            Self::Deadline => "Frist",
        }
    }

    /// The shape that says it without colour: ■ ◆ ▲.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Illegal => "■",
            Self::Data => "◆",
            Self::Deadline => "▲",
        }
    }
}

/// One of the checks, in order of consequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Check {
    /// Installed after its Eichfrist ran out.
    ExpiredInstalled,
    /// Installed after its Eichfrist ended early.
    EndedEarlyInstalled,
    /// The ERP states another Frist than the derivation.
    ErpDiffers,
    /// No start of the Frist is known.
    NoStart,
    /// The Bauart gives no basis for a Frist.
    NoBasis,
    /// The field reported something about it that a person has to look at (spec 008).
    Auftrag,
    /// Installed, and due within [`LEAD_MONTHS`].
    DueSoon,
    /// Its next visit in a committed plan falls after its due day.
    PlanLate,
    /// In stock after its Eichfrist ran out or ended: it must not go in as it is.
    ExpiredInStock,
}

impl Check {
    /// Every check, in order of consequence; the order of the `befund:` words too.
    pub const ALL: [Self; 9] = [
        Self::ExpiredInstalled,
        Self::EndedEarlyInstalled,
        Self::ErpDiffers,
        Self::NoStart,
        Self::NoBasis,
        Self::Auftrag,
        Self::DueSoon,
        Self::PlanLate,
        Self::ExpiredInStock,
    ];

    /// The stable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::ExpiredInstalled => "expired-installed",
            Self::EndedEarlyInstalled => "ended-early-installed",
            Self::ErpDiffers => "erp-differs",
            Self::NoStart => "no-start",
            Self::NoBasis => "no-basis",
            Self::Auftrag => "auftrag",
            Self::DueSoon => "due-soon",
            Self::PlanLate => "plan-late",
            Self::ExpiredInStock => "expired-in-stock",
        }
    }

    /// The check read back from its code.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code() == code)
    }

    /// The word after `befund:`.
    pub fn word(self) -> &'static str {
        match self {
            Self::ExpiredInstalled => "überfällig",
            Self::EndedEarlyInstalled => "vorzeitig",
            Self::ErpDiffers => "erp",
            Self::NoStart => "ohne-beginn",
            Self::NoBasis => "ohne-grundlage",
            Self::Auftrag => "auftrag",
            Self::DueSoon => "bald",
            Self::PlanLate => "nach-frist",
            Self::ExpiredInStock => "lager",
        }
    }

    /// 1 for the gravest.
    pub fn rank(self) -> u8 {
        match self {
            Self::ExpiredInstalled => 1,
            Self::EndedEarlyInstalled => 2,
            Self::ErpDiffers => 3,
            Self::NoStart => 4,
            Self::NoBasis => 5,
            Self::Auftrag => 6,
            Self::DueSoon => 7,
            Self::PlanLate => 8,
            Self::ExpiredInStock => 9,
        }
    }

    /// How grave it is.
    pub fn severity(self) -> Severity {
        match self {
            Self::ExpiredInstalled | Self::EndedEarlyInstalled => Severity::Illegal,
            Self::ErpDiffers | Self::NoStart | Self::NoBasis | Self::Auftrag => Severity::Data,
            Self::DueSoon | Self::PlanLate | Self::ExpiredInStock => Severity::Deadline,
        }
    }

    /// What the check finds, in German.
    pub fn title(self) -> &'static str {
        match self {
            Self::ExpiredInstalled => "Eingebaut nach Ablauf der Eichfrist",
            Self::EndedEarlyInstalled => "Eingebaut, Eichfrist vorzeitig beendet",
            Self::ErpDiffers => "ERP-Frist weicht von der Herleitung ab",
            Self::NoStart => "Kein Fristbeginn bekannt",
            Self::NoBasis => "Bauart ohne Grundlage für eine Eichfrist",
            Self::Auftrag => "Rückmeldung aus dem Feld offen",
            Self::DueSoon => "Eingebaut, Eichfrist endet in sechs Monaten",
            Self::PlanLate => "Geplanter Besuch nach dem Fristende",
            Self::ExpiredInStock => "Im Lager, Eichfrist abgelaufen",
        }
    }

    /// The first thing to do, in German.
    pub fn action(self) -> &'static str {
        match self {
            Self::ExpiredInstalled => {
                "Sofort tauschen: Das Gerät darf so nicht verwendet werden. Ausbau oder Nacheichung beauftragen."
            }
            Self::EndedEarlyInstalled => {
                "Sofort tauschen: Die Eichfrist ist erloschen. Gilt das für ein ganzes Los, alle Geräte des Loses prüfen."
            }
            Self::ErpDiffers => {
                "Herleitung öffnen und mit dem ERP vergleichen. Meist fehlt dort eine Nacheichung, Verlängerung oder das Jahresende."
            }
            Self::NoStart => "Eichung, Inverkehrbringen oder die Kennzeichnung vom Typenschild nachtragen.",
            Self::NoBasis => {
                "Zeile der Anlage 7 oder die Frist der Zulassung zur Bauart erfassen. Bis dahin gilt die Grundfrist von zwei Jahren."
            }
            Self::Auftrag => {
                "Auftrag öffnen: Hinweis prüfen, Fehlendes erfassen und die Zeile erneut anwenden, oder als erledigt zeichnen."
            }
            Self::DueSoon => "Tausch oder Stichprobe einplanen, bevor die Frist endet.",
            Self::PlanLate => "Besuch in einen früheren Monat legen oder einen neuen Plan ziehen.",
            Self::ExpiredInStock => "Nicht einbauen: vorher nacheichen lassen oder ausmustern.",
        }
    }

    /// The rule that makes it a Befund, quoted.
    pub fn rule(self) -> Citation {
        match self {
            Self::ExpiredInstalled | Self::DueSoon | Self::PlanLate | Self::ExpiredInStock => {
                citations::MESSEG_37_1_1_NR1
            }
            Self::EndedEarlyInstalled => citations::MESSEG_37_1_1_NR2,
            Self::ErpDiffers => citations::MESSEV_34_2_1,
            Self::NoStart => citations::MESSEV_34_1_2,
            Self::NoBasis => citations::MESSEV_34_1_1,
            // A broken seal is the commonest report: its marks removed (Nr. 4).
            Self::Auftrag => citations::MESSEG_37_2[3],
        }
    }

    /// What a Befund of this check is about.
    pub fn subject(self) -> SubjectKind {
        match self {
            Self::NoBasis => SubjectKind::Bauart,
            _ => SubjectKind::Device,
        }
    }

    /// Whether the check holds for a device on `on`. Off the books, nothing holds.
    pub fn holds(self, e: &Entry, on: Date) -> bool {
        self.since(e, on).is_some()
    }

    /// The first day the check held, if it holds for a device on `on`.
    pub fn since(self, e: &Entry, on: Date) -> Option<Date> {
        if !e.on_books {
            return None;
        }
        let status = e.status(on);
        match self {
            Self::ExpiredInstalled if e.installed() && status == Status::Expired => {
                e.last.map(|l| l.tomorrow().unwrap_or(l))
            }
            Self::EndedEarlyInstalled if e.installed() && status == Status::EndedEarly => e.ended_early_on,
            Self::ErpDiffers => {
                let (claim, day) = e.erp?;
                differs(claim, e.due).then_some(day)
            }
            Self::NoStart if e.gap == Some(Gap::NoStart) => Some(e.received),
            Self::NoBasis if e.gap == Some(Gap::NoBasis) => Some(e.received),
            Self::Auftrag => e.work_note,
            Self::DueSoon
                if e.installed()
                    && !matches!(status, Status::Expired | Status::EndedEarly)
                    && e.due.is_some_and(|d| on <= d && d <= lead_end(on)) =>
            {
                e.due.map(|d| d.saturating_sub(i64::from(LEAD_MONTHS).months()))
            }
            Self::PlanLate => {
                let (v, due) = (e.next_visit()?, e.due?);
                v.month.is_none_or(|m| m.last() > due).then_some(v.committed)
            }
            Self::ExpiredInStock if !e.installed() => match status {
                Status::Expired => e.last.map(|l| l.tomorrow().unwrap_or(l)),
                Status::EndedEarly => e.ended_early_on,
                _ => None,
            },
            _ => None,
        }
    }

    /// The checks that hold for a device on `on`, gravest first.
    pub fn of(e: &Entry, on: Date) -> Vec<Self> {
        Self::ALL.into_iter().filter(|c| c.holds(e, on)).collect()
    }
}

/// The last due day `due-soon` covers on `on`.
pub fn lead_end(on: Date) -> Date {
    on.saturating_add(i64::from(LEAD_MONTHS).months())
}

/// Whether the ERP's claim differs from the derived due day: a day must be the due day, a
/// year its year; without a due day every claim differs.
pub fn differs(claim: ErpFrist, due: Option<Date>) -> bool {
    match (claim, due) {
        (ErpFrist::Day(c), Some(d)) => c != d,
        (ErpFrist::Year(y), Some(d)) => y != d.year(),
        (_, None) => true,
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn base() -> Entry {
        Entry {
            work_note: None,
            id: Uuid::nil(),
            number: "1".into(),
            serial: "1".into(),
            flag: "EMH".into(),
            designation: "eHZ".into(),
            row: Some("6.3".into()),
            bauart: Uuid::nil(),
            place: Some("DE1".into()),
            received: d("2018-05-01"),
            on_books: true,
            due: Some(d("2026-11-01")),
            ended_early_on: None,
            last: Some(d("2026-11-01")),
            gap: None,
            erp: None,
            plans: Vec::new(),
            lot: None,
        }
    }

    const ON: &str = "2026-11-02";

    #[test]
    fn overdue_and_installed() {
        let e = base();
        assert_eq!(Check::ExpiredInstalled.since(&e, d(ON)), Some(d(ON)));
        assert_eq!(Check::of(&e, d(ON)), [Check::ExpiredInstalled]);
        assert_eq!(Check::of(&Entry { place: None, ..base() }, d(ON)), [Check::ExpiredInStock], "in stock");
        assert_eq!(Check::ExpiredInStock.since(&Entry { place: None, ..base() }, d(ON)), Some(d(ON)));
        assert!(
            Check::of(&Entry { place: None, ..base() }, d("2026-11-01")).is_empty(),
            "in stock, still valid"
        );
        assert!(Check::of(&Entry { on_books: false, ..base() }, d(ON)).is_empty(), "off the books");
        assert!(Check::of(&e, d("2026-11-01")).contains(&Check::DueSoon), "the last usable day");
    }

    #[test]
    fn ended_early() {
        let e = Entry {
            ended_early_on: Some(d("2026-06-15")),
            due: Some(d("2026-06-15")),
            last: Some(d("2031-12-31")),
            ..base()
        };
        assert_eq!(Check::of(&e, d(ON)), [Check::EndedEarlyInstalled]);
        assert_eq!(Check::EndedEarlyInstalled.since(&e, d(ON)), Some(d("2026-06-15")));
    }

    #[test]
    fn erp_claims() {
        let at = d("2026-10-01");
        let with = |c| Entry {
            erp: Some((c, at)),
            due: Some(d("2027-12-31")),
            last: Some(d("2027-12-31")),
            ..base()
        };
        assert_eq!(Check::ErpDiffers.since(&with(ErpFrist::Year(2026)), d(ON)), Some(at));
        assert!(!Check::ErpDiffers.holds(&with(ErpFrist::Year(2027)), d(ON)));
        assert!(!Check::ErpDiffers.holds(&with(ErpFrist::Day(d("2027-12-31"))), d(ON)));
        assert!(Check::ErpDiffers.holds(&with(ErpFrist::Day(d("2027-12-30"))), d(ON)));
        let none = Entry { erp: Some((ErpFrist::Year(2027), at)), due: None, last: None, ..base() };
        assert!(Check::ErpDiffers.holds(&none, d(ON)));
    }

    #[test]
    fn gaps() {
        let gap = |g| Entry { gap: Some(g), due: None, last: None, ..base() };
        assert_eq!(Check::of(&gap(Gap::NoStart), d(ON)), [Check::NoStart]);
        assert_eq!(Check::of(&gap(Gap::NoBasis), d(ON)), [Check::NoBasis]);
        let gateway = Entry { row: Some("6.8".into()), due: None, last: None, ..base() };
        assert!(Check::of(&gateway, d(ON)).is_empty(), "a row without a period is not missing");
    }

    #[test]
    fn due_soon_window() {
        let due = |s: &str| Entry { due: Some(d(s)), last: Some(d(s)), ..base() };
        assert!(Check::DueSoon.holds(&due("2027-05-02"), d(ON)));
        assert!(!Check::DueSoon.holds(&due("2027-05-03"), d(ON)));
        assert_eq!(Check::DueSoon.since(&due("2026-12-31"), d(ON)), Some(d("2026-06-30")));
    }

    #[test]
    fn every_rule_is_quoted() {
        for c in Check::ALL {
            assert_ne!(c.rule().wording, "");
            assert_eq!(Check::from_code(c.code()), Some(c));
        }
        let ranks: Vec<u8> = Check::ALL.iter().map(|c| c.rank()).collect();
        assert_eq!(ranks, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let words: Vec<&str> = Check::ALL.iter().map(|c| c.word()).collect();
        assert_eq!(
            words,
            crate::query::Key::Befund.words(),
            "the query reads the same words in the same order"
        );
    }
}
