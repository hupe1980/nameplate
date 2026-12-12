//! Queries and Befunde in SQL: the store's twin of [`nameplate_core::query`] and
//! [`nameplate_core::finding`].
//!
//! The pure core says what a query and a check mean; this module says it again in SQL so
//! that 1M devices are filtered, counted and paged in the database. The parity test
//! (`tests/query.rs`) holds the two to the same answer. Keys and columns come from a
//! closed set; every value a person typed reaches the database as a bound parameter, and a
//! value in a pattern has `%`, `_` and `\` escaped. A list runs read-only, with a statement
//! timeout.

use std::fmt::Write as _;

use jiff::civil::Date;
use nameplate_core::finding::{CERTIFICATE_LEAD_DAYS, Check, SILENT_DAYS, lead_end};
use nameplate_core::import::ErpFrist;
use nameplate_core::lose::LotId;
use nameplate_core::query::{Entry, GatewayOps, Key, Planned, Query, Sparte, Term, Value};
use nameplate_core::register::frist::{Gap, Status};
use nameplate_core::register::ids::Role;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, QueryBuilder, Row as _};
use uuid::Uuid;

use crate::store::{Result, Store};

/// Plan every statement for its own values. The same statement text serves `frist:2030`
/// and `befund:überfällig`; a generic plan guesses one Stichtag's installations at a
/// thousandth of what they are and walks a million rows by index.
const CUSTOM: &str = "SET LOCAL plan_cache_mode = force_custom_plan";

/// No JIT: it compiles for about 50 ms per statement, more than it saves on lists and
/// summaries that read at most a few hundred thousand rows.
const NO_JIT: &str = "SET LOCAL jit = off";

/// The tables a statement joins to `frist f`; `k` holds the Stichtag and the last day
/// `due-soon` covers, bound once per statement. A count joins only what its terms read.
#[derive(Debug, Clone, Copy, Default)]
#[expect(clippy::struct_excessive_bools, reason = "independent joins, any combination is valid")]
struct Joins {
    device: bool,
    bauart: bool,
    installation: bool,
    place: bool,
    claim: bool,
    gateway: bool,
}

impl Joins {
    const ALL: Self =
        Self { device: true, bauart: true, installation: true, place: true, claim: true, gateway: true };

    /// What a query's terms read.
    fn of(q: &Query) -> Self {
        let mut j = Self::default();
        for t in &q.terms {
            match t.key {
                Key::Frist | Key::Status | Key::Plan => {}
                Key::Ist => j.installation = true,
                Key::Platz => {
                    j.installation = true;
                    j.place = true;
                }
                Key::Sparte | Key::Zeile | Key::Hersteller | Key::Bauart => j.bauart = true,
                Key::Los => {
                    j.bauart = true;
                    j.installation = true;
                }
                Key::Nummer => j.device = true,
                Key::Befund => {
                    for v in &t.values {
                        match v {
                            Value::Befund(
                                Check::ExpiredInstalled
                                | Check::EndedEarlyInstalled
                                | Check::DueSoon
                                | Check::ExpiredInStock,
                            ) => {
                                j.installation = true;
                            }
                            Value::Befund(Check::ErpDiffers) => j.claim = true,
                            Value::Befund(c) if c.is_gateway() => j.gateway = true,
                            _ => {}
                        }
                    }
                }
            }
        }
        j
    }

    fn sql(self) -> String {
        format!(" FROM k CROSS JOIN frist f{}", self.rest())
    }

    /// The joins after `frist f`, and the filter on the books.
    fn rest(self) -> String {
        let mut s = String::new();
        if self.device {
            s.push_str(" JOIN device d ON d.id = f.device_id");
        }
        if self.bauart {
            s.push_str(" JOIN bauart b ON b.id = f.bauart_id");
        }
        if self.installation {
            s.push_str(
                " LEFT JOIN installation i ON i.device_id = f.device_id AND upper_inf(i.recorded) \
                 AND i.valid @> k.on_day",
            );
        }
        if self.place {
            s.push_str(" LEFT JOIN place p ON p.id = i.place_id");
        }
        if self.claim {
            s.push_str(
                " LEFT JOIN erp_claim c ON c.device_id = f.device_id LEFT JOIN import m ON m.id = c.import_id",
            );
        }
        if self.gateway {
            s.push_str(GATEWAY_JOIN);
        }
        s.push_str(" WHERE f.on_books");
        s
    }
}

