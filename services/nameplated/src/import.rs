//! The import against the store: preview an export, commit it.
//!
//! A preview reads the register's state for every device, number, identification number
//! and slot the file names, in a handful of batched queries, and runs the pure
//! [`reconcile()`] row by row; it writes nothing. It also predicts what the register would
//! refuse (a number or slot another device holds), so the person sees those rows refused
//! before committing. A commit does the same inside one transaction under the clock lock,
//! refuses with `register-changed` when a fact was recorded after the preview's basis, and
//! then records: new Bauarten and changes to known devices through the ordinary path, new
//! devices in bulk (`crate::bulk`), and one `import` row. Every fact carries the import as
//! its source. An ERP Eichfrist is compared with the derived one; on commit it is kept as
//! the ERP's claim (`erp_claim`), never as a Frist.

use std::collections::HashMap;
use std::path::Path;

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::eichfrist::Frist;
use nameplate_core::import::profile::valid_name;
use nameplate_core::import::{
    BauartKey, Class, ErpFrist, Profile, Row, RowRefusal, Staged, group, reconcile, stage,
};
use nameplate_core::register::device::{Bauart, Device, effective_facts};
use nameplate_core::register::frist::frist_of;
use nameplate_core::register::ids::{PlaceKey, Role};
use nameplate_core::register::{Content, Fact};
use nameplate_core::rule::visible;
use schemars::JsonSchema;
use serde::Serialize;
use sqlx::{PgConnection, Row as _};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::outbox::Outbox;
use crate::store::{Error, Result, Store, place_columns, record_one};

/// The most changes and differing Fristen a report lists (its counts have the totals).
pub const LISTED: usize = 500;
/// New devices per bulk batch.
const CHUNK: usize = 20_000;
/// A commit of more facts than this refreshes the planner's statistics.
const ANALYZE_AFTER: u64 = 10_000;

/// The profiles a daemon offers: the built-ins and those of `NAMEPLATE_PROFILE_DIR`.
#[derive(Debug, Clone)]
pub struct Profiles {
    list: Vec<Profile>,
}

impl Default for Profiles {
    /// The built-ins only.
    fn default() -> Self {
        Self { list: Profile::built_ins() }
    }
}

impl Profiles {
    /// The built-ins, and every `*.toml` in `dir`. A file that is not a valid profile, or
    /// whose name is taken, stops the daemon with the reason: better than a missing profile
    /// at the first import.
    pub fn load(dir: Option<&Path>) -> std::result::Result<Self, String> {
        let mut list = Profile::built_ins();
        let Some(dir) = dir else { return Ok(Self { list }) };
        let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut paths: Vec<_> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        paths.sort();
        for path in paths {
            let p = read_profile(&path).map_err(|r| format!("{}: {}", path.display(), r.message))?;
            if list.iter().any(|q| q.name == p.name) {
                return Err(format!("{}: den Profilnamen „{}“ gibt es schon.", path.display(), p.name));
            }
            list.push(p);
        }
        Ok(Self { list })
    }

    /// A profile by name; only a valid name is looked up, never a path.
    pub fn get(&self, name: &str) -> Option<&Profile> {
        valid_name(name).then(|| self.list.iter().find(|p| p.name == name)).flatten()
    }

    /// Every profile, built-ins first.
    pub fn all(&self) -> &[Profile] {
        &self.list
    }

    /// For the command line: a name, or the path of a `.toml` file.
    pub fn resolve(&self, arg: &str) -> std::result::Result<Profile, Refusal> {
        if let Some(p) = self.get(arg) {
            return Ok(p.clone());
        }
        if Path::new(arg).extension().is_some_and(|x| x == "toml") {
            return read_profile(Path::new(arg));
        }
        Err(unknown_profile(arg, self))
    }
}

/// The refusal for a profile nobody offers.
pub fn unknown_profile(name: &str, profiles: &Profiles) -> Refusal {
    let names: Vec<&str> = profiles.all().iter().map(|p| p.name.as_str()).collect();
    Refusal::new(
        "profile-unknown",
        "profile",
        format!("Das Profil „{}“ gibt es nicht; es gibt {}.", visible(name), names.join(", ")),
    )
}

