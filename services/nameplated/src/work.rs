//! Aufträge in PostgreSQL: requests frozen at a plan's commit, read for the desk, and the
//! field's outcomes applied to the register.
//!
//! The documents are the pure core's ([`nameplate_core::work`]); this module stores them,
//! reads them, and records what an outcome's lines report through the ordinary fact path,
//! so Fristen and `de.nameplate.fact.recorded` events follow as for any other fact.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::plan::{Member, PlanSettings, Schedule};
use nameplate_core::register::Fact;
use nameplate_core::register::ids::{PlaceKey, Role};
use nameplate_core::work::{self, Note, Outcome, OutcomeLine, Register, Requested, State};
use serde::Serialize;
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;

use crate::outbox::Outbox;
use crate::store::{Error, Result, Store, record_one};

/// Requests per page of a plan's list.
pub const PAGE: i64 = 100;

fn refused(code: &'static str, field: &str, message: impl Into<String>) -> Error {
    Error::Refused(Refusal::new(code, field, message.into()))
}

// ── Freezing ─────────────────────────────────────────────────────────────────

/// Build and store the requests of a plan being committed, in the commit's transaction,
/// after its visits. Returns how many requests were made.
pub(crate) async fn freeze(
    c: &mut PgConnection,
    plan_id: Uuid,
    number: u32,
    settings: &PlanSettings,
    members: &[Member],
    s: &Schedule,
) -> Result<usize> {
    let ids: Vec<Uuid> = members.iter().map(|m| m.device).collect();
    let rows = sqlx::query(
        "SELECT d.id, d.serial, d.din, d.flag, b.designation, b.row, \
            (SELECT f.body ->> 'marking' FROM fact f WHERE f.device_id = d.id AND f.kind = 'device-received' \
             ORDER BY f.recorded_at DESC LIMIT 1), \
            (SELECT i.role FROM installation i WHERE i.device_id = d.id AND upper_inf(i.valid) AND upper_inf(i.recorded) \
             LIMIT 1) \
         FROM device d JOIN bauart b ON b.id = d.bauart_id WHERE d.id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    let detail: HashMap<Uuid, sqlx::postgres::PgRow> = rows.into_iter().map(|r| (r.get(0), r)).collect();
    let fallback = s.months.last().map_or(s.earliest, |l| l.month);
    let (mut refs, mut visits, mut parts, mut docs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut line_refs, mut line_ids, mut line_devices, mut places, mut roles, mut buildings) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (n, v) in s.visits.iter().enumerate() {
        let n = u32::try_from(n + 1).unwrap_or(u32::MAX);
        let visit_members: Vec<work::Member> = v
            .members
            .iter()
            .filter_map(|(i, deadline)| {
                let m = members.get(*i)?;
                let d = detail.get(&m.device)?;
                Some(work::Member {
                    device: m.device,
                    number: m.number.clone(),
                    serial: d.get(1),
                    din: d.get(2),
                    flag: d.get::<String, _>(3).trim().to_owned(),
                    designation: d.get(4),
                    row: d.get(5),
                    marking: d.get(6),
                    place: PlaceKey::parse(&m.place, "place").ok()?,
                    building: m.building.clone(),
                    deadline: *deadline,
                })
            })
            .collect();
        let visit = work::Visit {
            plan: number,
            reason: settings.reason,
            bundle: settings.bundle,
            n,
            month: v.month,
            fallback,
            members: &visit_members,
        };
        let (built, _) = work::requests(&visit);
        for b in built {
            for (line, device) in &b.lines {
                let m = visit_members.iter().find(|m| m.device == *device);
                line_refs.push(b.request.client_reference.clone());
                line_ids.push(line.clone());
                line_devices.push(*device);
                places.push(m.map(|m| m.place.to_string()).unwrap_or_default());
                let role = detail.get(device).and_then(|d| d.get::<Option<String>, _>(7));
                roles.push(role.unwrap_or_else(|| "meter".to_owned()));
                buildings.push(m.and_then(|m| m.building.clone()));
            }
            refs.push(b.request.client_reference.clone());
            visits.push(i32::try_from(n).unwrap_or(i32::MAX));
            parts.push(i32::try_from(b.part).unwrap_or(i32::MAX));
            docs.push(serde_json::to_string(&crate::contract::Document::of(&b.request)).unwrap_or_default());
        }
    }
    sqlx::query(
        "INSERT INTO work_request (reference, plan_id, visit, part, document, state_at) \
         SELECT r, $1, v, p, d::json, clock_timestamp() FROM unnest($2::text[], $3::int4[], $4::int4[], $5::text[]) AS t (r, v, p, d)",
    )
    .bind(plan_id)
    .bind(&refs)
    .bind(&visits)
    .bind(&parts)
    .bind(&docs)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO work_line (reference, line, device_id, place, role, building) \
         SELECT * FROM unnest($1::text[], $2::text[], $3::uuid[], $4::text[], $5::text[], $6::text[])",
    )
    .bind(&line_refs)
    .bind(&line_ids)
    .bind(&line_devices)
    .bind(&places)
    .bind(&roles)
    .bind(&buildings)
    .execute(&mut *c)
    .await?;
    Ok(refs.len())
}

