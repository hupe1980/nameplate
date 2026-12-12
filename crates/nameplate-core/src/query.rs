//! The query grammar: one line that means the same in the desk's address, the API, the
//! command line and MCP.
//!
//! `sparte:gas frist:2027..2029 ist:eingebaut -hersteller:EMH`: terms are and, the values
//! of one term (`sparte:gas,wasser`) are or, a leading `-` negates the term, a bare word is
//! a device number or serial. Text values match whole, `*` stands for any run of
//! characters (`bauart:ehz*`, `12*`). Keys and keyword values are German,
//! because planners type them; `ae`, `oe`, `ue` and `ss` are read as umlauts and ß.
//!
//! [`Query::matches`] defines what a query means, over an [`Entry`]: the line of one
//! device as queries and [checks](crate::finding) see it on a Stichtag. A store that
//! answers queries in SQL must answer the same; a parity test holds it to that.
//!
//! A query nameplate cannot read is refused as a whole, with the position and the nearest
//! known word, never guessed.

use std::fmt::{self, Write as _};

use jiff::ToSpan;
use jiff::civil::Date;
use serde::Serialize;
use uuid::Uuid;

use crate::eichfrist::Frist;
use crate::finding::Check;
use crate::import::ErpFrist;
use crate::lose::LotId;
use crate::plan::Month;
use crate::register::device::{Bauart, Device};
use crate::register::frist::{FristState, Gap, Status};

/// The most characters a query may have.
pub const MAX_CHARS: usize = 1000;
/// The most terms a query may have.
pub const MAX_TERMS: usize = 20;
/// The most characters one value may have.
pub const MAX_VALUE: usize = 200;

/// One device as a query and a check see it on a Stichtag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its id.
    pub id: Uuid,
    /// The operator's device number.
    pub number: String,
    /// The serial number.
    pub serial: String,
    /// The manufacturer's FLAG.
    pub flag: String,
    /// The Bauart's designation.
    pub designation: String,
    /// The Bauart's Anlage 7 row.
    pub row: Option<String>,
    /// The Bauart's id.
    pub bauart: Uuid,
    /// Where it is installed on the Stichtag, as currently known: a MeLo-ID or site key.
    pub place: Option<String>,
    /// The day of receipt.
    pub received: Date,
    /// Neither retired nor disposed of.
    pub on_books: bool,
    /// The day it is due: its early end, else its last usable day, else its last day.
    pub due: Option<Date>,
    /// The day its Frist ended early.
    pub ended_early_on: Option<Date>,
    /// Its last usable day, else its last day.
    pub last: Option<Date>,
    /// Why it has no Frist.
    pub gap: Option<Gap>,
    /// The ERP's last stated Frist and the day of the import that stated it.
    pub erp: Option<(ErpFrist, Date)>,
    /// Its visits in committed plans (not withdrawn ones): plans are work product, not
    /// facts, so the store fills this and the replay leaves it empty.
    pub plans: Vec<Planned>,
    /// The candidate lot it belongs to when installed ([`crate::lose::lot_of`]).
    pub lot: Option<LotId>,
    /// The day the oldest note of a field outcome no person has settled arrived: work
    /// product like `plans`, so the store fills it and the replay leaves it empty.
    pub work_note: Option<Date>,
    /// What imsys last said about the gateway this device is: work product, so the store
    /// fills it and the replay leaves it empty.
    pub gateway: Option<GatewayOps>,
}

/// A gateway's operating state, as imsys last reported it (spec 009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayOps {
    /// The day its TLS certificate ends, in Berlin.
    pub certificate_expires: Date,
    /// The day imsys last reached it.
    pub last_contact: Option<Date>,
    /// The day it was first reported hearing a meter the register has elsewhere.
    pub foreign_since: Option<Date>,
    /// Not retired by imsys.
    pub active: bool,
}

/// A device's visit in a committed plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Planned {
    /// The plan's number (`P-<n>`).
    pub plan: u32,
    /// The visit's month; none when it did not fit the plan.
    pub month: Option<Month>,
    /// A removal, Eichung, retirement or disposal was recorded since the commit.
    pub done: bool,
    /// The day the plan was committed.
    pub committed: Date,
}

