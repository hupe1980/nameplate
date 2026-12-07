//! Pläne: what goes to the field, when, and whether it is in time (ADR-10, ADR-11).
//!
//! A plan's members are devices with a place, a building and a deadline. [`schedule`] groups
//! them into visits (one per building when the plan bundles, else one per place), orders the
//! visits by deadline and fills calendar months from the earliest allowed month with at most
//! the capacity in each. A member is late when its visit's month ends after its deadline.
//! No optimiser: the order is the deadline's, the capacity a person's.

use std::collections::BTreeMap;
use std::fmt;

use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::citations;
use crate::derivation::Citation;
use crate::query::{Query, QueryError};

/// The most months a schedule fills; what does not fit is late.
pub const MAX_MONTHS: usize = 120;
/// The most members a plan holds.
pub const MAX_MEMBERS: usize = 250_000;
/// The largest capacity per month.
pub const MAX_CAPACITY: u32 = 100_000;
/// The longest title.
pub const MAX_TITLE: usize = 120;
/// The longest reason for a withdrawal.
pub const MAX_WHY: usize = 500;
/// The longest sign.
pub const MAX_SIGN: usize = 16;
/// How many late members a schedule names.
pub const LATE_LISTED: usize = 50;

/// Why a plan is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// Exchange devices whose Eichfrist ends.
    Turnuswechsel,
    /// Equip places with an intelligent measuring system (MsbG § 29).
    Imsys,
    /// Retrofit remote reading.
    Fernauslesung,
    /// Maintenance.
    Wartung,
}

impl Reason {
    /// Every reason, in the order the desk offers them.
    pub const ALL: [Self; 4] = [Self::Turnuswechsel, Self::Imsys, Self::Fernauslesung, Self::Wartung];

    /// The wire word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Turnuswechsel => "turnuswechsel",
            Self::Imsys => "imsys",
            Self::Fernauslesung => "fernauslesung",
            Self::Wartung => "wartung",
        }
    }

    /// The German name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Turnuswechsel => "Turnuswechsel",
            Self::Imsys => "iMSys-Rollout",
            Self::Fernauslesung => "Fernauslesung nachrüsten",
            Self::Wartung => "Wartung",
        }
    }

    /// The reason for a wire word.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }
}

/// A calendar month, written `2027-03`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month(Date);

impl Month {
    /// The month a day is in.
    pub fn of(day: Date) -> Self {
        Self(day.first_of_month())
    }

    /// `YYYY-MM`.
    pub fn parse(s: &str) -> Option<Self> {
        let (y, m) = s.split_once('-')?;
        if y.len() != 4 || m.len() != 2 {
            return None;
        }
        Date::new(y.parse().ok()?, m.parse().ok()?, 1).ok().map(Self)
    }

    /// Its first day.
    pub fn first(self) -> Date {
        self.0
    }

    /// Its last day.
    pub fn last(self) -> Date {
        self.0.last_of_month()
    }

    /// The month `n` months later.
    #[must_use]
    pub fn plus(self, n: usize) -> Self {
        let n = i32::try_from(n).unwrap_or(i32::MAX);
        Self(self.0.saturating_add(n.months()))
    }

    /// The first whole month on or after a day: the day's month if it is the first.
    pub fn whole_from(day: Date) -> Self {
        if day.day() == 1 { Self(day) } else { Self::of(day).plus(1) }
    }

    /// „März 2027".
    pub fn label(self) -> String {
        const NAMES: [&str; 12] = [
            "Januar",
            "Februar",
            "März",
            "April",
            "Mai",
            "Juni",
            "Juli",
            "August",
            "September",
            "Oktober",
            "November",
            "Dezember",
        ];
        let m = usize::try_from(self.0.month() - 1).unwrap_or(0);
        format!("{} {}", NAMES.get(m).copied().unwrap_or_default(), self.0.year())
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.0.year(), self.0.month())
    }
}