/// Read a profile file, bounded.
pub fn read_profile(path: &Path) -> std::result::Result<Profile, Refusal> {
    use std::io::Read as _;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| {
            f.take(nameplate_core::import::profile::MAX_PROFILE as u64 + 1).read_to_string(&mut text)
        })
        .map_err(|e| Refusal::new("profile-unknown", "profile", format!("{}: {e}", path.display())))?;
    Profile::parse(&text)
}

// ── The report ───────────────────────────────────────────────────────────────

/// The import report of one file (`nameplate.import/1`): what a commit records, or recorded.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct Report {
    /// Always `nameplate.import/1`.
    #[schema(example = "nameplate.import/1")]
    pub contract: &'static str,
    /// The profile that read the file.
    pub profile: ProfileRef,
    /// The file.
    pub file: FileRef,
    /// The register's last record time the report was computed against; a commit sends it back.
    #[schema(example = "2026-12-07T08:00:00.000000Z")]
    pub basis: String,
    /// The last commit of the same file, if any.
    pub previously: Option<Previously>,
    /// Rows by class, and the facts a commit records.
    pub counts: Counts,
    /// Bauarten the file names that are new or differ from the register.
    pub bauarten: Vec<BauartLine>,
    /// Refused rows, grouped by code, column and value, largest group first.
    pub refusals: Vec<RefusalGroup>,
    /// Changed, moved and removed devices, in file order (at most 500).
    pub changes: Vec<ChangeLine>,
    /// The ERP's Eichfrist against nameplate's.
    pub fristen: Fristen,
    /// The commit, once committed.
    pub import: Option<Committed>,
}

/// A profile by name and digest.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct ProfileRef {
    /// Its name.
    #[schema(example = "sap-isu")]
    pub name: String,
    /// Its title.
    pub title: String,
    /// SHA-256 of its text.
    pub digest: String,
}

/// The file by digest.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct FileRef {
    /// SHA-256 of its bytes.
    pub digest: String,
    /// Data rows.
    pub rows: usize,
}

/// A commit of the same file before.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct Previously {
    /// The import.
    pub import: Uuid,
    /// When.
    pub at: String,
    /// By whom (a handle).
    pub by: String,
}

/// Rows by class.
#[derive(Debug, Clone, Default, Serialize, ToSchema, JsonSchema)]
pub struct Counts {
    /// Data rows.
    pub rows: usize,
    /// Devices the register does not know.
    pub new: usize,
    /// Devices whose receipt fields or installation day differ.
    pub changed: usize,
    /// Devices at another place, or installed from stock.
    pub moved: usize,
    /// Devices removed.
    pub removed: usize,
    /// Devices as the register knows them.
    pub unchanged: usize,
    /// Rows refused.
    pub refused: usize,
    /// Devices on the books the file does not name: left as they are.
    pub absent: u64,
    /// Facts a commit records.
    pub facts: usize,
}

/// A Bauart the file names that is new or differs.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct BauartLine {
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
    /// The approval.
    pub approval: Option<String>,
    /// `new`: recorded with the import; `differs`: the register's row stays, the file's is shown.
    #[schema(example = "new")]
    pub class: &'static str,
    /// The Anlage 7 row the file gives.
    pub row: Option<String>,
    /// The row the register has.
    pub register_row: Option<String>,
}

/// One group of refused rows.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct RefusalGroup {
    /// The reason code.
    #[schema(example = "code-unknown")]
    pub code: &'static str,
    /// The file's column.
    pub column: String,
    /// The cell, as text.
    pub value: String,
    /// The first row's message, in German.
    pub message: String,
    /// How many rows.
    pub count: usize,
    /// The first lines (the header is line 1).
    pub lines: Vec<u32>,
}

/// One device that changes.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct ChangeLine {
    /// The file's line.
    pub line: u32,
    /// `changed`, `moved` or `removed`.
    #[schema(example = "moved")]
    pub class: &'static str,
    /// The device.
    pub device: Uuid,
    /// Its device number per the file.
    pub number: String,
    /// The fields, before and after.
    pub fields: Vec<FieldChange>,
}

/// A field before and after.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct FieldChange {
    /// The field.
    #[schema(example = "number")]
    pub field: &'static str,
    /// Its German label.
    #[schema(example = "Gerätenummer")]
    pub label: &'static str,
    /// What the register knows.
    pub before: Option<String>,
    /// What the file says.
    pub after: Option<String>,
}