impl Entry {
    /// A device's line on `on`, from its replay, its Bauart and its Frist; without the
    /// ERP's claim, which is not a fact.
    pub fn of(d: &Device, b: &Bauart, f: Option<&FristState>, on: Date) -> Self {
        let e = f.and_then(|f| f.eichfrist.as_ref());
        Self {
            id: d.id,
            number: d.identity.number.clone(),
            serial: d.identity.serial.clone(),
            flag: b.flag.to_string(),
            designation: b.designation.clone(),
            row: match &b.frist {
                Some(Frist::Row(m)) => Some(m.as_str().to_owned()),
                _ => None,
            },
            bauart: b.id,
            place: d.installation_on(on).map(|i| i.place.to_string()),
            received: d.identity.received,
            on_books: d.retired.is_none() && d.disposed.is_none(),
            due: f.and_then(FristState::due),
            ended_early_on: e.and_then(|e| e.ended_early_on),
            last: e.and_then(|e| e.usable_through.or(e.last_day)),
            gap: f.and_then(|f| f.gap),
            erp: None,
            plans: Vec::new(),
            lot: crate::lose::lot_of(
                b.id,
                match &b.frist {
                    Some(Frist::Row(m)) => Some(m.as_str()),
                    _ => None,
                },
                e.and_then(|e| e.last_day),
                e.is_some_and(|e| e.ended_early_on.is_some()),
                f.map_or(0, |f| f.extended),
            ),
            work_note: None,
            gateway: None,
        }
    }

    /// Its next visit: the earliest open one in a committed plan, a month before none.
    pub fn next_visit(&self) -> Option<&Planned> {
        self.plans.iter().filter(|p| !p.done).min_by_key(|p| (p.month.is_none(), p.month, p.plan))
    }

    /// Its Eichfrist state on `on`.
    pub fn status(&self, on: Date) -> Status {
        Status::on(on, self.ended_early_on, self.last)
    }

    /// Installed on the Stichtag.
    pub fn installed(&self) -> bool {
        self.place.is_some()
    }

    /// The order of every list: by due day, devices without one last, then by id.
    pub fn order(&self) -> (bool, Option<Date>, Uuid) {
        (self.due.is_none(), self.due, self.id)
    }
}

/// What a term filters on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Key {
    /// The due day.
    Frist,
    /// The Eichfrist state on the Stichtag.
    Status,
    /// Installed or in stock.
    Ist,
    /// Electricity, gas, water, heat.
    Sparte,
    /// The Anlage 7 row.
    Zeile,
    /// The manufacturer's FLAG.
    Hersteller,
    /// The Bauart's designation; `*` for any run of characters.
    Bauart,
    /// A place key; `*` for any run of characters.
    Platz,
    /// A check that holds.
    Befund,
    /// A committed plan: `P-<n>`, `ja` (an open visit) or `nein`.
    Plan,
    /// A candidate lot by its id.
    Los,
    /// A bare word: a device number or a serial; `*` for any run of characters.
    Nummer,
}

impl Key {
    /// The keys a person types before a colon.
    pub const NAMED: [Self; 11] = [
        Self::Frist,
        Self::Status,
        Self::Ist,
        Self::Sparte,
        Self::Zeile,
        Self::Hersteller,
        Self::Bauart,
        Self::Platz,
        Self::Befund,
        Self::Plan,
        Self::Los,
    ];

    /// The key as typed.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Frist => "frist",
            Self::Status => "status",
            Self::Ist => "ist",
            Self::Sparte => "sparte",
            Self::Zeile => "zeile",
            Self::Hersteller => "hersteller",
            Self::Bauart => "bauart",
            Self::Platz => "platz",
            Self::Befund => "befund",
            Self::Plan => "plan",
            Self::Los => "los",
            Self::Nummer => "nummer",
        }
    }

    /// The German word for the description.
    fn label(self) -> &'static str {
        match self {
            Self::Frist => "Frist",
            Self::Status => "Status",
            Self::Ist => "",
            Self::Sparte => "Sparte",
            Self::Zeile => "Anlage 7",
            Self::Hersteller => "Hersteller",
            Self::Bauart => "Bauart",
            Self::Platz => "Platz",
            Self::Befund => "Befund",
            Self::Plan => "Plan",
            Self::Los => "Los",
            Self::Nummer => "Nummer",
        }
    }

    /// The keyword values, or none when the key takes free text.
    pub(crate) fn words(self) -> &'static [&'static str] {
        match self {
            Self::Status => &["gültig", "läuft-ab", "abgelaufen", "vorzeitig", "ohne-frist"],
            Self::Ist => &["eingebaut", "lager"],
            Self::Sparte => &["strom", "gas", "wasser", "wärme"],
            Self::Befund => &[
                "überfällig",
                "vorzeitig",
                "zertifikat-abgelaufen",
                "stumm",
                "erp",
                "ohne-beginn",
                "ohne-grundlage",
                "auftrag",
                "gateway-unbekannt",
                "fremder-zähler",
                "bald",
                "nach-frist",
                "lager",
                "zertifikat-endet",
            ],
            Self::Plan => &["ja", "nein"],
            _ => &[],
        }
    }
}

/// The medium a meter measures, from its Anlage 7 row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sparte {
    /// Anlage 7 Nr. 6.
    Strom,
    /// Anlage 7 Nr. 5.6 and 10.
    Gas,
    /// Anlage 7 Nr. 5.5.
    Wasser,
    /// Anlage 7 Nr. 7.
    Waerme,
}

impl Sparte {
    const ALL: [Self; 4] = [Self::Strom, Self::Gas, Self::Wasser, Self::Waerme];

