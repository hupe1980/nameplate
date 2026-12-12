//! The register in PostgreSQL.
//!
//! Recording a fact appends it to `fact` and brings the projections of the one device or
//! Bauart it touches up to date, in the transaction that records it. The projection is
//! the pure core's: the device's effective facts are replayed by
//! [`Device::replay`] and its Frist derived by [`frist_of`], the functions the in-memory
//! register uses, so the two cannot disagree. What spans devices — one serial per
//! manufacturer, one device per slot — is held by the schema's constraints, and a
//! violation comes back as the refusal the in-memory register gives.
//!
//! Dates and times cross as text and are cast in SQL.

use std::collections::{BTreeMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::derivation::RULE_VERSION;
use nameplate_core::register::device::{Bauart, Device, check_correction, effective_facts};
use nameplate_core::register::frist::{FristState, Status, frist_of};
use nameplate_core::register::ids::{DinNumber, PlaceKey, Role};
use nameplate_core::register::{Content, Fact, Subject};
use sqlx::postgres::PgPool;
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;

use crate::outbox::Outbox;

/// Why a call did not go through.
#[derive(Debug)]
pub enum Error {
    /// The register refused: it would not stay consistent.
    Refused(Refusal),
    /// The database failed.
    Db(sqlx::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(r) => write!(f, "{}: {}", r.code, r.message),
            Self::Db(e) => write!(f, "Datenbank: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Refusal> for Error {
    fn from(r: Refusal) -> Self {
        Self::Refused(r)
    }
}

impl From<sqlx::Error> for Error {
    /// A constraint the schema holds becomes the refusal the in-memory register gives.
    fn from(e: sqlx::Error) -> Self {
        let refusal = e.as_database_error().and_then(|d| d.constraint()).and_then(|c| {
            Some(match c {
                "bauart_known" => ("bauart-known", "bauart", "Diese Bauart ist schon erfasst."),
                "device_known" => (
                    "device-known",
                    "serial",
                    "Ein Gerät dieses Herstellers mit dieser Seriennummer ist schon erfasst.",
                ),
                "identification_taken" => (
                    "identification-taken",
                    "din",
                    "Diese Identifikationsnummer trägt schon ein anderes Gerät.",
                ),
                "number_taken" => (
                    "number-taken",
                    "number",
                    "Diese Gerätenummer trägt schon ein anderes Gerät, das nicht entsorgt ist.",
                ),
                "external_id_taken" => {
                    ("external-id-taken", "external_ids", "Diese Id trägt schon ein anderes Gerät.")
                }
                "slot_taken" => {
                    ("slot-taken", "place", "An diesem Platz ist die Rolle an diesem Tag schon besetzt.")
                }
                "device_in_two_places" => {
                    ("device-in-two-places", "place", "Das Gerät ist an diesem Tag schon anderswo eingebaut.")
                }
                "device_bauart_id_fkey" => ("bauart-unknown", "bauart", "Die Bauart ist nicht erfasst."),
                "fact_pkey" => ("fact-known", "id", "Der Fakt ist schon erfasst."),
                _ => return None,
            })
        });
        match refusal {
            Some((code, field, message)) => Self::Refused(Refusal::new(code, field, message)),
            None => Self::Db(e),
        }
    }
}

/// A result of the store.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The schema, applied by the owner role.
pub const SCHEMA: &str = include_str!("../schema.sql");

/// What the Frist cache holds for a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cached {
    /// The last day of the Eichfrist.
    pub last_day: Option<Date>,
    /// The early end.
    pub ended_early_on: Option<Date>,
    /// The last usable day.
    pub usable_through: Option<Date>,
    /// The day the device is due.
    pub due: Option<Date>,
    /// The digest of the inputs.
    pub digest: String,
    /// The rule version it was derived under.
    pub rule_version: String,
}

impl Cached {
    /// The state on `d`.
    pub fn status(&self, d: Date) -> Status {
        Status::on(d, self.ended_early_on, self.usable_through.or(self.last_day))
    }
}

/// One device as known at a time, with its history.
#[derive(Debug, Clone)]
pub struct DeviceView {
    /// The device.
    pub device: Device,
    /// Its Bauart.
    pub bauart: Bauart,
    /// Its Frist, derived from the facts known.
    pub frist: FristState,
    /// What the cache holds, when the view is of now.
    pub cached: Option<Cached>,
    /// Every fact about it known, in record order, corrections included.
    pub facts: Vec<Fact>,
}

/// The rule version as stored next to each cached Frist.
pub fn rule_version() -> String {
    serde_json::to_string(&RULE_VERSION).unwrap_or_default()
}

fn day(s: Option<String>) -> Option<Date> {
    s.and_then(|s| s.parse().ok())
}

fn text(d: Option<Date>) -> Option<String> {
    d.map(|d| d.to_string())
}

/// The register store.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
    /// How long one list or summary statement may run, in milliseconds.
    pub(crate) read_timeout_ms: u32,
}

impl Store {
    /// A store over an existing pool; a list or summary statement may run ten seconds.
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool, read_timeout_ms: 10_000 }
    }

    /// The same store with another limit for list and summary statements.
    #[must_use]
    pub fn with_read_timeout(mut self, ms: u32) -> Self {
        self.read_timeout_ms = ms;
        self
    }

    /// The pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Apply [`SCHEMA`] through a connection of the owner role, once: the schema's digest is
    /// kept as the comment on `clock`, so a second run finds the same schema and leaves it
    /// (`false`), and a database with another schema is refused rather than half changed.
    pub async fn apply_schema(owner_url: &nameplate_service::config::Secret) -> Result<bool> {
        use sha2::Digest as _;
        use sqlx::Connection as _;
        let digest =
            format!("nameplate schema sha256:{}", crate::work_hook::hex(&sha2::Sha256::digest(SCHEMA)));
        let mut c = PgConnection::connect(owner_url.expose()).await?;
        let found: Option<Option<String>> = sqlx::query_scalar(
            "SELECT obj_description(to_regclass('clock'), 'pg_class') WHERE to_regclass('clock') IS NOT NULL",
        )
        .fetch_optional(&mut c)
        .await?;
        let applied = match found {
            None => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(SCHEMA)).execute(&mut c).await?;
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!("COMMENT ON TABLE clock IS '{digest}'")))
                    .execute(&mut c)
                    .await?;
                true
            }
            Some(Some(d)) if d == digest => false,
            Some(_) => {
                return Err(crate::bulk::refused(
                    "schema-other",
                    "Die Datenbank trägt das Schema einer anderen Version. Ohne Migrationen: \
                     leere sie und lege das Schema neu an."
                        .into(),
                ));
            }
        };
        c.close().await?;
        Ok(applied)
    }

    /// Record facts, all or none: the index of the first refused one on refusal.
    ///
    /// A fact already recorded with the same content is skipped, so a batch sent again
    /// after a lost answer is a no-op; the same id with other content is refused
    /// (`fact-known`). Returns how many facts were new.
    pub async fn record(&self, facts: &[Fact]) -> Result<usize, (usize, Error)> {
        let mut tx = self.pool.begin().await.map_err(|e| (0, e.into()))?;
        sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await.map_err(|e| (0, e.into()))?;
        let (mut new, mut out) = (0, Outbox::record());
        for (i, f) in facts.iter().enumerate() {
            new += usize::from(record_one(&mut tx, f, &mut out).await.map_err(|e| (i, e))?);
        }
        // The events commit with the facts, or neither does.
        out.write(&mut tx).await.map_err(|e| (facts.len().saturating_sub(1), e))?;
        tx.commit().await.map_err(|e| (facts.len().saturating_sub(1), e.into()))?;
        Ok(new)
    }

    /// A device on the books as known at `known_at` (now when `None`).
    pub async fn device(&self, id: Uuid, known_at: Option<Timestamp>) -> Result<Option<DeviceView>> {
        let mut c = self.pool.acquire().await?;
        let facts = facts_of(&mut c, Of::Device(id), known_at).await?;
        let effective = effective_facts(&facts);
        if effective.is_empty() {
            return Ok(None);
        }
        let Some(bauart) = bauart_of(&mut c, &effective, known_at).await? else { return Ok(None) };
        let device = Device::replay(id, &effective, |b| (b == bauart.id).then_some(&bauart))?;
        let frist = frist_of(&device, &bauart)?;
        let cached = match known_at {
            Some(_) => None,
            None => cached(&mut c, id).await?,
        };
        Ok(Some(DeviceView { device, bauart, frist, cached, facts }))
    }

    /// What is installed at a place on `on` as known at `known_at`: role → device.
    pub async fn place(
        &self,
        place: &PlaceKey,
        on: Date,
        known_at: Option<Timestamp>,
    ) -> Result<Vec<(Role, Uuid)>> {
        let (melo, site) = place_columns(place);
        let rows = sqlx::query(
            "SELECT i.role, i.device_id FROM installation i JOIN place p ON p.id = i.place_id \
             WHERE (p.melo = $1 OR p.site = $4) AND i.valid @> $2::date \
             AND (CASE WHEN $3::timestamptz IS NULL THEN upper_inf(i.recorded) ELSE i.recorded @> $3::timestamptz END) \
             ORDER BY i.role",
        )
        .bind(melo)
        .bind(on.to_string())
        .bind(known_at.map(|t| t.to_string()))
        .bind(site)
        .fetch_all(&self.pool)
        .await?;
        let mut out: Vec<(Role, Uuid)> = rows
            .iter()
            .filter_map(|r| Some((Role::from_code(r.get::<&str, _>(0))?, r.get::<Uuid, _>(1))))
            .collect();
        out.sort();
        Ok(out)
    }

    /// Find a device by any identity: its id, its device number (not disposed of),
    /// `FLAG:serial`, its DIN 43863-5 number, or an external id `owner/kind/id`.
    pub async fn find(&self, key: &str) -> Result<Option<Uuid>> {
        let key = key.trim();
        let id = key.parse::<Uuid>().ok();
        let din = DinNumber::parse(key, "").ok().map(|d| d.to_string());
        let (flag, serial) =
            key.split_once(':').map_or((None, None), |(f, s)| (Some(f.to_ascii_uppercase()), Some(s)));
        let mut ext = key.splitn(3, '/');
        let (owner, kind, ext_id) = (ext.next(), ext.next(), ext.next());
        // One indexed lookup per identity: an OR across them would walk every device.
        let found = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM ( \
               SELECT id FROM device WHERE id = $1 \
               UNION ALL SELECT id FROM device WHERE number = $2 AND disposed IS NULL \
               UNION ALL SELECT id FROM device WHERE flag = $3 AND serial = $4 \
               UNION ALL SELECT id FROM device WHERE din = $5 \
               UNION ALL SELECT device_id FROM external_id WHERE owner = $6 AND kind = $7 AND id = $8 \
             ) k ORDER BY id LIMIT 1",
        )
        .bind(id)
        .bind(key)
        .bind(flag)
        .bind(serial)
        .bind(din)
        .bind(owner)
        .bind(kind.filter(|_| ext_id.is_some()))
        .bind(ext_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(found)
    }
}

