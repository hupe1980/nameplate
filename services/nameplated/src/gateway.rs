//! Gateways' operating state from imsys (spec 009): `de.imsys.gateway.state.changed`.
//!
//! imsys sends a gateway's whole state with each change; the latest wins, by `revision`
//! and then the event's `time`. nameplate keeps that one state per gateway and the meters
//! it hears, nothing older (SR-010), and derives Befunde from it ([`nameplate_core::finding`]).
//! The data is checked against imsys's schema by hand, so that a refusal names its JSON
//! pointer; the free text the schema allows is cleaned, never refused, because imsys holds
//! its later events until one is acknowledged (SR-003).

use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::Row as _;

use crate::store::{Result, Store};

/// The event's type.
pub const TYPE: &str = "de.imsys.gateway.state.changed";
/// imsys's schema for its data; the event is selected by it.
pub const DATASCHEMA: &str =
    "https://hupe1980.github.io/imsys/contracts/events/v1/de.imsys.gateway.state.changed.json";
/// The longest free text kept, in characters.
pub const MAX_TEXT: usize = 200;
/// The most meters an event may name: a wM-Bus gateway hears a building, not a town.
pub const MAX_METERS: usize = 1000;

/// One gateway's state as imsys reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayState {
    /// The wake-up recipient, 18 lower-case hex digits: imsys's key.
    pub recipient: String,
    /// The DIN 43863-5 identification as imsys gives it; matched to a device's `din`.
    pub identification: String,
    /// The inventory revision.
    pub revision: i64,
    /// False once imsys retired it.
    pub active: bool,
    /// The TR-03109-1 edition: `1.1` or `2.0`.
    pub tr_edition: String,
    /// When its TLS certificate ends.
    pub certificate_expires: Timestamp,
    /// When it last answered.
    pub last_contact: Option<Timestamp>,
    /// Its last read, if any.
    pub read: Option<Read>,
}

/// What a gateway said about itself in one read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// When imsys read it.
    pub read_at: Timestamp,
    /// Its manufacturer, cleaned.
    pub manufacturer: String,
    /// Its firmware, cleaned.
    pub firmware: String,
    /// Its firmware update process, cleaned.
    pub firmware_update: String,
    /// Whether it considers its clock valid.
    pub clock_synchronized: bool,
    /// The meters it hears; none once the household was erased.
    pub meters: Vec<Heard>,
}

/// A wM-Bus meter a gateway hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// Its FLAG.
    pub flag: String,
    /// Its eight-digit serial.
    pub serial: String,
    /// When the gateway last received it.
    pub last_seen: Timestamp,
}

/// Why the data is not imsys's gateway state: where, and what. German.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    /// The JSON pointer.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

fn invalid(path: &str, message: impl Into<String>) -> Invalid {
    Invalid { path: if path.is_empty() { "/".to_owned() } else { path.to_owned() }, message: message.into() }
}

/// An object with exactly the keys allowed, the required ones present.
fn object<'a>(
    v: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result_<&'a Map<String, Value>> {
    let Value::Object(m) = v else { return Err(invalid(path, "kein Objekt")) };
    if let Some(k) = m.keys().find(|k| !required.contains(&k.as_str()) && !optional.contains(&k.as_str())) {
        return Err(invalid(&format!("{path}/{k}"), "unbekanntes Feld"));
    }
    if let Some(k) = required.iter().find(|k| !m.contains_key(**k)) {
        return Err(invalid(&format!("{path}/{k}"), "fehlt"));
    }
    Ok(m)
}

type Result_<T> = std::result::Result<T, Invalid>;

fn string<'a>(m: &'a Map<String, Value>, key: &str, path: &str) -> Result_<&'a str> {
    m[key].as_str().ok_or_else(|| invalid(&format!("{path}/{key}"), "kein Text"))
}