    /// The rows it covers, each with its sub-rows.
    pub fn rows(self) -> &'static [&'static str] {
        match self {
            Self::Strom => &["6"],
            Self::Gas => &["5.6", "10"],
            Self::Wasser => &["5.5"],
            Self::Waerme => &["7"],
        }
    }

    /// The Sparte of a row.
    pub fn of(row: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.rows().iter().any(|r| row_within(row, r)))
    }

    fn word(self) -> &'static str {
        match self {
            Self::Strom => "strom",
            Self::Gas => "gas",
            Self::Wasser => "wasser",
            Self::Waerme => "wärme",
        }
    }

    /// The Sparte in German: „Strom“, „Wärme“.
    pub fn label(self) -> &'static str {
        match self {
            Self::Strom => "Strom",
            Self::Gas => "Gas",
            Self::Wasser => "Wasser",
            Self::Waerme => "Wärme",
        }
    }
}

/// Whether `row` is `prefix` or one of its sub-rows: `5.6.2` is within `5.6`, `5.60` is not.
pub fn row_within(row: &str, prefix: &str) -> bool {
    row.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// One end of a Frist range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// A whole year.
    Year(i16),
    /// A day.
    Day(Date),
}

impl Bound {
    fn first(self) -> Date {
        match self {
            Self::Year(y) => Date::new(y, 1, 1).unwrap_or(Date::MIN),
            Self::Day(d) => d,
        }
    }

    fn last(self) -> Date {
        match self {
            Self::Year(y) => Date::new(y, 12, 31).unwrap_or(Date::MAX),
            Self::Day(d) => d,
        }
    }
}

impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Year(y) => write!(f, "{y}"),
            Self::Day(d) => write!(f, "{:02}.{:02}.{}", d.day(), d.month(), d.year()),
        }
    }
}

/// A `frist:` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// From one bound through another; at least one is set. A year alone is `(y, y)`.
    Range(Option<Bound>, Option<Bound>),
    /// From the Stichtag through the same day this many months later.
    Months(u8),
    /// No due day.
    None,
}

impl Due {
    /// The first and last due day the value covers on `on`; `None` for [`Due::None`].
    pub fn days(self, on: Date) -> Option<(Option<Date>, Option<Date>)> {
        match self {
            Self::Range(a, b) => Some((a.map(Bound::first), b.map(Bound::last))),
            Self::Months(m) => Some((Some(on), Some(on.saturating_add(i64::from(m).months())))),
            Self::None => None,
        }
    }

    fn covers(self, due: Option<Date>, on: Date) -> bool {
        match (self.days(on), due) {
            (None, d) => d.is_none(),
            (Some(_), None) => false,
            (Some((a, b)), Some(d)) => a.is_none_or(|a| a <= d) && b.is_none_or(|b| d <= b),
        }
    }
}

impl fmt::Display for Due {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Range(Some(a), Some(b)) if a == b => write!(f, "{a}"),
            Self::Range(a, b) => {
                if let Some(a) = a {
                    write!(f, "{a}")?;
                }
                f.write_str("..")?;
                if let Some(b) = b {
                    write!(f, "{b}")?;
                }
                Ok(())
            }
            Self::Months(m) => write!(f, "{m}m"),
            Self::None => f.write_str("keine"),
        }
    }
}

/// One value of a term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// `frist:`
    Due(Due),
    /// `status:`
    Status(Status),
    /// `ist:` — installed when true.
    Installed(bool),
    /// `sparte:`
    Sparte(Sparte),
    /// `zeile:`
    Row(String),
    /// `hersteller:`, upper case.
    Flag(String),
    /// `bauart:`, `platz:`, or a bare word, as typed.
    Text(String),
    /// `befund:`
    Befund(Check),
    /// `plan:` — a plan by number.
    Plan(u32),
    /// `plan:ja` when true, `plan:nein` when false.
    Planned(bool),
    /// `los:` — a candidate lot.
    Lot(LotId),
}