/// A place as its two columns: the MeLo-ID or the site key.
pub(crate) fn place_columns(place: &PlaceKey) -> (Option<String>, Option<String>) {
    match place {
        PlaceKey::Melo(m) => (Some(m.to_string()), None),
        PlaceKey::Site(s) => (None, Some(s.clone())),
    }
}

/// Whose facts: a device's or a Bauart's.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Of {
    Device(Uuid),
    Bauart(Uuid),
}

/// Record one fact; `false` when it was already recorded with the same content.
pub(crate) async fn record_one(c: &mut PgConnection, f: &Fact, out: &mut Outbox) -> Result<bool> {
    // The stored body is `to_json` of the parsed, canonical fact: equal JSON is the same fact.
    if let Some(same) = sqlx::query_scalar::<_, bool>("SELECT body = $2::jsonb FROM fact WHERE id = $1")
        .bind(f.id)
        .bind(f.to_json())
        .fetch_optional(&mut *c)
        .await?
    {
        if same {
            return Ok(false);
        }
        return Err(Refusal::new(
            "fact-known",
            "id",
            format!("Unter der Id {} ist schon ein anderer Fakt erfasst.", f.id),
        )
        .into());
    }
    let at = f.recorded_at.to_string();
    if let Some(last) = sqlx::query_scalar::<_, String>(
        "SELECT to_char(last_recorded AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM clock \
         WHERE $1::timestamptz < last_recorded",
    )
    .bind(&at)
    .fetch_optional(&mut *c)
    .await?
    {
        return Err(Refusal::new(
            "recorded-backwards",
            "recorded_at",
            format!("Erfasst wird nur vorwärts: der letzte Fakt ist von {last}."),
        )
        .into());
    }
    let (subject, corrects) = match &f.content {
        Content::Corrected { corrects, .. } => {
            let original = fact(c, *corrects).await?;
            check_correction(original.as_ref(), f)?;
            (original.map(|o| o.content.subject()), Some(*corrects))
        }
        content => (Some(content.subject()), None),
    };
    let (device, bauart) = match subject {
        Some(Subject::Device(d)) => (Some(d), None),
        Some(Subject::Bauart(b)) => (None, Some(b)),
        _ => {
            return Err(Refusal::new(
                "correction-unknown",
                "corrects",
                "Der korrigierte Fakt ist nicht erfasst.",
            )
            .into());
        }
    };
    sqlx::query(
        "INSERT INTO fact (id, recorded_at, effective, source, kind, device_id, bauart_id, corrects, body) \
         VALUES ($1, $2::timestamptz, $3::date, $4, $5, $6, $7, $8, $9::jsonb)",
    )
    .bind(f.id)
    .bind(&at)
    .bind(f.effective.to_string())
    .bind(&f.source)
    .bind(f.content.kind())
    .bind(device)
    .bind(bauart)
    .bind(corrects)
    .bind(f.to_json())
    .execute(&mut *c)
    .await?;
    out.fact_recorded(f, device, bauart);
    match (device, bauart) {
        (Some(d), _) => project_device(c, d, &at, out).await?,
        (_, Some(b)) => project_bauart(c, b, &at, out).await?,
        _ => {}
    }
    sqlx::query("UPDATE clock SET last_recorded = $1::timestamptz").bind(&at).execute(&mut *c).await?;
    Ok(true)
}

