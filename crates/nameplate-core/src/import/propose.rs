//! A profile drafted from a file, for a person to confirm and complete.
//!
//! No model: each header is matched against the names a field goes by (the column list's
//! own, SAP IS-U's technical names, common German labels), the delimiter is the one the
//! header uses most, the encoding is UTF-8 when the bytes are, and the date formats are the
//! ones the first values use. Values a field cannot take as they are (a manufacturer's
//! name instead of its FLAG code, a material number instead of an Anlage 7 row) get a code
//! table with the values found, commented out, for a person to fill.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::profile::{CONTRACT, Field};
use super::read;
use crate::Refusal;

/// What a proposal could not settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The profile as TOML.
    pub toml: String,
    /// Header columns no field took.
    pub unplaced: Vec<String>,
    /// Required fields no column took.
    pub missing: Vec<Field>,
    /// Code tables a person has to fill.
    pub tables: Vec<String>,
}

/// The rows a proposal looks at.
const SAMPLE: usize = 500;
/// The most values a code table lists.
const TABLE_VALUES: usize = 50;

fn names(field: Field) -> &'static [&'static str] {
    match field {
        Field::Flag => &["flag", "hersteller", "herst", "manufacturer", "flagkuerzel", "herstellerkuerzel"],
        Field::Designation => {
            &["designation", "typ", "typbz", "typbezeichnung", "modell", "model", "geraetetyp"]
        }
        Field::Approval => &["approval", "zulassung", "zulassungsnummer", "baumusterpruefbescheinigung"],
        Field::Row => &["row", "anlage7", "zeile", "anlage7zeile", "matnr", "material", "materialnummer"],
        Field::Serial => {
            &["serial", "seriennummer", "serialnummer", "geraet", "sernr", "serge", "herstellernummer"]
        }
        Field::Number => &[
            "number",
            "geraetenummer",
            "zaehlernummer",
            "equnr",
            "equipment",
            "equipmentnummer",
            "inventarnummer",
        ],
        Field::Din => &["din", "identifikationsnummer", "din43863", "zaehleridentifikation"],
        Field::Marking => {
            &["marking", "kennzeichnung", "bgljahr", "beglaubigungsjahr", "eichjahr", "konformitaetsjahr"]
        }
        Field::Verified => &["verified", "geeicht", "eichdatum", "geeichtam"],
        Field::PlacedOnMarket => &["placedonmarket", "inverkehrbringen", "inverkehrgebracht"],
        Field::Received => &["received", "eingang", "wareneingang", "lieferdatum", "erhalten"],
        Field::Place => &[
            "place",
            "melo",
            "meloid",
            "messlokation",
            "marktlokation",
            "devloc",
            "geraeteplatz",
            "standort",
            "platz",
        ],
        Field::Role => &["role", "rolle"],
        Field::Building => &["building", "gebaeude", "haus", "anschlussobjekt", "ao"],
        Field::Installed => &["installed", "einbaudatum", "einbdat", "eingebaut", "einbau", "eingebautam"],
        Field::Removed => &["removed", "ausbaudatum", "ausbdat", "ausgebaut", "ausbau", "ausgebautam"],
        Field::Eichfrist => &["eichfrist", "eichfristende", "eichablauf", "ablaufjahr", "fristende"],
    }
}

/// A header as the matcher sees it: lower case, umlauts spelt out, letters and digits only.
fn normal(s: &str) -> String {
    s.to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// TOML's basic string.
fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A file as a proposal reads it: decoded, its delimiter guessed, every column kept.
#[derive(Debug, Clone)]
pub struct Sniffed {
    /// UTF-8, else Windows-1252.
    pub utf8: bool,
    /// The delimiter the header uses most.
    pub delimiter: u8,
    /// The header and the rows.
    pub records: read::Records,
}

/// Decode `bytes` and split them, guessing encoding and delimiter.
pub fn sniff(bytes: &[u8]) -> Result<Sniffed, Refusal> {
    let utf8 = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).is_ok();
    let encoding = if utf8 { super::profile::Encoding::Utf8 } else { super::profile::Encoding::Windows1252 };
    let text = read::decode(bytes, encoding)?;
    let first = text.lines().next().unwrap_or_default();
    let delimiter =
        b";,\t|".iter().copied().max_by_key(|d| first.bytes().filter(|b| b == d).count()).unwrap_or(b';');
    let records = read::records(&text, delimiter, |h| (0..h.len()).collect())?;
    Ok(Sniffed { utf8, delimiter, records })
}

