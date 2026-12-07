//! What a model may propose, and the code that judges it.
//!
//! A model writes the question, the register writes the answer: a query, a profile, an
//! Anlage 7 row or a plate reading is a proposal, and each kind has a judge here that needs
//! no model. Nothing in this module calls one; the service does, and hands the answer to
//! these functions before a person sees it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::import::profile::{Field, Profile};
use crate::import::propose::{placed, sniff};
use crate::import::{Group, Row, stage};
use crate::query::{Query, QueryError, Sparte};
use crate::register::ids::{DinNumber, Flag};
use crate::rule::Refusal;

/// The disclosure every model-made text carries (Verordnung (EU) 2024/1689 Art. 50).
pub const DISCLOSURE: &str = "KI-generiert: Vorschlag eines Sprachmodells (Art. 50 KI-Verordnung). Prüfe ihn, bevor du ihn übernimmst.";

/// The most characters a question may have.
pub const MAX_QUESTION: usize = 500;

/// The most characters a model-written explanation or reason keeps.
pub const MAX_TEXT: usize = 600;

/// A question as a person typed it: 1 to [`MAX_QUESTION`] characters, no control characters.
pub fn question(text: &str) -> Result<&str, Refusal> {
    let t = text.trim();
    if t.is_empty() {
        return Err(Refusal::new("question-invalid", "question", "Stell eine Frage."));
    }
    if t.chars().count() > MAX_QUESTION {
        return Err(Refusal::new(
            "question-invalid",
            "question",
            format!("Eine Frage hat höchstens {MAX_QUESTION} Zeichen."),
        ));
    }
    if t.chars().any(char::is_control) {
        return Err(Refusal::new("question-invalid", "question", "Die Frage enthält Steuerzeichen."));
    }
    Ok(t)
}

/// Model text as nameplate shows it: control characters as spaces, runs of space as one,
/// at most `max` characters (with „…" when cut).
pub fn clean(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.trim().chars() {
        if c.is_control() || c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    if out.chars().count() > max {
        out = out.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
    }
    out
}

// ── Fragen ───────────────────────────────────────────────────────────────────

/// Judge a proposed query: the parser reads it, and it is not empty.
pub fn query(answer: &str) -> Result<Query, QueryError> {
    let q = Query::parse(answer.trim())?;
    if q.terms.is_empty() {
        return Err(QueryError {
            position: 1,
            message: "Die Abfrage ist leer: sie fände jedes Gerät.".into(),
            hint: None,
        });
    }
    Ok(q)
}

// ── Abgleich ─────────────────────────────────────────────────────────────────

/// A value's shape: digits as `9`, letters as `A` or `a`, everything else as it is.
pub fn shape(value: &str) -> String {
    let mut out: String = value
        .chars()
        .take(40)
        .map(|c| {
            if c.is_ascii_digit() {
                '9'
            } else if c.is_alphabetic() {
                if c.is_uppercase() { 'A' } else { 'a' }
            } else {
                c
            }
        })
        .collect();
    if value.chars().count() > 40 {
        out.push('…');
    }
    out
}

/// One column of a file as a model may see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Column {
    /// The header.
    pub name: String,
    /// The most frequent value shapes, with their counts.
    pub shapes: Vec<(String, usize)>,
    /// Its distinct values, only when it holds device or Bauart data (FLAG, type, approval,
    /// Anlage 7 row, marking, role): never names or places.
    pub values: Vec<String>,
}

/// The fields whose values describe a device type, not a person or a place.
const DEVICE_DATA: [Field; 6] =
    [Field::Flag, Field::Designation, Field::Approval, Field::Row, Field::Marking, Field::Role];

/// The rows a column description looks at.
const SAMPLE: usize = 2000;