/// The ERP's Eichfrist against nameplate's (shadow mode): compared, never stored.
#[derive(Debug, Clone, Default, Serialize, ToSchema, JsonSchema)]
pub struct Fristen {
    /// Rows with an ERP Frist.
    pub compared: usize,
    /// Rows where they differ.
    pub differing: usize,
    /// The differing rows (at most 500).
    pub rows: Vec<FristLine>,
}

/// One differing Frist.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct FristLine {
    /// The file's line.
    pub line: u32,
    /// The device number.
    pub number: String,
    /// The ERP's Frist: a day or a year.
    #[schema(example = "2028")]
    pub erp: String,
    /// nameplate's due day after the import.
    pub nameplate: Option<String>,
    /// nameplate's Herleitung in one sentence.
    pub rule: Option<String>,
}

/// A committed import.
#[derive(Debug, Clone, Serialize, ToSchema, JsonSchema)]
pub struct Committed {
    /// Its id; every fact it recorded has the source `import:<id>`.
    pub id: Uuid,
    /// When.
    pub at: String,
    /// By whom.
    pub by: String,
    /// Facts recorded.
    pub facts: usize,
}

// ── The snapshot ─────────────────────────────────────────────────────────────

/// What the register knows about everything the file names.
struct Snapshot {
    basis: String,
    bauarten: HashMap<BauartKey, Bauart>,
    keys: HashMap<Uuid, BauartKey>,
    devices: HashMap<(String, String), Uuid>,
    facts: HashMap<Uuid, Vec<Fact>>,
    numbers: HashMap<String, Uuid>,
    dins: HashMap<String, Uuid>,
    slots: HashMap<(PlaceKey, Role), Uuid>,
    on_books: u64,
    previously: Option<Previously>,
}

fn key_of(b: &Bauart) -> BauartKey {
    BauartKey { flag: b.flag.to_string(), designation: b.designation.clone(), approval: b.approval.clone() }
}

async fn snapshot(c: &mut PgConnection, staged: &Staged) -> Result<Snapshot> {
    let basis: String = sqlx::query_scalar(
        "SELECT to_char(last_recorded AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM clock",
    )
    .fetch_one(&mut *c)
    .await?;
    let mut bauarten = HashMap::new();
    let mut keys = HashMap::new();
    for body in sqlx::query_scalar::<_, String>("SELECT content::text FROM bauart").fetch_all(&mut *c).await?
    {
        if let Some(b) = serde_json::from_str::<Content>(&body).ok().and_then(|ct| Bauart::from_content(&ct))
        {
            keys.insert(b.id, key_of(&b));
            bauarten.insert(key_of(&b), b);
        }
    }
    let flags: Vec<&str> = staged.rows.iter().map(|r| r.bauart.flag.as_str()).collect();
    let serials: Vec<&str> = staged.rows.iter().map(|r| r.serial.as_str()).collect();
    let rows = sqlx::query(
        "SELECT d.id, d.flag::text, d.serial FROM device d \
         JOIN unnest($1::text[], $2::text[]) AS u(flag, serial) ON d.flag = u.flag::char(3) AND d.serial = u.serial",
    )
    .bind(&flags)
    .bind(&serials)
    .fetch_all(&mut *c)
    .await?;
    let devices: HashMap<(String, String), Uuid> =
        rows.iter().map(|r| ((r.get::<String, _>(1), r.get::<String, _>(2)), r.get::<Uuid, _>(0))).collect();
    let ids: Vec<Uuid> = devices.values().copied().collect();
    let mut facts: HashMap<Uuid, Vec<Fact>> = HashMap::new();
    for r in sqlx::query(
        "SELECT device_id, body::text FROM fact WHERE device_id = ANY($1) ORDER BY recorded_at, id",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?
    {
        if let Ok(f) = serde_json::from_str::<Fact>(r.get::<&str, _>(1)) {
            facts.entry(r.get(0)).or_default().push(f);
        }
    }
    let numbers_in: Vec<&str> = staged.rows.iter().map(|r| r.number.as_str()).collect();
    let numbers = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT number, id FROM device WHERE number = ANY($1) AND disposed IS NULL",
    )
    .bind(&numbers_in)
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .collect();
    let dins_in: Vec<&str> = staged.rows.iter().filter_map(|r| r.din.as_deref()).collect();
    let dins = sqlx::query_as::<_, (String, Uuid)>("SELECT din, id FROM device WHERE din = ANY($1)")
        .bind(&dins_in)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .collect();
    let (melos, sites): (Vec<Option<String>>, Vec<Option<String>>) =
        staged.rows.iter().filter_map(|r| r.place.as_ref()).map(|p| place_columns(&p.place)).unzip();
    let mut slots = HashMap::new();
    for r in sqlx::query(
        "SELECT coalesce(p.melo, p.site), i.role, i.device_id FROM installation i JOIN place p ON p.id = i.place_id \
         WHERE upper_inf(i.recorded) AND upper_inf(i.valid) AND (p.melo = ANY($1) OR p.site = ANY($2))",
    )
    .bind(&melos)
    .bind(&sites)
    .fetch_all(&mut *c)
    .await?
    {
        if let (Ok(p), Some(role)) =
            (PlaceKey::parse(r.get::<&str, _>(0), ""), Role::from_code(r.get::<&str, _>(1)))
        {
            slots.insert((p, role), r.get::<Uuid, _>(2));
        }
    }
    let on_books: i64 =
        sqlx::query_scalar("SELECT count(*) FROM device WHERE retired IS NULL AND disposed IS NULL")
            .fetch_one(&mut *c)
            .await?;
    let previously = sqlx::query(
        "SELECT id, to_char(committed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), committed_by \
         FROM import WHERE file_digest = $1 ORDER BY committed_at DESC LIMIT 1",
    )
    .bind(&staged.digest)
    .fetch_optional(&mut *c)
    .await?
    .map(|r| Previously { import: r.get(0), at: r.get(1), by: r.get(2) });
    Ok(Snapshot {
        basis,
        bauarten,
        keys,
        devices,
        facts,
        numbers,
        dins,
        slots,
        on_books: u64::try_from(on_books).unwrap_or_default(),
        previously,
    })
}