impl Serialize for Month {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Month {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| serde::de::Error::custom("a month is YYYY-MM"))
    }
}

/// What a planner states about a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSettings {
    /// What the plan is called.
    pub title: String,
    /// Why.
    pub reason: Reason,
    /// Which devices: a query.
    pub scope: String,
    /// The first month visits may fall in.
    pub start: Month,
    /// Visits per month.
    pub capacity: u32,
    /// A second capacity to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare: Option<u32>,
    /// One visit per building.
    pub bundle: bool,
    /// Every member's deadline is at most this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Date>,
    /// The day the iMSys notices go out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<Date>,
}

/// A plan refused, with its code and German text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanError {
    /// The stable code.
    pub code: &'static str,
    /// The field it concerns.
    pub field: &'static str,
    /// What is wrong, in German.
    pub message: String,
    /// For a scope nameplate cannot read: where.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    /// For a scope nameplate cannot read: the nearest word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl PlanError {
    fn new(code: &'static str, field: &'static str, message: impl Into<String>) -> Self {
        Self { code, field, message: message.into(), position: None, hint: None }
    }

    fn query(e: QueryError) -> Self {
        Self {
            code: QueryError::CODE,
            field: "scope",
            message: e.message,
            position: Some(e.position),
            hint: e.hint,
        }
    }
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PlanError {}

/// A line of text a person typed: trimmed, within its length, without control characters.
fn line(s: &str, max: usize) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && t.chars().count() <= max && !t.chars().any(char::is_control)).then(|| t.to_owned())
}

/// A sign, the planner's short name: 1–16 characters, no control characters.
pub fn sign(s: &str) -> Result<String, PlanError> {
    line(s, MAX_SIGN).ok_or_else(|| {
        PlanError::new(
            "sign-invalid",
            "by",
            format!("Das Kürzel hat 1 bis {MAX_SIGN} Zeichen, ohne Steuerzeichen."),
        )
    })
}

/// Why a plan is withdrawn: 1–500 characters, no control characters.
pub fn why(s: &str) -> Result<String, PlanError> {
    line(s, MAX_WHY).ok_or_else(|| {
        PlanError::new(
            "plan-why",
            "why",
            format!("Der Grund hat 1 bis {MAX_WHY} Zeichen, ohne Steuerzeichen."),
        )
    })
}

impl PlanSettings {
    /// The settings checked, with the title trimmed, and the scope parsed.
    pub fn validate(mut self) -> Result<(Self, Query), PlanError> {
        self.title = line(&self.title, MAX_TITLE).ok_or_else(|| {
            PlanError::new(
                "plan-title",
                "title",
                format!("Der Titel hat 1 bis {MAX_TITLE} Zeichen, ohne Steuerzeichen."),
            )
        })?;
        let query = Query::parse(&self.scope).map_err(PlanError::query)?;
        self.scope = query.text();
        let capacity = |n: u32, field| {
            if (1..=MAX_CAPACITY).contains(&n) {
                Ok(())
            } else {
                Err(PlanError::new(
                    "plan-capacity",
                    field,
                    format!("Die Kapazität ist 1 bis {MAX_CAPACITY} Besuche im Monat."),
                ))
            }
        };
        capacity(self.capacity, "capacity")?;
        if let Some(c) = self.compare {
            capacity(c, "compare")?;
        }
        if self.reason == Reason::Imsys && self.notice.is_none() {
            return Err(PlanError::new(
                "plan-notice-missing",
                "notice",
                "Ein iMSys-Plan braucht den Tag, an dem die Ankündigungen hinausgehen (MsbG § 37 Abs. 2).",
            ));
        }
        Ok((self, query))
    }

    /// The first month a visit may fall in: the start, and for an iMSys plan not before the
    /// first whole month on or after notice + 3 months.
    pub fn earliest(&self) -> Month {
        match (self.reason, self.notice) {
            (Reason::Imsys, Some(n)) => self.start.max(Month::whole_from(n.saturating_add(3.months()))),
            _ => self.start,
        }
    }

