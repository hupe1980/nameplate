//! The import: an ERP export, read through a [`Profile`], compared with the register.
//!
//! [`stage`] reads every row into a proposed device ([`Row`]) or refuses it with its line,
//! column and value ([`RowRefusal`]); nothing is guessed, nothing repaired. Each proposed
//! device has passed the fact contract's checks and a replay through the register's own
//! rules, so a staged row never holds what the register would refuse for its form.
//! [`reconcile()`] then compares one row with the device as the register knows it and says
//! which facts would make them agree. Pure: no clock, no I/O; the daemon brings the
//! register's state, the ids and the time.
//!
//! ```
//! use nameplate_core::import::{Profile, stage};
//!
//! let profile = Profile::built_in("standard").unwrap();
//! let file = "flag;designation;row;serial;number;marking\nEMH;eHZ;6.3;12345678;Z-1;M19\nEMH;eHZ;6.3;1;Z-2;Mxx\n";
//! let staged = stage(&profile, file.as_bytes())?;
//! assert_eq!(staged.rows.len(), 1);
//! assert_eq!(staged.refusals[0].code, "marking-unreadable");
//! assert_eq!((staged.refusals[0].line, staged.refusals[0].column.as_str()), (3, "marking"));
//! # Ok::<(), nameplate_core::Refusal>(())
//! ```

pub mod profile;
pub mod propose;
pub mod read;
pub mod reconcile;

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

pub use profile::{Field, Profile};
pub use propose::{Proposal, propose};
pub use read::ErpFrist;
pub use reconcile::{Change, Class, Plan, reconcile};

use crate::Refusal;
use crate::register::device::{Bauart, Device};
use crate::register::ids::{ExternalId, PlaceKey, Role};
use crate::register::{Content, Fact};
use crate::rule::visible;
use read::Cell;

/// The contract of the import report.
pub const REPORT: &str = "nameplate.import/1";

/// What a file says without a register, as `nameplate import --json` prints it: the
/// profile, the file's digest, readable and refused rows, the Bauarten it names and the
/// refusals grouped. Whether a row agrees with the register is the preview's question.
pub fn summary(profile: &Profile, staged: &Staged) -> serde_json::Value {
    let groups = staged.groups();
    serde_json::json!({
        "contract": REPORT,
        "profile": {"name": profile.name, "title": profile.title, "digest": profile.digest},
        "file": {"digest": staged.digest, "rows": staged.total},
        "counts": {
            "rows": staged.total,
            "readable": staged.rows.len(),
            "refused": staged.total - staged.rows.len(),
        },
        "bauarten": staged.bauarten.iter().map(|(k, row)| serde_json::json!({
            "flag": k.flag, "designation": k.designation, "approval": k.approval, "row": row,
        })).collect::<Vec<_>>(),
        "refusals": groups.iter().map(|g| serde_json::json!({
            "code": g.code, "column": g.column, "value": g.value, "message": g.message,
            "count": g.count, "lines": g.lines,
        })).collect::<Vec<_>>(),
    })
}
/// The most lines a refusal group names.
pub const GROUP_LINES: usize = 5;

/// A Bauart as a row names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct BauartKey {
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
    /// The approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
}

impl std::fmt::Display for BauartKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.flag, self.designation)?;
        if let Some(a) = &self.approval {
            write!(f, " ({a})")?;
        }
        Ok(())
    }
}

/// Where a row says the device is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The place.
    pub place: PlaceKey,
    /// The role.
    pub role: Role,
    /// The place's building, if the file states one.
    pub building: Option<String>,
    /// The first day installed.
    pub installed: Date,
}