/// The devices any check can hold for, as index ranges: due by the end of the lead (an
/// overdue or soon-due Frist), an early end or a gap at all (time travel can put an early
/// end after the Stichtag), or a claim of the ERP. A superset of every check's devices,
/// joined as a set so the planner sees its size; the lead's end is bound, not read from `k`,
/// so the first range is an index range.
fn candidates(qb: &mut QueryBuilder<Postgres>, on: Date, late: &[Uuid]) {
    qb.push(
        " FROM k CROSS JOIN (SELECT device_id FROM frist WHERE on_books AND coalesce(due, 'infinity'::date) <= ",
    );
    qb.push_bind(lead_end(on).to_string()).push(
        "::date UNION SELECT device_id FROM frist WHERE on_books AND (ended_early_on IS NOT NULL OR gap IN ('no-basis', 'no-start')) \
         UNION SELECT device_id FROM erp_claim \
         UNION SELECT device_id FROM work_line WHERE notes <> '[]' AND settled_at IS NULL \
         UNION SELECT dg.id FROM gateway_state gs JOIN device dg ON dg.din = gs.identification WHERE gs.active \
         UNION SELECT unnest(",
    );
    qb.push_bind(late.to_vec()).push(
        "::uuid[])) AS w JOIN frist f ON f.device_id = w.device_id LEFT JOIN nv ON nv.device_id = f.device_id",
    );
}

/// The latest state imsys reported for `f`'s device as a gateway, as `g`; only an active one:
/// a gateway imsys retired gives no operating Befund.
const GATEWAY_JOIN: &str = " LEFT JOIN LATERAL (SELECT gs.* FROM device dg JOIN gateway_state gs ON gs.identification = dg.din \
     WHERE dg.id = f.device_id AND gs.active ORDER BY gs.event_time DESC LIMIT 1) g ON true";

/// `g` hears a meter the register has installed on the Stichtag at another building than
/// the gateway, or at another place when either has no building.
macro_rules! foreign_meter {
    () => {
        "EXISTS (SELECT 1 FROM gateway_meter gm \
         JOIN device dm ON dm.flag = gm.flag AND dm.serial = gm.serial \
         JOIN installation im ON im.device_id = dm.id AND upper_inf(im.recorded) AND im.valid @> k.on_day \
         JOIN place pm ON pm.id = im.place_id \
         JOIN installation ig ON ig.device_id = f.device_id AND upper_inf(ig.recorded) AND ig.valid @> k.on_day \
         JOIN place pg ON pg.id = ig.place_id \
         WHERE gm.recipient = g.recipient AND pm.id <> pg.id \
         AND (pm.building IS NULL OR pg.building IS NULL OR pm.building <> pg.building))"
    };
}
const FOREIGN_METER: &str = foreign_meter!();

/// The gateways imsys operates that no device carries: how many, since when, the oldest three.
const UNKNOWN: &str = "WITH u AS (SELECT identification, received_at FROM gateway_state g WHERE g.active \
     AND NOT EXISTS (SELECT 1 FROM device d WHERE d.din = g.identification)) \
     SELECT count(*), (min(received_at) AT TIME ZONE 'Europe/Berlin')::date::text, \
     ARRAY(SELECT identification FROM u ORDER BY received_at, identification LIMIT 3) FROM u";

/// The day a gateway's certificate ends, in Berlin.
const CERT: &str = "(g.certificate_expires AT TIME ZONE 'Europe/Berlin')::date";
/// The day imsys last reached it, in Berlin.
const CONTACT: &str = "(g.last_contact AT TIME ZONE 'Europe/Berlin')::date";

const COLUMNS: &str = concat!(
    "SELECT f.device_id, d.number, d.serial, b.flag::text, b.designation, b.row, b.id, \
     coalesce(p.melo, p.site), d.received::text, f.due::text, f.ended_early_on::text, \
     coalesce(f.usable_through, f.last_day)::text, f.gap, c.day::text, c.year, \
     (m.committed_at AT TIME ZONE 'Europe/Berlin')::date::text, i.role, f.last_day::text, f.extended, \
     (SELECT (min(wl.noted_at) AT TIME ZONE 'Europe/Berlin')::date::text FROM work_line wl \
      WHERE wl.device_id = f.device_id AND wl.notes <> '[]' AND wl.settled_at IS NULL), \
     (g.certificate_expires AT TIME ZONE 'Europe/Berlin')::date::text, \
     (g.last_contact AT TIME ZONE 'Europe/Berlin')::date::text, \
     CASE WHEN g.recipient IS NOT NULL AND ",
    foreign_meter!(),
    " THEN (g.received_at AT TIME ZONE 'Europe/Berlin')::date::text END"
);

/// A line of a field outcome with notes no person has settled (the Befund `auftrag`).
const OPEN_NOTE: &str = "EXISTS (SELECT 1 FROM work_line wl WHERE wl.device_id = f.device_id AND wl.notes <> '[]' AND wl.settled_at IS NULL)";