// ── The plan ─────────────────────────────────────────────────────────────────

/// One row's outcome.
struct Outcome<'a> {
    row: &'a Row,
    device: Uuid,
    known: Option<Device>,
    class: Class,
    changes: Vec<nameplate_core::import::Change>,
    contents: Vec<(Date, Content)>,
}

/// Everything a commit would record, and the report's parts.
struct Planned<'a> {
    new_bauarten: Vec<(Uuid, Content)>,
    bauart_lines: Vec<BauartLine>,
    bauarten_by_id: HashMap<Uuid, Bauart>,
    outcomes: Vec<Outcome<'a>>,
    refused: Vec<RowRefusal>,
}

fn row_refusal(profile: &Profile, row: &Row, r: Refusal) -> RowRefusal {
    let field = nameplate_core::import::Field::from_name(&r.field);
    RowRefusal {
        line: row.line,
        code: r.code,
        column: field.and_then(|f| profile.column(f)).unwrap_or_default().to_owned(),
        field: r.field,
        value: String::new(),
        message: r.message,
    }
}

#[allow(clippy::too_many_lines)]
fn plan<'a>(profile: &Profile, staged: &'a Staged, snap: &Snapshot, today: Date) -> Planned<'a> {
    let mut new_bauarten = Vec::new();
    let mut bauart_lines = Vec::new();
    let mut ids: HashMap<&BauartKey, Uuid> = HashMap::new();
    let mut bauarten_by_id: HashMap<Uuid, Bauart> =
        snap.bauarten.values().map(|b| (b.id, b.clone())).collect();
    for (key, row) in &staged.bauarten {
        if let Some(b) = snap.bauarten.get(key) {
            ids.insert(key, b.id);
            let register_row = match &b.frist {
                Some(Frist::Row(m)) => Some(m.as_str().to_owned()),
                _ => None,
            };
            if row.is_some() && row != &register_row {
                bauart_lines.push(BauartLine {
                    flag: key.flag.clone(),
                    designation: key.designation.clone(),
                    approval: key.approval.clone(),
                    class: "differs",
                    row: row.clone(),
                    register_row,
                });
            }
        } else if let Some(r) = row {
            let id = Uuid::now_v7();
            let content = Content::BauartRecorded {
                bauart: id,
                flag: key.flag.clone(),
                designation: key.designation.clone(),
                approval: key.approval.clone(),
                row: Some(r.clone()),
                period: None,
                exempt: None,
            };
            if let Some(b) = Bauart::from_content(&content) {
                bauarten_by_id.insert(id, b);
            }
            ids.insert(key, id);
            new_bauarten.push((id, content));
            bauart_lines.push(BauartLine {
                flag: key.flag.clone(),
                designation: key.designation.clone(),
                approval: key.approval.clone(),
                class: "new",
                row: Some(r.clone()),
                register_row: None,
            });
        }
    }

    let mut outcomes = Vec::new();
    let mut refused = Vec::new();
    for row in &staged.rows {
        let Some(bauart) = ids.get(&row.bauart).copied() else {
            refused.push(RowRefusal {
                line: row.line,
                code: "row-missing",
                field: "row".into(),
                column: profile.column(nameplate_core::import::Field::Row).unwrap_or_default().to_owned(),
                value: String::new(),
                message: format!(
                    "Die Bauart {} kennt das Register nicht, und die Datei nennt keine Zeile der Anlage 7.",
                    row.bauart
                ),
            });
            continue;
        };
        let matched = snap.devices.get(&(row.bauart.flag.clone(), row.serial.clone())).copied();
        let result = if let Some(id) = matched {
            let effective = effective_facts(snap.facts.get(&id).map_or(&[][..], Vec::as_slice));
            Device::replay(id, &effective, |b| bauarten_by_id.get(&b)).and_then(|d| {
                let key = snap.keys.get(&d.identity.bauart).cloned().unwrap_or_else(|| row.bauart.clone());
                let p = reconcile(row, staged.places, Some((&d, &key)), id, bauart, today)?;
                Ok((id, Some(d), p))
            })
        } else {
            let id = Uuid::now_v7();
            reconcile(row, staged.places, None, id, bauart, today).map(|p| (id, None, p))
        };
        match result {
            Ok((device, known, p)) => outcomes.push(Outcome {
                row,
                device,
                known,
                class: p.class,
                changes: p.changes,
                contents: p.contents,
            }),
            Err(r) => refused.push(row_refusal(profile, row, r)),
        }
    }

    // What the register would refuse: a number, identification number or slot another
    // device keeps after the file is applied.
    let final_number: HashMap<Uuid, &str> =
        outcomes.iter().filter(|o| o.known.is_some()).map(|o| (o.device, o.row.number.as_str())).collect();
    let vacated: HashMap<Uuid, Date> = outcomes
        .iter()
        .filter_map(|o| {
            o.contents
                .iter()
                .find_map(|(d, c)| matches!(c, Content::Removed { .. }).then_some((o.device, *d)))
        })
        .collect();
    let mut kept = Vec::with_capacity(outcomes.len());
    for o in outcomes {
        if o.contents.is_empty() {
            kept.push(o);
            continue;
        }
        let number_changes = o.known.as_ref().is_none_or(|d| d.identity.number != o.row.number);
        let taken = |holder: Option<&Uuid>| holder.filter(|h| **h != o.device).copied();
        let conflict = if let Some(h) = taken(snap.numbers.get(&o.row.number))
            .filter(|h| number_changes && final_number.get(h).is_none_or(|n| *n == o.row.number))
        {
            Some(Refusal::new(
                "number-taken",
                "number",
                format!("Die Gerätenummer „{}“ trägt im Register das Gerät {h}.", o.row.number),
            ))
        } else if let Some(h) = o.row.din.as_ref().and_then(|d| taken(snap.dins.get(d))) {
            Some(Refusal::new(
                "identification-taken",
                "din",
                format!("Diese Identifikationsnummer trägt im Register das Gerät {h}."),
            ))
        } else {
            o.contents.iter().find_map(|(from, c)| {
                let Content::Installed { place, role, .. } = c else { return None };
                let h = taken(snap.slots.get(&(place.clone(), *role)))?;
                (vacated.get(&h).is_none_or(|v| v > from)).then(|| {
                    Refusal::new(
                        "slot-taken",
                        "place",
                        format!(
                            "An {place} ist die Rolle {} im Register mit dem Gerät {h} besetzt.",
                            role.as_str()
                        ),
                    )
                })
            })
        };
        match conflict {
            Some(r) => refused.push(row_refusal(profile, o.row, r)),
            None => kept.push(o),
        }
    }
    refused.sort_by_key(|r| r.line);
    Planned { new_bauarten, bauart_lines, bauarten_by_id, outcomes: kept, refused }
}