/// One data row as a proposed device. `None` means the file says nothing about the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The file's line (the header is line 1).
    pub line: u32,
    /// The Bauart.
    pub bauart: BauartKey,
    /// The Anlage 7 row the file gives the Bauart.
    pub row: Option<String>,
    /// The serial number.
    pub serial: String,
    /// The operator's device number.
    pub number: String,
    /// The DIN 43863-5 identification number.
    pub din: Option<String>,
    /// The marking.
    pub marking: Option<String>,
    /// The Eichung before receipt.
    pub verified: Option<Date>,
    /// The proven placing on the market.
    pub placed_on_market: Option<Date>,
    /// The day of receipt.
    pub received: Option<Date>,
    /// Where it is installed; `None` with a mapped place column: not installed.
    pub place: Option<Placement>,
    /// The first day no longer installed.
    pub removed: Option<Date>,
    /// Ids other systems give it.
    pub external_ids: Vec<ExternalId>,
    /// The ERP's Eichfrist: compared, never stored.
    pub eichfrist: Option<ErpFrist>,
}

/// A row nameplate cannot read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowRefusal {
    /// The file's line.
    pub line: u32,
    /// The reason code.
    pub code: &'static str,
    /// The register field, when one.
    pub field: String,
    /// The file's column, when one.
    pub column: String,
    /// The cell, shown as text (control characters escaped, at most 64 characters).
    pub value: String,
    /// What is wrong, in German.
    pub message: String,
}

/// Refusals of one cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    /// The reason code.
    pub code: &'static str,
    /// The file's column.
    pub column: String,
    /// The cell.
    pub value: String,
    /// The first row's message.
    pub message: String,
    /// How many rows.
    pub count: usize,
    /// The first lines.
    pub lines: Vec<u32>,
}

/// A file read through a profile.
#[derive(Debug, Clone)]
pub struct Staged {
    /// The profile's name.
    pub profile: String,
    /// The profile's digest.
    pub profile_digest: String,
    /// SHA-256 of the file's bytes, hex.
    pub digest: String,
    /// Data rows read.
    pub total: usize,
    /// Rows read.
    pub rows: Vec<Row>,
    /// Rows refused.
    pub refusals: Vec<RowRefusal>,
    /// Whether the profile maps a place: then a row without one says „not installed".
    pub places: bool,
    /// The Anlage 7 row each Bauart of the file was given.
    pub bauarten: BTreeMap<BauartKey, Option<String>>,
}

impl Staged {
    /// Refusals grouped by code, column and value, largest group first.
    pub fn groups(&self) -> Vec<Group> {
        group(&self.refusals)
    }
}

/// Refusals grouped by code, column and value, largest group first, then by first line.
pub fn group(refusals: &[RowRefusal]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut at: HashMap<(&str, &str, &str), usize> = HashMap::new();
    for r in refusals {
        let key = (r.code, r.column.as_str(), r.value.as_str());
        if let Some(g) = at.get(&key).and_then(|i| groups.get_mut(*i)) {
            g.count += 1;
            if g.lines.len() < GROUP_LINES {
                g.lines.push(r.line);
            }
        } else {
            at.insert(key, groups.len());
            groups.push(Group {
                code: r.code,
                column: r.column.clone(),
                value: r.value.clone(),
                message: r.message.clone(),
                count: 1,
                lines: vec![r.line],
            });
        }
    }
    groups.sort_by(|a, b| b.count.cmp(&a.count).then(a.lines.cmp(&b.lines)));
    groups
}