const LAST: &str = "coalesce(f.usable_through, f.last_day)";
const ENDED: &str = "coalesce(f.ended_early_on <= k.on_day, false)";

/// The order of every list; the index `frist_due` has the same expression.
const ORDER: &str = "coalesce(f.due, 'infinity'::date)";

/// One device of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The device as the query saw it.
    pub entry: Entry,
    /// Its role where it is installed.
    pub role: Option<Role>,
}

/// Where a page starts: after this (due day or none, device).
pub type After = (Option<Date>, Uuid);

/// The checks' counts on a Stichtag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tally {
    /// The check.
    pub check: Check,
    /// Devices for which it holds.
    pub devices: u64,
    /// Subjects: devices, or Bauarten for `no-basis`.
    pub subjects: u64,
    /// The first day it held for any of them.
    pub since: Option<Date>,
    /// The devices for which it held longest, at most three: by that day, then id.
    pub oldest: Vec<Uuid>,
    /// For `gateway-unknown`, the identifications imsys reported longest ago, at most three.
    pub gateways: Vec<String>,
}

/// A Bauart without a basis for a Frist, with its devices on the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BauartSubject {
    /// The Bauart.
    pub id: Uuid,
    /// Its FLAG.
    pub flag: String,
    /// Its designation.
    pub designation: String,
    /// Its devices on the books.
    pub devices: u64,
    /// The first receipt among them.
    pub since: Option<Date>,
}

fn status_sql(s: Status) -> String {
    match s {
        Status::EndedEarly => ENDED.to_owned(),
        Status::Expired => format!("NOT {ENDED} AND {LAST} < k.on_day"),
        Status::NoFrist => format!("NOT {ENDED} AND {LAST} IS NULL"),
        Status::Expiring => format!(
            "NOT {ENDED} AND {LAST} >= k.on_day AND extract(year FROM k.on_day) >= extract(year FROM {LAST}) - 1"
        ),
        Status::Valid => format!(
            "NOT {ENDED} AND {LAST} >= k.on_day AND extract(year FROM k.on_day) < extract(year FROM {LAST}) - 1"
        ),
    }
}

/// `f.device_id`'s visits in committed plans that no fact has finished yet, as `pm`, `pp`,
/// `pv`: the twin of [`Entry::next_visit`]'s candidates.
fn open_visits() -> String {
    format!(
        "FROM plan_member pm JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
         JOIN plan_visit pv ON pv.plan_id = pm.plan_id AND pv.n = pm.visit \
         WHERE pm.device_id = f.device_id AND NOT EXISTS (SELECT 1 FROM fact x WHERE x.device_id = pm.device_id \
         AND x.recorded_at >= pp.committed_at AND x.kind IN {})",
        crate::plans::DONE_KINDS
    )
}

/// The members that may be late, a superset of `plan-late` from two small reads: late at
/// the commit (by its deadline), or the Frist moved since (`frist.due_moved`).
fn late_members() -> String {
    format!(
        "SELECT pm.device_id FROM plan_member pm \
         JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
         JOIN plan_visit pv ON pv.plan_id = pm.plan_id AND pv.n = pm.visit \
         WHERE pm.deadline IS NOT NULL AND (pv.month IS NULL OR {} > pm.deadline) \
         UNION SELECT pm.device_id FROM frist l JOIN plan_member pm ON pm.device_id = l.device_id \
         JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
         WHERE l.due_moved >= (SELECT min(committed_at) FROM plan WHERE state = 'committed') \
         AND l.due_moved >= pp.committed_at",
        month_end("pv.month")
    )
}

/// [`late_members`], read only when a query asks for `befund:nach-frist`.
async fn late_for(c: &mut sqlx::PgConnection, q: &Query) -> Result<Vec<Uuid>> {
    let asks = q.terms.iter().any(|t| t.values.iter().any(|v| matches!(v, Value::Befund(Check::PlanLate))));
    if !asks {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(late_members())).fetch_all(c).await?)
}

/// The last day of the month that begins on `month`.
fn month_end(month: &str) -> String {
    format!("({month} + interval '1 month' - interval '1 day')::date")
}

/// The next of them: [`Entry::next_visit`]'s order.
const NEXT: &str = " ORDER BY pv.month NULLS LAST, pp.number LIMIT 1";

