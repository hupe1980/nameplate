//! Pläne in PostgreSQL: drafts, the commit that freezes a schedule, the withdrawal beside
//! it, and progress read from the facts recorded since.
//!
//! The schedule is the pure core's ([`nameplate_core::plan::schedule`]); this module only
//! fetches a scope's members and stores what a commit froze. A plan is nameplate's own work
//! product, never a fact: drafts change freely, a committed plan never changes, and
//! the schema's trigger refuses anything else (SR-002 of 005).

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::plan::{self, MAX_MEMBERS, Member, Month, PlanError, PlanSettings, Reason, Schedule};
use nameplate_core::query::{Planned, Query};
use sqlx::{PgConnection, Row as _};
use std::collections::HashMap;
use uuid::Uuid;

use crate::store::{Error, Result, Store};

/// The kinds of fact that finish a member's visit: it was exchanged, verified again, or
/// left the books.
pub const DONE_KINDS: &str = "('removed', 'eichung', 'retired', 'disposed')";

/// `fin`: per device, its newest fact of a [`DONE_KINDS`] kind recorded since `since` (a
/// bound `timestamptz`, the first commit). A member is done when its device's `fin` is no
/// older than its plan's commit. Read through `fact_recorded`, so only facts since then count.
pub(crate) fn fin_cte(since: &str) -> String {
    format!(
        "fin AS MATERIALIZED (SELECT device_id, max(recorded_at) AS at FROM fact \
         WHERE recorded_at >= {since}::timestamptz AND kind IN {DONE_KINDS} AND device_id IS NOT NULL \
         GROUP BY device_id)"
    )
}

/// `fin`, then `nv`: per device, its next open visit in a committed plan (month, commit
/// time), in [`nameplate_core::query::Entry::next_visit`]'s order. As hash joins, so a
/// summary over every member reads each table once.
/// `only`, a bound `uuid[]`, restricts `nv` to those devices.
pub(crate) fn next_visit_ctes(since: &str, only: Option<&str>) -> String {
    let only = only.map(|o| format!(" AND pm.device_id = ANY({o}::uuid[])")).unwrap_or_default();
    format!(
        "{}, nv AS MATERIALIZED (SELECT DISTINCT ON (pm.device_id) pm.device_id, pv.month, pp.committed_at \
         FROM plan_member pm JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
         JOIN plan_visit pv ON pv.plan_id = pm.plan_id AND pv.n = pm.visit \
         LEFT JOIN fin ON fin.device_id = pm.device_id \
         WHERE (fin.at IS NULL OR fin.at < pp.committed_at){only} \
         ORDER BY pm.device_id, pv.month NULLS LAST, pp.number)",
        fin_cte(since)
    )
}

/// When the first committed plan was committed: no earlier fact finishes a visit.
pub(crate) async fn first_commit(c: &mut PgConnection) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT min(committed_at)::text FROM plan WHERE state = 'committed'")
        .fetch_one(c)
        .await?)
}

/// Where a plan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanState {
    /// Settings only; changed and deleted freely.
    Draft,
    /// Frozen into visits.
    Committed,
    /// Committed, then withdrawn.
    Withdrawn,
}

impl PlanState {
    /// The stable code.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Committed => "committed",
            Self::Withdrawn => "withdrawn",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "committed" => Self::Committed,
            "withdrawn" => Self::Withdrawn,
            _ => Self::Draft,
        }
    }
}

/// A plan as stored.
#[derive(Debug, Clone)]
pub struct StoredPlan {
    /// Its id.
    pub id: Uuid,
    /// Its number, from the commit on.
    pub number: Option<i32>,
    /// What the planner stated.
    pub settings: PlanSettings,
    /// Where it stands.
    pub state: PlanState,
    /// When its settings last changed.
    pub changed_at: Timestamp,
    /// When and by whom it was committed.
    pub committed: Option<(Timestamp, String)>,
    /// When, by whom and why it was withdrawn.
    pub withdrawn: Option<(Timestamp, String, String)>,
}

impl StoredPlan {
    /// `P-<n>` once committed.
    pub fn label(&self) -> Option<String> {
        self.number.map(|n| format!("P-{n}"))
    }
}

/// One plan of the list, with its progress when committed.
#[derive(Debug, Clone)]
pub struct PlanLine {
    /// The plan.
    pub plan: StoredPlan,
    /// Members, visits and done visits, when committed or withdrawn.
    pub counts: Option<(u32, u32, u32)>,
}