/// The field each header column goes by, as the draft places them.
pub fn placed(header: &[String]) -> Vec<(Field, usize)> {
    let mut taken: Vec<(Field, usize)> = Vec::new();
    for field in Field::ALL {
        let found = header
            .iter()
            .enumerate()
            .find(|(i, h)| !taken.iter().any(|(_, t)| t == i) && names(field).contains(&normal(h).as_str()));
        if let Some((i, _)) = found {
            taken.push((field, i));
        }
    }
    taken
}

/// Propose a profile for `bytes`.
#[allow(clippy::too_many_lines)]
pub fn propose(bytes: &[u8]) -> Result<Proposal, Refusal> {
    let Sniffed { utf8, delimiter, records } = sniff(bytes)?;
    let sample: Vec<&Vec<String>> = records.rows.iter().take(SAMPLE).map(|(_, r)| r).collect();
    let values = |i: usize| sample.iter().filter_map(move |r| r.get(i)).filter(|v| !v.is_empty());

    let taken = placed(&records.header);
    let column = |i: usize| records.header.get(i).cloned().unwrap_or_default();

    let mut dates: Vec<&str> = Vec::new();
    for (field, i) in &taken {
        if matches!(
            field,
            Field::Verified
                | Field::PlacedOnMarket
                | Field::Received
                | Field::Installed
                | Field::Removed
                | Field::Eichfrist
        ) {
            for v in values(*i).take(20) {
                let f = if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
                    "YYYYMMDD"
                } else if v.contains('.') {
                    "DD.MM.YYYY"
                } else if v.contains('-') {
                    "YYYY-MM-DD"
                } else {
                    continue;
                };
                if !dates.contains(&f) {
                    dates.push(f);
                }
            }
        }
    }
    if dates.is_empty() {
        dates.push("YYYY-MM-DD");
    }
    let mut empty: Vec<&str> = Vec::new();
    for (_, i) in &taken {
        for v in values(*i) {
            if (v == "00000000" || v == "99991231") && !empty.contains(&v.as_str()) {
                empty.push(v);
            }
        }
    }

    let mut toml = String::new();
    let _ = writeln!(
        toml,
        "# Vorschlag von `nameplate profile`: prüfen, ergänzen, dann mit `nameplate import` testen."
    );
    let _ = writeln!(toml, "profile = {}", quoted(CONTRACT));
    let _ = writeln!(toml, "name = \"vorschlag\"");
    let _ = writeln!(toml, "title = \"Vorschlag: bitte benennen\"\n");
    let _ = writeln!(toml, "[file]");
    let d = match delimiter {
        b',' => ",",
        b'\t' => "\\t",
        b'|' => "|",
        _ => ";",
    };
    let _ = writeln!(toml, "delimiter = \"{d}\"");
    let _ = writeln!(toml, "encoding = \"{}\"", if utf8 { "utf-8" } else { "windows-1252" });
    let _ = writeln!(toml, "dates = [{}]", dates.iter().map(|d| quoted(d)).collect::<Vec<_>>().join(", "));
    if !empty.is_empty() {
        let _ =
            writeln!(toml, "empty = [{}]", empty.iter().map(|d| quoted(d)).collect::<Vec<_>>().join(", "));
    }
    let _ = writeln!(toml, "\n[fields]");
    let mut tables: Vec<(String, Field, BTreeSet<String>)> = Vec::new();
    for (field, i) in &taken {
        let col = column(*i);
        let needs_table = match field {
            Field::Flag => values(*i).any(|v| !(v.len() == 3 && v.bytes().all(|b| b.is_ascii_alphabetic()))),
            Field::Row => values(*i).any(|v| crate::eichfrist::row(v).is_none()),
            _ => false,
        };
        let trim = *field == Field::Number
            && values(*i).any(|v| v.len() > 1 && v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit()));
        if needs_table {
            let table = if *field == Field::Flag { "hersteller" } else { "anlage7" };
            let _ =
                writeln!(toml, "{} = {{ column = {}, codes = \"{table}\" }}", field.as_str(), quoted(&col));
            tables.push((table.into(), *field, values(*i).take(SAMPLE).cloned().collect()));
        } else if trim {
            let _ = writeln!(toml, "{} = {{ column = {}, trim_zeros = true }}", field.as_str(), quoted(&col));
        } else {
            let _ = writeln!(toml, "{} = {}", field.as_str(), quoted(&col));
        }
    }
    let missing: Vec<Field> =
        Field::REQUIRED.into_iter().filter(|f| !taken.iter().any(|(t, _)| t == f)).collect();
    for f in &missing {
        let _ = writeln!(toml, "# {} = \"?\"   # Pflicht: welche Spalte ist die {}?", f.as_str(), f.label());
    }
    for (table, field, found) in &tables {
        let _ = writeln!(
            toml,
            "\n# {} der Datei → {}. Jeder Wert ohne Eintrag wird abgewiesen.",
            field.label(),
            match field {
                Field::Flag => "FLAG-Kürzel (drei Buchstaben)",
                _ => "Zeile der Anlage 7 (`nameplate anlage7`)",
            }
        );
        let _ = writeln!(toml, "[codes.{table}]");
        for v in found.iter().take(TABLE_VALUES) {
            let _ = writeln!(toml, "# {} = \"\"", quoted(v));
        }
        if found.len() > TABLE_VALUES {
            let _ = writeln!(toml, "# … und {} weitere", found.len() - TABLE_VALUES);
        }
    }
    let unplaced: Vec<String> = records
        .header
        .iter()
        .enumerate()
        .filter(|(i, h)| !h.is_empty() && !taken.iter().any(|(_, t)| t == i))
        .map(|(_, h)| h.clone())
        .collect();
    Ok(Proposal { toml, unplaced, missing, tables: tables.into_iter().map(|(t, ..)| t).collect() })
}