async fn fact(c: &mut PgConnection, id: Uuid) -> Result<Option<Fact>> {
    let body = sqlx::query_scalar::<_, String>("SELECT body::text FROM fact WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(body.and_then(|b| serde_json::from_str(&b).ok()))
}

/// A subject's facts known at `known_at` (all when `None`), in record order.
pub(crate) async fn facts_of(c: &mut PgConnection, of: Of, known_at: Option<Timestamp>) -> Result<Vec<Fact>> {
    let (sql, id) = match of {
        Of::Device(id) => (
            "SELECT body::text FROM fact WHERE device_id = $1 \
             AND ($2::timestamptz IS NULL OR recorded_at <= $2::timestamptz) ORDER BY recorded_at, id",
            id,
        ),
        Of::Bauart(id) => (
            "SELECT body::text FROM fact WHERE bauart_id = $1 \
             AND ($2::timestamptz IS NULL OR recorded_at <= $2::timestamptz) ORDER BY recorded_at, id",
            id,
        ),
    };
    let bodies = sqlx::query_scalar::<_, String>(sql)
        .bind(id)
        .bind(known_at.map(|t| t.to_string()))
        .fetch_all(&mut *c)
        .await?;
    Ok(bodies.iter().filter_map(|b| serde_json::from_str(b).ok()).collect())
}

/// The Bauart a device's effective facts name, as known at `known_at`.
async fn bauart_of(
    c: &mut PgConnection,
    effective: &[Fact],
    known_at: Option<Timestamp>,
) -> Result<Option<Bauart>> {
    let Some(id) = effective.iter().find_map(|f| match f.content {
        Content::DeviceReceived { bauart, .. } => Some(bauart),
        _ => None,
    }) else {
        return Ok(None);
    };
    let facts = facts_of(c, Of::Bauart(id), known_at).await?;
    Ok(effective_facts(&facts).first().and_then(|f| Bauart::from_content(&f.content)))
}

async fn cached(c: &mut PgConnection, id: Uuid) -> Result<Option<Cached>> {
    let row = sqlx::query(
        "SELECT last_day::text, ended_early_on::text, usable_through::text, due::text, digest, rule_version \
         FROM frist WHERE device_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|r| Cached {
        last_day: day(r.get(0)),
        ended_early_on: day(r.get(1)),
        usable_through: day(r.get(2)),
        due: day(r.get(3)),
        digest: r.get(4),
        rule_version: r.get(5),
    }))
}