    /// The rule the schedule follows beyond the Fristen.
    pub fn rule(&self) -> Option<Citation> {
        (self.reason == Reason::Imsys).then_some(citations::MSBG_37_2)
    }
}

/// A device the plan visits, as the store or the register gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The device.
    pub device: Uuid,
    /// Its number, for people.
    pub number: String,
    /// Where it is installed: a MeLo-ID or site key.
    pub place: String,
    /// The place's building, if stated.
    pub building: Option<String>,
    /// Its due day.
    pub due: Option<Date>,
}

/// One visit: a building or a place, its members and its month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Visit {
    /// `building:<key>` or the place key.
    pub key: String,
    /// The earliest member deadline.
    pub deadline: Option<Date>,
    /// The month, unless it does not fit.
    pub month: Option<Month>,
    /// Indexes into the members, with each member's deadline.
    #[serde(skip)]
    pub members: Vec<(usize, Option<Date>)>,
}

/// A month's load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Load {
    /// The month.
    pub month: Month,
    /// Visits in it.
    pub visits: u32,
    /// Devices in it.
    pub devices: u32,
    /// Devices in it after their deadline.
    pub late: u32,
}

/// A member visited after its deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Late {
    /// The device.
    pub device: Uuid,
    /// Its number.
    pub number: String,
    /// Its deadline.
    pub deadline: Date,
    /// The visit's month, unless it does not fit.
    pub month: Option<Month>,
    /// Days from the deadline to the month's end, unless it does not fit.
    pub risk_days: Option<i32>,
}

/// A schedule's figures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Figures {
    /// What it is, in German: „gebündelt, 400 im Monat".
    pub label: String,
    /// One visit per building.
    pub bundle: bool,
    /// Visits per month.
    pub capacity: u32,
    /// Devices.
    pub members: u32,
    /// Visits.
    pub visits: u32,
    /// Months that hold a visit.
    pub months_used: u32,
    /// Devices after their deadline, including those that do not fit.
    pub late: u32,
    /// Visits that do not fit into [`MAX_MONTHS`].
    pub unfit: u32,
    /// The largest number of days a member is late.
    pub largest_risk_days: Option<i32>,
}

/// A plan's schedule: its visits by month, what is late, and the scenarios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Schedule {
    /// The plan's own figures.
    #[serde(flatten)]
    pub figures: Figures,
    /// The first month a visit may fall in.
    pub earliest: Month,
    /// Per month from the earliest to the last used.
    pub months: Vec<Load>,
    /// The latest members, gravest first, at most [`LATE_LISTED`].
    pub late_members: Vec<Late>,
    /// The plan's own setting first, then the other bundling, then the second capacity.
    pub scenarios: Vec<Figures>,
    /// The rule beyond the Fristen, for an iMSys plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<Citation>,
    /// The visits, in schedule order.
    #[serde(skip)]
    pub visits: Vec<Visit>,
}

/// 250.000: a count as German text writes it.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn label(bundle: bool, capacity: u32) -> String {
    format!("{}, {capacity} im Monat", if bundle { "gebündelt" } else { "getrennt" })
}