/// The SQL of a check, over the aliases `Joins` gives (`f`, `i`, `c`, `m`, `d`); `NULL` counts as not holding.
pub fn check_sql(c: Check) -> String {
    match c {
        Check::ExpiredInstalled => format!("i.id IS NOT NULL AND NOT {ENDED} AND {LAST} < k.on_day"),
        Check::EndedEarlyInstalled => format!("i.id IS NOT NULL AND {ENDED}"),
        Check::ErpDiffers => "c.device_id IS NOT NULL AND (f.due IS NULL \
             OR (c.day IS NOT NULL AND c.day <> f.due) \
             OR (c.year IS NOT NULL AND c.year <> extract(year FROM f.due)))"
            .to_owned(),
        Check::NoStart => "f.gap = 'no-start'".to_owned(),
        Check::NoBasis => "f.gap = 'no-basis'".to_owned(),
        Check::Auftrag => OPEN_NOTE.to_owned(),
        Check::DueSoon => format!(
            "i.id IS NOT NULL AND NOT {ENDED} AND NOT coalesce({LAST} < k.on_day, false) \
             AND f.due >= k.on_day AND f.due <= k.lead_end"
        ),
        Check::ExpiredInStock => format!("i.id IS NULL AND ({ENDED} OR {LAST} < k.on_day)"),
        Check::PlanLate => format!(
            "f.due IS NOT NULL AND (SELECT pv.month IS NULL OR {} > f.due \
             {}{NEXT})",
            month_end("pv.month"),
            open_visits()
        ),
        Check::GatewayCertificateEnded => format!("{CERT} < k.on_day"),
        Check::GatewayCertificateEnds => {
            format!("{CERT} >= k.on_day AND {CERT} <= k.on_day + {CERTIFICATE_LEAD_DAYS}")
        }
        Check::GatewaySilent => format!("{CONTACT} < k.on_day - {SILENT_DAYS}"),
        Check::GatewayForeignMeter => format!("g.recipient IS NOT NULL AND {FOREIGN_METER}"),
        // No device carries it: counted from `gateway_state` (`Store::unknown_gateways`).
        Check::GatewayUnknown => "false".to_owned(),
    }
}

fn since_sql(c: Check) -> String {
    match c {
        Check::ExpiredInstalled => format!("({LAST} + 1)"),
        Check::EndedEarlyInstalled => "f.ended_early_on".to_owned(),
        Check::ErpDiffers => "(m.committed_at AT TIME ZONE 'Europe/Berlin')::date".to_owned(),
        // Looked up for the few devices with a gap, not joined for all candidates.
        Check::NoStart | Check::NoBasis => {
            "CASE WHEN f.gap IS NOT NULL THEN (SELECT d.received FROM device d WHERE d.id = f.device_id) END"
                .to_owned()
        }
        Check::Auftrag => format!(
            "CASE WHEN {OPEN_NOTE} THEN (SELECT (min(wl.noted_at) AT TIME ZONE 'Europe/Berlin')::date FROM work_line wl \
             WHERE wl.device_id = f.device_id AND wl.notes <> '[]' AND wl.settled_at IS NULL) END"
        ),
        Check::DueSoon => "(f.due - interval '6 months')::date".to_owned(),
        Check::ExpiredInStock => format!("CASE WHEN {ENDED} THEN f.ended_early_on ELSE {LAST} + 1 END"),
        Check::PlanLate => {
            format!("(SELECT (pp.committed_at AT TIME ZONE 'Europe/Berlin')::date {}{NEXT})", open_visits())
        }
        Check::GatewayCertificateEnded => format!("({CERT} + 1)"),
        Check::GatewayCertificateEnds => format!("({CERT} - {CERTIFICATE_LEAD_DAYS})"),
        Check::GatewaySilent => format!("({CONTACT} + {})", SILENT_DAYS + 1),
        Check::GatewayForeignMeter => "(g.received_at AT TIME ZONE 'Europe/Berlin')::date".to_owned(),
        Check::GatewayUnknown => "NULL::date".to_owned(),
    }
}

/// `%`, `_` and `\` matched literally.
fn like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// A query's text value as a LIKE pattern: `*` is any run, everything else literal.
fn pattern(t: &str) -> String {
    t.split('*').map(like).collect::<Vec<_>>().join("%")
}

const UPPER: &str = "'ABCDEFGHIJKLMNOPQRSTUVWXYZ'";
const LOWER: &str = "'abcdefghijklmnopqrstuvwxyz'";

fn push_rows(qb: &mut QueryBuilder<Postgres>, rows: &[&str]) {
    qb.push("(");
    for (n, r) in rows.iter().enumerate() {
        if n > 0 {
            qb.push(" OR ");
        }
        qb.push("b.row = ").push_bind((*r).to_owned());
        qb.push(" OR b.row LIKE ").push_bind(format!("{}.%", like(r))).push(" ESCAPE '\\'");
    }
    qb.push(")");
}

