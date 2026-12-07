//! A profile (`nameplate.profile/1`): how one ERP's export maps onto register fields.
//!
//! TOML, so an operator can copy a shipped profile, fill its code tables and keep it in
//! version control. A profile that does not hold up is refused as a whole, with its line.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::Refusal;
use crate::rule::visible;

/// The contract a profile is written in.
pub const CONTRACT: &str = "nameplate.profile/1";
/// The largest profile, in bytes.
pub const MAX_PROFILE: usize = 1024 * 1024;
/// The most entries in one code table.
pub const MAX_CODES: usize = 10_000;

/// The profiles nameplate ships: name and TOML.
pub const BUILT_IN: [(&str, &str); 2] = [
    ("standard", include_str!("../../profiles/standard.toml")),
    ("sap-isu", include_str!("../../profiles/sap-isu.toml")),
];

/// A register field a column can feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    /// The manufacturer's FLAG code.
    Flag,
    /// The type designation.
    Designation,
    /// The approval.
    Approval,
    /// The Anlage 7 row.
    Row,
    /// The serial number.
    Serial,
    /// The operator's device number.
    Number,
    /// The DIN 43863-5 identification number.
    Din,
    /// The marking on the plate.
    Marking,
    /// The Eichung before receipt.
    Verified,
    /// The proven placing on the market.
    PlacedOnMarket,
    /// The day of receipt.
    Received,
    /// The place: a MeLo-ID or the operator's site key.
    Place,
    /// The role at the place.
    Role,
    /// The place's building: the ERP's Anschlussobjekt (SAP `HAUS`), never an address.
    Building,
    /// The first day installed.
    Installed,
    /// The first day no longer installed.
    Removed,
    /// The ERP's Eichfrist: compared, never stored.
    Eichfrist,
}

impl Field {
    /// Every field, in the column list's order.
    pub const ALL: [Self; 17] = [
        Self::Flag,
        Self::Designation,
        Self::Approval,
        Self::Row,
        Self::Serial,
        Self::Number,
        Self::Din,
        Self::Marking,
        Self::Verified,
        Self::PlacedOnMarket,
        Self::Received,
        Self::Place,
        Self::Role,
        Self::Building,
        Self::Installed,
        Self::Removed,
        Self::Eichfrist,
    ];

    /// The fields a profile must map.
    pub const REQUIRED: [Self; 4] = [Self::Flag, Self::Designation, Self::Serial, Self::Number];

    /// The wire name, which is also the column name in the published column list.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Designation => "designation",
            Self::Approval => "approval",
            Self::Row => "row",
            Self::Serial => "serial",
            Self::Number => "number",
            Self::Din => "din",
            Self::Marking => "marking",
            Self::Verified => "verified",
            Self::PlacedOnMarket => "placed_on_market",
            Self::Received => "received",
            Self::Place => "place",
            Self::Role => "role",
            Self::Building => "building",
            Self::Installed => "installed",
            Self::Removed => "removed",
            Self::Eichfrist => "eichfrist",
        }
    }

    /// The German label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Flag => "Hersteller (FLAG)",
            Self::Designation => "Typ",
            Self::Approval => "Zulassung",
            Self::Row => "Zeile der Anlage 7",
            Self::Serial => "Seriennummer",
            Self::Number => "Gerätenummer",
            Self::Din => "Identifikationsnummer",
            Self::Marking => "Kennzeichnung",
            Self::Verified => "Geeicht am",
            Self::PlacedOnMarket => "In Verkehr gebracht am",
            Self::Received => "Erhalten am",
            Self::Place => "Platz (MeLo-ID oder Platzschlüssel)",
            Self::Role => "Rolle",
            Self::Building => "Gebäude (Anschlussobjekt)",
            Self::Installed => "Eingebaut am",
            Self::Removed => "Ausgebaut am",
            Self::Eichfrist => "Eichfrist laut ERP",
        }
    }

    /// The field of a wire name.
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the file's text is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8; a byte-order mark is dropped.
    Utf8,
    /// Windows-1252, as SAP GUI downloads and most Windows tools write.
    Windows1252,
}