/// A plan is withdrawn: its unsent requests with it; sent, unfinished ones are to be
/// cancelled by hand in the field-service system (the contract has no cancel path).
pub(crate) async fn withdraw(c: &mut PgConnection, plan_id: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE work_request SET state = 'withdrawn', state_at = clock_timestamp() \
         WHERE plan_id = $1 AND state = 'ready'",
    )
    .bind(plan_id)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "UPDATE work_request SET cancel_by_hand = true WHERE plan_id = $1 \
         AND state NOT IN ('ready', 'withdrawn', 'rejected', 'completed', 'partial', 'failed', 'cancelled')",
    )
    .bind(plan_id)
    .execute(&mut *c)
    .await?;
    Ok(())
}

// ── Reading ──────────────────────────────────────────────────────────────────

/// One request in a plan's list.
#[derive(Debug, Clone, Serialize)]
pub struct RequestLine {
    /// Its `client_reference`.
    pub reference: String,
    /// The visit.
    pub visit: i32,
    /// The part.
    pub part: i32,
    /// The state.
    pub state: State,
    /// When it reached it.
    pub state_at: Timestamp,
    /// The window's first day.
    pub earliest: Option<Date>,
    /// The last day.
    pub due: Option<Date>,
    /// The site.
    pub site: String,
    /// How many lines.
    pub lines: i64,
    /// How many lines are done.
    pub done: i64,
    /// How many lines have unsettled notes.
    pub open_notes: i64,
    /// Sending attempts since the last success.
    pub attempts: i32,
    /// The last sending error.
    pub last_error: Option<String>,
    /// The field's or the endpoint's reason.
    pub reason: Option<String>,
    /// The field's work order id.
    pub work_order: Option<String>,
    /// Sent, unfinished, plan withdrawn.
    pub cancel_by_hand: bool,
}

/// A plan's requests: counts by state and one page.
#[derive(Debug, Clone, Serialize)]
pub struct PlanWork {
    /// Requests per state.
    pub counts: BTreeMap<String, i64>,
    /// Members in no request (their Bauart has no Anlage 7 row).
    pub left_out: i64,
    /// Lines with notes no person has settled.
    pub open_notes: i64,
    /// The page.
    pub requests: Vec<RequestLine>,
    /// The reference to continue after.
    pub next: Option<String>,
}

/// One line of a request.
#[derive(Debug, Clone, Serialize)]
pub struct LineView {
    /// `1` … `20`.
    pub line: String,
    /// The device.
    pub device: Uuid,
    /// Its number.
    pub number: Option<String>,
    /// Its place at the commit.
    pub place: String,
    /// The field's state of the line.
    pub state: Option<State>,
    /// The day done.
    pub done_on: Option<Date>,
    /// What it left for a person.
    pub notes: Vec<Note>,
    /// When and by whom they were settled.
    pub settled: Option<(Timestamp, String)>,
}