impl Value {
    /// The value as the canonical query writes it.
    pub fn text(&self) -> String {
        match self {
            Self::Due(d) => d.to_string(),
            Self::Status(s) => status_word(*s).to_owned(),
            Self::Installed(true) => "eingebaut".to_owned(),
            Self::Installed(false) => "lager".to_owned(),
            Self::Sparte(s) => s.word().to_owned(),
            Self::Row(r) | Self::Flag(r) => r.clone(),
            Self::Text(t) => quoted(t),
            Self::Befund(c) => c.word().to_owned(),
            Self::Plan(n) => format!("P-{n}"),
            Self::Planned(true) => "ja".to_owned(),
            Self::Planned(false) => "nein".to_owned(),
            Self::Lot(id) => id.to_string(),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Due(Due::None) => "keine".to_owned(),
            Self::Due(Due::Months(m)) => format!("in {m} Monaten"),
            Self::Due(Due::Range(Some(a), Some(b))) if a == b => a.to_string(),
            Self::Due(Due::Range(a, b)) => match (a, b) {
                (Some(a), Some(b)) => format!("{a} bis {b}"),
                (Some(a), None) => format!("ab {a}"),
                (None, Some(b)) => format!("bis {b}"),
                (None, None) => String::new(),
            },
            Self::Status(s) => s.label().to_owned(),
            Self::Installed(true) => "eingebaut".to_owned(),
            Self::Installed(false) => "im Lager".to_owned(),
            Self::Sparte(s) => s.label().to_owned(),
            Self::Row(r) => format!("Nr. {r}"),
            Self::Flag(r) => r.clone(),
            Self::Text(t) => format!("„{t}“"),
            Self::Befund(c) => c.title().to_owned(),
            Self::Plan(n) => format!("P-{n}"),
            Self::Planned(true) => "geplant".to_owned(),
            Self::Planned(false) => "nicht geplant".to_owned(),
            Self::Lot(id) => format!("Fristende {}, {} Jahre verlängert", id.year, id.prior),
        }
    }
}

fn status_word(s: Status) -> &'static str {
    match s {
        Status::Valid => "gültig",
        Status::Expiring => "läuft-ab",
        Status::Expired => "abgelaufen",
        Status::EndedEarly => "vorzeitig",
        Status::NoFrist => "ohne-frist",
    }
}

fn quoted(t: &str) -> String {
    if t.contains([' ', ',', '"']) || t.starts_with('-') || t.contains(':') {
        format!("\"{t}\"")
    } else {
        t.to_owned()
    }
}

/// One term: a key, the values any of which may hold, and whether it is negated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// The key.
    pub key: Key,
    /// The values; one must hold.
    pub values: Vec<Value>,
    /// From a leading `-`: none may hold.
    pub negated: bool,
}

impl Term {
    /// The term as the canonical query writes it.
    pub fn text(&self) -> String {
        let values = self.values.iter().map(Value::text).collect::<Vec<_>>().join(",");
        let not = if self.negated { "-" } else { "" };
        match self.key {
            Key::Nummer => format!("{not}{values}"),
            k => format!("{not}{}:{values}", k.as_str()),
        }
    }

    /// The term in German: „nicht Hersteller EMH", „Frist 2027 bis 2029".
    pub fn label(&self) -> String {
        let values = self.values.iter().map(Value::label).collect::<Vec<_>>().join(" oder ");
        let mut out = String::new();
        if self.negated {
            out.push_str("nicht ");
        }
        let key = self.key.label();
        if !key.is_empty() {
            out.push_str(key);
            out.push(' ');
        }
        out.push_str(&values);
        out
    }

    /// Whether the term holds for a device on `on`.
    pub fn holds(&self, e: &Entry, on: Date) -> bool {
        self.values.iter().any(|v| value_holds(self.key, v, e, on)) != self.negated
    }
}

fn value_holds(key: Key, v: &Value, e: &Entry, on: Date) -> bool {
    match v {
        Value::Due(d) => d.covers(e.due, on),
        Value::Status(s) => e.status(on) == *s,
        Value::Installed(i) => e.installed() == *i,
        Value::Sparte(s) => e.row.as_deref().and_then(Sparte::of) == Some(*s),
        Value::Row(r) => e.row.as_deref().is_some_and(|row| row_within(row, r)),
        Value::Flag(f) => e.flag == *f,
        Value::Text(t) => match key {
            // ASCII case only, so a store answers the same whatever its locale.
            Key::Bauart => glob(&e.designation.to_ascii_lowercase(), &t.to_ascii_lowercase()),
            Key::Platz => {
                e.place.as_deref().is_some_and(|p| glob(&p.to_ascii_uppercase(), &t.to_ascii_uppercase()))
            }
            _ => glob(&e.number, t) || glob(&e.serial, t),
        },
        Value::Befund(c) => c.holds(e, on),
        Value::Plan(n) => e.plans.iter().any(|p| p.plan == *n),
        Value::Planned(yes) => e.next_visit().is_some() == *yes,
        Value::Lot(id) => e.lot == Some(*id) && e.installed() && id.year >= on.year(),
    }
}