/// The visits of `members` in order, each with its month.
fn fill(
    members: &[Member],
    target: Option<Date>,
    bundle: bool,
    capacity: u32,
    earliest: Month,
) -> Vec<Visit> {
    let mut groups: BTreeMap<String, Vec<(usize, Option<Date>)>> = BTreeMap::new();
    for (i, m) in members.iter().enumerate() {
        let key = match (&m.building, bundle) {
            (Some(b), true) => format!("building:{b}"),
            _ => m.place.clone(),
        };
        let deadline = match (m.due, target) {
            (Some(d), Some(t)) => Some(d.min(t)),
            (d, t) => d.or(t),
        };
        groups.entry(key).or_default().push((i, deadline));
    }
    let mut visits: Vec<Visit> = groups
        .into_iter()
        .map(|(key, members)| {
            let deadline = members.iter().filter_map(|(_, d)| *d).min();
            Visit { key, deadline, month: None, members }
        })
        .collect();
    // By deadline, none last; the keys are already in order within a deadline.
    visits.sort_by_key(|v| (v.deadline.is_none(), v.deadline));
    let per = usize::try_from(capacity.max(1)).unwrap_or(usize::MAX);
    for (n, v) in visits.iter_mut().enumerate() {
        let index = n / per;
        v.month = (index < MAX_MONTHS).then(|| earliest.plus(index));
    }
    visits
}

/// How a member stands against its deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Risk {
    /// Its month ends by its deadline, or it has none.
    InTime,
    /// Its month ends this many days after its deadline.
    Late(i32),
    /// Its visit fits no month, and it has a deadline.
    Unfit,
}

fn risk(month: Option<Month>, deadline: Option<Date>) -> Risk {
    let Some(deadline) = deadline else { return Risk::InTime };
    match month {
        None => Risk::Unfit,
        Some(m) if m.last() > deadline => Risk::Late((m.last() - deadline).get_days()),
        Some(_) => Risk::InTime,
    }
}