/// Every column of `bytes` as shapes, and the values of the columns the draft places on a
/// device-type field.
pub fn columns(bytes: &[u8]) -> Result<Vec<Column>, Refusal> {
    let s = sniff(bytes)?;
    let device: BTreeSet<usize> = placed(&s.records.header)
        .into_iter()
        .filter(|(f, _)| DEVICE_DATA.contains(f))
        .map(|(_, i)| i)
        .collect();
    Ok(s.records
        .header
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
            let mut values: BTreeSet<String> = BTreeSet::new();
            for (_, row) in s.records.rows.iter().take(SAMPLE) {
                let v = row.get(i).map(String::as_str).unwrap_or_default();
                *shapes.entry(shape(v)).or_default() += 1;
                if device.contains(&i) && !v.is_empty() && values.len() < 50 {
                    values.insert(v.chars().take(64).collect());
                }
            }
            let mut shapes: Vec<(String, usize)> = shapes.into_iter().collect();
            shapes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            shapes.truncate(5);
            Column { name: name.clone(), shapes, values: values.into_iter().collect() }
        })
        .collect())
}

/// The judge's word on a proposed profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileVerdict {
    /// Fewer rows refused, every other row read the same.
    Better,
    /// As many refused, every row read the same.
    Same,
    /// A row the current profile reads is refused or read differently.
    Worse,
    /// The proposal is no profile, or cannot read the file.
    Invalid,
}

/// A row the proposal reads worse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorseLine {
    /// The file's line.
    pub line: u32,
    /// What changed, in German.
    pub what: String,
}

/// The judge's finding on a proposed profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileJudgement {
    /// The verdict.
    pub verdict: ProfileVerdict,
    /// Data rows of the file.
    pub rows: usize,
    /// Rows the current profile refuses (all of them when it cannot read the file).
    pub refused_before: usize,
    /// Rows the proposal refuses.
    pub refused_after: usize,
    /// Rows read worse, at most [`MAX_WORSE`].
    pub worse: Vec<WorseLine>,
    /// How many rows are read worse in all.
    pub worse_count: usize,
    /// Why the proposal is invalid.
    pub refusal: Option<Refusal>,
    /// The proposal's refusals, grouped.
    pub groups: Vec<Group>,
}

/// The most worse lines a judgement names.
pub const MAX_WORSE: usize = 20;

/// Judge `proposed` (TOML) against `current` over the whole file.
pub fn profile(current: &Profile, proposed: &str, bytes: &[u8]) -> ProfileJudgement {
    let invalid = |r: Refusal| ProfileJudgement {
        verdict: ProfileVerdict::Invalid,
        rows: 0,
        refused_before: 0,
        refused_after: 0,
        worse: Vec::new(),
        worse_count: 0,
        refusal: Some(r),
        groups: Vec::new(),
    };
    let next = match Profile::parse(proposed) {
        Ok(p) => p,
        Err(r) => return invalid(r),
    };
    let after = match stage(&next, bytes) {
        Ok(s) => s,
        Err(r) => return invalid(r),
    };
    let before = stage(current, bytes).ok();
    let rows = after.total;
    let refused_before = before.as_ref().map_or(rows, |b| b.refusals.len());
    let read: BTreeMap<u32, &Row> = after.rows.iter().map(|r| (r.line, r)).collect();
    let refused: BTreeMap<u32, &str> = after.refusals.iter().map(|r| (r.line, r.message.as_str())).collect();
    let mut worse = Vec::new();
    let mut worse_count = 0;
    for b in before.iter().flat_map(|b| &b.rows) {
        let what = match read.get(&b.line) {
            Some(a) => difference(b, a),
            None => {
                Some(format!("abgelehnt: {}", refused.get(&b.line).copied().unwrap_or("nicht mehr gelesen")))
            }
        };
        if let Some(what) = what {
            worse_count += 1;
            if worse.len() < MAX_WORSE {
                worse.push(WorseLine { line: b.line, what });
            }
        }
    }
    let refused_after = after.refusals.len();
    let verdict = if worse_count > 0 || refused_after > refused_before {
        ProfileVerdict::Worse
    } else if refused_after < refused_before {
        ProfileVerdict::Better
    } else {
        ProfileVerdict::Same
    };
    ProfileJudgement {
        verdict,
        rows,
        refused_before,
        refused_after,
        worse,
        worse_count,
        refusal: None,
        groups: after.groups(),
    }
}