fn boolean(m: &Map<String, Value>, key: &str, path: &str) -> Result_<bool> {
    m[key].as_bool().ok_or_else(|| invalid(&format!("{path}/{key}"), "nicht true oder false"))
}

/// `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$`, a real instant.
fn time(m: &Map<String, Value>, key: &str, path: &str) -> Result_<Timestamp> {
    let s = string(m, key, path)?;
    let shape = s.len() == 20
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        });
    shape
        .then(|| s.parse().ok())
        .flatten()
        .ok_or_else(|| invalid(&format!("{path}/{key}"), "keine Zeit der Form 2026-11-30T06:50:02Z"))
}

/// Free text kept as given, without control characters, at most [`MAX_TEXT`] characters.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_TEXT).collect()
}

fn hex_lower(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `^E[A-Z]{3}[0-9A-F]{2}[0-9]{8,10}$`: imsys's pattern, wider than DIN's eight digits.
fn identification(s: &str) -> bool {
    let b = s.as_bytes();
    (14..=16).contains(&b.len())
        && b[0] == b'E'
        && b[1..4].iter().all(u8::is_ascii_uppercase)
        && b[4..6].iter().all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(c))
        && b[6..].iter().all(u8::is_ascii_digit)
}

/// A heard meter's `^[A-Z]{3}[0-9]{8}$`, as FLAG and serial.
fn meter(s: &str) -> Option<(String, String)> {
    let b = s.as_bytes();
    (b.len() == 11 && b[..3].iter().all(u8::is_ascii_uppercase) && b[3..].iter().all(u8::is_ascii_digit))
        .then(|| (s[..3].to_owned(), s[3..].to_owned()))
}

fn integers(v: &Value, path: &str) -> Result_<()> {
    let Value::Array(a) = v else { return Err(invalid(path, "keine Liste")) };
    match a.iter().position(|x| x.as_u64().is_none()) {
        Some(i) => Err(invalid(&format!("{path}/{i}"), "keine ganze Zahl ab 0")),
        None => Ok(()),
    }
}

/// The event's data, checked against imsys's schema.
pub fn parse(data: &[u8]) -> Result_<GatewayState> {
    let v: Value = serde_json::from_slice(data).map_err(|e| invalid("", format!("kein JSON: {e}")))?;
    let m = object(
        &v,
        "",
        &["gateway", "identification", "revision", "active", "tr_edition", "certificate_expires"],
        &["last_contact", "state"],
    )?;
    let recipient = string(m, "gateway", "")?;
    if !hex_lower(recipient, 18) {
        return Err(invalid("/gateway", "nicht 18 Hex-Ziffern in Kleinbuchstaben"));
    }
    let ident = string(m, "identification", "")?;
    if !identification(ident) {
        return Err(invalid("/identification", "keine Kennung der Form ETST0000000001"));
    }
    let revision = m["revision"]
        .as_i64()
        .filter(|r| *r >= 1)
        .ok_or_else(|| invalid("/revision", "keine ganze Zahl ab 1"))?;
    let tr = string(m, "tr_edition", "")?;
    if !matches!(tr, "1.1" | "2.0") {
        return Err(invalid("/tr_edition", "weder 1.1 noch 2.0"));
    }
    let read = match m.get("state") {
        None => None,
        Some(s) => {
            let p = "/state";
            let s = object(
                s,
                p,
                &["read_at", "manufacturer", "firmware", "clock", "security_module", "firmware_update"],
                &["meters"],
            )?;
            let clock =
                object(&s["clock"], "/state/clock", &["synchronized", "current_time"], &["last_sync"])?;
            time(clock, "current_time", "/state/clock")?;
            if clock.contains_key("last_sync") {
                time(clock, "last_sync", "/state/clock")?;
            }
            let sm = object(
                &s["security_module"],
                "/state/security_module",
                &["root_certificates", "administrator_keys"],
                &["external_authentication"],
            )?;
            integers(&sm["root_certificates"], "/state/security_module/root_certificates")?;
            integers(&sm["administrator_keys"], "/state/security_module/administrator_keys")?;
            if sm.contains_key("external_authentication") {
                boolean(sm, "external_authentication", "/state/security_module")?;
            }
            let mut meters = Vec::new();
            if let Some(list) = s.get("meters") {
                let Value::Array(list) = list else { return Err(invalid("/state/meters", "keine Liste")) };
                for (i, x) in list.iter().enumerate() {
                    let p = format!("/state/meters/{i}");
                    if i == MAX_METERS {
                        return Err(invalid(&p, "mehr als 1.000 Zähler: so viele hört kein Gateway"));
                    }
                    let x = object(x, &p, &["identification", "last_seen"], &[])?;
                    let (flag, serial) = meter(string(x, "identification", &p)?).ok_or_else(|| {
                        invalid(&format!("{p}/identification"), "keine Zählerkennung der Form EMH12345678")
                    })?;
                    let last_seen = time(x, "last_seen", &p)?;
                    meters.push(Heard { flag, serial, last_seen });
                }
            }
            Some(Read {
                read_at: time(s, "read_at", p)?,
                manufacturer: clean(string(s, "manufacturer", p)?),
                firmware: clean(string(s, "firmware", p)?),
                firmware_update: clean(string(s, "firmware_update", p)?),
                clock_synchronized: boolean(clock, "synchronized", "/state/clock")?,
                meters,
            })
        }
    };
    Ok(GatewayState {
        recipient: recipient.to_owned(),
        identification: ident.to_owned(),
        revision,
        active: boolean(m, "active", "")?,
        tr_edition: tr.to_owned(),
        certificate_expires: time(m, "certificate_expires", "")?,
        last_contact: if m.contains_key("last_contact") { Some(time(m, "last_contact", "")?) } else { None },
        read,
    })
}