impl Encoding {
    /// The encoding as a profile names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Windows1252 => "windows-1252",
        }
    }
}

/// A date format a column may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFormat {
    /// `2024-03-01`
    Iso,
    /// `01.03.2024`
    German,
    /// `20240301`
    Compact,
}

impl DateFormat {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "YYYY-MM-DD" => Some(Self::Iso),
            "DD.MM.YYYY" => Some(Self::German),
            "YYYYMMDD" => Some(Self::Compact),
            _ => None,
        }
    }

    /// The format as a profile names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Iso => "YYYY-MM-DD",
            Self::German => "DD.MM.YYYY",
            Self::Compact => "YYYYMMDD",
        }
    }
}

/// Where a field's value comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A column, optionally through a code table, optionally without leading zeros.
    Column {
        /// The column's header.
        column: String,
        /// The code table its values pass through.
        codes: Option<String>,
        /// Drop leading zeros (SAP's equipment numbers).
        trim_zeros: bool,
        /// A file may lack the column; then the profile says nothing about the field.
        optional: bool,
    },
    /// The same value for every row.
    Value(String),
}

/// An id another system gives a device, read from a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    /// The system that issued it („sap").
    pub owner: String,
    /// What kind of id („equipment").
    pub kind: String,
    /// The column.
    pub column: String,
    /// Drop leading zeros.
    pub trim_zeros: bool,
}

/// A checked profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Its name: `a-z0-9-`, at most 32.
    pub name: String,
    /// What it reads, for people.
    pub title: String,
    /// The delimiter byte.
    pub delimiter: u8,
    /// The text encoding.
    pub encoding: Encoding,
    /// The date formats, tried in order.
    pub dates: Vec<DateFormat>,
    /// Values read as empty („00000000").
    pub empty: Vec<String>,
    /// Field → source.
    pub fields: BTreeMap<Field, Source>,
    /// External ids.
    pub external: Vec<External>,
    /// Code tables: name → (source value → value).
    pub codes: BTreeMap<String, BTreeMap<String, String>>,
    /// SHA-256 of the TOML, hex.
    pub digest: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    profile: String,
    name: String,
    title: String,
    #[serde(default)]
    file: RawFile,
    fields: BTreeMap<String, toml::Value>,
    #[serde(default)]
    external: Vec<RawExternal>,
    #[serde(default)]
    codes: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFile {
    delimiter: Option<String>,
    encoding: Option<String>,
    dates: Option<Vec<String>>,
    #[serde(default)]
    empty: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    column: Option<String>,
    codes: Option<String>,
    #[serde(default)]
    trim_zeros: bool,
    #[serde(default)]
    optional: bool,
    value: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExternal {
    owner: String,
    kind: String,
    column: String,
    #[serde(default)]
    trim_zeros: bool,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new("profile-invalid", "profile", message)
}

fn line_of(text: &str, at: usize) -> usize {
    text.get(..at).map_or(0, |t| t.matches('\n').count()) + 1
}

/// „Zeile N: “ for the line that sets `key` (as `key =` or `"key" =`), if there is one.
fn at_key(text: &str, key: &str) -> String {
    text.lines()
        .position(|l| {
            let l = l.trim_start();
            let rest = l.strip_prefix(key).or_else(|| l.strip_prefix(&format!("\"{key}\"")[..]));
            rest.is_some_and(|r| r.trim_start().starts_with('='))
        })
        .map_or_else(String::new, |i| format!("Zeile {}: ", i + 1))
}

fn column_name(s: &str, what: &str) -> Result<String, Refusal> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > 128 || t.chars().any(char::is_control) {
        return Err(invalid(format!("{what}: ein Spaltenname hat 1–128 Zeichen ohne Steuerzeichen.")));
    }
    Ok(t.to_owned())
}