/// One received outcome.
#[derive(Debug, Clone, Serialize)]
pub struct EventView {
    /// Its CloudEvents source.
    pub source: String,
    /// Its id.
    pub id: String,
    /// The state it reported.
    pub state: String,
    /// When the field reached it.
    pub at: Timestamp,
    /// When nameplate received it.
    pub received_at: Timestamp,
}

/// One request with its document, lines and received outcomes.
#[derive(Debug, Clone, Serialize)]
pub struct RequestView {
    /// The summary.
    #[serde(flatten)]
    pub summary: RequestLine,
    /// The plan's id.
    pub plan: Uuid,
    /// The document as sent.
    pub document: serde_json::Value,
    /// The lines.
    pub lines: Vec<LineView>,
    /// The outcomes, newest first.
    pub events: Vec<EventView>,
}

const LINE_COLUMNS: &str = "SELECT r.reference, r.visit, r.part, r.state, r.state_at::text, \
     r.document ->> 'earliest_date', r.document ->> 'due_date', r.document -> 'site' ->> 'id', \
     (SELECT count(*) FROM work_line l WHERE l.reference = r.reference), \
     (SELECT count(*) FROM work_line l WHERE l.reference = r.reference AND l.state = 'completed'), \
     (SELECT count(*) FROM work_line l WHERE l.reference = r.reference AND l.notes <> '[]' AND l.settled_at IS NULL), \
     r.attempts, r.last_error, r.reason, r.work_order, r.cancel_by_hand FROM work_request r";

fn line_of(r: &sqlx::postgres::PgRow) -> RequestLine {
    RequestLine {
        reference: r.get(0),
        visit: r.get(1),
        part: r.get(2),
        state: State::parse(r.get(3)).unwrap_or(State::Ready),
        state_at: r.get::<String, _>(4).parse().unwrap_or(Timestamp::UNIX_EPOCH),
        earliest: r.get::<Option<String>, _>(5).and_then(|d| d.parse().ok()),
        due: r.get::<Option<String>, _>(6).and_then(|d| d.parse().ok()),
        site: r.get::<Option<String>, _>(7).unwrap_or_default(),
        lines: r.get(8),
        done: r.get(9),
        open_notes: r.get(10),
        attempts: r.get(11),
        last_error: r.get(12),
        reason: r.get(13),
        work_order: r.get(14),
        cancel_by_hand: r.get(15),
    }
}

/// A plan's request states as their filter words, for a `state=` query.
pub fn states(filter: Option<&str>) -> std::result::Result<Vec<String>, Error> {
    let Some(f) = filter.filter(|f| !f.is_empty()) else { return Ok(Vec::new()) };
    f.split(',')
        .map(|s| {
            State::parse(s.trim()).map(|s| s.as_str().to_owned()).ok_or_else(|| {
                refused("state-unknown", "state", format!("„{s}“ ist kein Zustand eines Auftrags."))
            })
        })
        .collect()
}