/// Where an event came from: its source, id and time.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    /// The CloudEvent `source`.
    pub source: &'a str,
    /// The CloudEvent `id`.
    pub id: &'a str,
    /// The CloudEvent `time`, else when it was received.
    pub time: Timestamp,
}

/// What a delivery changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kept {
    /// It is the gateway's state now.
    Newer,
    /// An older revision or a repeat: acknowledged, nothing changed.
    Older,
}

/// One gateway as the desk shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The state as kept.
    pub state: GatewayState,
    /// When it was received.
    pub received_at: Timestamp,
    /// The device that carries its identification, with its number.
    pub device: Option<(uuid::Uuid, String)>,
    /// Where that device is installed on the Stichtag, with its building.
    pub place: Option<(String, Option<String>)>,
    /// The meters it hears, with the register's device and place for each.
    pub meters: Vec<MeterRow>,
}

/// A heard meter beside the register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeterRow {
    /// As heard.
    pub heard: Heard,
    /// The device with that FLAG and serial, with its number.
    pub device: Option<(uuid::Uuid, String)>,
    /// Where the register has it installed on the Stichtag, with its building.
    pub place: Option<(String, Option<String>)>,
}

impl MeterRow {
    /// Installed at another building than the gateway, or another place when either has
    /// no building: the twin of `find.rs`'s `FOREIGN_METER`.
    pub fn elsewhere(&self, gateway: Option<&(String, Option<String>)>) -> bool {
        match (gateway, &self.place) {
            (Some((gp, gb)), Some((mp, mb))) => gp != mp && !matches!((gb, mb), (Some(a), Some(b)) if a == b),
            _ => false,
        }
    }
}

fn ts(r: &sqlx::postgres::PgRow, i: usize) -> Option<Timestamp> {
    r.get::<Option<String>, _>(i).and_then(|s| s.parse().ok())
}

const PLACE: &str = "SELECT coalesce(p.melo, p.site), p.building FROM installation i JOIN place p ON p.id = i.place_id \
     WHERE i.device_id = $1 AND upper_inf(i.recorded) AND i.valid @> $2::date";