/// The first field two readings of one line differ in, as „Feld: „neu" statt „alt"".
fn difference(before: &Row, after: &Row) -> Option<String> {
    fn opt<T: std::fmt::Display>(v: Option<&T>) -> String {
        v.map_or_else(|| "–".to_owned(), ToString::to_string)
    }
    let place = |r: &Row| {
        r.place.as_ref().map(|p| {
            format!(
                "{} {} ab {}{}",
                p.place,
                p.role.as_str(),
                p.installed,
                p.building.as_deref().map_or(String::new(), |b| format!(" ({b})"))
            )
        })
    };
    let pairs: [(&str, String, String); 13] = [
        ("Bauart", before.bauart.to_string(), after.bauart.to_string()),
        ("Anlage 7", opt(before.row.as_ref()), opt(after.row.as_ref())),
        ("Seriennummer", before.serial.clone(), after.serial.clone()),
        ("Gerätenummer", before.number.clone(), after.number.clone()),
        ("Identifikationsnummer", opt(before.din.as_ref()), opt(after.din.as_ref())),
        ("Kennzeichnung", opt(before.marking.as_ref()), opt(after.marking.as_ref())),
        ("Eichung", opt(before.verified.as_ref()), opt(after.verified.as_ref())),
        ("Inverkehrbringen", opt(before.placed_on_market.as_ref()), opt(after.placed_on_market.as_ref())),
        ("Eingang", opt(before.received.as_ref()), opt(after.received.as_ref())),
        ("Einbau", opt(place(before).as_ref()), opt(place(after).as_ref())),
        ("Ausbau", opt(before.removed.as_ref()), opt(after.removed.as_ref())),
        ("Fremdnummern", format!("{:?}", before.external_ids), format!("{:?}", after.external_ids)),
        ("Eichfrist des ERP", opt(before.eichfrist.as_ref()), opt(after.eichfrist.as_ref())),
    ];
    pairs.into_iter().find(|(_, b, a)| b != a).map(|(field, b, a)| format!("{field}: „{a}“ statt „{b}“"))
}

// ── Bauart ───────────────────────────────────────────────────────────────────

/// The medium a DIN 43863-5 identification number names, as a Sparte.
pub fn medium(din: &str) -> Option<Sparte> {
    match din.trim().chars().next()? {
        '1' => Some(Sparte::Strom),
        '6' => Some(Sparte::Waerme),
        '7' => Some(Sparte::Gas),
        '8' | '9' => Some(Sparte::Wasser),
        _ => None,
    }
}

/// The judge's word on a proposed row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowVerdict {
    /// The row's Sparte is the devices' medium.
    Fits,
    /// The devices measure something else.
    Contradicts,
    /// No device names its medium.
    Unknown,
    /// No row of the rule.
    NotARow,
}

/// The judge's finding on a proposed row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowJudgement {
    /// The verdict.
    pub verdict: RowVerdict,
    /// The row's name in Anlage 7.
    pub name: Option<&'static str>,
    /// Why, in German.
    pub message: String,
}