/// SHA-256 of `bytes`, hex.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Read a file through a profile.
///
/// A file the profile cannot read at all (too large, wrong encoding, no header, a mapped
/// column missing) is refused as a whole; otherwise every data row is a [`Row`] or a
/// [`RowRefusal`].
pub fn stage(profile: &Profile, bytes: &[u8]) -> Result<Staged, Refusal> {
    let text = read::decode(bytes, profile.encoding)?;
    let mut effective = None;
    let mut problem = None;
    let records = read::records(&text, profile.delimiter, |header| match profile.for_header(header) {
        Ok(p) => {
            let kept = p
                .columns()
                .iter()
                .filter_map(|w| header.iter().position(|h| h.eq_ignore_ascii_case(w)))
                .collect();
            effective = Some(p);
            kept
        }
        Err(r) => {
            problem = Some(r);
            Vec::new()
        }
    })?;
    if let Some(p) = problem {
        return Err(p);
    }
    let Some(profile) = effective.as_ref() else {
        return Err(Refusal::new("header-missing", "", "Die Datei hat keine Kopfzeile."));
    };
    let wanted: Vec<&str> = profile.columns().into_iter().collect();
    let index: HashMap<&str, usize> = wanted.iter().enumerate().map(|(i, w)| (*w, i)).collect();
    let mut staged = Staged {
        profile: profile.name.clone(),
        profile_digest: profile.digest.clone(),
        digest: digest(bytes),
        total: records.rows.len() + records.broken.len(),
        rows: Vec::new(),
        refusals: Vec::new(),
        places: profile.maps(Field::Place),
        bauarten: BTreeMap::new(),
    };
    for (line, code, what) in records.broken {
        let (column, message) = if code == "field-too-long" {
            (what, format!("Ein Feld hat höchstens {} KiB.", read::MAX_FIELD / 1024))
        } else {
            (String::new(), what)
        };
        staged.refusals.push(RowRefusal {
            line,
            code,
            field: String::new(),
            column,
            value: String::new(),
            message,
        });
    }
    let mut seen = Seen::default();
    for (line, cells) in &records.rows {
        let cell = |column: &str| index.get(column).and_then(|i| cells.get(*i)).map(String::as_str);
        match read_row(profile, *line, &cell).and_then(|row| seen.check(row, profile)) {
            Ok(row) => {
                staged.bauarten.entry(row.bauart.clone()).or_insert_with(|| row.row.clone());
                staged.rows.push(row);
            }
            Err(r) => staged.refusals.push(r),
        }
    }
    staged.refusals.sort_by_key(|r| r.line);
    Ok(staged)
}

/// What the rows before have claimed, to refuse a second claim in the same file.
#[derive(Default)]
struct Seen {
    device: HashMap<(String, String), u32>,
    number: HashMap<String, u32>,
    din: HashMap<String, u32>,
    slot: HashMap<(PlaceKey, Role), u32>,
    bauart: HashMap<BauartKey, (Option<String>, u32)>,
}

impl Seen {
    fn check(&mut self, row: Row, profile: &Profile) -> Result<Row, RowRefusal> {
        let refuse = |code: &'static str, field: Field, value: &str, first: u32, what: &str| RowRefusal {
            line: row.line,
            code,
            field: field.as_str().to_owned(),
            column: profile.column(field).unwrap_or_default().to_owned(),
            value: visible(value),
            message: format!("{what} steht schon in Zeile {first}."),
        };
        let key = (row.bauart.flag.clone(), row.serial.clone());
        if let Some(first) = self.device.get(&key) {
            return Err(refuse(
                "row-duplicate",
                Field::Serial,
                &row.serial,
                *first,
                "Dieses Gerät (Hersteller und Seriennummer)",
            ));
        }
        if let Some(first) = self.number.get(&row.number) {
            return Err(refuse("number-twice", Field::Number, &row.number, *first, "Diese Gerätenummer"));
        }
        if let Some(d) = &row.din
            && let Some(first) = self.din.get(d)
        {
            return Err(refuse("identification-twice", Field::Din, d, *first, "Diese Identifikationsnummer"));
        }
        let slot = row.place.as_ref().filter(|_| row.removed.is_none()).map(|p| (p.place.clone(), p.role));
        if let Some(s) = &slot
            && let Some(first) = self.slot.get(s)
        {
            return Err(refuse(
                "slot-twice",
                Field::Place,
                &s.0.to_string(),
                *first,
                "Dieser Platz in dieser Rolle",
            ));
        }
        if let Some((row_of, first)) = self.bauart.get(&row.bauart)
            && row.row.is_some()
            && row_of.is_some()
            && row_of != &row.row
        {
            return Err(RowRefusal {
                line: row.line,
                code: "bauart-inconsistent",
                field: Field::Row.as_str().to_owned(),
                column: profile.column(Field::Row).unwrap_or_default().to_owned(),
                value: visible(row.row.as_deref().unwrap_or_default()),
                message: format!(
                    "Die Bauart {} hat in Zeile {first} die Zeile {} der Anlage 7.",
                    row.bauart,
                    row_of.as_deref().unwrap_or_default()
                ),
            });
        }
        self.device.insert(key, row.line);
        self.number.insert(row.number.clone(), row.line);
        if let Some(d) = &row.din {
            self.din.insert(d.clone(), row.line);
        }
        if let Some(s) = slot {
            self.slot.insert(s, row.line);
        }
        let entry = self.bauart.entry(row.bauart.clone()).or_insert((None, row.line));
        if entry.0.is_none() {
            entry.0.clone_from(&row.row);
        }
        Ok(row)
    }
}