impl Store {
    /// Keep a gateway's state when it is newer than the one kept (FR-018): by revision,
    /// then time; the meters it hears are replaced with it (SR-010).
    pub async fn keep_gateway(&self, s: &GatewayState, o: Origin<'_>) -> Result<Kept> {
        let read = s.read.as_ref();
        let meters = read.map_or(&[][..], |r| r.meters.as_slice());
        // One statement, one round trip: imsys waits for each answer before the next event.
        // The meters are upserted and the rest deleted, only when the state was newer.
        let newer: bool = sqlx::query_scalar(
            "WITH up AS (INSERT INTO gateway_state (recipient, identification, revision, event_time, active, tr_edition, \
             certificate_expires, last_contact, read_at, manufacturer, firmware, firmware_update, clock_synchronized, \
             source, event_id, received_at) \
             VALUES ($1, $2, $3, $4::timestamptz, $5, $6, $7::timestamptz, $8::timestamptz, $9::timestamptz, $10, $11, $12, $13, $14, $15, clock_timestamp()) \
             ON CONFLICT (recipient) DO UPDATE SET identification = EXCLUDED.identification, revision = EXCLUDED.revision, \
             event_time = EXCLUDED.event_time, active = EXCLUDED.active, tr_edition = EXCLUDED.tr_edition, \
             certificate_expires = EXCLUDED.certificate_expires, last_contact = EXCLUDED.last_contact, \
             read_at = EXCLUDED.read_at, manufacturer = EXCLUDED.manufacturer, firmware = EXCLUDED.firmware, \
             firmware_update = EXCLUDED.firmware_update, clock_synchronized = EXCLUDED.clock_synchronized, \
             source = EXCLUDED.source, event_id = EXCLUDED.event_id, received_at = EXCLUDED.received_at \
             WHERE (gateway_state.revision, gateway_state.event_time) < (EXCLUDED.revision, EXCLUDED.event_time) \
             RETURNING recipient), \
             heard AS (SELECT DISTINCT ON (f, s) f, s, l::timestamptz AS l FROM unnest($16::text[], $17::text[], $18::text[]) AS m (f, s, l)), \
             gone AS (DELETE FROM gateway_meter gm USING up WHERE gm.recipient = up.recipient \
             AND NOT EXISTS (SELECT 1 FROM heard h WHERE h.f = gm.flag AND h.s = gm.serial)), \
             kept AS (INSERT INTO gateway_meter (recipient, flag, serial, last_seen) SELECT up.recipient, h.f, h.s, h.l \
             FROM up CROSS JOIN heard h ON CONFLICT (recipient, flag, serial) DO UPDATE SET last_seen = EXCLUDED.last_seen) \
             SELECT EXISTS (SELECT 1 FROM up)",
        )
        .bind(&s.recipient)
        .bind(&s.identification)
        .bind(s.revision)
        .bind(o.time.to_string())
        .bind(s.active)
        .bind(&s.tr_edition)
        .bind(s.certificate_expires.to_string())
        .bind(s.last_contact.map(|t| t.to_string()))
        .bind(read.map(|r| r.read_at.to_string()))
        .bind(read.map(|r| r.manufacturer.as_str()))
        .bind(read.map(|r| r.firmware.as_str()))
        .bind(read.map(|r| r.firmware_update.as_str()))
        .bind(read.map(|r| r.clock_synchronized))
        .bind(o.source)
        .bind(o.id)
        .bind(meters.iter().map(|m| m.flag.clone()).collect::<Vec<_>>())
        .bind(meters.iter().map(|m| m.serial.clone()).collect::<Vec<_>>())
        .bind(meters.iter().map(|m| m.last_seen.to_string()).collect::<Vec<_>>())
        .fetch_one(self.pool())
        .await?;
        Ok(if newer { Kept::Newer } else { Kept::Older })
    }

