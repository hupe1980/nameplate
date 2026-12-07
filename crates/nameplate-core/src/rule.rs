//! The contract `nameplate.rule/1`: one JSON request, one JSON answer.
//!
//! [`answer`] is the only entry. The `nameplate` command and the browser module call it,
//! so the same request gives the same bytes everywhere. Keys and codes are English;
//! display text are German. A request is at most [`MAX_REQUEST`] bytes; unknown keys are
//! refused; nothing panics. See `contracts/rule-v1.md` in the specification.
//!
//! ```
//! use nameplate_core::rule::answer;
//! let a = answer(r#"{"op":"losnummer","value":"E19 00057 03-01"}"#);
//! assert!(a.contains(r#""first_year":2019"#));
//! let r = answer(r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M1x"}}"#);
//! assert!(r.contains(r#""code":"marking-unreadable""#));
//! ```

use jiff::civil::Date;
use metering::time::holiday::Bundesland;
use metering::vee::eichfrist::Messgeraet;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::derivation::Derivation;
use crate::eichfrist::{self, Case, Duration, Extension, Frist, Marking, Start};
use crate::stichprobe::{self, Category, DeviceKind, Instruction, Lot};

/// The contract's name and version.
pub const CONTRACT: &str = "nameplate.rule/1";
/// The largest request, in bytes.
pub const MAX_REQUEST: usize = 64 * 1024;

/// A refusal: a stable code, the field it concerns, a German message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// The stable reason code.
    pub code: &'static str,
    /// The request field, dotted; empty when the request as a whole.
    pub field: String,
    /// What is wrong, in German.
    pub message: String,
}

