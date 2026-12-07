//! Writing many new devices at once: the generator's load and an import's new devices.
//!
//! Each device's facts are replayed through the pure core ([`Device::replay`],
//! [`frist_of`]), as the ordinary path does fact by fact, and the facts with their
//! projections are written by `COPY`: the register's constraints (one serial per
//! manufacturer, one device per slot) hold here as everywhere. Installations get their
//! record-time history from replaying each prefix, so an as-of question answers alike.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::register::device::{Bauart, Device, effective_facts};
use nameplate_core::register::frist::frist_of;
use nameplate_core::register::ids::{PlaceKey, Role};
use nameplate_core::register::{Content, Fact};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::outbox::Outbox;
use crate::store::{Error, Result, place_columns, rule_version};

/// Text-format COPY: escape a field.
pub(crate) fn field(out: &mut String, value: Option<&str>) {
    match value {
        None => out.push_str("\\N"),
        Some(v) => {
            for c in v.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\t' => out.push_str("\\t"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    c => out.push(c),
                }
            }
        }
    }
}

pub(crate) fn row(out: &mut String, fields: &[Option<&str>]) {
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push('\t');
        }
        field(out, *f);
    }
    out.push('\n');
}

pub(crate) async fn copy(c: &mut PgConnection, statement: &'static str, data: String) -> Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let mut copy = c.copy_in_raw(statement).await?;
    copy.send(data.into_bytes()).await?;
    copy.finish().await?;
    Ok(())
}

pub(crate) fn refused(code: &'static str, message: String) -> Error {
    Error::Refused(nameplate_core::Refusal::new(code, "", message))
}

pub(crate) fn push_fact(
    out: &mut String,
    f: &Fact,
    device: Option<Uuid>,
    bauart: Option<Uuid>,
    corrects: Option<Uuid>,
) {
    let ids = [device, bauart, corrects].map(|x| x.map(|u| u.to_string()));
    row(
        out,
        &[
            Some(&f.id.to_string()),
            Some(&f.recorded_at.to_string()),
            Some(&f.effective.to_string()),
            Some(&f.source),
            Some(f.content.kind()),
            ids[0].as_deref(),
            ids[1].as_deref(),
            ids[2].as_deref(),
            Some(&f.to_json()),
        ],
    );
}

type Open = (PlaceKey, Role, Date, Option<Date>, Uuid);

/// How many devices and facts were written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Written {
    /// Devices.
    pub devices: u64,
    /// Facts.
    pub facts: u64,
}