async fn project_bauart(c: &mut PgConnection, id: Uuid, at: &str, out: &mut Outbox) -> Result<()> {
    let facts = facts_of(c, Of::Bauart(id), None).await?;
    let effective = effective_facts(&facts);
    let devices: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM device WHERE bauart_id = $1 ORDER BY id")
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    match effective.as_slice() {
        [] => {
            if !devices.is_empty() {
                return Err(Refusal::new(
                    "bauart-unknown",
                    "bauart",
                    format!(
                        "Die Bauart {id} trägt noch {} Geräte; sie kann nicht zurückgezogen werden.",
                        devices.len()
                    ),
                )
                .into());
            }
            sqlx::query("DELETE FROM bauart WHERE id = $1").bind(id).execute(&mut *c).await?;
        }
        [one] => {
            let b = Bauart::from_content(&one.content)
                .ok_or_else(|| Refusal::new("fact-malformed", "", "Die Bauart ist unvollständig."))?;
            sqlx::query(
                "INSERT INTO bauart (id, flag, designation, approval, content) VALUES ($1, $2, $3, $4, $5::jsonb) \
                 ON CONFLICT (id) DO UPDATE SET flag = EXCLUDED.flag, designation = EXCLUDED.designation, \
                 approval = EXCLUDED.approval, content = EXCLUDED.content",
            )
            .bind(id)
            .bind(b.flag.as_str())
            .bind(&b.designation)
            .bind(&b.approval)
            .bind(serde_json::to_string(&one.content).unwrap_or_default())
            .execute(&mut *c)
            .await?;
            // A Bauart's period is every one of its devices' input: their Fristen follow.
            for d in devices {
                project_device(c, d, at, out).await?;
            }
        }
        _ => {
            return Err(Refusal::new(
                "bauart-known",
                "bauart",
                format!("Die Bauart {id} ist schon erfasst."),
            )
            .into());
        }
    }
    Ok(())
}