impl Refusal {
    /// A refusal.
    pub fn new(code: &'static str, field: &str, message: impl Into<String>) -> Self {
        Self { code, field: field.to_owned(), message: message.into() }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for Refusal {}

/// Input shown back in a message, with control characters escaped and cut at 64 chars.
#[must_use]
pub fn visible(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i == 64 {
            out.push('…');
            break;
        }
        if c.is_control() {
            out.push_str(&c.escape_unicode().to_string());
        } else {
            out.push(c);
        }
    }
    out
}

// ── Requests ────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EichfristRequest {
    #[allow(dead_code)]
    op: String,
    row: Option<String>,
    period: Option<PeriodRequest>,
    start: StartRequest,
    early_end: Option<EarlyEndRequest>,
    application: Option<ApplicationRequest>,
    #[serde(default)]
    extensions: Vec<ExtensionRequest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PeriodRequest {
    years: Option<u8>,
    months: Option<u8>,
    basis: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum StartRequest {
    Marking(String),
    Verified(String),
    PlacedOnMarket(String),
    Reverified(ReverifiedRequest),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReverifiedRequest {
    on: String,
    previous_last_day: String,
    #[serde(default)]
    unused_over_a_year: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EarlyEndRequest {
    on: String,
    ground: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplicationRequest {
    applied: String,
    checked: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionRequest {
    tests_began: i16,
    years: u8,
    decided: Option<String>,
    lot: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StichprobeRequest {
    #[allow(dead_code)]
    op: String,
    device: String,
    category: String,
    size: u32,
    years: Vec<i16>,
    period_years: u8,
    capacity_per_day: u32,
    state: String,
    #[serde(default)]
    prior_extension_years: u8,
    last_day: Option<String>,
    plan: Option<String>,
    extension: Option<String>,
    #[serde(default)]
    ptb_lot: bool,
    as_of: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LosnummerRequest {
    #[allow(dead_code)]
    op: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anlage7Request {
    #[allow(dead_code)]
    op: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuellenRequest {
    #[allow(dead_code)]
    op: String,
}

// ── Answers ─────────────────────────────────────────────────────────────────

#[derive(Serialize)]
struct Answer<'a, T: Serialize> {
    contract: &'static str,
    op: &'static str,
    #[serde(flatten)]
    result: &'a T,
    derivation: &'a Derivation,
}

#[derive(Serialize)]
struct EichfristResult<'a> {
    eichfrist: &'a eichfrist::Eichfrist,
}

#[derive(Serialize)]
struct StichprobeResult<'a> {
    stichprobe: &'a stichprobe::LotAssessment,
}

#[derive(Serialize)]
struct LosnummerResult<'a> {
    losnummer: &'a stichprobe::Losnummer,
}

#[derive(Serialize)]
struct Anlage7Row {
    row: &'static str,
    label: &'static str,
    period: String,
    text: &'static str,
}

#[derive(Serialize)]
struct Anlage7Answer {
    contract: &'static str,
    op: &'static str,
    anlage7: Vec<Anlage7Row>,
}

#[derive(Serialize)]
struct QuoteRow {
    rule: &'static str,
    quote: &'static str,
}

#[derive(Serialize)]
struct SourceRow {
    #[serde(flatten)]
    source: &'static crate::citations::Source,
    citations: Vec<QuoteRow>,
}

#[derive(Serialize)]
struct QuellenAnswer {
    contract: &'static str,
    op: &'static str,
    quellen: Vec<SourceRow>,
}

#[derive(Serialize)]
struct RefusalAnswer<'a> {
    contract: &'static str,
    refused: &'a Refusal,
}

/// Answer a request. Always returns JSON: an answer or a refusal.
#[must_use]
pub fn answer(request: &str) -> String {
    match respond(request) {
        Ok(json) => json,
        Err(a) => refusal_json(&a),
    }
}

/// A refusal as the contract writes it.
#[must_use]
pub fn refusal_json(a: &Refusal) -> String {
    serde_json::to_string(&RefusalAnswer { contract: CONTRACT, refused: a }).unwrap_or_else(|_| {
        format!(r#"{{"contract":"{CONTRACT}","refused":{{"code":"internal","field":"","message":""}}}}"#)
    })
}

/// Answer a request, or say why not.
pub fn respond(request: &str) -> Result<String, Refusal> {
    if request.len() > MAX_REQUEST {
        return Err(Refusal::new(
            "request-too-large",
            "",
            format!("Die Anfrage ist größer als {} KiB.", MAX_REQUEST / 1024),
        ));
    }
    let value: Value = serde_json::from_str(request).map_err(|e| unreadable(&e))?;
    let op = value.get("op").and_then(Value::as_str).unwrap_or_default().to_owned();
    let json = match op.as_str() {
        "eichfrist" => {
            let a: EichfristRequest = parse(value)?;
            let case = case(a)?;
            let (e, h) = eichfrist::derive(&case)?;
            serde_json::to_string(&Answer {
                contract: CONTRACT,
                op: "eichfrist",
                result: &EichfristResult { eichfrist: &e },
                derivation: &h,
            })
        }
        "stichprobe" => {
            let a: StichprobeRequest = parse(value)?;
            let lot = lot(a)?;
            let (b, h) = stichprobe::assess(&lot)?;
            serde_json::to_string(&Answer {
                contract: CONTRACT,
                op: "stichprobe",
                result: &StichprobeResult { stichprobe: &b },
                derivation: &h,
            })
        }
        "losnummer" => {
            let a: LosnummerRequest = parse(value)?;
            let (l, h) = stichprobe::losnummer(&a.value)?;
            serde_json::to_string(&Answer {
                contract: CONTRACT,
                op: "losnummer",
                result: &LosnummerResult { losnummer: &l },
                derivation: &h,
            })
        }
        "anlage7" => {
            let _: Anlage7Request = parse(value)?;
            let anlage7 = crate::citations::ANLAGE_7
                .iter()
                .map(|(m, z)| Anlage7Row {
                    row: m.as_str(),
                    label: m.name(),
                    period: match m.eichfrist() {
                        metering::vee::eichfrist::Eichfrist::Jahre(n) => {
                            crate::eichfrist::Duration::Years(n).text()
                        }
                        metering::vee::eichfrist::Eichfrist::Monate(n) => {
                            crate::eichfrist::Duration::Months(n).text()
                        }
                        metering::vee::eichfrist::Eichfrist::Unbefristet => "nicht befristet".to_owned(),
                    },
                    text: z.wording,
                })
                .collect();
            serde_json::to_string(&Anlage7Answer { contract: CONTRACT, op: "anlage7", anlage7 })
        }
        "quellen" => {
            let _: QuellenRequest = parse(value)?;
            let all = crate::citations::all();
            let quellen = crate::citations::SOURCES
                .iter()
                .map(|source| SourceRow {
                    source,
                    citations: all
                        .iter()
                        .filter(|c| c.source == source.id)
                        .map(|c| QuoteRow { rule: c.reference, quote: c.wording })
                        .collect(),
                })
                .collect();
            serde_json::to_string(&QuellenAnswer { contract: CONTRACT, op: "quellen", quellen })
        }
        _ => {
            return Err(Refusal::new(
                "unknown-op",
                "op",
                format!(
                    "„{}“ ist keine Frage dieser Regel. Möglich: eichfrist, stichprobe, losnummer, anlage7, quellen.",
                    visible(&op)
                ),
            ));
        }
    };
    json.map_err(|_| Refusal::new("internal", "", "Die Antwort ließ sich nicht schreiben."))
}

fn unreadable(e: &serde_json::Error) -> Refusal {
    Refusal::new(
        "request-malformed",
        "",
        format!("Die Anfrage ist nicht lesbar: {}", visible(&e.to_string())),
    )
}

fn parse<T: DeserializeOwned>(value: Value) -> Result<T, Refusal> {
    serde_json::from_value(value).map_err(|e| unreadable(&e))
}

fn date(s: &str, field: &str) -> Result<Date, Refusal> {
    let d: Date = s.parse().map_err(|_| {
        Refusal::new("date-invalid", field, format!("„{}“ ist kein Datum. Erwartet: JJJJ-MM-TT.", visible(s)))
    })?;
    eichfrist::check_date(d, field)
}

fn date_opt(s: Option<&str>, field: &str) -> Result<Option<Date>, Refusal> {
    s.map(|s| date(s, field)).transpose()
}

fn case(a: EichfristRequest) -> Result<Case, Refusal> {
    let frist = match (a.row, a.period) {
        (Some(row), None) => {
            let (m, _, _) = eichfrist::row(row.trim()).ok_or_else(|| {
                Refusal::new(
                    "unknown-row",
                    "row",
                    format!(
                        "„{}“ ist keine Zeile der Anlage 7, die nameplate führt (5.5.1–10.3).",
                        visible(&row)
                    ),
                )
            })?;
            Frist::Row(m)
        }
        (None, Some(p)) => {
            let duration = match (p.years, p.months) {
                (Some(y), None) => Duration::Years(y),
                (None, Some(m)) => Duration::Months(m),
                _ => {
                    return Err(Refusal::new(
                        "row-or-period",
                        "period",
                        "Die Frist braucht entweder Jahre oder Monate.",
                    ));
                }
            };
            if p.basis.trim().is_empty() {
                return Err(Refusal::new(
                    "row-or-period",
                    "period.basis",
                    "Eine Frist aus der Bauartzulassung braucht ihre Fundstelle.",
                ));
            }
            Frist::Approval { duration, basis: p.basis.trim().to_owned() }
        }
        _ => {
            return Err(Refusal::new(
                "row-or-period",
                "row",
                "Entweder eine Zeile der Anlage 7 oder eine Frist aus der Bauartzulassung.",
            ));
        }
    };
    let start = match a.start {
        StartRequest::Marking(m) => Start::Marking(Marking::parse(&m)?),
        StartRequest::Verified(d) => Start::Eichung(date(&d, "start.verified")?),
        StartRequest::PlacedOnMarket(d) => Start::Inverkehrbringen(date(&d, "start.placed_on_market")?),
        StartRequest::Reverified(n) => Start::Nacheichung {
            on: date(&n.on, "start.reverified.on")?,
            previous_end: date(&n.previous_last_day, "start.reverified.previous_last_day")?,
            unused: n.unused_over_a_year,
        },
    };
    let early_end = a.early_end.map(|v| date(&v.on, "early_end.on").map(|d| (d, v.ground))).transpose()?;
    let application = a
        .application
        .map(|v| {
            Ok::<_, Refusal>((
                date(&v.applied, "application.applied")?,
                date_opt(v.checked.as_deref(), "application.checked")?,
            ))
        })
        .transpose()?;
    let extensions = a
        .extensions
        .into_iter()
        .map(|v| {
            Ok::<_, Refusal>(Extension {
                tests_began: v.tests_began,
                years: v.years,
                bescheid: date_opt(v.decided.as_deref(), "extensions.decided")?,
                lot: v.lot.map(|l| l.trim().to_owned()),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Case { frist, start, early_end, application, extensions })
}

fn lot(a: StichprobeRequest) -> Result<Lot, Refusal> {
    let kind = DeviceKind::from_code(&a.device).ok_or_else(|| {
        let all = DeviceKind::ALL.map(DeviceKind::code).join(", ");
        Refusal::new(
            "unknown-device",
            "device",
            format!("„{}“ ist keine Geräteart. Möglich: {all}.", visible(&a.device)),
        )
    })?;
    let category = Category::from_code(&a.category).ok_or_else(|| {
        Refusal::new(
            "unknown-category",
            "category",
            format!("„{}“ ist keine Kategorie. Möglich: 4.1, 4.2, 4.3.", visible(&a.category)),
        )
    })?;
    let state: Bundesland = a.state.trim().to_uppercase().parse().map_err(|_| {
        Refusal::new(
            "unknown-state",
            "state",
            format!("„{}“ ist kein Bundesland. Erwartet: BW, BY, … NW, … TH.", visible(&a.state)),
        )
    })?;
    let instruction = a
        .plan
        .map(|p| {
            Instruction::from_code(p.trim()).ok_or_else(|| {
                Refusal::new(
                    "unknown-plan",
                    "plan",
                    format!("„{}“ ist keine Stichprobenanweisung. Möglich: A, A2, B.", visible(&p)),
                )
            })
        })
        .transpose()?;
    let half = match a.extension.as_deref() {
        None | Some("full") => false,
        Some("half") => true,
        Some(x) => {
            return Err(Refusal::new(
                "half-only-4-3",
                "extension",
                format!("„{}“: erwartet full oder half.", visible(x)),
            ));
        }
    };
    if a.years.len() > stichprobe::MAX_YEARS {
        return Err(Refusal::new(
            "years-too-many",
            "years",
            format!("Höchstens {} Jahresangaben.", stichprobe::MAX_YEARS),
        ));
    }
    Ok(Lot {
        kind,
        category,
        size: a.size,
        years: a.years,
        eichfrist_years: a.period_years,
        previously_extended: a.prior_extension_years,
        last_day: date_opt(a.last_day.as_deref(), "last_day")?,
        instruction,
        half,
        ptb_lot: a.ptb_lot,
        capacity: a.capacity_per_day,
        state,
        stichtag: date_opt(a.as_of.as_deref(), "as_of")?,
    })
}

/// Every Anlage 7 row the rule holds, as `metering` names them.
#[must_use]
pub fn rows() -> Vec<Messgeraet> {
    crate::citations::ANLAGE_7.iter().map(|(m, _)| *m).collect()
}
