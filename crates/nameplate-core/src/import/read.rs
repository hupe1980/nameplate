//! Reading a file through a profile: decode, split into records, turn cells into values.
//!
//! Bounded throughout: the file, the row count and every field have a limit, checked
//! before the next byte is looked at. Only the columns the profile maps are kept.

use std::borrow::Cow;

use jiff::civil::Date;

use super::profile::{DateFormat, Encoding, Field, Profile, Source};
use crate::Refusal;
use crate::register::ids::{DinNumber, Flag, PlaceKey, Role, free_text, short_text};
use crate::rule::visible;

/// The largest file, in bytes.
pub const MAX_FILE: usize = 64 * 1024 * 1024;
/// The most data rows in one file.
pub const MAX_ROWS: usize = 1_000_000;
/// The longest field, in bytes.
pub const MAX_FIELD: usize = 4 * 1024;

/// Windows-1252's 0x80–0x9F; the five unassigned bytes stay C1 controls, as browsers read them.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}',
    '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž',
    'Ÿ',
];

/// The ERP's Eichfrist as the file gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ErpFrist {
    /// A last day.
    Day(Date),
    /// A year.
    Year(i16),
}

impl std::fmt::Display for ErpFrist {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Day(d) => write!(f, "{d}"),
            Self::Year(y) => write!(f, "{y}"),
        }
    }
}

/// One cell as a value of its field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// A checked, canonical text.
    Text(String),
    /// A day.
    Date(Date),
    /// The ERP's Frist.
    Frist(ErpFrist),
}

/// Decode the file's bytes.
pub fn decode(bytes: &[u8], encoding: Encoding) -> Result<Cow<'_, str>, Refusal> {
    if bytes.len() > MAX_FILE {
        return Err(Refusal::new(
            "file-too-large",
            "",
            format!("Eine Datei hat höchstens {} MiB.", MAX_FILE >> 20),
        ));
    }
    match encoding {
        Encoding::Utf8 => {
            let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            std::str::from_utf8(bytes).map(Cow::Borrowed).map_err(|e| {
                #[allow(clippy::naive_bytecount)]
                let line = bytes.get(..e.valid_up_to()).map_or(0, |b| b.iter().filter(|c| **c == b'\n').count()) + 1;
                Refusal::new(
                    "encoding-invalid",
                    "",
                    format!(
                        "Zeile {line} ist kein UTF-8. Ist die Datei Windows-1252? Dann braucht das Profil encoding = \"windows-1252\"."
                    ),
                )
            })
        }
        Encoding::Windows1252 => Ok(Cow::Owned(
            bytes
                .iter()
                .map(|b| match b {
                    0x80..=0x9F => CP1252.get(usize::from(b - 0x80)).copied().unwrap_or('\u{fffd}'),
                    _ => char::from(*b),
                })
                .collect(),
        )),
    }
}

/// The records of a decoded file: the header, then each data row with its line.
#[derive(Debug, Clone)]
pub struct Records {
    /// The header's cells, trimmed.
    pub header: Vec<String>,
    /// Data rows: line, cells.
    pub rows: Vec<(u32, Vec<String>)>,
    /// Data rows refused while splitting (wrong field count, an over-long field).
    pub broken: Vec<(u32, &'static str, String)>,
}

/// Split the text into records, keeping only the columns in `keep` (indexes into the header).
pub fn records(
    text: &str,
    delimiter: u8,
    keep: impl FnOnce(&[String]) -> Vec<usize>,
) -> Result<Records, Refusal> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut iter = reader.records();
    let header: Vec<String> = match iter.next() {
        Some(Ok(h)) => h.iter().map(|c| c.trim().to_owned()).collect(),
        Some(Err(e)) => {
            return Err(Refusal::new(
                "header-missing",
                "",
                format!("Die Kopfzeile ist unlesbar: {}.", visible(&e.to_string())),
            ));
        }
        None => {
            return Err(Refusal::new("header-missing", "", "Die Datei ist leer: es fehlt die Kopfzeile."));
        }
    };
    if header.iter().all(String::is_empty) {
        return Err(Refusal::new("header-missing", "", "Die erste Zeile ist leer: es fehlt die Kopfzeile."));
    }
    let kept = keep(&header);
    let mut out = Records { header, rows: Vec::new(), broken: Vec::new() };
    // Lines from byte offsets, counted forward once: a quoted field may span lines.
    let (mut at, mut lines) = (0usize, 1u32);
    // A record's position is where the previous one ended: skip its line break.
    let mut line_of = |byte: u64| {
        let mut to = usize::try_from(byte).unwrap_or(usize::MAX).min(text.len());
        while text.as_bytes().get(to).is_some_and(|b| matches!(b, b'\r' | b'\n')) {
            to += 1;
        }
        if to > at {
            let n = text.get(at..to).map_or(0, |t| t.matches('\n').count());
            lines = lines.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
            at = to;
        }
        lines
    };
    for (n, record) in iter.enumerate() {
        if n >= MAX_ROWS {
            return Err(Refusal::new(
                "rows-too-many",
                "",
                format!("Eine Datei hat höchstens {MAX_ROWS} Datenzeilen."),
            ));
        }
        let record = match record {
            Ok(r) => r,
            Err(e) => {
                let line = e.position().map_or(0, |p| line_of(p.byte()));
                out.broken.push((line, "row-malformed", "Die Zeile ist kein gültiges CSV.".into()));
                continue;
            }
        };
        let line = record.position().map_or(0, |p| line_of(p.byte()));
        if record.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if record.len() != out.header.len() {
            out.broken.push((
                line,
                "row-malformed",
                format!("Die Zeile hat {} Felder, die Kopfzeile {}.", record.len(), out.header.len()),
            ));
            continue;
        }
        if let Some(i) = kept.iter().find(|i| record.get(**i).is_some_and(|c| c.len() > MAX_FIELD)) {
            let column = out.header.get(*i).cloned().unwrap_or_default();
            out.broken.push((line, "field-too-long", column));
            continue;
        }
        out.rows.push((
            line,
            kept.iter().map(|i| record.get(*i).unwrap_or_default().trim().to_owned()).collect(),
        ));
    }
    Ok(out)
}