impl Store {
    /// A plan's requests: the counts, and up to [`PAGE`] after `after` in plan order,
    /// restricted to `states` when not empty.
    pub async fn plan_work(&self, plan_id: Uuid, states: &[String], after: Option<&str>) -> Result<PlanWork> {
        let counts =
            sqlx::query("SELECT state, count(*) FROM work_request WHERE plan_id = $1 GROUP BY state")
                .bind(plan_id)
                .fetch_all(self.pool())
                .await?
                .iter()
                .map(|r| (r.get::<String, _>(0), r.get::<i64, _>(1)))
                .collect();
        let (left_out, open_notes): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM plan_member m WHERE m.plan_id = $1 AND NOT EXISTS \
                 (SELECT 1 FROM work_line l JOIN work_request r ON r.reference = l.reference \
                  WHERE r.plan_id = $1 AND l.device_id = m.device_id)), \
                (SELECT count(*) FROM work_line l JOIN work_request r ON r.reference = l.reference \
                 WHERE r.plan_id = $1 AND l.notes <> '[]' AND l.settled_at IS NULL)",
        )
        .bind(plan_id)
        .fetch_one(self.pool())
        .await?;
        let after_key: Option<(i32, i32)> = match after {
            Some(a) => {
                sqlx::query_as("SELECT visit, part FROM work_request WHERE reference = $1 AND plan_id = $2")
                    .bind(a)
                    .bind(plan_id)
                    .fetch_optional(self.pool())
                    .await?
            }
            None => None,
        };
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{LINE_COLUMNS} WHERE r.plan_id = $1 AND (cardinality($2::text[]) = 0 OR r.state = ANY($2)) \
             AND ($3::int4 IS NULL OR (r.visit, r.part) > ($3, $4)) ORDER BY r.visit, r.part LIMIT $5"
        )))
        .bind(plan_id)
        .bind(states)
        .bind(after_key.map(|k| k.0))
        .bind(after_key.map(|k| k.1))
        .bind(PAGE + 1)
        .fetch_all(self.pool())
        .await?;
        let mut requests: Vec<RequestLine> = rows.iter().map(line_of).collect();
        let next = (requests.len() > usize::try_from(PAGE).unwrap_or(usize::MAX)).then(|| {
            requests.truncate(usize::try_from(PAGE).unwrap_or(0));
            requests.last().map(|r| r.reference.clone())
        });
        Ok(PlanWork { counts, left_out, open_notes, requests, next: next.flatten() })
    }

    /// One request, with its document, lines and outcomes.
    pub async fn work_request(&self, reference: &str) -> Result<Option<RequestView>> {
        let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!("{LINE_COLUMNS} WHERE r.reference = $1")))
            .bind(reference)
            .fetch_optional(self.pool())
            .await?
        else {
            return Ok(None);
        };
        let (plan, document): (Uuid, String) =
            sqlx::query_as("SELECT plan_id, document::text FROM work_request WHERE reference = $1")
                .bind(reference)
                .fetch_one(self.pool())
                .await?;
        let lines = sqlx::query(
            "SELECT l.line, l.device_id, d.number, l.place, l.state, l.done_on::text, l.notes::text, \
                    l.settled_at::text, l.settled_by \
             FROM work_line l LEFT JOIN device d ON d.id = l.device_id WHERE l.reference = $1 \
             ORDER BY length(l.line), l.line",
        )
        .bind(reference)
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(|r| LineView {
            line: r.get(0),
            device: r.get(1),
            number: r.get(2),
            place: r.get(3),
            state: r.get::<Option<String>, _>(4).as_deref().and_then(State::parse),
            done_on: r.get::<Option<String>, _>(5).and_then(|d| d.parse().ok()),
            notes: serde_json::from_str(&r.get::<String, _>(6)).unwrap_or_default(),
            settled: r
                .get::<Option<String>, _>(7)
                .and_then(|t| t.parse().ok())
                .zip(r.get::<Option<String>, _>(8)),
        })
        .collect();
        let events = sqlx::query(
            "SELECT source, id, state, at::text, received_at::text FROM work_event WHERE reference = $1 \
             ORDER BY received_at DESC, at DESC LIMIT 50",
        )
        .bind(reference)
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(|r| EventView {
            source: r.get(0),
            id: r.get(1),
            state: r.get(2),
            at: r.get::<String, _>(3).parse().unwrap_or(Timestamp::UNIX_EPOCH),
            received_at: r.get::<String, _>(4).parse().unwrap_or(Timestamp::UNIX_EPOCH),
        })
        .collect();
        Ok(Some(RequestView {
            summary: line_of(&row),
            plan,
            document: serde_json::from_str(&document).unwrap_or_default(),
            lines,
            events,
        }))
    }

    /// The day the oldest unsettled note on a device's work lines arrived (the Befund
    /// `auftrag`).
    pub async fn work_note(&self, device: Uuid) -> Result<Option<Date>> {
        let d: Option<String> = sqlx::query_scalar(
            "SELECT (min(noted_at) AT TIME ZONE 'Europe/Berlin')::date::text FROM work_line \
             WHERE device_id = $1 AND notes <> '[]' AND settled_at IS NULL",
        )
        .bind(device)
        .fetch_one(self.pool())
        .await?;
        Ok(d.and_then(|d| d.parse().ok()))
    }

    /// The checks that hold for a device on `on`, as the lists see it.
    pub async fn device_findings(
        &self,
        device: Uuid,
        on: Date,
    ) -> Result<Vec<nameplate_core::finding::Check>> {
        Ok(self
            .entry(device, on)
            .await?
            .map(|f| nameplate_core::finding::Check::of(&f.entry, on))
            .unwrap_or_default())
    }

    /// A plan's request documents in plan order, byte for byte as stored.
    pub async fn work_documents(&self, plan_id: Uuid) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT document::text FROM work_request WHERE plan_id = $1 ORDER BY visit, part",
        )
        .bind(plan_id)
        .fetch_all(self.pool())
        .await?)
    }
}