/// Read one row's cells into a [`Row`], or refuse it.
#[allow(clippy::too_many_lines)]
fn read_row<'a>(
    profile: &Profile,
    line: u32,
    cell: &impl Fn(&str) -> Option<&'a str>,
) -> Result<Row, RowRefusal> {
    let refusal = |r: Refusal, value: &str| {
        let field = Field::from_name(r.field.split('.').next().unwrap_or_default());
        RowRefusal {
            line,
            code: r.code,
            field: field.map(Field::as_str).unwrap_or_default().to_owned(),
            column: field.and_then(|f| profile.column(f)).unwrap_or_default().to_owned(),
            value: visible(value),
            message: r.message,
        }
    };
    let mut values: BTreeMap<Field, Cell> = BTreeMap::new();
    for field in Field::ALL {
        let column = profile.column(field);
        let text = column.and_then(cell);
        let raw = read::raw(profile, field, text).map_err(|r| refusal(r, text.unwrap_or_default()))?;
        if let Some(raw) = raw {
            let v = read::field_value(profile, field, &raw).map_err(|r| refusal(r, text.unwrap_or(&raw)))?;
            values.insert(field, v);
        } else if Field::REQUIRED.contains(&field) {
            return Err(RowRefusal {
                line,
                code: "value-missing",
                field: field.as_str().to_owned(),
                column: column.unwrap_or_default().to_owned(),
                value: String::new(),
                message: format!("{} fehlt.", field.label()),
            });
        }
    }
    let text = |f: Field| match values.get(&f) {
        Some(Cell::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let day = |f: Field| match values.get(&f) {
        Some(Cell::Date(d)) => Some(*d),
        _ => None,
    };
    let missing = |f: Field| RowRefusal {
        line,
        code: "value-missing",
        field: f.as_str().to_owned(),
        column: profile.column(f).unwrap_or_default().to_owned(),
        value: String::new(),
        message: format!("{} fehlt.", f.label()),
    };
    let place = match text(Field::Place) {
        Some(p) => {
            let place = PlaceKey::parse(&p, "place").map_err(|r| refusal(r, &p))?;
            let role = text(Field::Role).and_then(|r| Role::from_code(&r)).unwrap_or(Role::Meter);
            let installed = day(Field::Installed).ok_or_else(|| RowRefusal {
                code: "installed-missing",
                message: "Ein Platz ohne Einbaudatum: wann wurde das Gerät eingebaut?".into(),
                ..missing(Field::Installed)
            })?;
            Some(Placement { place, role, building: text(Field::Building), installed })
        }
        None => None,
    };
    let removed = day(Field::Removed);
    if let (Some(p), Some(r)) = (&place, removed)
        && r <= p.installed
    {
        return Err(RowRefusal {
            code: "removed-before-installed",
            value: r.to_string(),
            message: format!(
                "Ausgebaut am {} liegt nicht nach dem Einbau am {}.",
                crate::derivation::de(Some(r)),
                crate::derivation::de(Some(p.installed))
            ),
            ..missing(Field::Removed)
        });
    }
    let mut external_ids = Vec::new();
    for e in &profile.external {
        let Some(v) = cell(&e.column).filter(|v| !v.is_empty() && !profile.empty.iter().any(|x| x == v))
        else {
            continue;
        };
        let v = if e.trim_zeros { read::trim_leading_zeros(v) } else { v };
        let mut id = ExternalId { owner: e.owner.clone(), kind: e.kind.clone(), id: v.to_owned() };
        id.check("external").map_err(|r| RowRefusal {
            line,
            code: r.code,
            field: "external".into(),
            column: e.column.clone(),
            value: visible(v),
            message: r.message,
        })?;
        external_ids.push(id);
    }
    external_ids.sort();
    external_ids.dedup();
    let row = Row {
        line,
        bauart: BauartKey {
            flag: text(Field::Flag).unwrap_or_default(),
            designation: text(Field::Designation).unwrap_or_default(),
            approval: text(Field::Approval),
        },
        row: text(Field::Row),
        serial: text(Field::Serial).unwrap_or_default(),
        number: text(Field::Number).unwrap_or_default(),
        din: text(Field::Din),
        marking: text(Field::Marking),
        verified: day(Field::Verified),
        placed_on_market: day(Field::PlacedOnMarket),
        received: day(Field::Received),
        place,
        removed,
        external_ids,
        eichfrist: match values.get(&Field::Eichfrist) {
            Some(Cell::Frist(f)) => Some(*f),
            _ => None,
        },
    };
    // The register's own rules, on the device as if it were new: identity, dates in order.
    let replay = row
        .as_new(jiff::civil::date(2000, 1, 1))
        .and_then(|(facts, bauart)| Device::replay(Uuid::nil(), &facts, |_| Some(&bauart)).map(|_| ()));
    replay.map_err(|r| {
        let value = if r.field == "din" { row.din.clone().unwrap_or_default() } else { String::new() };
        let mut out = refusal(r, &value);
        if out.field.is_empty() {
            out.field = "received".into();
            profile
                .column(Field::Received)
                .or(profile.column(Field::Installed))
                .unwrap_or_default()
                .clone_into(&mut out.column);
        }
        out
    })?;
    Ok(row)
}

impl Row {
    /// The day of receipt the row implies: `received`, else the installation day, else `today`.
    pub fn receipt_day(&self, today: Date) -> Date {
        self.received.or(self.place.as_ref().map(|p| p.installed)).unwrap_or(today)
    }

    /// The `device-received` content for this row.
    pub fn receipt(&self, device: Uuid, bauart: Uuid) -> Content {
        Content::DeviceReceived {
            device,
            bauart,
            serial: self.serial.clone(),
            number: self.number.clone(),
            din: self.din.clone(),
            marking: self.marking.clone(),
            verified: self.verified,
            placed_on_market: self.placed_on_market,
            external_ids: self.external_ids.clone(),
        }
    }

    /// The facts a new device would get, with placeholder ids, and a Bauart for the replay.
    fn as_new(&self, today: Date) -> Result<(Vec<Fact>, Bauart), Refusal> {
        let bauart = Bauart {
            id: Uuid::nil(),
            flag: crate::register::ids::Flag::parse(&self.bauart.flag, "flag")?,
            designation: self.bauart.designation.clone(),
            approval: self.bauart.approval.clone(),
            frist: None,
            exempt: None,
        };
        let mut contents = vec![(self.receipt_day(today), self.receipt(Uuid::nil(), Uuid::nil()))];
        if let Some(p) = &self.place {
            contents.push((
                p.installed,
                Content::Installed {
                    device: Uuid::nil(),
                    place: p.place.clone(),
                    role: p.role,
                    building: p.building.clone(),
                },
            ));
            if let Some(r) = self.removed {
                contents.push((r, Content::Removed { device: Uuid::nil() }));
            }
        }
        let mut facts = Vec::new();
        for (n, (effective, mut content)) in (1u128..).zip(contents) {
            content.check("")?;
            facts.push(Fact {
                id: Uuid::from_u128(n),
                recorded_at: jiff::Timestamp::UNIX_EPOCH,
                effective,
                source: "import".into(),
                content,
            });
        }
        Ok((facts, bauart))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "flag;designation;row;serial;number;place;installed;removed;eichfrist\n";

    fn staged(body: &str) -> Staged {
        stage(&Profile::built_in("standard").unwrap(), format!("{HEAD}{body}").as_bytes()).unwrap()
    }

    #[test]
    fn reads_rows_and_names_refusals() {
        let s = staged(
            "EMH;eHZ;6.3;1;Z-1;GP-1;01.03.2024;;2027\n\
             EMH;eHZ;6.3;2;Z-2;GP-2;31.02.2024;;\n\
             EMH;eHZ;6.3;3;Z-3;GP-3;;;\n\
             EMH;eHZ;6.3;1;Z-4;;;;\n\
             EMH;eHZ;6.3;5;Z-1;;;;\n\
             EMH;eHZ;6.1;6;Z-6;;;;\n\
             EMH;eHZ;6.3;7;Z-7;GP-1;02.03.2024;;\n\
             EMH;eHZ;6.3;8;Z-8;GP-8;02.03.2024;01.03.2024;\n\
             EMH;eHZ;6.3;9;Z-9;GP-9;02.03.2024;03.03.2024;\n\
             ;eHZ;6.3;10;Z-10;;;;\n",
        );
        assert_eq!(s.total, 10);
        let rows: Vec<u32> = s.rows.iter().map(|r| r.line).collect();
        assert_eq!(rows, [2, 10]);
        assert_eq!(s.rows[0].eichfrist, Some(ErpFrist::Year(2027)));
        let refused: Vec<(u32, &str, &str)> =
            s.refusals.iter().map(|r| (r.line, r.code, r.column.as_str())).collect();
        assert_eq!(
            refused,
            [
                (3, "date-invalid", "installed"),
                (4, "installed-missing", "installed"),
                (5, "row-duplicate", "serial"),
                (6, "number-twice", "number"),
                (7, "bauart-inconsistent", "row"),
                (8, "slot-twice", "place"),
                (9, "removed-before-installed", "removed"),
                (11, "value-missing", "flag"),
            ]
        );
        assert_eq!(s.refusals[0].value, "31.02.2024");
    }

    #[test]
    fn groups_by_cause() {
        let body = (0..300).fold(String::new(), |mut s, i| {
            use std::fmt::Write as _;
            let _ = writeln!(s, "EMH;eHZ;6.3;{i};Z-{i};GP-{i};01.13.2024;;");
            s
        });
        let s = staged(&body);
        let g = s.groups();
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].count, g[0].lines.len(), g[0].value.as_str()), (300, GROUP_LINES, "01.13.2024"));
    }

    #[test]
    fn refuses_files_it_cannot_read() {
        let p = Profile::built_in("standard").unwrap();
        assert_eq!(stage(&p, b"flag;designation;serial\nEMH;x;1\n").unwrap_err().code, "column-missing");
        assert_eq!(stage(&p, b"").unwrap_err().code, "header-missing");
        assert_eq!(stage(&p, b"flag;flag;designation;serial;number\n").unwrap_err().code, "column-ambiguous");
    }

    #[test]
    fn hostile_cells_come_back_visible() {
        let s = staged(&format!("EMH;eHZ;6.3;1;Z-1;GP-1;\u{1b}[2J{};;\n", "9".repeat(200)));
        let r = &s.refusals[0];
        assert!(r.value.starts_with("\\u{1b}[2J"), "{}", r.value);
        assert!(r.value.chars().count() <= 70, "{}", r.value);
    }
}