fn push_value(qb: &mut QueryBuilder<Postgres>, key: Key, v: &Value, on: Date, late: &[Uuid]) {
    qb.push("(");
    match v {
        Value::Due(d) => match d.days(on) {
            None => {
                qb.push("f.due IS NULL");
            }
            // On the index's expression, so that a range is an index range; a closed upper
            // end leaves out `infinity`, an open one says so.
            Some((a, b)) => {
                qb.push(format!("{ORDER} < 'infinity'::date"));
                if let Some(a) = a {
                    qb.push(format!(" AND {ORDER} >= ")).push_bind(a.to_string()).push("::date");
                }
                if let Some(b) = b {
                    qb.push(format!(" AND {ORDER} <= ")).push_bind(b.to_string()).push("::date");
                }
            }
        },
        Value::Status(s) => {
            qb.push(status_sql(*s));
        }
        Value::Installed(true) => {
            qb.push("i.id IS NOT NULL");
        }
        Value::Installed(false) => {
            qb.push("i.id IS NULL");
        }
        Value::Sparte(s) => push_rows(qb, Sparte::rows(*s)),
        Value::Row(r) => push_rows(qb, &[r.as_str()]),
        Value::Flag(f) => {
            qb.push("b.flag = ").push_bind(f.clone()).push("::bpchar");
        }
        Value::Text(t) => match key {
            Key::Bauart => {
                qb.push(format!("translate(b.designation, {UPPER}, {LOWER}) LIKE "))
                    .push_bind(pattern(&t.to_ascii_lowercase()))
                    .push(" ESCAPE '\\'");
            }
            Key::Platz => {
                qb.push(format!("translate(coalesce(p.melo, p.site), {LOWER}, {UPPER}) LIKE "))
                    .push_bind(pattern(&t.to_ascii_uppercase()))
                    .push(" ESCAPE '\\'");
            }
            _ if !t.contains('*') => {
                qb.push("d.number = ").push_bind(t.clone()).push(" OR d.serial = ").push_bind(t.clone());
            }
            _ => {
                qb.push("d.number LIKE ")
                    .push_bind(pattern(t))
                    .push(" ESCAPE '\\' OR d.serial LIKE ")
                    .push_bind(pattern(t))
                    .push(" ESCAPE '\\'");
            }
        },
        Value::Befund(c) => {
            if *c == Check::PlanLate {
                // Only the members that may be late are looked at, read before the statement.
                qb.push("f.device_id = ANY(").push_bind(late.to_vec()).push("::uuid[]) AND ");
            }
            qb.push(check_sql(*c));
        }
        Value::Plan(n) => {
            qb.push(
                // The plan first, then its members: an EXISTS per device would be probed only
                // after every join, for each row of the register in due order.
                "f.device_id IN (SELECT pm.device_id FROM plan_member pm WHERE pm.plan_id = \
                 (SELECT pp.id FROM plan pp WHERE pp.state = 'committed' AND pp.number = ",
            )
            .push_bind(i32::try_from(*n).unwrap_or(i32::MAX))
            .push("))");
        }
        Value::Planned(yes) => {
            qb.push(format!("{}EXISTS (SELECT 1 {})", if *yes { "" } else { "NOT " }, open_visits()));
        }
        Value::Lot(id) => push_lot(qb, *id, on),
    }
    qb.push(")");
}

/// A lot's members on `on` (`lose::lot_of`, installed, its year not past), on `frist_lot`.
pub(crate) fn push_lot(qb: &mut QueryBuilder<Postgres>, id: LotId, on: Date) {
    if id.year < on.year() {
        qb.push("false");
        return;
    }
    qb.push("f.bauart_id = ").push_bind(id.bauart);
    qb.push(" AND f.extended = ").push_bind(i16::from(id.prior));
    qb.push(" AND f.last_day BETWEEN ").push_bind(format!("{}-01-01", id.year)).push("::date AND ");
    qb.push_bind(format!("{}-12-31", id.year)).push("::date");
    qb.push(" AND f.ended_early_on IS NULL AND i.id IS NOT NULL AND b.row = ANY(");
    qb.push_bind(nameplate_core::lose::ROWS.map(str::to_owned).to_vec()).push(")");
}

/// A term: its values or'ed. In a WHERE, NULL already fails, so only a negated term needs
/// `coalesce` (NOT NULL is NULL); a plain one stays sargable.
fn push_term(qb: &mut QueryBuilder<Postgres>, t: &Term, on: Date, late: &[Uuid]) {
    qb.push(if t.negated { " AND NOT coalesce((" } else { " AND (" });
    for (n, v) in t.values.iter().enumerate() {
        if n > 0 {
            qb.push(" OR ");
        }
        push_value(qb, t.key, v, on, late);
    }
    qb.push(if t.negated { "), false)" } else { ")" });
}