// ── Applying outcomes ────────────────────────────────────────────────────────

/// What a received outcome did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyReport {
    /// The same (source, id) was received before: nothing changed.
    pub duplicate: bool,
    /// The request's state now.
    pub state: Option<State>,
    /// Facts recorded.
    pub recorded: usize,
    /// Notes left, as `(line, code)`.
    pub notes: Vec<(String, String)>,
    /// Line ids the request does not have: nothing recorded for them.
    pub unknown_lines: Vec<String>,
}

/// One received outcome event.
#[derive(Debug, Clone)]
pub struct Received<'a> {
    /// The CloudEvents `source`.
    pub source: &'a str,
    /// The CloudEvents `id`.
    pub id: &'a str,
    /// SHA-256 of the body as received, hex.
    pub digest: &'a str,
    /// The outcome.
    pub outcome: &'a Outcome,
}

/// The register's answers for one outcome's installed plates, fetched before applying.
#[derive(Debug, Default)]
struct Lookups {
    approvals: HashMap<String, Vec<Uuid>>,
    designations: HashMap<(String, String), Vec<Uuid>>,
    devices: HashMap<(String, String), Uuid>,
    numbers: HashSet<String>,
}

impl Register for Lookups {
    fn by_approval(&self, a: &str) -> Vec<Uuid> {
        self.approvals.get(a).cloned().unwrap_or_default()
    }
    fn by_designation(&self, flag: &str, designation: &str) -> Vec<Uuid> {
        self.designations.get(&(flag.to_owned(), designation.to_owned())).cloned().unwrap_or_default()
    }
    fn device(&self, flag: &str, serial: &str) -> Option<Uuid> {
        self.devices.get(&(flag.to_owned(), serial.to_owned())).copied()
    }
    fn number_taken(&self, number: &str) -> bool {
        self.numbers.contains(number)
    }
}

async fn lookups(
    c: &mut PgConnection,
    lines: &[&OutcomeLine],
    default_flag: &HashMap<String, String>,
) -> Result<Lookups> {
    let mut l = Lookups::default();
    for line in lines {
        let Some(f) = &line.installed else { continue };
        let flag = f.manufacturer.clone().or_else(|| default_flag.get(&line.id).cloned()).unwrap_or_default();
        if let Some(a) = &f.approval {
            let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM bauart WHERE approval = $1 ORDER BY id")
                .bind(a)
                .fetch_all(&mut *c)
                .await?;
            l.approvals.insert(a.clone(), ids);
        }
        if let Some(m) = &f.model {
            let ids: Vec<Uuid> =
                sqlx::query_scalar("SELECT id FROM bauart WHERE flag = $1 AND designation = $2 ORDER BY id")
                    .bind(&flag)
                    .bind(m)
                    .fetch_all(&mut *c)
                    .await?;
            l.designations.insert((flag.clone(), m.clone()), ids);
        }
        if let Some(id) =
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM device WHERE flag = $1 AND serial = $2")
                .bind(&flag)
                .bind(&f.serial)
                .fetch_optional(&mut *c)
                .await?
        {
            l.devices.insert((flag.clone(), f.serial.clone()), id);
        }
        if let Some(n) = &f.number
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM device WHERE number = $1 AND disposed IS NULL)",
            )
            .bind(n)
            .fetch_one(&mut *c)
            .await?
        {
            l.numbers.insert(n.clone());
        }
    }
    Ok(l)
}