/// A committed visit and how far it is.
#[derive(Debug, Clone)]
pub struct VisitState {
    /// 1-based in schedule order.
    pub n: i32,
    /// Its month; none when it did not fit.
    pub month: Option<Month>,
    /// `building:<key>` or the place key.
    pub key: String,
    /// The earliest member deadline.
    pub deadline: Option<Date>,
    /// Members.
    pub devices: u32,
    /// Members done.
    pub done_devices: u32,
    /// When the last member was done, once all are.
    pub done_at: Option<Timestamp>,
}

/// A member of a committed visit.
#[derive(Debug, Clone)]
pub struct MemberState {
    /// The visit.
    pub visit: i32,
    /// The device.
    pub device: Uuid,
    /// Its number.
    pub number: String,
    /// Its deadline at the commit.
    pub deadline: Option<Date>,
    /// When a fact finished it.
    pub done_at: Option<Timestamp>,
}

fn refused(code: &'static str, field: &str, message: impl Into<String>) -> Error {
    Error::Refused(Refusal::new(code, field, message.into()))
}

/// A plan refusal as the store's.
pub fn plan_refused(e: PlanError) -> Error {
    Error::Refused(Refusal::new(e.code, e.field, e.message))
}

fn ts(s: Option<String>) -> Option<Timestamp> {
    s.and_then(|s| s.parse().ok())
}

fn day(s: Option<String>) -> Option<Date> {
    s.and_then(|s| s.parse().ok())
}

const PLAN_COLUMNS: &str = "SELECT id, number, title, reason, scope, start::text, capacity, compare, bundle, \
     target::text, notice::text, state, changed_at::text, committed_at::text, committed_by, \
     withdrawn_at::text, withdrawn_by, withdrawn_why FROM plan";

fn stored(r: &sqlx::postgres::PgRow) -> StoredPlan {
    let start: Date = r.get::<String, _>(5).parse().unwrap_or_default();
    StoredPlan {
        id: r.get(0),
        number: r.get(1),
        settings: PlanSettings {
            title: r.get(2),
            reason: Reason::parse(r.get(3)).unwrap_or(Reason::Turnuswechsel),
            scope: r.get(4),
            start: Month::of(start),
            capacity: u32::try_from(r.get::<i32, _>(6)).unwrap_or(1),
            compare: r.get::<Option<i32>, _>(7).and_then(|c| u32::try_from(c).ok()),
            bundle: r.get(8),
            target: day(r.get(9)),
            notice: day(r.get(10)),
        },
        state: PlanState::parse(r.get(11)),
        changed_at: ts(r.get(12)).unwrap_or(Timestamp::UNIX_EPOCH),
        committed: ts(r.get(13)).zip(r.get::<Option<String>, _>(14)),
        withdrawn: match (ts(r.get(15)), r.get::<Option<String>, _>(16), r.get::<Option<String>, _>(17)) {
            (Some(a), Some(b), Some(w)) => Some((a, b, w)),
            _ => None,
        },
    }
}

/// A plan's id or its number (`P-12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanRef {
    /// By id.
    Id(Uuid),
    /// By number.
    Number(i32),
}

impl PlanRef {
    /// Read `0190…` or `P-12` (case-insensitive).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(n) = s.strip_prefix("P-").or_else(|| s.strip_prefix("p-")) {
            return n.parse().ok().filter(|n| *n > 0).map(Self::Number);
        }
        s.parse().ok().map(Self::Id)
    }
}

impl Store {
    /// The devices a scope names that are installed on `on`, with place, building and due
    /// day: a plan's members. At most one more than a plan holds, so the caller can refuse.
    pub async fn plan_members(&self, scope: &Query, on: Date) -> Result<Vec<Member>> {
        let mut tx = self.reading().await?;
        let m = crate::find::members(&mut tx, scope, on, MAX_MEMBERS + 1).await?;
        tx.commit().await?;
        Ok(m)
    }

    /// A draft's or a preview's schedule on `on`: its scope's members, scheduled.
    pub async fn preview_plan(&self, settings: PlanSettings, on: Date) -> Result<(PlanSettings, Schedule)> {
        let (settings, query) = settings.validate().map_err(plan_refused)?;
        let members = self.plan_members(&query, on).await?;
        let s = plan::schedule(&settings, &members).map_err(plan_refused)?;
        Ok((settings, s))
    }