/// Judge `row` for a Bauart whose devices carry the DIN numbers `dins`.
pub fn row<'a>(row: &str, dins: impl IntoIterator<Item = &'a str>) -> RowJudgement {
    let Some((_, name, _)) = crate::eichfrist::row(row.trim()) else {
        return RowJudgement {
            verdict: RowVerdict::NotARow,
            name: None,
            message: format!("„{}“ ist keine Zeile der Anlage 7, die nameplate kennt.", clean(row, 20)),
        };
    };
    let media: BTreeSet<&'static str> = dins.into_iter().filter_map(medium).map(Sparte::label).collect();
    let sparte = Sparte::of(row.trim());
    let (verdict, message) = match (sparte, media.len()) {
        (_, 0) => (
            RowVerdict::Unknown,
            "Keine Identifikationsnummer nennt das Medium: prüfe die Zeile selbst.".to_owned(),
        ),
        (Some(s), 1) if media.contains(s.label()) => (
            RowVerdict::Fits,
            format!("Die Geräte messen {}, Zeile {} ist {}.", s.label(), row.trim(), s.label()),
        ),
        (s, _) => (
            RowVerdict::Contradicts,
            format!(
                "Die Geräte messen {}, Zeile {} ist {}.",
                media.into_iter().collect::<Vec<_>>().join(" und "),
                row.trim(),
                s.map_or("keine Sparte", Sparte::label)
            ),
        ),
    };
    RowJudgement { verdict, name: Some(name), message }
}

/// Judge a proposed exemption (no measuring instrument under the Eichrecht: a gateway's
/// modem, a Steuerbox, a router) for a Bauart whose devices carry the DIN numbers `dins`.
/// A DIN number names a meter's medium, and a meter is never exempt.
pub fn exemption<'a>(dins: impl IntoIterator<Item = &'a str>) -> RowJudgement {
    let media: BTreeSet<&'static str> = dins.into_iter().filter_map(medium).map(Sparte::label).collect();
    if media.is_empty() {
        RowJudgement {
            verdict: RowVerdict::Unknown,
            name: None,
            message: "Kein Gerät trägt eine Zähler-Identifikationsnummer: prüfe selbst, ob die Bauart eichpflichtig ist."
                .into(),
        }
    } else {
        RowJudgement {
            verdict: RowVerdict::Contradicts,
            name: None,
            message: format!(
                "Die Geräte tragen Identifikationsnummern von Zählern ({}): ein Zähler ist eichpflichtig.",
                media.into_iter().collect::<Vec<_>>().join(", ")
            ),
        }
    }
}

// ── Typenschild ──────────────────────────────────────────────────────────────

/// What a plate says, as a model read it; `None` where it was not sure.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Plate {
    /// The manufacturer's FLAG.
    pub flag: Option<String>,
    /// The type designation.
    pub designation: Option<String>,
    /// The serial number.
    pub serial: Option<String>,
    /// The marking („M17").
    pub marking: Option<String>,
    /// The approval.
    pub approval: Option<String>,
    /// The DIN 43863-5 identification number.
    pub din: Option<String>,
}

/// How a field of the plate compares with the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    /// The same.
    Equal,
    /// Different.
    Differs,
    /// Not read.
    Unread,
    /// Read, but not a valid value or contradicting the plate itself.
    Inconsistent,
}

/// One field compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldCheck {
    /// The field: `flag`, `designation`, `serial`, `marking`, `approval`, `din`.
    pub field: &'static str,
    /// The field in German.
    pub label: &'static str,
    /// As read.
    pub read: Option<String>,
    /// As the register has it.
    pub recorded: Option<String>,
    /// The comparison.
    pub check: Check,
    /// Why it is inconsistent.
    pub note: Option<String>,
}

fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect()
}

/// Compare a reading with what the register records (`recorded` in the same shape).
pub fn plate(read: &Plate, recorded: &Plate) -> Vec<FieldCheck> {
    let fields: [(&str, &str, &Option<String>, &Option<String>); 6] = [
        ("flag", "Hersteller", &read.flag, &recorded.flag),
        ("designation", "Typ", &read.designation, &recorded.designation),
        ("serial", "Seriennummer", &read.serial, &recorded.serial),
        ("marking", "Kennzeichnung", &read.marking, &recorded.marking),
        ("approval", "Zulassung", &read.approval, &recorded.approval),
        ("din", "Identifikationsnummer", &read.din, &recorded.din),
    ];
    fields
        .into_iter()
        .map(|(field, label, r, rec)| {
            let r = r.as_deref().map(|v| clean(v, 64)).filter(|v| !v.is_empty());
            let mut note = None;
            let check = match &r {
                None => Check::Unread,
                Some(v) => {
                    note = consistency(field, v, read.flag.as_deref());
                    if note.is_some() {
                        Check::Inconsistent
                    } else if rec.as_deref().is_some_and(|x| key(x) == key(v)) {
                        Check::Equal
                    } else {
                        Check::Differs
                    }
                }
            };
            FieldCheck { field, label, read: r, recorded: rec.clone(), check, note }
        })
        .collect()
}