fn with_k(on: Date) -> QueryBuilder<Postgres> {
    let mut qb = QueryBuilder::new("WITH k AS NOT MATERIALIZED (SELECT ");
    qb.push_bind(on.to_string()).push("::date AS on_day, ");
    qb.push_bind(lead_end(on).to_string()).push("::date AS lead_end)");
    qb
}

fn start(select: &str, on: Date, joins: Joins) -> QueryBuilder<Postgres> {
    let mut qb = with_k(on);
    qb.push(" ").push(select).push(joins.sql());
    qb
}

fn date(r: &PgRow, i: usize) -> Option<Date> {
    r.get::<Option<String>, _>(i).and_then(|s| s.parse().ok())
}

fn found(r: &PgRow) -> Option<Found> {
    let erp = match (date(r, 13), r.get::<Option<i16>, _>(14)) {
        (Some(d), _) => Some(ErpFrist::Day(d)),
        (None, Some(y)) => Some(ErpFrist::Year(y)),
        _ => None,
    };
    Some(Found {
        entry: Entry {
            id: r.get(0),
            number: r.get(1),
            serial: r.get(2),
            flag: r.get(3),
            designation: r.get(4),
            row: r.get(5),
            bauart: r.get(6),
            place: r.get(7),
            received: date(r, 8)?,
            on_books: true,
            due: date(r, 9),
            ended_early_on: date(r, 10),
            last: date(r, 11),
            gap: r.get::<Option<&str>, _>(12).and_then(Gap::from_code),
            erp: erp.zip(date(r, 15)),
            plans: Vec::new(),
            lot: nameplate_core::lose::lot_of(
                r.get(6),
                r.get::<Option<&str>, _>(5),
                date(r, 17),
                r.get::<Option<String>, _>(10).is_some(),
                u8::try_from(r.get::<i16, _>(18)).unwrap_or(0),
            ),
            work_note: date(r, 19),
            gateway: date(r, 20).map(|certificate_expires| GatewayOps {
                certificate_expires,
                last_contact: date(r, 21),
                foreign_since: date(r, 22),
                active: true,
            }),
        },
        role: r.get::<Option<&str>, _>(16).and_then(Role::from_code),
    })
}

/// A plan's members: the devices `scope` names that are installed on `on`, with place key,
/// building and due day, by id; at most `limit`. The scope is the device list's own SQL.
pub(crate) async fn members(
    c: &mut sqlx::PgConnection,
    scope: &Query,
    on: Date,
    limit: usize,
) -> Result<Vec<nameplate_core::plan::Member>> {
    let joins = Joins { device: true, installation: true, place: true, ..Joins::of(scope) };
    let late = late_for(&mut *c, scope).await?;
    let mut qb =
        start("SELECT f.device_id, d.number, coalesce(p.melo, p.site), p.building, f.due::text", on, joins);
    for t in &scope.terms {
        push_term(&mut qb, t, on, &late);
    }
    qb.push(" AND i.id IS NOT NULL ORDER BY f.device_id LIMIT ")
        .push_bind(i64::try_from(limit).unwrap_or(i64::MAX));
    let rows = qb.build().fetch_all(&mut *c).await?;
    Ok(rows
        .iter()
        .map(|r| nameplate_core::plan::Member {
            device: r.get(0),
            number: r.get(1),
            place: r.get::<Option<String>, _>(2).unwrap_or_default(),
            building: r.get(3),
            due: date(r, 4),
        })
        .collect())
}

/// Fill each line's visits in committed plans.
async fn with_plans(c: &mut sqlx::PgConnection, lines: &mut [Found]) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = lines.iter().map(|l| l.entry.id).collect();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT pm.device_id, pp.number, pv.month::text, \
                EXISTS (SELECT 1 FROM fact x WHERE x.device_id = pm.device_id AND x.recorded_at >= pp.committed_at \
                        AND x.kind IN {}), \
                (pp.committed_at AT TIME ZONE 'Europe/Berlin')::date::text \
         FROM plan_member pm JOIN plan pp ON pp.id = pm.plan_id AND pp.state = 'committed' \
         JOIN plan_visit pv ON pv.plan_id = pm.plan_id AND pv.n = pm.visit \
         WHERE pm.device_id = ANY($1) ORDER BY pp.number",
        crate::plans::DONE_KINDS
    )))
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut by: std::collections::HashMap<Uuid, Vec<Planned>> = std::collections::HashMap::new();
    for r in &rows {
        let Some(committed) = date(r, 4) else { continue };
        by.entry(r.get(0)).or_default().push(Planned {
            plan: u32::try_from(r.get::<i32, _>(1)).unwrap_or(0),
            month: date(r, 2).map(nameplate_core::plan::Month::of),
            done: r.get(3),
            committed,
        });
    }
    for l in lines {
        if let Some(p) = by.remove(&l.entry.id) {
            l.entry.plans = p;
        }
    }
    Ok(())
}