/// Whether `text` is `pattern`, where `*` in the pattern stands for any run of characters.
pub fn glob(text: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for m in middle {
        match rest.find(m) {
            Some(i) => rest = rest.get(i + m.len()..).unwrap_or_default(),
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// A query: its terms, all of which must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// The terms.
    pub terms: Vec<Term>,
}

/// Why a query was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueryError {
    /// The 1-based character position the problem starts at.
    pub position: usize,
    /// What is wrong, in German.
    pub message: String,
    /// The nearest known key or value, when one is near.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl QueryError {
    /// The stable code.
    pub const CODE: &'static str = "query-invalid";

    fn at(position: usize, message: impl Into<String>) -> Self {
        Self { position, message: message.into(), hint: None }
    }

    fn hint(mut self, hint: Option<&str>) -> Self {
        if let Some(h) = hint {
            let _ = write!(self.message, " Meintest du „{h}“?");
            self.hint = Some(h.to_owned());
        }
        self
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Stelle {}: {}", self.position, self.message)
    }
}

impl Query {
    /// Read a query; refuse it whole when any part of it cannot be read.
    pub fn parse(text: &str) -> Result<Self, QueryError> {
        let chars: Vec<char> = text.chars().collect();
        if chars.len() > MAX_CHARS {
            return Err(QueryError::at(
                MAX_CHARS + 1,
                format!("Eine Abfrage hat höchstens {MAX_CHARS} Zeichen."),
            ));
        }
        let mut terms = Vec::new();
        for token in tokens(&chars)? {
            if terms.len() == MAX_TERMS {
                return Err(QueryError::at(
                    token.start,
                    format!("Eine Abfrage hat höchstens {MAX_TERMS} Bedingungen."),
                ));
            }
            terms.push(term(&token)?);
        }
        Ok(Self { terms })
    }

    /// The canonical text: the terms in the order given, single spaces.
    pub fn text(&self) -> String {
        self.terms.iter().map(Term::text).collect::<Vec<_>>().join(" ")
    }

    /// Whether a device matches on `on`: it is on the books and every term holds.
    pub fn matches(&self, e: &Entry, on: Date) -> bool {
        e.on_books && self.terms.iter().all(|t| t.holds(e, on))
    }

    /// The checks the query asks for, if any (`befund:` terms that are not negated).
    pub fn checks(&self) -> impl Iterator<Item = Check> + '_ {
        self.terms.iter().filter(|t| !t.negated).flat_map(|t| {
            t.values.iter().filter_map(|v| if let Value::Befund(c) = v { Some(*c) } else { None })
        })
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// A token: its text, 1-based start position, and where each comma-separated part starts.
struct Token {
    start: usize,
    negated: bool,
    key: Option<(String, usize)>,
    values: Vec<(String, usize)>,
}

fn tokens(chars: &[char]) -> Result<Vec<Token>, QueryError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut negated = false;
        if chars.get(i) == Some(&'-') {
            negated = true;
            i += 1;
        }
        let mut key = None;
        let mut values = Vec::new();
        let mut part = String::new();
        let mut part_start = i + 1;
        let mut in_quote: Option<usize> = None;
        let mut quoted_part = false;
        while let Some(&c) = chars.get(i) {
            if in_quote.is_none() && c.is_whitespace() {
                break;
            }
            match c {
                '"' if in_quote.is_some() => in_quote = None,
                '"' => {
                    in_quote = Some(i + 1);
                    quoted_part = true;
                }
                ':' if in_quote.is_none() && key.is_none() && !quoted_part => {
                    key = Some((std::mem::take(&mut part), part_start));
                    part_start = i + 2;
                }
                ',' if in_quote.is_none() && key.is_some() => {
                    values.push((std::mem::take(&mut part), part_start));
                    part_start = i + 2;
                    quoted_part = false;
                }
                c if c.is_control() => {
                    return Err(QueryError::at(i + 1, "Steuerzeichen gehören nicht in eine Abfrage."));
                }
                c => part.push(c),
            }
            i += 1;
        }
        if let Some(q) = in_quote {
            return Err(QueryError::at(q, "Das Anführungszeichen wird nicht geschlossen."));
        }
        values.push((part, part_start));
        if negated && key.is_none() && values.iter().all(|(v, _)| v.is_empty()) {
            return Err(QueryError::at(start, "Nach dem Minus fehlt eine Bedingung."));
        }
        out.push(Token { start, negated, key, values });
    }
    Ok(out)
}

fn term(t: &Token) -> Result<Term, QueryError> {
    let key = match &t.key {
        None => Key::Nummer,
        Some((k, at)) if k.is_empty() => {
            return Err(QueryError::at(*at, "Vor dem Doppelpunkt fehlt der Schlüssel, etwa „frist:2027“."));
        }
        Some((k, at)) => {
            let folded = fold(k);
            let Some(n) = Key::NAMED.into_iter().find(|n| n.as_str() == folded) else {
                let known: Vec<&str> = Key::NAMED.iter().map(|k| k.as_str()).collect();
                return Err(QueryError::at(
                    *at,
                    format!("Den Schlüssel „{k}“ gibt es nicht. Es gibt {}.", known.join(", ")),
                )
                .hint(nearest(&folded, &known)));
            };
            n
        }
    };
    let mut values = Vec::new();
    for (v, at) in &t.values {
        if v.is_empty() {
            let message = match key {
                Key::Nummer => "Hier fehlt ein Wert.".to_owned(),
                k => format!("Nach „{}:“ fehlt ein Wert.", k.as_str()),
            };
            return Err(QueryError::at(*at, message));
        }
        if v.chars().count() > MAX_VALUE {
            return Err(QueryError::at(*at, format!("Ein Wert hat höchstens {MAX_VALUE} Zeichen.")));
        }
        values.push(value(key, v, *at)?);
    }
    Ok(Term { key, values, negated: t.negated })
}