/// Why a read value cannot be right on its own terms.
fn consistency(field: &str, value: &str, flag: Option<&str>) -> Option<String> {
    match field {
        "flag" => Flag::parse(&key(value), "flag").err().map(|_| format!("„{value}“ ist kein FLAG-Kürzel.")),
        "marking" => {
            let k = key(value);
            let digits = k.strip_prefix('M').unwrap_or(&k);
            (digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| format!("„{value}“ ist keine Kennzeichnung wie „M17“."))
        }
        "din" => match DinNumber::parse(value, "din") {
            Err(_) => Some(format!("„{value}“ ist keine Identifikationsnummer nach DIN 43863-5.")),
            Ok(d) => flag
                .map(key)
                .filter(|f| *f != d.flag.as_str())
                .map(|f| format!("Die Nummer nennt den Hersteller {}, das Schild {f}.", d.flag.as_str())),
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = "Zählernummer;Hersteller;Typ;Seriennummer;Einbaudatum;Kunde\n\
        Z-1;EMH;eHZ;1001;01.03.2024;Erika Muster\n\
        Z-2;EMH;eHZ;1002;02.03.2024;Max Muster\n\
        Z-3;Elster;AS1440;1003;03.03.2024;Eva Muster\n";

    fn draft() -> String {
        crate::import::propose::propose(EXPORT.as_bytes()).unwrap().toml
    }

    /// The draft with its manufacturer table filled: reads every row.
    fn filled() -> String {
        draft()
            .replace("# \"EMH\" = \"\"", "\"EMH\" = \"EMH\"")
            .replace("# \"Elster\" = \"\"", "\"Elster\" = \"ELS\"")
    }

    #[test]
    fn a_question_is_bounded_and_plain() {
        assert_eq!(question("  Gaszähler 2027 "), Ok("Gaszähler 2027"));
        assert_eq!(question("").unwrap_err().code, "question-invalid");
        assert_eq!(question(&"x".repeat(501)).unwrap_err().code, "question-invalid");
        assert_eq!(question("a\u{7}b").unwrap_err().code, "question-invalid");
    }

    #[test]
    fn model_text_is_cleaned_and_capped() {
        // [007-ki-raender/SR-008]
        let t = clean("a\u{0}\n\tb   c", 100);
        assert_eq!(t, "a b c");
        let long = clean(&"<b>x</b>".repeat(2000), MAX_TEXT);
        assert_eq!(long.chars().count(), MAX_TEXT);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_query_must_parse_and_find_less_than_everything() {
        // [007-ki-raender/SR-002]
        assert_eq!(query("sparte:gas frist:2027").unwrap().terms.len(), 2);
        assert!(query("Hier sind die Gaszähler: sparte=gas").is_err());
        assert!(query("   ").is_err());
    }

    #[test]
    fn shapes_hide_values_but_device_columns_show_them() {
        // [007-ki-raender/SR-004]
        let cols = columns(EXPORT.as_bytes()).unwrap();
        let kunde = cols.iter().find(|c| c.name == "Kunde").unwrap();
        assert_eq!(kunde.values, Vec::<String>::new());
        assert_eq!(kunde.shapes[0], ("Aaa Aaaaaa".to_owned(), 2));
        assert!(!format!("{cols:?}").contains("Erika"));
        let herst = cols.iter().find(|c| c.name == "Hersteller").unwrap();
        assert_eq!(herst.values, ["EMH", "Elster"]);
        assert_eq!(shape("2024-03-01"), "9999-99-99");
    }

    #[test]
    fn a_profile_that_fixes_refusals_is_better() {
        // [007-ki-raender/SR-001]
        let cur = Profile::parse(&draft()).unwrap();
        let j = profile(&cur, &filled(), EXPORT.as_bytes());
        assert_eq!(j.refused_before, 3, "{j:?}");
        assert_eq!((j.verdict, j.refused_after, j.worse_count), (ProfileVerdict::Better, 0, 0), "{j:?}");
    }

    #[test]
    fn a_profile_that_swaps_columns_is_worse_and_names_the_line() {
        // [007-ki-raender/SR-001]
        let cur = Profile::parse(&filled()).unwrap();
        let swapped = filled()
            .replace("number = \"Zählernummer\"", "number = \"TMP\"")
            .replace("serial = \"Seriennummer\"", "serial = \"Zählernummer\"")
            .replace("number = \"TMP\"", "number = \"Seriennummer\"");
        let j = profile(&cur, &swapped, EXPORT.as_bytes());
        assert_eq!((j.verdict, j.worse_count), (ProfileVerdict::Worse, 3), "{j:?}");
        assert_eq!(j.worse[0].line, 2);
        assert!(j.worse[0].what.starts_with("Seriennummer: „Z-1“ statt „1001“"), "{}", j.worse[0].what);
    }

    #[test]
    fn a_profile_that_does_not_parse_is_invalid() {
        let j = profile(&Profile::parse(&draft()).unwrap(), "profile = 1", EXPORT.as_bytes());
        assert_eq!(j.verdict, ProfileVerdict::Invalid);
        assert!(j.refusal.is_some());
    }

    #[test]
    fn a_row_must_fit_the_devices_medium() {
        // [007-ki-raender/SR-007]
        assert_eq!(row("6.1", ["1EMH0012345678"]).verdict, RowVerdict::Fits);
        let c = row("5.5.1", ["1EMH0012345678", "1EMH0012345679"]);
        assert_eq!(c.verdict, RowVerdict::Contradicts);
        assert!(c.message.contains("Strom"), "{}", c.message);
        assert_eq!(row("6.1", []).verdict, RowVerdict::Unknown);
        assert_eq!(row("99.9", []).verdict, RowVerdict::NotARow);
        // Not every device is a meter: a Steuerbox has no DIN number, a meter cannot be exempt.
        assert_eq!(exemption([]).verdict, RowVerdict::Unknown);
        assert_eq!(exemption(["7ELS0012345678"]).verdict, RowVerdict::Contradicts);
    }

    #[test]
    fn a_plate_is_compared_field_by_field() {
        // [007-ki-raender/SR-007]
        let rec = Plate {
            flag: Some("EMH".into()),
            designation: Some("eHZ-IW8E2A5".into()),
            serial: Some("12345678".into()),
            marking: Some("M18".into()),
            approval: None,
            din: Some("1EMH0012345678".into()),
        };
        let read = Plate {
            flag: Some("ITR".into()),
            designation: Some("eHZ IW8E2A5".into()),
            serial: Some("12345678".into()),
            marking: Some("M 17".into()),
            approval: None,
            din: Some("1 EMH 00 12345678".into()),
        };
        let c: BTreeMap<&str, Check> = plate(&read, &rec).into_iter().map(|f| (f.field, f.check)).collect();
        assert_eq!(c["designation"], Check::Equal);
        assert_eq!(c["serial"], Check::Equal);
        assert_eq!(c["marking"], Check::Differs);
        assert_eq!(c["approval"], Check::Unread);
        assert_eq!(c["flag"], Check::Differs);
        assert_eq!(c["din"], Check::Inconsistent);
        let bad = Plate { din: Some("12345".into()), marking: Some("2017".into()), ..Plate::default() };
        let c: BTreeMap<&str, Check> = plate(&bad, &rec).into_iter().map(|f| (f.field, f.check)).collect();
        assert_eq!((c["din"], c["marking"]), (Check::Inconsistent, Check::Inconsistent));
    }
}