    /// Every plan: drafts first, then committed by number descending, then withdrawn.
    pub async fn plans(&self) -> Result<Vec<PlanLine>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{PLAN_COLUMNS} ORDER BY CASE state WHEN 'draft' THEN 0 WHEN 'committed' THEN 1 ELSE 2 END, \
             number DESC NULLS FIRST, changed_at DESC"
        )))
        .fetch_all(self.pool())
        .await?;
        let mut c = self.pool().acquire().await?;
        let since = first_commit(&mut c).await?;
        let counts: std::collections::HashMap<Uuid, (u32, u32, u32)> = sqlx::query(sqlx::AssertSqlSafe(format!(
            "WITH {}, m AS (SELECT m.plan_id, m.visit, coalesce(fin.at >= p.committed_at, false) AS done \
               FROM plan_member m JOIN plan p ON p.id = m.plan_id LEFT JOIN fin ON fin.device_id = m.device_id), \
             v AS (SELECT plan_id, visit, count(*) AS devices, bool_and(done) AS done FROM m GROUP BY plan_id, visit) \
             SELECT plan_id, sum(devices)::int8, count(*), count(*) FILTER (WHERE done) FROM v GROUP BY plan_id",
            fin_cte("$1")
        )))
        .bind(since)
        .fetch_all(&mut *c)
        .await?
        .iter()
        .map(|r| {
            let n = |i| u32::try_from(r.get::<i64, _>(i)).unwrap_or(0);
            (r.get(0), (n(1), n(2), n(3)))
        })
        .collect();
        Ok(rows
            .iter()
            .map(stored)
            .map(|plan| PlanLine { counts: counts.get(&plan.id).copied(), plan })
            .collect())
    }

    /// One plan.
    pub async fn plan(&self, r: PlanRef) -> Result<Option<StoredPlan>> {
        let q = match r {
            PlanRef::Id(id) => {
                sqlx::query(sqlx::AssertSqlSafe(format!("{PLAN_COLUMNS} WHERE id = $1"))).bind(id)
            }
            PlanRef::Number(n) => {
                sqlx::query(sqlx::AssertSqlSafe(format!("{PLAN_COLUMNS} WHERE number = $1"))).bind(n)
            }
        };
        Ok(q.fetch_optional(self.pool()).await?.as_ref().map(stored))
    }

    /// Save a draft: a new one without `id`, else change the draft `id`.
    pub async fn save_plan(&self, id: Option<Uuid>, settings: PlanSettings) -> Result<StoredPlan> {
        let (s, _) = settings.validate().map_err(plan_refused)?;
        let id = id.unwrap_or_else(Uuid::now_v7);
        let mut tx = self.pool().begin().await?;
        let state: Option<String> = sqlx::query_scalar("SELECT state FROM plan WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        if state.as_deref().is_some_and(|s| s != "draft") {
            return Err(committed());
        }
        sqlx::query(
            "INSERT INTO plan (id, title, reason, scope, start, capacity, compare, bundle, target, notice, state, changed_at) \
             VALUES ($1, $2, $3, $4, $5::date, $6, $7, $8, $9::date, $10::date, 'draft', clock_timestamp()) \
             ON CONFLICT (id) DO UPDATE SET title = EXCLUDED.title, reason = EXCLUDED.reason, scope = EXCLUDED.scope, \
             start = EXCLUDED.start, capacity = EXCLUDED.capacity, compare = EXCLUDED.compare, bundle = EXCLUDED.bundle, \
             target = EXCLUDED.target, notice = EXCLUDED.notice, changed_at = EXCLUDED.changed_at",
        )
        .bind(id)
        .bind(&s.title)
        .bind(s.reason.as_str())
        .bind(&s.scope)
        .bind(s.start.first().to_string())
        .bind(i32::try_from(s.capacity).unwrap_or(i32::MAX))
        .bind(s.compare.and_then(|c| i32::try_from(c).ok()))
        .bind(s.bundle)
        .bind(s.target.map(|d| d.to_string()))
        .bind(s.notice.map(|d| d.to_string()))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.plan(PlanRef::Id(id)).await?.ok_or_else(unknown)
    }

    /// Delete a draft.
    pub async fn delete_plan(&self, r: PlanRef) -> Result<()> {
        let plan = self.plan(r).await?.ok_or_else(unknown)?;
        if plan.state != PlanState::Draft {
            return Err(committed());
        }
        sqlx::query("DELETE FROM plan WHERE id = $1 AND state = 'draft'")
            .bind(plan.id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Commit a draft on `today`: its schedule frozen into visits and members, with its
    /// number, the sign and the time, in one transaction. The commit's time is after every
    /// fact recorded before it; a fact recorded later with an earlier record time (a
    /// back-dated write) does not count towards the progress.
    pub async fn commit_plan(&self, r: PlanRef, by: &str, today: Date) -> Result<StoredPlan> {
        let by = plan::sign(by).map_err(plan_refused)?;
        let mut tx = self.pool().begin().await?;
        sqlx::query("SELECT set_config('statement_timeout', $1, true)")
            .bind((self.read_timeout_ms.saturating_mul(3)).to_string())
            .execute(&mut *tx)
            .await?;
        let row = match r {
            PlanRef::Id(id) => {
                sqlx::query(sqlx::AssertSqlSafe(format!("{PLAN_COLUMNS} WHERE id = $1 FOR UPDATE"))).bind(id)
            }
            PlanRef::Number(n) => {
                sqlx::query(sqlx::AssertSqlSafe(format!("{PLAN_COLUMNS} WHERE number = $1 FOR UPDATE")))
                    .bind(n)
            }
        }
        .fetch_optional(&mut *tx)
        .await?;
        let plan = row.as_ref().map(stored).ok_or_else(unknown)?;
        if plan.state != PlanState::Draft {
            return Err(committed());
        }
        if plan.settings.start < Month::of(today) {
            return Err(refused(
                "plan-start-past",
                "start",
                format!(
                    "Der Plan beginnt im {}; das ist vorbei. Leg den Beginn auf {} oder später.",
                    plan.settings.start.label(),
                    Month::of(today).label()
                ),
            ));
        }
        let (settings, query) = plan.settings.clone().validate().map_err(plan_refused)?;
        // Under the writers' lock, before the register is read: every Frist moved after this
        // read carries a `due_moved` later than the commit, so `plan-late` can tell.
        sqlx::query("SELECT 1 FROM clock FOR SHARE").execute(&mut *tx).await?;
        let members = crate::find::members(&mut tx, &query, today, MAX_MEMBERS + 1).await?;
        let schedule = plan::schedule(&settings, &members).map_err(plan_refused)?;
        if members.is_empty() {
            return Err(refused(
                "plan-empty",
                "scope",
                "Die Abfrage trifft heute kein eingebautes Gerät; ein leerer Plan wird nicht festgeschrieben.",
            ));
        }
        freeze(&mut tx, plan.id, &members, &schedule).await?;
        // The number first: the work requests' references carry it (spec 008).
        let number: i32 =
            sqlx::query_scalar("SELECT nextval('plan_number')::int4").fetch_one(&mut *tx).await?;
        crate::work::freeze(
            &mut tx,
            plan.id,
            u32::try_from(number).unwrap_or(0),
            &settings,
            &members,
            &schedule,
        )
        .await?;
        sqlx::query(
            "WITH t AS (SELECT greatest(clock_timestamp(), last_recorded + interval '1 microsecond') AS at FROM clock) \
             UPDATE plan SET state = 'committed', number = $3, \
             committed_at = (SELECT at FROM t), committed_by = $2 WHERE id = $1",
        )
        .bind(plan.id)
        .bind(&by)
        .bind(number)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        // A commit can add a quarter of a million members at once: tell the planner now, not
        // when autovacuum gets round to it, or `plan:` and the Befunde plan for a few hundred.
        sqlx::query("ANALYZE plan, plan_visit, plan_member, work_request, work_line")
            .execute(self.pool())
            .await?;
        self.plan(PlanRef::Id(plan.id)).await?.ok_or_else(unknown)
    }

    /// Withdraw a committed plan, with sign and reason. Its visits stay as they were.
    pub async fn withdraw_plan(&self, r: PlanRef, by: &str, why: &str) -> Result<StoredPlan> {
        let by = plan::sign(by).map_err(plan_refused)?;
        let why = plan::why(why).map_err(plan_refused)?;
        let plan = self.plan(r).await?.ok_or_else(unknown)?;
        if plan.state != PlanState::Committed {
            return Err(refused(
                "plan-not-committed",
                "state",
                "Nur ein festgeschriebener Plan kann zurückgezogen werden.",
            ));
        }
        let mut tx = self.pool().begin().await?;
        let n = sqlx::query(
            "UPDATE plan SET state = 'withdrawn', withdrawn_at = clock_timestamp(), withdrawn_by = $2, withdrawn_why = $3 \
             WHERE id = $1 AND state = 'committed'",
        )
        .bind(plan.id)
        .bind(&by)
        .bind(&why)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(refused("plan-not-committed", "state", "Der Plan wurde eben schon zurückgezogen."));
        }
        crate::work::withdraw(&mut tx, plan.id).await?;
        tx.commit().await?;
        self.plan(PlanRef::Id(plan.id)).await?.ok_or_else(unknown)
    }

    /// A committed plan's visits with how far each is, in schedule order.
    pub async fn plan_visits(&self, id: Uuid) -> Result<Vec<VisitState>> {
        // The commit time, bound, so the facts since are read by their index.
        let since: Option<String> = sqlx::query_scalar("SELECT committed_at::text FROM plan WHERE id = $1")
            .bind(id)
            .fetch_optional(self.pool())
            .await?
            .flatten();
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "WITH d AS MATERIALIZED (SELECT device_id, min(recorded_at) AS at FROM fact \
                 WHERE recorded_at >= $2::timestamptz AND kind IN {DONE_KINDS} AND device_id IS NOT NULL GROUP BY device_id), \
             m AS (SELECT m.visit, d.at AS done_at FROM plan_member m LEFT JOIN d ON d.device_id = m.device_id \
                   WHERE m.plan_id = $1) \
             SELECT v.n, v.month::text, v.key, v.deadline::text, count(*), count(m.done_at), \
                    CASE WHEN count(m.done_at) = count(*) THEN max(m.done_at)::text END \
             FROM plan_visit v JOIN m ON m.visit = v.n WHERE v.plan_id = $1 \
             GROUP BY v.plan_id, v.n ORDER BY v.n"
        )))
        .bind(id)
        .bind(since)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|r| VisitState {
                n: r.get(0),
                month: day(r.get(1)).map(Month::of),
                key: r.get(2),
                deadline: day(r.get(3)),
                devices: u32::try_from(r.get::<i64, _>(4)).unwrap_or(0),
                done_devices: u32::try_from(r.get::<i64, _>(5)).unwrap_or(0),
                done_at: ts(r.get(6)),
            })
            .collect())
    }

    /// The members of some visits of a committed plan.
    pub async fn plan_members_of(&self, id: Uuid, visits: &[i32]) -> Result<Vec<MemberState>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT m.visit, m.device_id, coalesce(d.number, ''), m.deadline::text, \
                    (SELECT min(x.recorded_at)::text FROM fact x WHERE x.device_id = m.device_id \
                     AND x.recorded_at >= p.committed_at AND x.kind IN {DONE_KINDS}) \
             FROM plan_member m JOIN plan p ON p.id = m.plan_id LEFT JOIN device d ON d.id = m.device_id \
             WHERE m.plan_id = $1 AND m.visit = ANY($2) ORDER BY m.visit, d.number"
        )))
        .bind(id)
        .bind(visits)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|r| MemberState {
                visit: r.get(0),
                device: r.get(1),
                number: r.get(2),
                deadline: day(r.get(3)),
                done_at: ts(r.get(4)),
            })
            .collect())
    }
}