impl Profile {
    /// Parse and check a profile.
    #[allow(clippy::too_many_lines)]
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        if text.len() > MAX_PROFILE {
            return Err(invalid(format!("Ein Profil hat höchstens {} KiB.", MAX_PROFILE / 1024)));
        }
        let raw: Raw = toml::from_str(text).map_err(|e| {
            let line = e.span().map_or(1, |s| line_of(text, s.start));
            invalid(format!("Zeile {line}: {}", visible(e.message())))
        })?;
        if raw.profile != CONTRACT {
            return Err(invalid(format!("„profile“ muss „{CONTRACT}“ sein.")));
        }
        let name = raw.name.trim().to_owned();
        if !valid_name(&name) {
            return Err(invalid("„name“: 1–32 Zeichen aus a–z, 0–9 und Bindestrich."));
        }
        let title = raw.title.trim().to_owned();
        if title.is_empty() || title.chars().count() > 80 || title.chars().any(char::is_control) {
            return Err(invalid("„title“: 1–80 Zeichen ohne Steuerzeichen."));
        }
        let delimiter = match raw.file.delimiter.as_deref().unwrap_or(";") {
            ";" => b';',
            "," => b',',
            "\t" => b'\t',
            "|" => b'|',
            d => {
                return Err(invalid(format!(
                    "„file.delimiter“ „{}“: erlaubt sind ; , | und Tab.",
                    visible(d)
                )));
            }
        };
        let encoding = match raw.file.encoding.as_deref().unwrap_or("utf-8") {
            "utf-8" => Encoding::Utf8,
            "windows-1252" => Encoding::Windows1252,
            e => {
                return Err(invalid(format!(
                    "„file.encoding“ „{}“: erlaubt sind utf-8 und windows-1252.",
                    visible(e)
                )));
            }
        };
        let dates = raw.file.dates.unwrap_or_else(|| vec!["YYYY-MM-DD".into(), "DD.MM.YYYY".into()]);
        if dates.is_empty() || dates.len() > 4 {
            return Err(invalid("„file.dates“: ein bis vier Formate."));
        }
        let dates = dates
            .iter()
            .map(|d| {
                DateFormat::parse(d).ok_or_else(|| {
                    invalid(format!(
                        "„file.dates“ „{}“: erlaubt sind YYYY-MM-DD, DD.MM.YYYY und YYYYMMDD.",
                        visible(d)
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if raw.file.empty.len() > 8 || raw.file.empty.iter().any(|e| e.chars().count() > 16) {
            return Err(invalid("„file.empty“: höchstens 8 Werte mit je höchstens 16 Zeichen."));
        }
        for (table, entries) in &raw.codes {
            if !valid_name(table) {
                return Err(invalid(format!(
                    "Codetabelle „{}“: 1–32 Zeichen aus a–z, 0–9 und Bindestrich.",
                    visible(table)
                )));
            }
            if entries.len() > MAX_CODES {
                return Err(invalid(format!("Codetabelle „{table}“ hat mehr als {MAX_CODES} Einträge.")));
            }
        }
        let mut fields = BTreeMap::new();
        for (key, source) in raw.fields {
            let field = Field::from_name(&key).ok_or_else(|| {
                invalid(format!("{}Das Feld „{}“ gibt es nicht.", at_key(text, &key), visible(&key)))
            })?;
            let source = match source {
                toml::Value::String(c) => Source::Column {
                    column: column_name(&c, &key)?,
                    codes: None,
                    trim_zeros: false,
                    optional: false,
                },
                toml::Value::Table(t) => {
                    let t: RawTable = t.try_into().map_err(|e: toml::de::Error| {
                        invalid(format!("„fields.{}“: {}", visible(&key), visible(e.message())))
                    })?;
                    table_source(&key, field, t, &raw.codes)?
                }
                _ => {
                    return Err(invalid(format!(
                        "„fields.{}“: ein Spaltenname oder eine Tabelle {{ column = … }} bzw. {{ value = … }}.",
                        visible(&key)
                    )));
                }
            };
            fields.insert(field, source);
        }
        for f in Field::REQUIRED {
            if !fields.contains_key(&f) {
                return Err(invalid(format!("Das Pflichtfeld „{f}“ ist keiner Spalte zugeordnet.")));
            }
        }
        if raw.external.len() > 4 {
            return Err(invalid("Höchstens vier externe Ids."));
        }
        let external = raw
            .external
            .into_iter()
            .map(|e| {
                let mut id =
                    crate::register::ids::ExternalId { owner: e.owner, kind: e.kind, id: "x".into() };
                id.check("external").map_err(|r| invalid(r.message))?;
                Ok(External {
                    owner: id.owner,
                    kind: id.kind,
                    column: column_name(&e.column, "external")?,
                    trim_zeros: e.trim_zeros,
                })
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        let digest = Sha256::digest(text.as_bytes()).iter().fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        });
        let profile = Self {
            name,
            title,
            delimiter,
            encoding,
            dates,
            empty: raw.file.empty,
            fields,
            external,
            codes: raw.codes,
            digest,
        };
        profile.check_values()?;
        Ok(profile)
    }

    /// A built-in profile by name.
    pub fn built_in(name: &str) -> Option<Self> {
        BUILT_IN.iter().find(|(n, _)| *n == name).and_then(|(_, t)| Self::parse(t).ok())
    }

    /// Every built-in profile.
    pub fn built_ins() -> Vec<Self> {
        BUILT_IN.iter().filter_map(|(_, t)| Self::parse(t).ok()).collect()
    }

    /// The columns the profile reads.
    pub fn columns(&self) -> BTreeSet<&str> {
        let mut out: BTreeSet<&str> = self
            .fields
            .values()
            .filter_map(|s| match s {
                Source::Column { column, .. } => Some(column.as_str()),
                Source::Value(_) => None,
            })
            .collect();
        out.extend(self.external.iter().map(|e| e.column.as_str()));
        out
    }

    /// The profile as it applies to a file with `header`: optional columns the file lacks
    /// are dropped; a column the profile needs and the file lacks is refused.
    pub fn for_header(&self, header: &[String]) -> Result<Self, Refusal> {
        let has = |c: &str| header.iter().filter(|h| h.eq_ignore_ascii_case(c)).count();
        let mut out = self.clone();
        out.fields
            .retain(|_, s| !matches!(s, Source::Column { column, optional: true, .. } if has(column) == 0));
        if out.maps(Field::Place) && !out.maps(Field::Installed) {
            return Err(Refusal::new(
                "column-missing",
                "",
                "Wer einen Platz angibt, braucht die Spalte für installed.",
            ));
        }
        for column in out.columns() {
            match has(column) {
                1 => {}
                0 => {
                    return Err(Refusal::new(
                        "column-missing",
                        "",
                        format!("Die Spalte „{}“ fehlt in der Kopfzeile.", visible(column)),
                    ));
                }
                _ => {
                    return Err(Refusal::new(
                        "column-ambiguous",
                        "",
                        format!("Die Spalte „{}“ steht mehrmals in der Kopfzeile.", visible(column)),
                    ));
                }
            }
        }
        Ok(out)
    }

    /// Whether the profile says anything about `field`.
    pub fn maps(&self, field: Field) -> bool {
        self.fields.contains_key(&field)
    }

    /// The column feeding `field`, if a column does.
    pub fn column(&self, field: Field) -> Option<&str> {
        match self.fields.get(&field) {
            Some(Source::Column { column, .. }) => Some(column),
            _ => None,
        }
    }

    /// A fixed value must pass the same check a cell would.
    fn check_values(&self) -> Result<(), Refusal> {
        for (field, source) in &self.fields {
            if let Source::Value(v) = source {
                super::read::field_value(self, *field, v).map_err(|r| {
                    invalid(format!("Der feste Wert für „{field}“ ist ungültig: {}", r.message))
                })?;
            }
        }
        if self.maps(Field::Place) && !self.maps(Field::Installed) {
            return Err(invalid("Wer einen Platz zuordnet, ordnet auch „installed“ zu."));
        }
        Ok(())
    }
}

fn table_source(
    key: &str,
    field: Field,
    t: RawTable,
    codes: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<Source, Refusal> {
    match t {
        RawTable { column: Some(c), codes: table, trim_zeros, optional, value: None } => {
            if optional && Field::REQUIRED.contains(&field) {
                return Err(invalid(format!("Das Pflichtfeld „{key}“ kann nicht optional sein.")));
            }
            if let Some(name) = &table
                && !codes.contains_key(name)
            {
                return Err(invalid(format!(
                    "„{key}“ nennt die Codetabelle „{}“, die es nicht gibt.",
                    visible(name)
                )));
            }
            Ok(Source::Column { column: column_name(&c, key)?, codes: table, trim_zeros, optional })
        }
        RawTable { column: None, codes: None, trim_zeros: false, optional: false, value: Some(v) } => {
            Ok(Source::Value(v))
        }
        _ => Err(invalid(format!(
            "„{key}“: entweder eine Spalte (column, codes, trim_zeros, optional) oder ein fester Wert (value)."
        ))),
    }
}

/// A profile or code table name: `a-z0-9-`, 1–32.
pub fn valid_name(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: &str = "profile = \"nameplate.profile/1\"\nname = \"t\"\ntitle = \"T\"\n[fields]\nflag = \"F\"\ndesignation = \"D\"\nserial = \"S\"\nnumber = \"N\"\n";

    #[test]
    fn built_ins_parse() {
        for (name, text) in BUILT_IN {
            let p = Profile::parse(text).unwrap_or_else(|r| panic!("{name}: {}", r.message));
            assert_eq!(p.name, name);
            assert_eq!(p.digest.len(), 64);
        }
    }

    #[test]
    fn refuses_with_reasons() {
        let cases = [
            (MIN.replace("nameplate.profile/1", "x/1"), "„profile“"),
            (MIN.replace("name = \"t\"", "name = \"T T\""), "„name“"),
            (MIN.replace("[fields]", "secret = \"x\"\n[fields]"), "Zeile 4"),
            (MIN.replace("number = \"N\"\n", ""), "Pflichtfeld „number“"),
            (format!("{MIN}colour = \"C\"\n"), "Zeile 9: Das Feld „colour“"),
            (format!("{MIN}row = {{ column = \"R\", codes = \"x\" }}\n"), "Codetabelle „x“"),
            (format!("{MIN}role = {{ value = \"chef\" }}\n"), "feste Wert für „role“"),
            (format!("{MIN}role = {{ column = \"R\", value = \"meter\" }}\n"), "entweder eine Spalte"),
            (format!("{MIN}place = \"P\"\n"), "„installed“"),
            (MIN.replace("[fields]", "[file]\ndelimiter = \":\"\n[fields]"), "file.delimiter"),
            (MIN.replace("[fields]", "[file]\nencoding = \"latin-9\"\n[fields]"), "file.encoding"),
            (MIN.replace("[fields]", "[file]\ndates = [\"MM/DD/YYYY\"]\n[fields]"), "file.dates"),
        ];
        for (text, needle) in cases {
            let r = Profile::parse(&text).unwrap_err();
            assert_eq!(r.code, "profile-invalid");
            assert!(r.message.contains(needle), "{needle}: {}", r.message);
        }
        let big = (0..=MAX_CODES).fold(String::new(), |mut s, i| {
            use std::fmt::Write as _;
            let _ = writeln!(s, "\"{i}\" = \"6.3\"");
            s
        });
        let r = Profile::parse(&format!("{MIN}[codes.t]\n{big}")).unwrap_err();
        assert!(r.message.contains("mehr als"), "{}", r.message);
    }

    #[test]
    fn digest_follows_the_text() {
        let a = Profile::parse(MIN).unwrap();
        let b = Profile::parse(&format!("{MIN}# comment\n")).unwrap();
        assert_ne!(a.digest, b.digest);
        assert_eq!(a.fields, b.fields);
    }
}