impl Store {
    /// A transaction for one list or summary: read-only, bounded in time, planned for its
    /// values.
    pub(crate) async fn reading(&self) -> Result<sqlx::Transaction<'static, Postgres>> {
        let mut tx = self.pool().begin().await?;
        // One snapshot for every statement of an answer: a list and its plans, a summary and
        // the late members it was given.
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY").execute(&mut *tx).await?;
        // `SET LOCAL statement_timeout`, with the value bound.
        sqlx::query("SELECT set_config('statement_timeout', $1, true)")
            .bind(self.read_timeout_ms.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query(CUSTOM).execute(&mut *tx).await?;
        sqlx::query(NO_JIT).execute(&mut *tx).await?;
        Ok(tx)
    }

    /// The devices matching a query on `on`, by due day (none last) then id, after a
    /// position, at most `limit` (1–500).
    pub async fn matching(
        &self,
        q: &Query,
        on: Date,
        after: Option<After>,
        limit: u32,
    ) -> Result<Vec<Found>> {
        let mut tx = self.reading().await?;
        let late = late_for(&mut tx, q).await?;
        let mut qb = start(COLUMNS, on, Joins::ALL);
        for t in &q.terms {
            push_term(&mut qb, t, on, &late);
        }
        if let Some((due, id)) = after {
            qb.push(format!(" AND ({ORDER}, f.device_id) > ("))
                .push_bind(due.map_or_else(|| "infinity".to_owned(), |d| d.to_string()))
                .push("::date, ")
                .push_bind(id)
                .push(")");
        }
        qb.push(format!(" ORDER BY {ORDER}, f.device_id LIMIT ")).push_bind(i64::from(limit.clamp(1, 500)));
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut out: Vec<Found> = rows.iter().filter_map(found).collect();
        with_plans(&mut tx, &mut out).await?;
        tx.commit().await?;
        Ok(out)
    }

    /// How many devices match a query on `on`.
    pub async fn count(&self, q: &Query, on: Date) -> Result<u64> {
        let mut tx = self.reading().await?;
        let late = late_for(&mut tx, q).await?;
        let mut qb = start("SELECT count(*)", on, Joins::of(q));
        for t in &q.terms {
            push_term(&mut qb, t, on, &late);
        }
        let n: i64 = qb.build_query_scalar().fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// Every check on `on`, in rank order: how many devices and subjects, since when, and
    /// the oldest three. One statement over the candidates, never the whole register.
    pub async fn tally(&self, on: Date) -> Result<Vec<Tally>> {
        let mut flags = String::from("SELECT f.device_id AS id, f.bauart_id AS bauart");
        let mut aggregates = Vec::new();
        for (n, c) in Check::ALL.iter().enumerate() {
            // Over every member, the next visit is joined once (`nv`), not looked up per device.
            let (check, since) = if *c == Check::PlanLate {
                (
                    format!(
                        "f.due IS NOT NULL AND nv.device_id IS NOT NULL AND (nv.month IS NULL OR {} > f.due)",
                        month_end("nv.month")
                    ),
                    "(nv.committed_at AT TIME ZONE 'Europe/Berlin')::date".to_owned(),
                )
            } else {
                (check_sql(*c), since_sql(*c))
            };
            let _ = write!(flags, ", coalesce(({check}), false) AS c{n}, {since} AS s{n}");
            // A Bauart without a basis is one subject however many devices it has.
            let subjects = if *c == Check::NoBasis { "DISTINCT bauart" } else { "*" };
            aggregates.push(format!(
                "count(*) FILTER (WHERE c{n}), count({subjects}) FILTER (WHERE c{n}), \
                 (min(s{n}) FILTER (WHERE c{n}))::text, \
                 ARRAY(SELECT id FROM x WHERE c{n} ORDER BY s{n} NULLS LAST, id LIMIT 3)"
            ));
        }
        let mut tx = self.reading().await?;
        let since = crate::plans::first_commit(&mut tx).await?;
        let mut qb = with_k(on);
        // Read first and bound, so the planner sees how few they are.
        let late: Vec<Uuid> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(late_members())).fetch_all(&mut *tx).await?;
        let ctes = crate::plans::next_visit_ctes("\u{0}", Some("\u{1}"));
        let (head, rest) = ctes.split_once('\u{0}').unwrap_or((&ctes, ""));
        let (middle, tail) = rest.split_once('\u{1}').unwrap_or((rest, ""));
        qb.push(", ").push(head).push_bind(since).push(middle).push_bind(late.clone()).push(tail);
        qb.push(", x AS (").push(flags);
        candidates(&mut qb, on, &late);
        qb.push(Joins { installation: true, claim: true, gateway: true, ..Joins::default() }.rest());
        qb.push(format!(") SELECT {} FROM x", aggregates.join(", ")));
        let row = qb.build().fetch_one(&mut *tx).await?;
        let unknown = sqlx::query(UNKNOWN).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        let count = |i: usize| u64::try_from(row.get::<i64, _>(i)).unwrap_or(0);
        Ok(Check::ALL
            .iter()
            .enumerate()
            .map(|(n, c)| {
                if *c == Check::GatewayUnknown {
                    let n = u64::try_from(unknown.get::<i64, _>(0)).unwrap_or(0);
                    return Tally {
                        check: *c,
                        devices: 0,
                        subjects: n,
                        since: date(&unknown, 1),
                        oldest: Vec::new(),
                        gateways: unknown.get::<Option<Vec<String>>, _>(2).unwrap_or_default(),
                    };
                }
                Tally {
                    check: *c,
                    devices: count(4 * n),
                    subjects: count(4 * n + 1),
                    since: date(&row, 4 * n + 2),
                    oldest: row.get::<Option<Vec<Uuid>>, _>(4 * n + 3).unwrap_or_default(),
                    gateways: Vec::new(),
                }
            })
            .collect())
    }