/// Bring one device's projection up to date with its facts, as recorded at `at`; a
/// changed Frist goes into `out`.
pub(crate) async fn project_device(c: &mut PgConnection, id: Uuid, at: &str, out: &mut Outbox) -> Result<()> {
    let before = cached(c, id).await?;
    let facts = facts_of(c, Of::Device(id), None).await?;
    let effective = effective_facts(&facts);
    if effective.is_empty() {
        // The receipt itself was retracted: the device was never on the books.
        let number: Option<String> = sqlx::query_scalar("SELECT number FROM device WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?;
        out.frist_changed(id, number.as_deref().unwrap_or_default(), before.as_ref(), None);
        close_installations(c, id, &HashSet::new(), at).await?;
        for sql in ["DELETE FROM frist WHERE device_id = $1", "DELETE FROM external_id WHERE device_id = $1"]
        {
            sqlx::query(sql).bind(id).execute(&mut *c).await?;
        }
        sqlx::query("DELETE FROM device WHERE id = $1").bind(id).execute(&mut *c).await?;
        return Ok(());
    }
    let bauart = bauart_of(c, &effective, None).await?;
    let device = Device::replay(id, &effective, |b| bauart.as_ref().filter(|x| x.id == b))?;
    let Some(bauart) = bauart else {
        return Err(Refusal::new("bauart-unknown", "bauart", "Die Bauart ist nicht erfasst.").into());
    };
    let frist = frist_of(&device, &bauart)?;
    write_device(c, &device, &bauart).await?;
    write_installations(c, &device, at).await?;
    write_frist(c, id, &frist).await?;
    out.frist_changed(id, &device.identity.number, before.as_ref(), Some(&frist));
    Ok(())
}

async fn write_device(c: &mut PgConnection, d: &Device, b: &Bauart) -> Result<()> {
    let i = &d.identity;
    sqlx::query(
        "INSERT INTO device (id, bauart_id, flag, serial, number, din, received, retired, disposed) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8::date, $9::date) \
         ON CONFLICT (id) DO UPDATE SET bauart_id = EXCLUDED.bauart_id, flag = EXCLUDED.flag, \
         serial = EXCLUDED.serial, number = EXCLUDED.number, din = EXCLUDED.din, \
         received = EXCLUDED.received, retired = EXCLUDED.retired, disposed = EXCLUDED.disposed",
    )
    .bind(d.id)
    .bind(b.id)
    .bind(&i.flag)
    .bind(&i.serial)
    .bind(&i.number)
    .bind(i.din.as_ref().and_then(|x| DinNumber::parse(x, "").ok()).map(|x| x.to_string()))
    .bind(i.received.to_string())
    .bind(text(d.retired))
    .bind(text(d.disposed))
    .execute(&mut *c)
    .await?;
    sqlx::query("DELETE FROM external_id WHERE device_id = $1").bind(d.id).execute(&mut *c).await?;
    for e in &i.external_ids {
        sqlx::query("INSERT INTO external_id (device_id, owner, kind, id) VALUES ($1, $2, $3, $4)")
            .bind(d.id)
            .bind(&e.owner)
            .bind(&e.kind)
            .bind(&e.id)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

type InstallationKey = (String, String, String, Option<String>, Uuid);

async fn write_installations(c: &mut PgConnection, d: &Device, at: &str) -> Result<()> {
    let wanted: BTreeMap<InstallationKey, &PlaceKey> = d
        .installations
        .iter()
        .map(|i| {
            (
                (i.place.to_string(), i.role.as_str().to_owned(), i.from.to_string(), text(i.until), i.fact),
                &i.place,
            )
        })
        .collect();
    let keep: HashSet<InstallationKey> = wanted.keys().cloned().collect();
    let have = close_installations(c, d.id, &keep, at).await?;
    for (key, place) in wanted {
        if have.contains(&key) {
            continue;
        }
        let place_id = place_id(c, place).await?;
        if let Some(b) = d.installations.iter().find(|i| i.fact == key.4).and_then(|i| i.building.as_ref()) {
            sqlx::query("UPDATE place SET building = $2 WHERE id = $1")
                .bind(place_id)
                .bind(b)
                .execute(&mut *c)
                .await?;
        }
        sqlx::query(
            "INSERT INTO installation (device_id, place_id, role, valid, recorded, fact_id) \
             VALUES ($1, $2, $3, daterange($4::date, $5::date), tstzrange($6::timestamptz, NULL), $7)",
        )
        .bind(d.id)
        .bind(place_id)
        .bind(&key.1)
        .bind(&key.2)
        .bind(&key.3)
        .bind(at)
        .bind(key.4)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// Close the device's open installations not in `keep`; the ones left open.
async fn close_installations(
    c: &mut PgConnection,
    device: Uuid,
    keep: &HashSet<InstallationKey>,
    at: &str,
) -> Result<HashSet<InstallationKey>> {
    let rows = sqlx::query(
        "SELECT i.id, coalesce(p.melo, p.site), i.role, lower(i.valid)::text, upper(i.valid)::text, i.fact_id \
         FROM installation i JOIN place p ON p.id = i.place_id \
         WHERE i.device_id = $1 AND upper_inf(i.recorded)",
    )
    .bind(device)
    .fetch_all(&mut *c)
    .await?;
    let mut open = HashSet::new();
    for r in rows {
        let key: InstallationKey = (r.get(1), r.get(2), r.get(3), r.get(4), r.get(5));
        if keep.contains(&key) {
            open.insert(key);
        } else {
            sqlx::query("UPDATE installation SET recorded = tstzrange(lower(recorded), $2::timestamptz) WHERE id = $1")
                .bind(r.get::<i64, _>(0))
                .bind(at)
                .execute(&mut *c)
                .await?;
        }
    }
    Ok(open)
}

async fn place_id(c: &mut PgConnection, place: &PlaceKey) -> Result<i64> {
    let (melo, site) = place_columns(place);
    if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM place WHERE melo = $1 OR site = $2")
        .bind(&melo)
        .bind(&site)
        .fetch_optional(&mut *c)
        .await?
    {
        return Ok(id);
    }
    Ok(sqlx::query_scalar("INSERT INTO place (melo, site) VALUES ($1, $2) RETURNING id")
        .bind(melo)
        .bind(site)
        .fetch_one(&mut *c)
        .await?)
}

pub(crate) async fn write_frist(c: &mut PgConnection, id: Uuid, f: &FristState) -> Result<()> {
    let e = f.eichfrist.as_ref();
    sqlx::query(
        "INSERT INTO frist (device_id, last_day, ended_early_on, usable_through, due, rule_version, digest, gap, derivation, \
                            bauart_id, on_books, \
                            start_year, extended, lots) \
         SELECT $1, $2::date, $3::date, $4::date, $5::date, $6, $7, $8, $9::jsonb, \
                d.bauart_id, d.retired IS NULL AND d.disposed IS NULL, $10, $11, $12::jsonb FROM device d WHERE d.id = $1 \
         ON CONFLICT (device_id) DO UPDATE SET last_day = EXCLUDED.last_day, \
         ended_early_on = EXCLUDED.ended_early_on, usable_through = EXCLUDED.usable_through, \
         due = EXCLUDED.due, \
         due_moved = CASE WHEN frist.due IS DISTINCT FROM EXCLUDED.due THEN clock_timestamp() ELSE frist.due_moved END, \
         rule_version = EXCLUDED.rule_version, digest = EXCLUDED.digest, \
         gap = EXCLUDED.gap, derivation = EXCLUDED.derivation, \
         bauart_id = EXCLUDED.bauart_id, on_books = EXCLUDED.on_books, \
         start_year = EXCLUDED.start_year, extended = EXCLUDED.extended, lots = EXCLUDED.lots",
    )
    .bind(id)
    .bind(text(e.and_then(|e| e.last_day)))
    .bind(text(e.and_then(|e| e.ended_early_on)))
    .bind(text(e.and_then(|e| e.usable_through)))
    .bind(text(f.due()))
    .bind(rule_version())
    .bind(&f.digest)
    .bind(f.gap.map(nameplate_core::register::frist::Gap::as_str))
    .bind(f.derivation.as_ref().map(|d| serde_json::to_string(d).unwrap_or_default()))
    .bind(f.start_year)
    .bind(i16::from(f.extended))
    .bind(lots_json(&f.lots))
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Record new `lot-extended` facts for devices of one Bauart in one pass: the caller holds
/// the clock lock, made the ids and checked that `recorded_at` moves forward. Such a fact
/// moves only the Frist, so only the Frist is derived again; a Bescheid for thousands of
/// devices stays one statement per device instead of ten.
pub(crate) async fn record_extensions(
    c: &mut PgConnection,
    facts: &[Fact],
    out: &mut Outbox,
) -> Result<usize> {
    let device = |f: &Fact| match &f.content {
        Content::LotExtended { device, .. } => Some(*device),
        _ => None,
    };
    let Some(at) = facts.last().map(|f| f.recorded_at.to_string()) else {
        return Ok(0);
    };
    let ids: Vec<Uuid> = facts.iter().filter_map(device).collect();
    if ids.len() != facts.len() {
        return Err(Refusal::new("fact-malformed", "kind", "Nur Verlängerungen eines Loses.").into());
    }
    let mut data = String::new();
    for f in facts {
        crate::bulk::push_fact(&mut data, f, device(f), None, None);
    }
    crate::bulk::copy(
        c,
        "COPY fact (id, recorded_at, effective, source, kind, device_id, bauart_id, corrects, body) FROM STDIN",
        data,
    )
    .await?;

    let mut of: BTreeMap<Uuid, Vec<Fact>> = BTreeMap::new();
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT device_id, body::text FROM fact WHERE device_id = ANY($1) ORDER BY recorded_at, id",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    for (d, body) in rows {
        if let Ok(f) = serde_json::from_str(&body) {
            of.entry(d).or_default().push(f);
        }
    }
    let mut before = BTreeMap::new();
    for r in sqlx::query(
        "SELECT device_id, last_day::text, ended_early_on::text, usable_through::text, due::text, digest, rule_version \
         FROM frist WHERE device_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?
    {
        let cached = Cached {
            last_day: day(r.get(1)),
            ended_early_on: day(r.get(2)),
            usable_through: day(r.get(3)),
            due: day(r.get(4)),
            digest: r.get(5),
            rule_version: r.get(6),
        };
        before.insert(r.get::<Uuid, _>(0), cached);
    }
    let effective = effective_facts(of.get(&ids[0]).map_or(&[][..], Vec::as_slice));
    let Some(bauart) = bauart_of(c, &effective, None).await? else {
        return Err(Refusal::new("bauart-unknown", "bauart", "Die Bauart ist nicht erfasst.").into());
    };
    for f in facts {
        let id = device(f).unwrap_or_default();
        out.fact_recorded(f, Some(id), None);
        let effective = effective_facts(of.get(&id).map_or(&[][..], Vec::as_slice));
        let d = Device::replay(id, &effective, |b| (b == bauart.id).then_some(&bauart))?;
        let frist = frist_of(&d, &bauart)?;
        write_frist(c, id, &frist).await?;
        out.frist_changed(id, &d.identity.number, before.get(&id), Some(&frist));
    }
    sqlx::query("UPDATE clock SET last_recorded = $1::timestamptz").bind(&at).execute(&mut *c).await?;
    Ok(facts.len())
}

/// A Frist's Losnummern as the `lots` column holds them: a JSON array, NULL when none.
pub(crate) fn lots_json(lots: &[String]) -> Option<String> {
    (!lots.is_empty()).then(|| serde_json::to_string(lots).unwrap_or_default())
}

/// How a re-derivation changed one device's Frist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The device.
    pub device: Uuid,
    /// The cached due day before.
    pub before: Option<Date>,
    /// The due day derived now.
    pub after: Option<Date>,
    /// Whether the rule version differs (the code changed, not the facts).
    pub rule_changed: bool,
}

/// What a re-derivation found: the blast radius of a rule or data change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rederivation {
    /// Devices checked.
    pub checked: u64,
    /// Devices whose cache differs (value, digest or rule version).
    pub changed: u64,
    /// Of those, due earlier than cached.
    pub earlier: u64,
    /// Of those, due later than cached.
    pub later: u64,
    /// The first [`EXAMPLES`] changes, in device order.
    pub examples: Vec<Change>,
    /// Whether the changes were written.
    pub applied: bool,
}

/// How many changes a re-derivation lists.
pub const EXAMPLES: usize = 100;

/// Devices per re-derivation batch.
const BATCH: i64 = 2_000;

impl Store {
    /// Derive every device's Frist from its facts again and compare with the cache; with
    /// `apply`, write the differing rows. Each batch is one transaction under the clock
    /// lock, so no fact is recorded between reading and writing it. An applied batch
    /// appends a `frist.changed` event for each device whose due day, last day or
    /// status moved, in the same transaction; a dry run emits nothing.
    #[allow(clippy::too_many_lines)]
    pub async fn rederive(&self, apply: bool) -> Result<Rederivation> {
        let mut out = Rederivation { applied: apply, ..Rederivation::default() };
        let started = Timestamp::now();
        let version = rule_version();
        let mut bauarten: BTreeMap<Uuid, Option<Bauart>> = BTreeMap::new();
        let mut after = Uuid::nil();
        loop {
            let mut tx = self.pool.begin().await?;
            sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
            let ids: Vec<Uuid> =
                sqlx::query_scalar("SELECT id FROM device WHERE id > $1 ORDER BY id LIMIT $2")
                    .bind(after)
                    .bind(BATCH)
                    .fetch_all(&mut *tx)
                    .await?;
            let Some(last) = ids.last().copied() else { break };
            let mut events = Outbox::rederive(started);
            let numbers = if apply { crate::outbox::numbers(&mut tx, &ids).await? } else { BTreeMap::new() };
            let mut facts: BTreeMap<Uuid, Vec<Fact>> = BTreeMap::new();
            let rows = sqlx::query(
                "SELECT device_id, body::text FROM fact WHERE device_id = ANY($1) ORDER BY device_id, recorded_at, id",
            )
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await?;
            for r in rows {
                if let Ok(f) = serde_json::from_str::<Fact>(r.get(1)) {
                    facts.entry(r.get(0)).or_default().push(f);
                }
            }
            let mut cache: BTreeMap<Uuid, Cached> = BTreeMap::new();
            let rows = sqlx::query(
                "SELECT device_id, last_day::text, ended_early_on::text, usable_through::text, due::text, digest, \
                 rule_version FROM frist WHERE device_id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await?;
            for r in rows {
                cache.insert(
                    r.get(0),
                    Cached {
                        last_day: day(r.get(1)),
                        ended_early_on: day(r.get(2)),
                        usable_through: day(r.get(3)),
                        due: day(r.get(4)),
                        digest: r.get(5),
                        rule_version: r.get(6),
                    },
                );
            }
            for id in ids {
                out.checked += 1;
                let effective = effective_facts(facts.get(&id).map_or(&[][..], Vec::as_slice));
                let Some(b) = effective.iter().find_map(|f| match f.content {
                    Content::DeviceReceived { bauart, .. } => Some(bauart),
                    _ => None,
                }) else {
                    continue;
                };
                if let std::collections::btree_map::Entry::Vacant(e) = bauarten.entry(b) {
                    e.insert(bauart_of(&mut tx, &effective, None).await?);
                }
                let Some(bauart) = bauarten.get(&b).and_then(Option::as_ref) else { continue };
                let device = Device::replay(id, &effective, |x| (x == bauart.id).then_some(bauart))?;
                let now = frist_of(&device, bauart)?;
                let before = cache.remove(&id);
                let same = before.as_ref().is_some_and(|c| {
                    let e = now.eichfrist.as_ref();
                    c.digest == now.digest
                        && c.rule_version == version
                        && c.due == now.due()
                        && c.last_day == e.and_then(|e| e.last_day)
                        && c.ended_early_on == e.and_then(|e| e.ended_early_on)
                        && c.usable_through == e.and_then(|e| e.usable_through)
                });
                if same {
                    continue;
                }
                out.changed += 1;
                let was = before.as_ref().and_then(|c| c.due);
                match (was, now.due()) {
                    (Some(a), Some(b)) if b < a => out.earlier += 1,
                    (Some(a), Some(b)) if b > a => out.later += 1,
                    _ => {}
                }
                if out.examples.len() < EXAMPLES {
                    out.examples.push(Change {
                        device: id,
                        before: was,
                        after: now.due(),
                        rule_changed: before.as_ref().is_none_or(|c| c.rule_version != version),
                    });
                }
                if apply {
                    write_frist(&mut tx, id, &now).await?;
                    events.frist_changed(
                        id,
                        numbers.get(&id).map_or("", String::as_str),
                        before.as_ref(),
                        Some(&now),
                    );
                }
            }
            events.write(&mut tx).await?;
            tx.commit().await?;
            after = last;
        }
        Ok(out)
    }
}

/// A Bauart with its device count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BauartLine {
    /// Its id.
    pub id: Uuid,
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
    /// Its Anlage 7 row, if it has one.
    pub row: Option<String>,
    /// Devices on the books.
    pub devices: u64,
}

/// The Fristen per Bauart and year: when each type's wave comes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Horizon {
    /// (Bauart, year) → devices due that year, from the Stichtag's year on.
    pub cells: BTreeMap<(Uuid, i16), u64>,
    /// Bauart → devices due before the Stichtag and still on the books.
    pub overdue: BTreeMap<Uuid, u64>,
    /// Bauart → devices without a Frist.
    pub without: BTreeMap<Uuid, u64>,
    /// Bauart → devices on the books (not retired, not disposed).
    pub devices: BTreeMap<Uuid, u64>,
}

impl Horizon {
    /// A column's total: the year's, or (with `None`) the overdue.
    pub fn total(&self, year: Option<i16>) -> u64 {
        match year {
            Some(y) => self.cells.iter().filter(|((_, yy), _)| *yy == y).map(|(_, n)| n).sum(),
            None => self.overdue.values().sum(),
        }
    }
}

impl Store {
    /// The Fristen per Bauart and year through `until_year`, and what is overdue on `on`.
    pub async fn horizon(&self, on: Date, until_year: i16) -> Result<Horizon> {
        // One index-only scan over the devices on the books: overdue (year NULL), a year up
        // to `until_year`, or later (year 0, counted only among the devices).
        let rows = sqlx::query(
            "SELECT bauart_id, CASE WHEN due < $1::date THEN NULL \
                                    WHEN due <= make_date($2, 12, 31) THEN extract(year FROM due)::int2 \
                                    ELSE 0::int2 END, \
                    due IS NULL, count(*) \
             FROM frist WHERE on_books GROUP BY 1, 2, 3",
        )
        .bind(on.to_string())
        .bind(i32::from(until_year))
        .fetch_all(&self.pool)
        .await?;
        let mut h = Horizon::default();
        for r in rows {
            let (b, year, without, n): (Uuid, Option<i16>, bool, i64) =
                (r.get(0), r.get(1), r.get(2), r.get(3));
            let n = u64::try_from(n).unwrap_or(0);
            *h.devices.entry(b).or_default() += n;
            match (without, year) {
                (true, _) => *h.without.entry(b).or_default() += n,
                (false, Some(0)) => {}
                (false, None) => *h.overdue.entry(b).or_default() += n,
                (false, Some(y)) => *h.cells.entry((b, y)).or_default() += n,
            }
        }
        Ok(h)
    }

    /// Every installation at a place as known at `known_at`: role, device, number, from, until.
    pub async fn place_history(
        &self,
        place: &PlaceKey,
        known_at: Option<Timestamp>,
    ) -> Result<Vec<(Role, Uuid, String, Date, Option<Date>)>> {
        let (melo, site) = place_columns(place);
        let rows = sqlx::query(
            "SELECT i.role, i.device_id, coalesce(d.number, ''), lower(i.valid)::text, upper(i.valid)::text \
             FROM installation i JOIN place p ON p.id = i.place_id LEFT JOIN device d ON d.id = i.device_id \
             WHERE (p.melo = $1 OR p.site = $2) \
               AND (CASE WHEN $3::timestamptz IS NULL THEN upper_inf(i.recorded) ELSE i.recorded @> $3::timestamptz END) \
             ORDER BY lower(i.valid) DESC, i.role",
        )
        .bind(melo)
        .bind(site)
        .bind(known_at.map(|t| t.to_string()))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                Some((
                    Role::from_code(r.get::<&str, _>(0))?,
                    r.get(1),
                    r.get(2),
                    day(r.get(3))?,
                    day(r.get(4)),
                ))
            })
            .collect())
    }

    /// The place's building and the other places in it, by key (at most 100).
    pub async fn house(&self, place: &PlaceKey) -> Result<(Option<String>, Vec<String>)> {
        let (melo, site) = place_columns(place);
        let building: Option<String> =
            sqlx::query_scalar("SELECT building FROM place WHERE melo = $1 OR site = $2")
                .bind(melo)
                .bind(site)
                .fetch_optional(&self.pool)
                .await?
                .flatten();
        let Some(b) = building else { return Ok((None, Vec::new())) };
        let me = place.to_string();
        let neighbours = sqlx::query_scalar(
            "SELECT coalesce(melo, site) k FROM place WHERE building = $1 AND coalesce(melo, site) <> $2 ORDER BY k LIMIT 100",
        )
        .bind(&b)
        .bind(me)
        .fetch_all(&self.pool)
        .await?;
        Ok((Some(b), neighbours))
    }

    /// The Bauarten with how many devices are on the books.
    pub async fn bauarten(&self) -> Result<Vec<BauartLine>> {
        let rows = sqlx::query(
            "SELECT b.id, b.flag, b.designation, b.content->>'row', count(d.id) FROM bauart b \
             LEFT JOIN device d ON d.bauart_id = b.id AND d.retired IS NULL AND d.disposed IS NULL \
             GROUP BY b.id ORDER BY b.flag, b.designation",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| BauartLine {
                id: r.get(0),
                flag: r.get(1),
                designation: r.get(2),
                row: r.get(3),
                devices: u64::try_from(r.get::<i64, _>(4)).unwrap_or(0),
            })
            .collect())
    }
}