/// A device's visit in a committed plan, with the plan's title.
#[derive(Debug, Clone)]
pub struct DevicePlan {
    /// The visit.
    pub planned: Planned,
    /// The plan.
    pub id: Uuid,
    /// Its title.
    pub title: String,
    /// The visit's key.
    pub key: String,
}

impl Store {
    /// A device's visits in committed plans, by plan number.
    pub async fn device_plans(&self, device: Uuid) -> Result<Vec<DevicePlan>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT pp.number, pv.month::text, \
                    EXISTS (SELECT 1 FROM fact x WHERE x.device_id = pm.device_id AND x.recorded_at >= pp.committed_at \
                            AND x.kind IN {DONE_KINDS}), \
                    (pp.committed_at AT TIME ZONE 'Europe/Berlin')::date::text, pp.id, pp.title, pv.key \
             FROM plan_member pm JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
             JOIN plan_visit pv ON pv.plan_id = pm.plan_id AND pv.n = pm.visit \
             WHERE pm.device_id = $1 ORDER BY pp.number"
        )))
        .bind(device)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                Some(DevicePlan {
                    planned: Planned {
                        plan: u32::try_from(r.get::<i32, _>(0)).ok()?,
                        month: day(r.get(1)).map(Month::of),
                        done: r.get(2),
                        committed: day(r.get(3))?,
                    },
                    id: r.get(4),
                    title: r.get(5),
                    key: r.get(6),
                })
            })
            .collect())
    }

    /// Devices on the books with an open visit in a committed plan: overdue on `on`, and
    /// by the year they fall due through `until_year`.
    pub async fn planned_by_year(&self, on: Date, until_year: i16) -> Result<(u64, HashMap<i16, u64>)> {
        let mut c = self.pool().acquire().await?;
        let Some(since) = first_commit(&mut c).await? else {
            return Ok((0, HashMap::new()));
        };
        // Each open member's Frist as it was at the commit, unless it moved since: then the
        // register's. Reads the members and the few moved Fristen, not a join over the register.
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "WITH {}, open AS (SELECT pm.device_id, min(pm.due) AS due, min(pp.committed_at) AS committed_at \
               FROM plan_member pm JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
               LEFT JOIN fin ON fin.device_id = pm.device_id \
               WHERE fin.at IS NULL OR fin.at < pp.committed_at GROUP BY pm.device_id), \
             moved AS (SELECT device_id, due, on_books, due_moved FROM frist WHERE due_moved >= $3::timestamptz), \
             now AS (SELECT CASE WHEN m.device_id IS NULL THEN o.due ELSE m.due END AS due \
               FROM open o LEFT JOIN moved m ON m.device_id = o.device_id AND m.due_moved >= o.committed_at \
               WHERE m.device_id IS NULL OR m.on_books) \
             SELECT CASE WHEN due < $1::date THEN NULL ELSE extract(year FROM due)::int2 END, count(*) \
             FROM now WHERE due <= make_date($2, 12, 31) GROUP BY 1",
            fin_cte("$3")
        )))
        .bind(on.to_string())
        .bind(i32::from(until_year))
        .bind(since)
        .fetch_all(&mut *c)
        .await?;
        let mut overdue = 0;
        let mut by = HashMap::new();
        for r in rows {
            let n = u64::try_from(r.get::<i64, _>(1)).unwrap_or(0);
            match r.get::<Option<i16>, _>(0) {
                None => overdue += n,
                Some(y) => {
                    by.insert(y, n);
                }
            }
        }
        Ok((overdue, by))
    }
}