/// The raw text of `field` in a row: the fixed value, or the cell through codes and trimming.
/// `None` when the cell is empty or one of the profile's empty markers.
pub fn raw<'a>(
    profile: &'a Profile,
    field: Field,
    cell: Option<&'a str>,
) -> Result<Option<Cow<'a, str>>, Refusal> {
    let (codes, trim_zeros, text) = match profile.fields.get(&field) {
        None => return Ok(None),
        Some(Source::Value(v)) => return Ok(Some(Cow::Borrowed(v.as_str()))),
        Some(Source::Column { codes, trim_zeros, .. }) => (codes, *trim_zeros, cell.unwrap_or_default()),
    };
    if text.is_empty() || profile.empty.iter().any(|e| e == text) {
        return Ok(None);
    }
    let text = if trim_zeros { trim_leading_zeros(text) } else { text };
    match codes {
        None => Ok(Some(Cow::Borrowed(text))),
        Some(table) => profile
            .codes
            .get(table)
            .and_then(|t| t.get(text))
            .map(|v| Some(Cow::Borrowed(v.as_str())))
            .ok_or_else(|| {
                Refusal::new(
                    "code-unknown",
                    field.as_str(),
                    format!("„{}“ steht nicht in der Codetabelle „{table}“ des Profils.", visible(text)),
                )
            }),
    }
}

/// Leading zeros dropped, one kept for an all-zero value.
pub fn trim_leading_zeros(s: &str) -> &str {
    let t = s.trim_start_matches('0');
    if t.is_empty() && !s.is_empty() { "0" } else { t }
}

/// A day in one of the profile's formats.
pub fn date(profile: &Profile, field: Field, s: &str) -> Result<Date, Refusal> {
    profile
        .dates
        .iter()
        .find_map(|f| parse_date(*f, s))
        .filter(|d| (1900..=2200).contains(&d.year()))
        .ok_or_else(|| {
            let formats: Vec<&str> = profile.dates.iter().map(|f| f.as_str()).collect();
            Refusal::new(
                "date-invalid",
                field.as_str(),
                format!("„{}“ ist kein Datum ({}).", visible(s), formats.join(" oder ")),
            )
        })
}

fn parse_date(format: DateFormat, s: &str) -> Option<Date> {
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<i16>().ok()).flatten();
    let (y, m, d) = match format {
        DateFormat::Iso => {
            let mut p = s.split('-');
            let (y, m, d) = (p.next()?, p.next()?, p.next()?);
            if p.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
                return None;
            }
            (digits(y)?, digits(m)?, digits(d)?)
        }
        DateFormat::German => {
            let mut p = s.split('.');
            let (d, m, y) = (p.next()?, p.next()?, p.next()?);
            if p.next().is_some()
                || y.len() != 4
                || !(1..=2).contains(&m.len())
                || !(1..=2).contains(&d.len())
            {
                return None;
            }
            (digits(y)?, digits(m)?, digits(d)?)
        }
        DateFormat::Compact => {
            if s.len() != 8 {
                return None;
            }
            (digits(s.get(..4)?)?, digits(s.get(4..6)?)?, digits(s.get(6..)?)?)
        }
    };
    Date::new(y, i8::try_from(m).ok()?, i8::try_from(d).ok()?).ok()
}