fn figures(visits: &[Visit], members: usize, bundle: bool, capacity: u32) -> Figures {
    let mut months = std::collections::BTreeSet::new();
    let (mut late, mut unfit, mut largest) = (0u32, 0u32, None::<i32>);
    for v in visits {
        match v.month {
            Some(m) => {
                months.insert(m);
            }
            None => unfit += 1,
        }
        for (_, d) in &v.members {
            // A member without a deadline is never late, also when its visit does not fit.
            match risk(v.month, *d) {
                Risk::InTime => {}
                Risk::Unfit => late += 1,
                Risk::Late(days) => {
                    late += 1;
                    largest = Some(largest.map_or(days, |l| l.max(days)));
                }
            }
        }
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Figures {
        label: label(bundle, capacity),
        bundle,
        capacity,
        members: count(members),
        visits: count(visits.len()),
        months_used: count(months.len()),
        late,
        unfit,
        largest_risk_days: largest,
    }
}

/// The schedule of `members` under `settings` (validated).
pub fn schedule(settings: &PlanSettings, members: &[Member]) -> Result<Schedule, PlanError> {
    if members.len() > MAX_MEMBERS {
        return Err(PlanError::new(
            "plan-too-large",
            "scope",
            format!(
                "Die Abfrage trifft {} eingebaute Geräte; ein Plan hält höchstens {}. Teile ihn auf, etwa nach Sparte oder Jahr.",
                thousands(members.len()),
                thousands(MAX_MEMBERS)
            ),
        ));
    }
    let earliest = settings.earliest();
    let run = |bundle: bool, capacity: u32| {
        let visits = fill(members, settings.target, bundle, capacity, earliest);
        let f = figures(&visits, members.len(), bundle, capacity);
        (visits, f)
    };
    let (visits, own) = run(settings.bundle, settings.capacity);
    let mut scenarios = vec![own.clone(), run(!settings.bundle, settings.capacity).1];
    if let Some(c) = settings.compare.filter(|c| *c != settings.capacity) {
        scenarios.push(run(settings.bundle, c).1);
    }

    let mut loads: BTreeMap<Month, Load> = BTreeMap::new();
    let mut late = Vec::new();
    for v in &visits {
        if let Some(m) = v.month {
            let l = loads.entry(m).or_insert(Load { month: m, visits: 0, devices: 0, late: 0 });
            l.visits += 1;
            l.devices += u32::try_from(v.members.len()).unwrap_or(u32::MAX);
        }
        for (i, d) in &v.members {
            let r = match risk(v.month, *d) {
                Risk::InTime => continue,
                Risk::Late(days) => Some(days),
                Risk::Unfit => None,
            };
            let (Some(deadline), Some(m)) = (d, members.get(*i)) else { continue };
            if let Some(l) = v.month.and_then(|m| loads.get_mut(&m)) {
                l.late += 1;
            }
            late.push(Late {
                device: m.device,
                number: m.number.clone(),
                deadline: *deadline,
                month: v.month,
                risk_days: r,
            });
        }
    }
    // Gravest first: what does not fit, then by risk, then by deadline.
    late.sort_by_key(|l| (l.risk_days.is_some(), std::cmp::Reverse(l.risk_days), l.deadline, l.device));
    late.truncate(LATE_LISTED);
    // Every month from the earliest to the last used, empty ones included, so a chart has no gaps.
    let months = match loads.keys().next_back() {
        Some(&last) => {
            let mut out = Vec::new();
            let mut m = earliest;
            while m <= last {
                out.push(loads.remove(&m).unwrap_or(Load { month: m, visits: 0, devices: 0, late: 0 }));
                m = m.plus(1);
            }
            out
        }
        None => Vec::new(),
    };
    Ok(Schedule {
        figures: own,
        earliest,
        months,
        late_members: late,
        scenarios,
        rule: settings.rule(),
        visits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn settings() -> PlanSettings {
        PlanSettings {
            title: "Turnuswechsel 2027".into(),
            reason: Reason::Turnuswechsel,
            scope: "frist:..2027 ist:eingebaut".into(),
            start: Month::parse("2027-01").unwrap(),
            capacity: 4,
            compare: None,
            bundle: true,
            target: None,
            notice: None,
        }
    }

    fn member(n: u128, place: &str, building: Option<&str>, due: Option<&str>) -> Member {
        Member {
            device: Uuid::from_u128(n),
            number: format!("Z-{n}"),
            place: place.into(),
            building: building.map(Into::into),
            due: due.map(d),
        }
    }

    #[test]
    fn months_read_and_write() {
        let m = Month::parse("2027-03").unwrap();
        assert_eq!(m.to_string(), "2027-03");
        assert_eq!(m.last(), d("2027-03-31"));
        assert_eq!(m.label(), "März 2027");
        assert_eq!(Month::whole_from(d("2027-04-15")), Month::parse("2027-05").unwrap());
        assert_eq!(Month::whole_from(d("2027-04-01")), Month::parse("2027-04").unwrap());
        for bad in ["2027-3", "27-03", "2027-13", "2027/03", ""] {
            assert!(Month::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_plan() {
        let refuse = |f: &dyn Fn(&mut PlanSettings)| {
            let mut s = settings();
            f(&mut s);
            s.validate().unwrap_err().code
        };
        assert_eq!(refuse(&|s| s.title = "  ".into()), "plan-title");
        assert_eq!(refuse(&|s| s.title = "x".repeat(121)), "plan-title");
        assert_eq!(refuse(&|s| s.title = "Plan\u{1b}[31m".into()), "plan-title");
        assert_eq!(refuse(&|s| s.capacity = 0), "plan-capacity");
        assert_eq!(refuse(&|s| s.compare = Some(100_001)), "plan-capacity");
        assert_eq!(refuse(&|s| s.scope = "frsit:2027".into()), "query-invalid");
        assert_eq!(refuse(&|s| s.reason = Reason::Imsys), "plan-notice-missing");
        let (ok, q) = settings().validate().unwrap();
        assert_eq!(ok.scope, q.text());
        assert_eq!(sign("").unwrap_err().code, "sign-invalid");
        assert_eq!(sign("MK").unwrap(), "MK");
        assert_eq!(why("\u{7}").unwrap_err().code, "plan-why");
    }

    #[test]
    fn a_house_is_one_visit_when_bundled() {
        let members = [
            member(1, "DE1", Some("AO-1"), Some("2027-03-31")),
            member(2, "GAS-1", Some("AO-1"), Some("2027-12-31")),
            member(3, "WAS-1", Some("AO-1"), Some("2027-06-30")),
        ];
        let s = schedule(&settings(), &members).unwrap();
        assert_eq!((s.figures.visits, s.figures.members), (1, 3));
        assert_eq!(s.visits[0].deadline, Some(d("2027-03-31")));
        let separate = &s.scenarios[1];
        assert_eq!((separate.bundle, separate.visits), (false, 3));
    }

    #[test]
    fn the_capacity_fills_months_and_what_overflows_is_late() {
        let members: Vec<Member> =
            (0..10).map(|n| member(n, &format!("P{n:02}"), None, Some("2027-01-31"))).collect();
        let s = schedule(&settings(), &members).unwrap();
        let per: Vec<(String, u32, u32)> =
            s.months.iter().map(|m| (m.month.to_string(), m.visits, m.late)).collect();
        assert_eq!(per, [("2027-01".into(), 4, 0), ("2027-02".into(), 4, 4), ("2027-03".into(), 2, 2)]);
        assert_eq!((s.figures.late, s.figures.largest_risk_days), (6, Some(59)));
        assert_eq!(s.late_members[0].risk_days, Some(59));
    }

    #[test]
    fn an_imsys_wave_waits_for_its_notice() {
        let mut p = settings();
        p.reason = Reason::Imsys;
        p.notice = Some(d("2027-01-15"));
        p.target = Some(d("2027-12-31"));
        let s = schedule(&p, &[member(1, "DE1", None, Some("2029-12-31"))]).unwrap();
        assert_eq!(s.earliest.to_string(), "2027-05");
        assert_eq!(s.visits[0].month.unwrap().to_string(), "2027-05");
        assert_eq!(s.visits[0].deadline, Some(d("2027-12-31")));
        assert_eq!(s.rule.unwrap().reference, "MsbG § 37 Abs. 2");
    }

    #[test]
    fn no_deadline_is_last_and_never_late() {
        let mut p = settings();
        p.capacity = 1;
        let s =
            schedule(&p, &[member(1, "A", None, None), member(2, "B", None, Some("2027-01-31"))]).unwrap();
        assert_eq!(s.visits[0].key, "B");
        assert_eq!((s.figures.late, s.visits[1].month.unwrap().to_string()), (0, "2027-02".into()));
    }

    #[test]
    fn what_does_not_fit_in_ten_years_is_late_without_a_month() {
        let mut p = settings();
        p.capacity = 1;
        let members: Vec<Member> =
            (0..121).map(|n| member(n, &format!("P{n:03}"), None, Some("2040-12-31"))).collect();
        let s = schedule(&p, &members).unwrap();
        assert_eq!((s.figures.unfit, s.figures.months_used, s.figures.late), (1, 120, 1));
        assert_eq!(s.late_members[0].month, None);
    }

    #[test]
    fn a_plan_has_a_size_limit() {
        let members: Vec<Member> = (0..=MAX_MEMBERS as u128).map(|n| member(n, "P", None, None)).collect();
        assert_eq!(schedule(&settings(), &members).unwrap_err().code, "plan-too-large");
    }

    #[test]
    fn a_second_capacity_is_a_scenario() {
        let mut p = settings();
        p.compare = Some(5);
        let members: Vec<Member> =
            (0..10).map(|n| member(n, &format!("P{n:02}"), None, Some("2027-02-28"))).collect();
        let s = schedule(&p, &members).unwrap();
        let late: Vec<(String, u32)> = s.scenarios.iter().map(|f| (f.label.clone(), f.late)).collect();
        assert_eq!(
            late,
            [
                ("gebündelt, 4 im Monat".into(), 2),
                ("getrennt, 4 im Monat".into(), 2),
                ("gebündelt, 5 im Monat".into(), 0)
            ]
        );
    }
}