/// The derived Frist of a row's device after its contents, for the shadow comparison.
fn derived(
    o: &Outcome<'_>,
    snap: &Snapshot,
    bauarten: &HashMap<Uuid, Bauart>,
) -> Option<nameplate_core::register::frist::FristState> {
    let mut facts = snap.facts.get(&o.device).cloned().unwrap_or_default();
    for (n, (effective, content)) in (1u128..).zip(&o.contents) {
        facts.push(Fact {
            id: Uuid::from_u128(u128::MAX - 1000 + n),
            recorded_at: Timestamp::MAX,
            effective: *effective,
            source: "import".into(),
            content: content.clone(),
        });
    }
    let effective = effective_facts(&facts);
    let d = Device::replay(o.device, &effective, |b| bauarten.get(&b)).ok()?;
    frist_of(&d, bauarten.get(&d.identity.bauart)?).ok()
}

fn report(profile: &Profile, staged: &Staged, snap: &Snapshot, planned: &Planned<'_>) -> Report {
    let mut refusals: Vec<RowRefusal> = staged.refusals.clone();
    refusals.extend(planned.refused.iter().cloned());
    let mut counts = Counts {
        rows: staged.total,
        refused: refusals.len(),
        facts: planned.new_bauarten.len(),
        ..Counts::default()
    };
    let mut changes = Vec::new();
    let mut fristen = Fristen::default();
    let mut on_books_named = 0u64;
    for o in &planned.outcomes {
        counts.facts += o.contents.len();
        if o.known.as_ref().is_some_and(|d| d.retired.is_none() && d.disposed.is_none()) {
            on_books_named += 1;
        }
        match o.class {
            Class::New => counts.new += 1,
            Class::Changed => counts.changed += 1,
            Class::Moved => counts.moved += 1,
            Class::Removed => counts.removed += 1,
            Class::Unchanged => counts.unchanged += 1,
        }
        if !matches!(o.class, Class::New | Class::Unchanged) && changes.len() < LISTED {
            changes.push(ChangeLine {
                line: o.row.line,
                class: match o.class {
                    Class::Changed => "changed",
                    Class::Moved => "moved",
                    _ => "removed",
                },
                device: o.device,
                number: o.row.number.clone(),
                fields: o
                    .changes
                    .iter()
                    .map(|c| FieldChange {
                        field: c.field,
                        label: nameplate_core::import::Field::from_name(c.field)
                            .map_or(c.field, |f| f.label()),
                        before: c.before.clone(),
                        after: c.after.clone(),
                    })
                    .collect(),
            });
        }
        if let Some(erp) = o.row.eichfrist {
            fristen.compared += 1;
            let f = derived(o, snap, &planned.bauarten_by_id);
            let ours = f.as_ref().and_then(nameplate_core::register::frist::FristState::due);
            let agrees = match (erp, ours) {
                (ErpFrist::Day(d), Some(o)) => d == o,
                (ErpFrist::Year(y), Some(o)) => y == o.year(),
                _ => false,
            };
            if !agrees {
                fristen.differing += 1;
                if fristen.rows.len() < LISTED {
                    fristen.rows.push(FristLine {
                        line: o.row.line,
                        number: o.row.number.clone(),
                        erp: erp.to_string(),
                        nameplate: ours.map(|d| d.to_string()),
                        rule: f.and_then(|f| {
                            f.derivation.map(|d| d.summary).or(f.gap.map(|g| g.reason().to_owned()))
                        }),
                    });
                }
            }
        }
    }
    counts.absent = snap.on_books.saturating_sub(on_books_named);
    Report {
        contract: nameplate_core::import::REPORT,
        profile: ProfileRef {
            name: profile.name.clone(),
            title: profile.title.clone(),
            digest: profile.digest.clone(),
        },
        file: FileRef { digest: staged.digest.clone(), rows: staged.total },
        basis: snap.basis.clone(),
        previously: snap.previously.clone(),
        counts,
        bauarten: planned.bauart_lines.clone(),
        refusals: group(&refusals)
            .into_iter()
            .map(|g| RefusalGroup {
                code: g.code,
                column: g.column,
                value: g.value,
                message: g.message,
                count: g.count,
                lines: g.lines,
            })
            .collect(),
        changes,
        fristen,
        import: None,
    }
}