fn value(key: Key, v: &str, at: usize) -> Result<Value, QueryError> {
    let unknown = |what: &str| {
        let words = key.words();
        QueryError::at(at, format!("{what} „{v}“ kenne ich nicht. Es gibt {}.", words.join(", ")))
            .hint(nearest(&fold(v), words))
    };
    let word = || key.words().iter().position(|w| fold(w) == fold(v));
    Ok(match key {
        Key::Frist => Value::Due(due(v, at)?),
        Key::Status => {
            let all = [Status::Valid, Status::Expiring, Status::Expired, Status::EndedEarly, Status::NoFrist];
            Value::Status(word().and_then(|i| all.get(i).copied()).ok_or_else(|| unknown("Den Status"))?)
        }
        Key::Ist => Value::Installed(word().map(|i| i == 0).ok_or_else(|| unknown("Den Zustand"))?),
        Key::Sparte => Value::Sparte(
            word().and_then(|i| Sparte::ALL.get(i).copied()).ok_or_else(|| unknown("Die Sparte"))?,
        ),
        Key::Befund => Value::Befund(
            word().and_then(|i| Check::ALL.get(i).copied()).ok_or_else(|| unknown("Den Befund"))?,
        ),
        Key::Zeile => {
            let ok =
                v.len() <= 16 && v.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
            if !ok {
                return Err(QueryError::at(
                    at,
                    format!("„{v}“ ist keine Zeile der Anlage 7, etwa „6.3“ oder „5.6“."),
                ));
            }
            Value::Row(v.to_owned())
        }
        Key::Hersteller => {
            if v.len() != 3 || !v.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err(QueryError::at(
                    at,
                    format!("„{v}“ ist kein Herstellerkürzel (FLAG), etwa „EMH“."),
                ));
            }
            Value::Flag(v.to_ascii_uppercase())
        }
        Key::Plan => {
            if let Some(i) = word() {
                Value::Planned(i == 0)
            } else {
                let n =
                    v.strip_prefix("P-").or_else(|| v.strip_prefix("p-")).and_then(|n| n.parse::<u32>().ok());
                Value::Plan(n.filter(|n| *n > 0).ok_or_else(|| {
                    QueryError::at(
                        at,
                        format!("„{v}“ ist kein Plan. Schreib die Nummer, etwa „P-3“, oder ja, nein."),
                    )
                })?)
            }
        }
        Key::Los => Value::Lot(v.parse().map_err(|_| {
            QueryError::at(
                at,
                format!("„{v}“ ist kein Los. Ein Los heißt <Bauart>.<Jahr>.<Vorverlängerung>."),
            )
        })?),
        Key::Bauart | Key::Platz | Key::Nummer => Value::Text(v.to_owned()),
    })
}

fn due(v: &str, at: usize) -> Result<Due, QueryError> {
    let lower = v.to_lowercase();
    if lower == "keine" {
        return Ok(Due::None);
    }
    if let Some(n) = lower.strip_suffix('m') {
        return match n.parse::<u8>() {
            Ok(m) if (1..=120).contains(&m) => Ok(Due::Months(m)),
            _ => Err(QueryError::at(at, format!("„{v}“: Monate von 1 bis 120, etwa „12m“."))),
        };
    }
    if let Some((a, b)) = v.split_once("..") {
        let a = (!a.is_empty()).then(|| bound(a, at)).transpose()?;
        let b_at = at + a.map_or(0, |_| v.find("..").unwrap_or(0)) + 2;
        let b = (!b.is_empty()).then(|| bound(b, b_at)).transpose()?;
        return match (a, b) {
            (None, None) => Err(QueryError::at(at, "„..“ braucht mindestens einen Anfang oder ein Ende.")),
            (Some(x), Some(y)) if x.first() > y.last() => {
                Err(QueryError::at(at, format!("„{v}“ läuft rückwärts: der Anfang liegt nach dem Ende.")))
            }
            (a, b) => Ok(Due::Range(a, b)),
        };
    }
    let b = bound(v, at)?;
    Ok(Due::Range(Some(b), Some(b)))
}

fn bound(v: &str, at: usize) -> Result<Bound, QueryError> {
    let year = |y: &str| {
        y.parse::<i16>()
            .ok()
            .filter(|y| (1900..=2200).contains(y))
            .ok_or_else(|| QueryError::at(at, format!("„{v}“: ein Jahr von 1900 bis 2200, etwa „2027“.")))
    };
    if v.bytes().all(|b| b.is_ascii_digit()) {
        return year(v).map(Bound::Year);
    }
    let parts: Vec<&str> = if v.contains('.') { v.split('.').collect() } else { v.split('-').collect() };
    let (d, m, y) = match parts.as_slice() {
        [d, m, y] if v.contains('.') => (*d, *m, *y),
        [y, m, d] => (*d, *m, *y),
        _ => {
            return Err(QueryError::at(
                at,
                format!("„{v}“ ist weder ein Jahr noch ein Tag, etwa „2027“ oder „31.12.2027“."),
            ));
        }
    };
    let y = year(y)?;
    let day = d.parse::<i8>().ok().zip(m.parse::<i8>().ok()).and_then(|(d, m)| Date::new(y, m, d).ok());
    day.map(Bound::Day).ok_or_else(|| QueryError::at(at, format!("Den Tag „{v}“ gibt es nicht.")))
}