    /// The lines of these devices on `on`, those on the books, in no order.
    pub async fn entries(&self, devices: &[Uuid], on: Date) -> Result<Vec<Found>> {
        if devices.is_empty() {
            return Ok(Vec::new());
        }
        let mut qb = start(COLUMNS, on, Joins::ALL);
        qb.push(" AND f.device_id = ANY(").push_bind(devices.to_vec()).push(")");
        let mut tx = self.reading().await?;
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut out: Vec<Found> = rows.iter().filter_map(found).collect();
        with_plans(&mut tx, &mut out).await?;
        tx.commit().await?;
        Ok(out)
    }

    /// The Bauarten without a basis for a Frist, oldest receipt first.
    pub async fn bauarten_without_basis(&self, on: Date, limit: u32) -> Result<Vec<BauartSubject>> {
        let mut qb = start(
            "SELECT b.id, b.flag::text, b.designation, count(*), min(d.received)::text",
            on,
            Joins { device: true, bauart: true, ..Joins::default() },
        );
        qb.push(" AND f.gap = 'no-basis' GROUP BY b.id, b.flag, b.designation ORDER BY min(d.received), b.id LIMIT ")
            .push_bind(i64::from(limit.clamp(1, 50)));
        Ok(qb
            .build()
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|r| BauartSubject {
                id: r.get(0),
                flag: r.get(1),
                designation: r.get(2),
                devices: u64::try_from(r.get::<i64, _>(3)).unwrap_or(0),
                since: date(r, 4),
            })
            .collect())
    }

    /// The ERP's last claim for a device and the day of the import that made it.
    pub async fn claim(&self, device: Uuid) -> Result<Option<(ErpFrist, Date)>> {
        let r = sqlx::query(
            "SELECT c.day::text, c.year, (m.committed_at AT TIME ZONE 'Europe/Berlin')::date::text \
             FROM erp_claim c JOIN import m ON m.id = c.import_id WHERE c.device_id = $1",
        )
        .bind(device)
        .fetch_optional(self.pool())
        .await?;
        Ok(r.and_then(|r| {
            let claim = match (date(&r, 0), r.get::<Option<i16>, _>(1)) {
                (Some(d), _) => ErpFrist::Day(d),
                (None, Some(y)) => ErpFrist::Year(y),
                _ => return None,
            };
            Some((claim, date(&r, 2)?))
        }))
    }

    /// One device's line on `on`, if it is on the books.
    pub async fn entry(&self, device: Uuid, on: Date) -> Result<Option<Found>> {
        let mut qb = start(COLUMNS, on, Joins::ALL);
        qb.push(" AND f.device_id = ").push_bind(device);
        let mut c = self.pool().acquire().await?;
        let mut out: Vec<Found> =
            qb.build().fetch_optional(&mut *c).await?.as_ref().and_then(found).into_iter().collect();
        with_plans(&mut c, &mut out).await?;
        Ok(out.pop())
    }
}