/// Write a schedule's visits and members into the draft `id` (before its state turns).
async fn freeze(c: &mut PgConnection, id: Uuid, members: &[Member], s: &Schedule) -> Result<()> {
    let (mut ns, mut months, mut keys, mut deadlines) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut visits, mut devices, mut member_deadlines, mut dues) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (n, v) in s.visits.iter().enumerate() {
        let n = i32::try_from(n + 1).unwrap_or(i32::MAX);
        ns.push(n);
        months.push(v.month.map(|m| m.first().to_string()));
        keys.push(v.key.clone());
        deadlines.push(v.deadline.map(|d| d.to_string()));
        for (i, deadline) in &v.members {
            visits.push(n);
            devices.push(members[*i].device);
            member_deadlines.push(deadline.map(|d| d.to_string()));
            dues.push(members[*i].due.map(|d| d.to_string()));
        }
    }
    sqlx::query(
        "INSERT INTO plan_visit (plan_id, n, month, key, deadline) \
         SELECT $1, n, m::date, k, d::date FROM unnest($2::int4[], $3::text[], $4::text[], $5::text[]) AS t (n, m, k, d)",
    )
    .bind(id)
    .bind(&ns)
    .bind(&months)
    .bind(&keys)
    .bind(&deadlines)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO plan_member (plan_id, visit, device_id, deadline, due) \
         SELECT $1, v, d, l::date, f::date FROM unnest($2::int4[], $3::uuid[], $4::text[], $5::text[]) AS t (v, d, l, f)",
    )
    .bind(id)
    .bind(&visits)
    .bind(&devices)
    .bind(&member_deadlines)
    .bind(&dues)
    .execute(&mut *c)
    .await?;
    Ok(())
}

fn unknown() -> Error {
    refused("plan-unknown", "id", "Diesen Plan gibt es nicht.")
}

fn committed() -> Error {
    refused(
        "plan-committed",
        "state",
        "Der Plan ist festgeschrieben und wird nicht mehr geändert. Zieh ihn zurück und leg einen neuen an.",
    )
}