/// Write new devices: each unit is one device's facts in record order. `invalid` is the
/// code a device that does not replay is refused with; `out` collects the events (none
/// for the generator's load).
#[allow(clippy::too_many_lines)]
pub(crate) async fn write_devices(
    c: &mut PgConnection,
    chunk: &[Vec<Fact>],
    bauarten: &HashMap<Uuid, Bauart>,
    places: &mut HashMap<PlaceKey, i64>,
    invalid: &'static str,
    mut out: Option<&mut Outbox>,
) -> Result<Written> {
    let mut written = Written::default();
    let (mut facts, mut devices, mut external, mut fristen) =
        (String::new(), String::new(), String::new(), String::new());
    // Installations as known over time: (device, open row, recorded from, recorded until).
    let mut history: Vec<(Uuid, Open, Timestamp, Option<Timestamp>)> = Vec::new();
    // Each place's building, as the latest installed fact states it.
    let mut buildings: HashMap<PlaceKey, (Timestamp, Uuid, String)> = HashMap::new();
    let version = rule_version();
    for unit in chunk {
        let Some(id) = unit.iter().find_map(|f| match &f.content {
            Content::DeviceReceived { device, .. } => Some(*device),
            _ => None,
        }) else {
            continue;
        };
        let lookup = |b: Uuid| bauarten.get(&b);
        // Replay each prefix: the installations as known after each fact.
        let mut open: Vec<(Open, Timestamp)> = Vec::new();
        let mut device = None;
        for k in 1..=unit.len() {
            let known = effective_facts(&unit[..k]);
            let d = Device::replay(id, &known, lookup)
                .map_err(|r| refused(invalid, format!("{id}: {} {}", r.code, r.message)))?;
            let now: BTreeSet<Open> =
                d.installations.iter().map(|i| (i.place.clone(), i.role, i.from, i.until, i.fact)).collect();
            let t = unit[k - 1].recorded_at;
            let mut still = Vec::new();
            for (o, since) in open.drain(..) {
                if now.contains(&o) {
                    still.push((o, since));
                } else {
                    history.push((id, o, since, Some(t)));
                }
            }
            for o in &now {
                if !still.iter().any(|(s, _)| s == o) {
                    still.push((o.clone(), t));
                }
            }
            open = still;
            device = Some(d);
        }
        history.extend(open.into_iter().map(|(o, since)| (id, o, since, None)));
        let Some(d) = device else { continue };
        for i in &d.installations {
            let (Some(b), Some(f)) = (&i.building, unit.iter().find(|f| f.id == i.fact)) else { continue };
            let at = (f.recorded_at, f.id, b.clone());
            buildings
                .entry(i.place.clone())
                .and_modify(|x| {
                    if (at.0, at.1) > (x.0, x.1) {
                        x.clone_from(&at);
                    }
                })
                .or_insert(at);
        }
        let b = &bauarten[&d.identity.bauart];
        let frist = frist_of(&d, b).map_err(|r| refused(invalid, format!("{id}: {}", r.message)))?;

        for f in unit {
            let corrects = match &f.content {
                Content::Corrected { corrects, .. } => Some(*corrects),
                _ => None,
            };
            push_fact(&mut facts, f, Some(id), None, corrects);
        }
        let i = &d.identity;
        let s = |x: Option<Date>| x.map(|d| d.to_string());
        row(
            &mut devices,
            &[
                Some(&id.to_string()),
                Some(&b.id.to_string()),
                Some(&i.flag),
                Some(&i.serial),
                Some(&i.number),
                i.din.as_deref(),
                Some(&i.received.to_string()),
                s(d.retired).as_deref(),
                s(d.disposed).as_deref(),
            ],
        );
        for e in &i.external_ids {
            row(&mut external, &[Some(&id.to_string()), Some(&e.owner), Some(&e.kind), Some(&e.id)]);
        }
        let e = frist.eichfrist.as_ref();
        let derivation = frist.derivation.as_ref().map(|x| serde_json::to_string(x).unwrap_or_default());
        let (start_year, extended) = (frist.start_year.map(|y| y.to_string()), frist.extended.to_string());
        let lots = crate::store::lots_json(&frist.lots);
        row(
            &mut fristen,
            &[
                Some(&id.to_string()),
                s(e.and_then(|e| e.last_day)).as_deref(),
                s(e.and_then(|e| e.ended_early_on)).as_deref(),
                s(e.and_then(|e| e.usable_through)).as_deref(),
                s(frist.due()).as_deref(),
                Some(&version),
                Some(&frist.digest),
                frist.gap.map(nameplate_core::register::frist::Gap::as_str),
                derivation.as_deref(),
                Some(&b.id.to_string()),
                Some(if d.retired.is_none() && d.disposed.is_none() { "t" } else { "f" }),
                start_year.as_deref(),
                Some(&extended),
                lots.as_deref(),
            ],
        );
        if let Some(out) = out.as_deref_mut() {
            for f in unit {
                out.fact_recorded(f, Some(id), None);
            }
            out.frist_changed(id, &i.number, None, Some(&frist));
        }
        written.devices += 1;
        written.facts += unit.len() as u64;
    }
    copy(c, "COPY fact (id, recorded_at, effective, source, kind, device_id, bauart_id, corrects, body) FROM STDIN", facts).await?;
    copy(
        c,
        "COPY device (id, bauart_id, flag, serial, number, din, received, retired, disposed) FROM STDIN",
        devices,
    )
    .await?;
    copy(c, "COPY external_id (device_id, owner, kind, id) FROM STDIN", external).await?;
    copy(c, "COPY frist (device_id, last_day, ended_early_on, usable_through, due, rule_version, digest, gap, derivation, bauart_id, on_books, start_year, extended, lots) FROM STDIN", fristen).await?;

    let wanted: Vec<&PlaceKey> = {
        let mut seen = BTreeSet::new();
        history
            .iter()
            .map(|(_, (p, ..), _, _)| p)
            .filter(|p| !places.contains_key(*p) && seen.insert(*p))
            .collect()
    };
    if !wanted.is_empty() {
        let (melos, sites): (Vec<Option<String>>, Vec<Option<String>>) =
            wanted.iter().map(|p| place_columns(p)).unzip();
        sqlx::query(
            "INSERT INTO place (melo, site) SELECT * FROM unnest($1::text[], $2::text[]) ON CONFLICT DO NOTHING",
        )
        .bind(&melos)
        .bind(&sites)
        .execute(&mut *c)
        .await?;
        let rows: Vec<(Option<String>, Option<String>, i64)> =
            sqlx::query_as("SELECT melo, site, id FROM place WHERE melo = ANY($1) OR site = ANY($2)")
                .bind(&melos)
                .bind(&sites)
                .fetch_all(&mut *c)
                .await?;
        for (melo, site, pid) in rows {
            if let Some(k) = melo.or(site).and_then(|k| PlaceKey::parse(&k, "").ok()) {
                places.insert(k, pid);
            }
        }
    }
    if !buildings.is_empty() {
        let (ids, keys): (Vec<i64>, Vec<String>) =
            buildings.into_iter().filter_map(|(p, (.., b))| places.get(&p).map(|id| (*id, b))).unzip();
        sqlx::query("UPDATE place SET building = v.b FROM unnest($1::bigint[], $2::text[]) AS v(id, b) WHERE place.id = v.id")
            .bind(&ids)
            .bind(&keys)
            .execute(&mut *c)
            .await?;
    }
    let mut installations = String::new();
    for (device, (p, r, from, until, fact), since, upto) in &history {
        let valid = format!("[{from},{})", until.map(|u| u.to_string()).unwrap_or_default());
        let recorded = format!("[{since},{})", upto.map(|u| u.to_string()).unwrap_or_default());
        let mut place = String::new();
        let _ = write!(place, "{}", places.get(p).copied().unwrap_or_default());
        row(
            &mut installations,
            &[
                Some(&device.to_string()),
                Some(&place),
                Some(r.as_str()),
                Some(&valid),
                Some(&recorded),
                Some(&fact.to_string()),
            ],
        );
    }
    copy(
        c,
        "COPY installation (device_id, place_id, role, valid, recorded, fact_id) FROM STDIN",
        installations,
    )
    .await?;
    Ok(written)
}