#[cfg(test)]
mod tests {
    use super::super::profile::Profile;
    use super::*;

    #[test]
    fn german_labels() {
        let p = propose(
            "Zählernummer;Hersteller;Typ;Seriennummer;Einbaudatum;Kunde\nZ-1;EMH;eHZ;1;01.03.2024;Erika\n"
                .as_bytes(),
        )
        .unwrap();
        assert!(p.toml.contains("number = \"Zählernummer\""), "{}", p.toml);
        assert!(p.toml.contains("installed = \"Einbaudatum\""));
        assert!(p.toml.contains("dates = [\"DD.MM.YYYY\"]"));
        assert_eq!(p.unplaced, ["Kunde"]);
        assert!(p.missing.is_empty() && p.tables.is_empty());
        Profile::parse(&p.toml).unwrap();
    }

    #[test]
    fn sap_names_with_code_tables() {
        let p = propose(b"EQUNR;GERAET;HERST;TYPBZ;MATNR;BGLJAHR;DEVLOC;EINBDAT;AUSBDAT\n000000000010001234;1;EMH metering;eHZ;4711;2019;GP-1;20240301;00000000\n").unwrap();
        for want in [
            "number = { column = \"EQUNR\", trim_zeros = true }",
            "flag = { column = \"HERST\", codes = \"hersteller\" }",
            "row = { column = \"MATNR\", codes = \"anlage7\" }",
            "place = \"DEVLOC\"",
            "# \"EMH metering\" = \"\"",
            "empty = [\"00000000\"]",
            "dates = [\"YYYYMMDD\"]",
        ] {
            assert!(p.toml.contains(want), "{want}\n{}", p.toml);
        }
        assert_eq!(p.tables, ["hersteller", "anlage7"]);
        assert!(p.toml.contains("encoding = \"utf-8\""));
    }

    #[test]
    fn missing_required_fields_are_named() {
        let p = propose(b"a,b\n1,2\n").unwrap();
        assert!(p.toml.contains("delimiter = \",\""));
        assert_eq!(p.missing, Field::REQUIRED);
    }
}