// ── Preview and commit ───────────────────────────────────────────────────────

/// What a commit of `bytes` through `profile` would change. Writes nothing.
pub async fn preview(store: &Store, profile: &Profile, bytes: &[u8], today: Date) -> Result<Report> {
    let staged = stage(profile, bytes)?;
    let mut tx = store.pool().begin().await?;
    // One consistent view of the register for every query of the snapshot.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY").execute(&mut *tx).await?;
    let snap = snapshot(&mut tx, &staged).await?;
    let planned = plan(profile, &staged, &snap, today);
    let report = report(profile, &staged, &snap, &planned);
    tx.rollback().await?;
    Ok(report)
}

/// Check a handle: 1–64 characters, no control characters; a handle, not a name.
pub fn handle(by: &str) -> std::result::Result<String, Refusal> {
    let t = by.trim();
    if t.is_empty() || t.chars().count() > 64 || t.chars().any(char::is_control) {
        return Err(Refusal::new(
            "handle-invalid",
            "by",
            "Wer übernimmt? Ein Kürzel mit 1–64 Zeichen ohne Steuerzeichen.",
        ));
    }
    Ok(t.to_owned())
}

/// Commit `bytes` through `profile`: everything the preview showed, or nothing.
///
/// `basis` is the preview's; when a fact was recorded since, the commit is refused as
/// `register-changed`. Without a basis (the command line's preview-and-commit in one step)
/// the basis is the state the commit itself reads under the lock.
#[allow(clippy::too_many_lines)]
pub async fn commit(
    store: &Store,
    profile: &Profile,
    bytes: &[u8],
    today: Date,
    basis: Option<&str>,
    by: &str,
) -> Result<Report> {
    let by = handle(by)?;
    let staged = stage(profile, bytes)?;
    let mut tx = store.pool().begin().await?;
    sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
    let snap = snapshot(&mut tx, &staged).await?;
    if let Some(b) = basis {
        let same: bool = sqlx::query_scalar("SELECT last_recorded = $1::timestamptz FROM clock")
            .bind(b)
            .fetch_one(&mut *tx)
            .await
            .unwrap_or(false);
        if !same {
            return Err(Error::Refused(Refusal::new(
                "register-changed",
                "basis",
                "Seit der Vorschau wurde etwas erfasst. Lade die Vorschau neu und prüfe sie noch einmal.",
            )));
        }
    }
    let planned = plan(profile, &staged, &snap, today);
    let mut report = report(profile, &staged, &snap, &planned);

    let last: Timestamp = snap.basis.parse().unwrap_or(Timestamp::UNIX_EPOCH);
    let now = Timestamp::now().max(last);
    let id = Uuid::now_v7();
    let source = format!("import:{id}");
    let fact = |effective: Date, content: Content| -> Result<Fact> {
        let f = Fact { id: Uuid::now_v7(), recorded_at: now, effective, source: source.clone(), content };
        Ok(Fact::parse(&f.to_json())?)
    };

    let mut recorded = 0usize;
    let mut out = Outbox::record();
    for (_, content) in &planned.new_bauarten {
        recorded += usize::from(record_one(&mut tx, &fact(today, content.clone())?, &mut out).await?);
    }
    // Known devices through the ordinary path: removals and corrections first, so a slot
    // one device leaves is free when another moves in.
    let known: Vec<&Outcome<'_>> = planned.outcomes.iter().filter(|o| o.known.is_some()).collect();
    for first in [true, false] {
        for o in &known {
            for (effective, content) in &o.contents {
                if first != matches!(content, Content::Installed { .. }) {
                    let f = fact(*effective, content.clone())?;
                    recorded += usize::from(
                        record_one(&mut tx, &f, &mut out).await.map_err(|e| at_line(e, o.row.line))?,
                    );
                }
            }
        }
    }
    out.write(&mut tx).await?;

    // New devices in bulk, replayed through the same core.
    let units: Vec<Vec<Fact>> = planned
        .outcomes
        .iter()
        .filter(|o| o.known.is_none())
        .map(|o| o.contents.iter().map(|(d, c)| fact(*d, c.clone())).collect::<Result<Vec<_>>>())
        .collect::<Result<_>>()?;
    let mut places = HashMap::new();
    for chunk in units.chunks(CHUNK) {
        let mut out = Outbox::record();
        let w = crate::bulk::write_devices(
            &mut tx,
            chunk,
            &planned.bauarten_by_id,
            &mut places,
            "import-invalid",
            Some(&mut out),
        )
        .await?;
        out.write(&mut tx).await?;
        recorded += usize::try_from(w.facts).unwrap_or(usize::MAX);
    }
    if !units.is_empty() {
        sqlx::query("UPDATE clock SET last_recorded = $1::timestamptz")
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;
    }

    let counts = serde_json::to_string(&report.counts).unwrap_or_default();
    sqlx::query(
        "INSERT INTO import (id, committed_at, committed_by, profile, profile_digest, file_digest, rows, facts, counts) \
         VALUES ($1, $2::timestamptz, $3, $4, $5, $6, $7, $8, $9::jsonb)",
    )
    .bind(id)
    .bind(now.to_string())
    .bind(&by)
    .bind(&profile.name)
    .bind(&profile.digest)
    .bind(&staged.digest)
    .bind(i32::try_from(staged.total).unwrap_or(i32::MAX))
    .bind(i32::try_from(recorded).unwrap_or(i32::MAX))
    .bind(counts)
    .execute(&mut *tx)
    .await?;

    // The ERP's claims, kept beside the Frist and never fed into it (SR-005 of 004): the
    // Befund `erp-differs` compares them. A row without one leaves the last claim.
    let (mut devices, mut days, mut years) = (Vec::new(), Vec::new(), Vec::new());
    for o in &planned.outcomes {
        let Some(c) = o.row.eichfrist else { continue };
        devices.push(o.device);
        days.push(match c {
            ErpFrist::Day(d) => Some(d.to_string()),
            ErpFrist::Year(_) => None,
        });
        years.push(match c {
            ErpFrist::Year(y) => Some(y),
            ErpFrist::Day(_) => None,
        });
    }
    if !devices.is_empty() {
        sqlx::query(
            "INSERT INTO erp_claim (device_id, day, year, import_id) \
             SELECT d, a::date, y, $4 FROM unnest($1::uuid[], $2::text[], $3::int2[]) AS t (d, a, y) \
             ON CONFLICT (device_id) DO UPDATE SET day = EXCLUDED.day, year = EXCLUDED.year, import_id = EXCLUDED.import_id",
        )
        .bind(devices)
        .bind(days)
        .bind(years)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    // The houses the file states: an unchanged file records no fact, yet a newly mapped
    // building column still reaches the places (latest wins). An empty cell says nothing.
    let mut houses: HashMap<&PlaceKey, &str> = HashMap::new();
    for o in &planned.outcomes {
        if let Some(p) = &o.row.place
            && let Some(b) = &p.building
        {
            houses.insert(&p.place, b);
        }
    }
    for column in ["melo", "site"] {
        let (keys, values): (Vec<String>, Vec<&str>) = houses
            .iter()
            .filter(|(p, _)| matches!(p, PlaceKey::Melo(_)) == (column == "melo"))
            .map(|(p, b)| (p.to_string(), *b))
            .unzip();
        if keys.is_empty() {
            continue;
        }
        let sql = if column == "melo" {
            "UPDATE place SET building = v.b FROM unnest($1::text[], $2::text[]) AS v (k, b) WHERE place.melo = v.k"
        } else {
            "UPDATE place SET building = v.b FROM unnest($1::text[], $2::text[]) AS v (k, b) WHERE place.site = v.k"
        };
        sqlx::query(sql).bind(keys).bind(values).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    if recorded as u64 > ANALYZE_AFTER {
        sqlx::query("ANALYZE bauart, device, external_id, place, fact, installation, frist")
            .execute(store.pool())
            .await?;
    }
    report.counts.facts = recorded;
    report.import = Some(Committed { id, at: now.to_string(), by, facts: recorded });
    Ok(report)
}

/// A refusal of the ordinary path, with the file's line in its message.
fn at_line(e: Error, line: u32) -> Error {
    match e {
        Error::Refused(mut r) => {
            r.message = format!("Zeile {line}: {}", r.message);
            Error::Refused(r)
        }
        e @ Error::Db(_) => e,
    }
}