/// A raw value as a value of `field`, checked as the fact contract checks it.
pub fn field_value(profile: &Profile, field: Field, s: &str) -> Result<Cell, Refusal> {
    let f = field.as_str();
    let text = |t: String| Ok(Cell::Text(t));
    match field {
        Field::Flag => text(Flag::parse(s, f)?.to_string()),
        Field::Designation => text(free_text(s, 64, f, "Typ")?),
        Field::Approval => text(free_text(s, 64, f, "Zulassung")?),
        Field::Row => {
            if crate::eichfrist::row(s).is_none() {
                return Err(Refusal::new(
                    "bauart-period",
                    f,
                    format!("Die Zeile „{}“ führt nameplate nicht (siehe `nameplate anlage7`).", visible(s)),
                ));
            }
            text(s.to_owned())
        }
        Field::Serial => text(short_text(s, 32, "serial-malformed", f, "Seriennummer")?),
        Field::Number => text(short_text(s, 32, "number-malformed", f, "Gerätenummer")?),
        Field::Din => text(DinNumber::parse(s, f)?.to_string()),
        Field::Marking => {
            let m = crate::eichfrist::Marking::parse(s).map_err(|mut r| {
                f.clone_into(&mut r.field);
                r
            })?;
            text(m.raw)
        }
        Field::Place => text(PlaceKey::parse(s, f)?.to_string()),
        Field::Building => text(crate::register::building_key(s, f)?),
        Field::Role => Role::from_code(s).map(|r| Cell::Text(r.as_str().to_owned())).ok_or_else(|| {
            Refusal::new(
                "role-unknown",
                f,
                format!(
                    "Die Rolle „{}“ gibt es nicht: meter, gateway, transformer, auxiliary oder control.",
                    visible(s)
                ),
            )
        }),
        Field::Verified | Field::PlacedOnMarket | Field::Received | Field::Installed | Field::Removed => {
            Ok(Cell::Date(date(profile, field, s)?))
        }
        Field::Eichfrist => {
            if s.len() == 4
                && let Ok(y) = s.parse::<i16>()
                && (1900..=2200).contains(&y)
            {
                return Ok(Cell::Frist(ErpFrist::Year(y)));
            }
            Ok(Cell::Frist(ErpFrist::Day(date(profile, field, s)?)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        Profile::built_in("standard").unwrap()
    }

    #[test]
    fn decodes() {
        assert_eq!(decode(b"\xEF\xBB\xBFa;b", Encoding::Utf8).unwrap(), "a;b");
        assert_eq!(decode(b"M\xfcller \x80 \x84x\x93", Encoding::Windows1252).unwrap(), "Müller € „x“");
        let r = decode(b"a\nb\xfc", Encoding::Utf8).unwrap_err();
        assert_eq!(r.code, "encoding-invalid");
        assert!(r.message.contains("Zeile 2"), "{}", r.message);
    }

    #[test]
    fn splits_records() {
        let text = "a;b;c\n1;\"x;y\";3\r\n\n4;\"line\nbreak\";6\n7;8\n9;10;11\n";
        let r = records(text, b';', |_| vec![0, 1]).unwrap();
        assert_eq!(r.header, ["a", "b", "c"]);
        assert_eq!(
            r.rows,
            [
                (2, vec!["1".into(), "x;y".into()]),
                (4, vec!["4".into(), "line\nbreak".into()]),
                (7, vec!["9".into(), "10".into()])
            ]
        );
        assert_eq!(r.broken.len(), 1);
        assert_eq!((r.broken[0].0, r.broken[0].1), (6, "row-malformed"));
        let long = format!("a;b\n{};1\n", "x".repeat(MAX_FIELD + 1));
        let r = records(&long, b';', |_| vec![0]).unwrap();
        assert_eq!(r.broken[0].1, "field-too-long");
        assert_eq!(records("", b';', |_| vec![]).err().unwrap().code, "header-missing");
        // One row more than a file may hold: the file is refused, not its last row.
        let many = format!("a\n{}", "1\n".repeat(MAX_ROWS + 1));
        assert_eq!(records(&many, b';', |_| vec![0]).err().unwrap().code, "rows-too-many");
    }

    #[test]
    fn reads_values() {
        let p = profile();
        assert_eq!(
            field_value(&p, Field::Installed, "01.03.2024").unwrap(),
            Cell::Date(jiff::civil::date(2024, 3, 1))
        );
        assert_eq!(
            field_value(&p, Field::Installed, "2024-03-01").unwrap(),
            Cell::Date(jiff::civil::date(2024, 3, 1))
        );
        assert_eq!(field_value(&p, Field::Installed, "31.02.2024").unwrap_err().code, "date-invalid");
        assert_eq!(field_value(&p, Field::Eichfrist, "2027").unwrap(), Cell::Frist(ErpFrist::Year(2027)));
        assert_eq!(field_value(&p, Field::Flag, "emh").unwrap(), Cell::Text("EMH".into()));
        assert_eq!(field_value(&p, Field::Row, "9.9").unwrap_err().code, "bauart-period");
        assert_eq!(field_value(&p, Field::Role, "chef").unwrap_err().code, "role-unknown");
        assert_eq!(field_value(&p, Field::Place, "").unwrap_err().code, "place-malformed");
        assert_eq!(trim_leading_zeros("000000000010001234"), "10001234");
        assert_eq!(trim_leading_zeros("000"), "0");
    }
}