/// A line's requested device as the register knows it, with the line's place.
async fn requested(c: &mut PgConnection, reference: &str, line: &str) -> Result<Option<Requested>> {
    let row = sqlx::query(
        "SELECT l.device_id, d.serial, d.din, d.flag, l.place, l.building, \
            (SELECT f.body ->> 'marking' FROM fact f WHERE f.device_id = d.id AND f.kind = 'device-received' \
             ORDER BY f.recorded_at DESC LIMIT 1), l.role \
         FROM work_line l JOIN device d ON d.id = l.device_id WHERE l.reference = $1 AND l.line = $2",
    )
    .bind(reference)
    .bind(line)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.and_then(|r| {
        Some(Requested {
            device: r.get(0),
            serial: r.get(1),
            din: r.get(2),
            flag: r.get::<String, _>(3).trim().to_owned(),
            place: PlaceKey::parse(&r.get::<String, _>(4), "place").ok()?,
            building: r.get(5),
            marking: r.get(6),
            role: Role::from_code(&r.get::<String, _>(7))?,
        })
    }))
}

/// Record one line's facts, all or none, and store its notes. A refusal of the register
/// becomes a `not-recorded` note. Returns how many facts were new.
async fn apply_line(
    c: &mut PgConnection,
    reference: &str,
    line: &OutcomeLine,
    register: &Lookups,
    replace_notes: bool,
) -> Result<(usize, Vec<Note>)> {
    let Some(req) = requested(c, reference, &line.id).await? else { return Ok((0, Vec::new())) };
    let at: String = sqlx::query_scalar(
        "SELECT to_char(greatest(clock_timestamp(), last_recorded + interval '1 microsecond') AT TIME ZONE 'UTC', \
         'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM clock",
    )
    .fetch_one(&mut *c)
    .await?;
    let at: Timestamp =
        at.parse().map_err(|_| refused("clock", "at", "Die Uhr des Registers ist unlesbar."))?;
    let applied = work::apply(reference, &req, line, register, at);
    let ids: Vec<Uuid> = applied.facts.iter().map(|f| f.id).collect();
    let known: HashSet<Uuid> = sqlx::query_scalar("SELECT id FROM fact WHERE id = ANY($1)")
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .collect();
    let fresh: Vec<&Fact> = applied.facts.iter().filter(|f| !known.contains(&f.id)).collect();
    let mut notes = applied.notes;
    let mut recorded = 0;
    if !fresh.is_empty() {
        sqlx::query("SAVEPOINT work_line").execute(&mut *c).await?;
        let mut out = Outbox::record();
        let mut result = Ok(());
        for f in &fresh {
            match record_one(c, f, &mut out).await {
                Ok(new) => recorded += usize::from(new),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        if result.is_ok() {
            result = out.write(c).await;
        }
        match result {
            Ok(()) => {
                sqlx::query("RELEASE SAVEPOINT work_line").execute(&mut *c).await?;
            }
            Err(Error::Refused(r)) => {
                sqlx::query("ROLLBACK TO SAVEPOINT work_line").execute(&mut *c).await?;
                recorded = 0;
                notes.push(Note {
                    code: "not-recorded".into(),
                    text: work::sanitize(&format!("Das Register lehnt ab ({}): {}", r.code, r.message)),
                });
            }
            Err(e) => return Err(e),
        }
    }
    let notes_json = serde_json::to_string(&notes).unwrap_or_else(|_| "[]".into());
    // Notes: on a delivery, the codes not yet there are added and reopen the line; on a
    // retry, the line's notes are what applying it says now.
    sqlx::query(
        "UPDATE work_line SET state = $3, done_on = coalesce($4::date, done_on), \
            notes = CASE WHEN $6 THEN $5::jsonb ELSE notes || coalesce((SELECT jsonb_agg(n) FROM jsonb_array_elements($5::jsonb) n \
                WHERE NOT EXISTS (SELECT 1 FROM jsonb_array_elements(notes) o WHERE o ->> 'code' = n ->> 'code')), '[]') END, \
            settled_at = CASE WHEN $6 OR EXISTS (SELECT 1 FROM jsonb_array_elements($5::jsonb) n \
                WHERE NOT EXISTS (SELECT 1 FROM jsonb_array_elements(notes) o WHERE o ->> 'code' = n ->> 'code')) \
                THEN NULL ELSE settled_at END, \
            settled_by = CASE WHEN $6 OR EXISTS (SELECT 1 FROM jsonb_array_elements($5::jsonb) n \
                WHERE NOT EXISTS (SELECT 1 FROM jsonb_array_elements(notes) o WHERE o ->> 'code' = n ->> 'code')) \
                THEN NULL ELSE settled_by END, \
            noted_at = CASE WHEN $5::jsonb = '[]' AND $6 THEN NULL ELSE coalesce(noted_at, clock_timestamp()) END \
         WHERE reference = $1 AND line = $2",
    )
    .bind(reference)
    .bind(&line.id)
    .bind(line.state.as_str())
    .bind(line.done_on.map(|d| d.to_string()))
    .bind(&notes_json)
    .bind(replace_notes)
    .execute(&mut *c)
    .await?;
    Ok((recorded, notes))
}

impl Store {
    /// Apply a received outcome (SR-002, SR-003): kept once by (source, id); the request's
    /// state only forward; each line's facts all or none; notes for the rest.
    pub async fn apply_outcome(&self, r: &Received<'_>) -> Result<ApplyReport> {
        let o = r.outcome;
        let mut tx = self.pool().begin().await?;
        sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
        let Some(row) =
            sqlx::query("SELECT state, state_at::text FROM work_request WHERE reference = $1 FOR UPDATE")
                .bind(&o.client_reference)
                .fetch_optional(&mut *tx)
                .await?
        else {
            return Err(refused(
                "request-unknown",
                "client_reference",
                format!(
                    "Einen Auftrag „{}“ hat nameplate nicht gesendet.",
                    work::sanitize(&o.client_reference)
                ),
            ));
        };
        let current = State::parse(row.get(0)).unwrap_or(State::Ready);
        let current_at: Option<Timestamp> = row.get::<String, _>(1).parse().ok();
        let at = o.at.unwrap_or_else(Timestamp::now);
        let inserted = sqlx::query(
            "INSERT INTO work_event (source, id, reference, state, at, received_at, data, body_digest) \
             VALUES ($1, $2, $3, $4, $5::timestamptz, clock_timestamp(), $6::jsonb, $7) ON CONFLICT DO NOTHING",
        )
        .bind(r.source)
        .bind(r.id)
        .bind(&o.client_reference)
        .bind(o.state.as_str())
        .bind(at.to_string())
        .bind(o.kept().to_string())
        .bind(r.digest)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if inserted == 0 {
            return Ok(ApplyReport { duplicate: true, state: Some(current), ..ApplyReport::default() });
        }
        let sent_states = matches!(current, State::Ready | State::Sent);
        let mut report = ApplyReport::default();
        let mut state = current;
        // `sent` is nameplate's own: any outcome follows it, whatever its time.
        if current.yields_to(if sent_states { None } else { current_at }, o.state, at) {
            sqlx::query(
                "UPDATE work_request SET state = $2, state_at = $3::timestamptz, reason = $4, \
                 work_order = coalesce($5, work_order) WHERE reference = $1",
            )
            .bind(&o.client_reference)
            .bind(o.state.as_str())
            .bind(at.to_string())
            .bind(o.reason_text())
            .bind(o.work_order.as_ref().map(|w| work::sanitize(&w.id)))
            .execute(&mut *tx)
            .await?;
            state = o.state;
        }
        report.state = Some(state);
        let known: HashMap<String, String> = sqlx::query(
            "SELECT l.line, d.flag FROM work_line l JOIN device d ON d.id = l.device_id WHERE l.reference = $1",
        )
        .bind(&o.client_reference)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| (r.get::<String, _>(0), r.get::<String, _>(1).trim().to_owned()))
        .collect();
        let (lines, unknown): (Vec<&OutcomeLine>, Vec<&OutcomeLine>) =
            o.lines.iter().partition(|l| known.contains_key(&l.id));
        report.unknown_lines = unknown.iter().map(|l| work::sanitize(&l.id)).collect();
        let register = lookups(&mut tx, &lines, &known).await?;
        for line in lines {
            let (n, notes) = apply_line(&mut tx, &o.client_reference, line, &register, false).await?;
            report.recorded += n;
            report.notes.extend(notes.into_iter().map(|n| (line.id.clone(), n.code)));
        }
        tx.commit().await?;
        Ok(report)
    }

    /// Apply a line again from the newest outcome that completed it, after a person
    /// recorded what was missing; its notes become what applying it says now.
    pub async fn retry_line(&self, reference: &str, line: &str) -> Result<ApplyReport> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
        let data: Option<String> = sqlx::query_scalar(
            "SELECT data::text FROM work_event WHERE reference = $1 AND EXISTS \
             (SELECT 1 FROM jsonb_array_elements(data -> 'lines') x WHERE x ->> 'id' = $2 AND x ->> 'state' = 'completed') \
             ORDER BY at DESC, received_at DESC LIMIT 1",
        )
        .bind(reference)
        .bind(line)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(data) = data else {
            return Err(refused(
                "line-not-completed",
                "line",
                "Für diese Zeile hat das Feld noch keine Erledigung gemeldet.",
            ));
        };
        let o: Outcome = serde_json::from_str(&data).map_err(|_| {
            refused("outcome-unreadable", "line", "Die gespeicherte Rückmeldung ist unlesbar.")
        })?;
        let Some(l) = o.lines.iter().find(|x| x.id == line) else {
            return Err(refused("line-unknown", "line", "Diese Zeile hat der Auftrag nicht."));
        };
        let flags: HashMap<String, String> = sqlx::query(
            "SELECT l.line, d.flag FROM work_line l JOIN device d ON d.id = l.device_id WHERE l.reference = $1",
        )
        .bind(reference)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| (r.get::<String, _>(0), r.get::<String, _>(1).trim().to_owned()))
        .collect();
        let register = lookups(&mut tx, &[l], &flags).await?;
        let (recorded, notes) = apply_line(&mut tx, reference, l, &register, true).await?;
        tx.commit().await?;
        Ok(ApplyReport {
            recorded,
            notes: notes.into_iter().map(|n| (line.to_owned(), n.code)).collect(),
            ..ApplyReport::default()
        })
    }

    /// A person ends a line's notes, with their handle (or a signed-in caller's `sub`).
    pub async fn settle_line(&self, reference: &str, line: &str, by: &str) -> Result<()> {
        let by = by.trim();
        if by.is_empty() || by.chars().count() > 64 || by.chars().any(char::is_control) {
            return Err(refused("sign-invalid", "by", "Wer erledigt: 1 bis 64 Zeichen, ohne Steuerzeichen."));
        }
        let n = sqlx::query(
            "UPDATE work_line SET settled_at = clock_timestamp(), settled_by = $3 \
             WHERE reference = $1 AND line = $2 AND notes <> '[]' AND settled_at IS NULL",
        )
        .bind(reference)
        .bind(line)
        .bind(by)
        .execute(self.pool())
        .await?
        .rows_affected();
        if n == 0 {
            return Err(refused("line-nothing-open", "line", "Diese Zeile hat keine offenen Hinweise."));
        }
        Ok(())
    }
}