/// Lower case with umlauts and ß spelt out, for comparing what was typed.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

fn nearest<'a>(typed: &str, known: &[&'a str]) -> Option<&'a str> {
    known
        .iter()
        .map(|k| (distance(typed, &fold(k)), *k))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row.first().copied().unwrap_or(0);
        if let Some(first) = row.first_mut() {
            *first = i + 1;
        }
        for (j, cb) in b.iter().enumerate() {
            let above = row.get(j + 1).copied().unwrap_or(0);
            let left = row.get(j).copied().unwrap_or(0);
            let next = (prev + usize::from(ca != *cb)).min(above + 1).min(left + 1);
            prev = above;
            if let Some(cell) = row.get_mut(j + 1) {
                *cell = next;
            }
        }
    }
    row.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn entry() -> Entry {
        Entry {
            work_note: None,
            gateway: None,
            id: Uuid::nil(),
            number: "4711".into(),
            serial: "S-1".into(),
            flag: "EMH".into(),
            designation: "eHZ-K".into(),
            row: Some("6.3".into()),
            bauart: Uuid::nil(),
            place: Some("DE0001".into()),
            received: d("2019-03-01"),
            on_books: true,
            due: Some(d("2027-12-31")),
            ended_early_on: None,
            last: Some(d("2027-12-31")),
            gap: None,
            erp: None,
            plans: Vec::new(),
            lot: None,
        }
    }

    fn holds(q: &str, e: &Entry) -> bool {
        Query::parse(q).unwrap().matches(e, d("2026-11-02"))
    }

    #[test]
    fn reads_and_writes_canonical() {
        for (typed, canonical) in [
            ("", ""),
            ("  frist:2027   IST:Eingebaut ", "frist:2027 ist:eingebaut"),
            ("sparte:Gas,WAERME -hersteller:emh", "sparte:gas,wärme -hersteller:EMH"),
            ("status:laeuft-ab befund:ueberfaellig", "status:läuft-ab befund:überfällig"),
            (
                "frist:2027..2029 frist:..31.12.2027 frist:2030.. frist:12m frist:keine",
                "frist:2027..2029 frist:..31.12.2027 frist:2030.. frist:12m frist:keine",
            ),
            ("frist:2027-12-31", "frist:31.12.2027"),
            ("bauart:\"MT 681\" 4711", "bauart:\"MT 681\" 4711"),
            ("zeile:5.6 platz:DE00", "zeile:5.6 platz:DE00"),
            ("plan:p-3,Ja -plan:NEIN befund:nach-frist", "plan:P-3,ja -plan:nein befund:nach-frist"),
        ] {
            let q = Query::parse(typed).unwrap_or_else(|e| panic!("{typed}: {e}"));
            assert_eq!(q.text(), canonical, "{typed}");
            assert_eq!(Query::parse(&q.text()).unwrap(), q, "{typed} round trip");
        }
    }

    #[test]
    fn describes_in_german() {
        let q = Query::parse("-hersteller:EMH frist:2027..2029 ist:lager sparte:gas,wasser").unwrap();
        let labels: Vec<String> = q.terms.iter().map(Term::label).collect();
        assert_eq!(
            labels,
            ["nicht Hersteller EMH", "Frist 2027 bis 2029", "im Lager", "Sparte Gas oder Wasser"]
        );
    }

    #[test]
    fn refuses_with_position_and_hint() {
        for (q, pos, hint) in [
            ("farbe:rot", 1, None),
            ("frsit:2027", 1, Some("frist")),
            ("ist:eingebaut frist:", 21, None),
            (":2027", 1, None),
            ("bauart:\"MT 681", 8, None),
            ("frist:2029..2027", 7, None),
            ("frist:31.02.2027", 7, None),
            ("frist:1800", 7, None),
            ("frist:0m", 7, None),
            ("frist:..", 7, None),
            ("status:ueberfaellig", 8, None),
            ("befund:überfälig", 8, Some("überfällig")),
            ("hersteller:EM", 12, None),
            ("zeile:6.x", 7, None),
            ("sparte:gas,", 12, None),
            ("-", 1, None),
            ("ist:eingebaut -", 15, None),
            ("plan:3", 6, None),
            ("plan:P-0", 6, None),
        ] {
            let e = Query::parse(q).expect_err(q);
            assert_eq!(e.position, pos, "{q}: {e}");
            assert_eq!(e.hint.as_deref(), hint, "{q}: {e}");
        }
        let long = "a".repeat(MAX_CHARS + 1);
        assert_eq!(Query::parse(&long).unwrap_err().position, MAX_CHARS + 1);
        let many = vec!["ist:eingebaut"; MAX_TERMS + 1].join(" ");
        assert_eq!(Query::parse(&many).unwrap_err().position, MAX_TERMS * 14 + 1);
        let value = format!("bauart:{}", "x".repeat(MAX_VALUE + 1));
        assert_eq!(Query::parse(&value).unwrap_err().position, 8);
        assert!(Query::parse("ist:eingebaut\u{1b}").is_err());
    }

    #[test]
    fn means_what_it_says() {
        let e = entry();
        for (q, want) in [
            ("", true),
            ("frist:2027", true),
            ("frist:2026", false),
            ("frist:2026..2028", true),
            ("frist:..2026", false),
            ("frist:31.12.2027", true),
            ("frist:12m", false),
            ("frist:14m", true),
            ("frist:keine", false),
            ("status:läuft-ab", true),
            ("status:gültig", false),
            ("ist:eingebaut", true),
            ("ist:lager", false),
            ("sparte:strom", true),
            ("sparte:gas,strom", true),
            ("-sparte:strom", false),
            ("zeile:6", true),
            ("zeile:6.3", true),
            ("zeile:6.30", false),
            ("hersteller:emh", true),
            ("-hersteller:EMH", false),
            ("bauart:ehz-k", true),
            ("bauart:ehz", false),
            ("bauart:ehz*", true),
            ("bauart:*-K", true),
            ("platz:de0001", true),
            ("platz:de00*", true),
            ("platz:de00", false),
            ("-platz:DE9*", true),
            ("4711", true),
            ("47", false),
            ("47*", true),
            ("S-1", true),
            ("S-", false),
            ("sparte:gas sparte:strom", false),
            ("befund:bald", false),
        ] {
            assert_eq!(holds(q, &e), want, "{q}");
        }
        let stock = Entry { place: None, row: None, ..entry() };
        assert!(holds("-platz:DE", &stock));
        assert!(holds("-sparte:gas", &stock));
        assert!(!holds("sparte:gas", &stock));
        assert!(!holds("", &Entry { on_books: false, ..entry() }));
    }

    #[test]
    fn globs() {
        for (t, p, want) in [
            ("abc", "abc", true),
            ("abc", "ab", false),
            ("abc", "a*", true),
            ("abc", "*c", true),
            ("abc", "*b*", true),
            ("abc", "a*b*c", true),
            ("abc", "a*c*c", false),
            ("aa", "a*a*a", false),
            ("abc", "*", true),
            ("", "*", true),
            ("", "", true),
        ] {
            assert_eq!(glob(t, p), want, "{t} ~ {p}");
        }
    }

    #[test]
    fn rows_nest_by_segment() {
        assert!(row_within("5.6.2", "5.6"));
        assert!(row_within("5.6", "5.6"));
        assert!(!row_within("5.60", "5.6"));
        assert_eq!(Sparte::of("10.2"), Some(Sparte::Gas));
        assert_eq!(Sparte::of("1"), None);
    }

    #[test]
    fn plans_and_the_next_visit() {
        let month = |m: &str| crate::plan::Month::parse(m);
        let at = |plan, m: &str, done| Planned { plan, month: month(m), done, committed: d("2026-10-01") };
        let e = Entry { plans: vec![at(3, "2027-03", true), at(4, "2028-02", false)], ..entry() };
        for (q, want) in [
            ("plan:P-3", true),
            ("plan:P-4", true),
            ("plan:P-5", false),
            ("plan:ja", true),
            ("plan:nein", false),
            ("-plan:ja", false),
            ("befund:nach-frist", true),
        ] {
            assert_eq!(holds(q, &e), want, "{q}");
        }
        assert!(holds("plan:nein", &entry()), "no plan");
        assert!(!holds("befund:nach-frist", &entry()), "no plan, nothing late");
        // In time: its month ends by the due day; a done visit counts for nothing.
        let e = Entry { plans: vec![at(4, "2027-12", false), at(5, "2028-03", true)], ..entry() };
        assert!(!holds("befund:nach-frist", &e));
        assert_eq!(e.next_visit().map(|p| p.plan), Some(4));
        // A visit that did not fit any month is late.
        let unfit = Planned { month: None, ..at(6, "2027-01", false) };
        let e = Entry { plans: vec![unfit], ..entry() };
        assert_eq!(Check::PlanLate.since(&e, d("2026-11-02")), Some(d("2026-10-01")));
        // Without a due day nothing is late.
        let e = Entry { due: None, plans: vec![unfit], ..entry() };
        assert!(!Check::PlanLate.holds(&e, d("2026-11-02")));
    }
}