    /// Every gateway kept, or the one a device carries, with the register beside it on `on`.
    pub async fn gateways(&self, on: jiff::civil::Date, device: Option<uuid::Uuid>) -> Result<Vec<Row>> {
        let mut c = self.pool().acquire().await?;
        let rows = sqlx::query(
            "SELECT g.recipient, g.identification, g.revision, g.active, g.tr_edition, g.certificate_expires::text, \
             g.last_contact::text, g.read_at::text, g.manufacturer, g.firmware, g.firmware_update, g.clock_synchronized, \
             g.received_at::text, d.id, d.number \
             FROM gateway_state g LEFT JOIN device d ON d.din = g.identification \
             WHERE $1::uuid IS NULL OR d.id = $1 ORDER BY g.identification, g.recipient",
        )
        .bind(device)
        .fetch_all(&mut *c)
        .await?;
        let heard = sqlx::query(
            "SELECT gm.recipient, gm.flag::text, gm.serial, gm.last_seen::text, d.id, d.number, \
             coalesce(p.melo, p.site), p.building \
             FROM gateway_meter gm LEFT JOIN device d ON d.flag = gm.flag AND d.serial = gm.serial \
             LEFT JOIN installation i ON i.device_id = d.id AND upper_inf(i.recorded) AND i.valid @> $2::date \
             LEFT JOIN place p ON p.id = i.place_id \
             WHERE gm.recipient = ANY($1) ORDER BY gm.recipient, gm.flag, gm.serial",
        )
        .bind(rows.iter().map(|r| r.get::<String, _>(0)).collect::<Vec<_>>())
        .bind(on.to_string())
        .fetch_all(&mut *c)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let recipient: String = r.get(0);
            let device: Option<(uuid::Uuid, String)> = r.get::<Option<uuid::Uuid>, _>(13).zip(r.get(14));
            let place = match &device {
                Some((id, _)) => sqlx::query(PLACE)
                    .bind(id)
                    .bind(on.to_string())
                    .fetch_optional(&mut *c)
                    .await?
                    .map(|p| (p.get::<String, _>(0), p.get::<Option<String>, _>(1))),
                None => None,
            };
            let meters = heard
                .iter()
                .filter(|m| m.get::<String, _>(0) == recipient)
                .filter_map(|m| {
                    Some(MeterRow {
                        heard: Heard { flag: m.get(1), serial: m.get(2), last_seen: ts(m, 3)? },
                        device: m.get::<Option<uuid::Uuid>, _>(4).zip(m.get(5)),
                        place: m.get::<Option<String>, _>(6).map(|p| (p, m.get(7))),
                    })
                })
                .collect();
            let read = ts(r, 7).map(|read_at| Read {
                read_at,
                manufacturer: r.get::<Option<String>, _>(8).unwrap_or_default(),
                firmware: r.get::<Option<String>, _>(9).unwrap_or_default(),
                firmware_update: r.get::<Option<String>, _>(10).unwrap_or_default(),
                clock_synchronized: r.get::<Option<bool>, _>(11).unwrap_or(false),
                meters: Vec::new(),
            });
            let (Some(certificate_expires), Some(received_at)) = (ts(r, 5), ts(r, 12)) else { continue };
            out.push(Row {
                state: GatewayState {
                    recipient,
                    identification: r.get(1),
                    revision: r.get(2),
                    active: r.get(3),
                    tr_edition: r.get(4),
                    certificate_expires,
                    last_contact: ts(r, 6),
                    read,
                },
                received_at,
                device,
                place,
                meters,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str =
        include_str!("../tests/contracts/imsys/de.imsys.gateway.state.changed.example.json");

    fn data() -> Value {
        serde_json::from_str::<Value>(EXAMPLE).unwrap()["data"].clone()
    }

    fn with(f: impl FnOnce(&mut Value)) -> Result_<GatewayState> {
        let mut v = data();
        f(&mut v);
        parse(&serde_json::to_vec(&v).unwrap())
    }

    #[test]
    fn imsys_example_reads() {
        let s = with(|_| {}).unwrap();
        assert_eq!(s.recipient, "0e5453540000000001");
        assert_eq!(s.identification, "ETST0000000001");
        assert_eq!(s.revision, 3);
        assert_eq!(s.certificate_expires, "2028-10-02T08:14:00Z".parse().unwrap());
        let r = s.read.unwrap();
        assert_eq!((r.meters[0].flag.as_str(), r.meters[0].serial.as_str()), ("EMH", "12345678"));
        assert!(r.clock_synchronized);
    }

    #[test]
    fn a_refusal_names_its_pointer() {
        let path = |f: fn(&mut Value)| with(f).unwrap_err().path;
        assert_eq!(path(|v| v["extra"] = 1.into()), "/extra");
        assert_eq!(path(|v| v["gateway"] = "0E5453540000000001".into()), "/gateway");
        assert_eq!(path(|v| v["identification"] = "ETST0G00000001".into()), "/identification");
        assert_eq!(path(|v| v["revision"] = 0.into()), "/revision");
        assert_eq!(path(|v| v["tr_edition"] = "2.1".into()), "/tr_edition");
        assert_eq!(
            path(|v| v["certificate_expires"] = "2028-10-02T08:14:00+01:00".into()),
            "/certificate_expires"
        );
        assert_eq!(
            path(|v| v["state"]["meters"][0]["identification"] = "emh12345678".into()),
            "/state/meters/0/identification"
        );
        assert_eq!(path(|v| v["state"]["clock"]["drift"] = 1.into()), "/state/clock/drift");
        assert_eq!(
            path(|v| v["state"]["security_module"]["root_certificates"][0] = (-1).into()),
            "/state/security_module/root_certificates/0"
        );
        assert_eq!(
            path(|v| {
                v.as_object_mut().unwrap().remove("active");
            }),
            "/active"
        );
    }

    #[test]
    fn free_text_is_cleaned_never_refused() {
        let s = with(|v| v["state"]["firmware"] = format!("1.4\u{7}\n{}", "x".repeat(300)).into()).unwrap();
        let fw = s.read.unwrap().firmware;
        assert!(fw.starts_with("1.4x"));
        assert_eq!(fw.chars().count(), MAX_TEXT);
    }

    #[test]
    fn identifications_imsys_allows() {
        assert!(identification("ETST0A12345678"));
        assert!(identification("ETST0000000001"));
        assert!(identification("ETSTFF1234567890"), "imsys allows ten digits and FF: kept as given");
        assert!(!identification("etst0a12345678"));
        assert!(!identification("ETST0a12345678"));
    }

    #[test]
    fn without_meters_none_are_kept() {
        let s = with(|v| {
            v["state"].as_object_mut().unwrap().remove("meters");
        })
        .unwrap();
        assert_eq!(s.read.unwrap().meters.len(), 0);
        let s = with(|v| {
            v.as_object_mut().unwrap().remove("state");
        })
        .unwrap();
        assert!(s.read.is_none());
    }

    #[test]
    fn a_meter_elsewhere() {
        let m = |place: Option<(&str, Option<&str>)>| MeterRow {
            heard: Heard { flag: "EMH".into(), serial: "12345678".into(), last_seen: Timestamp::UNIX_EPOCH },
            device: None,
            place: place.map(|(p, b)| (p.to_owned(), b.map(str::to_owned))),
        };
        let g = ("DE1".to_owned(), Some("H-1".to_owned()));
        assert!(!m(Some(("DE2", Some("H-1")))).elsewhere(Some(&g)), "same building");
        assert!(m(Some(("DE2", Some("H-2")))).elsewhere(Some(&g)));
        assert!(m(Some(("DE2", None))).elsewhere(Some(&g)), "no building: another place");
        assert!(!m(Some(("DE1", None))).elsewhere(Some(&g)));
        assert!(!m(None).elsewhere(Some(&g)), "not installed");
    }
}
