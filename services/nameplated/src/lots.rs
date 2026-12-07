//! Lose in PostgreSQL: candidate lots grouped from `frist`, a lot's members and Losakte,
//! and the Bescheid recorded as one `lot-extended` fact per member.
//!
//! A lot is derived on every read: the installed devices on the books whose
//! running Frist ends in one year, by Bauart and prior extension years
//! ([`nameplate_core::lose::lot_of`]). Only the Bescheid writes, and it writes facts.

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::lose::{AkteRow, Group, LotId, ROWS, period_years};
use nameplate_core::register::{Content, Fact};
use sqlx::{Postgres, QueryBuilder, Row as _};
use uuid::Uuid;

use crate::find::push_lot;
use crate::outbox::Outbox;
use crate::store::{Error, Result, Store, record_extensions};

/// A candidate lot with its Bauart's names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotGroup {
    /// What the rule needs.
    pub group: Group,
    /// The manufacturer.
    pub flag: String,
    /// The type designation.
    pub designation: String,
    /// The approval.
    pub approval: Option<String>,
}

/// Every candidate lot on a Stichtag, and the installed devices with a running Frist that
/// form none (a row without a Stichprobe, or no row).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LotGroups {
    /// The lots, by id.
    pub lots: Vec<LotGroup>,
    /// Devices in no lot.
    pub without: u64,
}

/// What a lot's page adds to its line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LotDetail {
    /// Of its Bauart, year and prior extensions: devices in stock on the Stichtag.
    pub in_stock: u64,
    /// Of its Bauart and year: devices whose Frist ended early.
    pub ended_early: u64,
    /// The Losnummern of its members' prior extensions.
    pub prior_lots: Vec<String>,
}

/// A Bescheid as entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bescheid {
    /// The day of the decision; the facts take effect then.
    pub decided: Date,
    /// The year the tests began.
    pub tests_began: i16,
    /// The extension in years.
    pub years: u8,
    /// The Losnummer.
    pub lot: Option<String>,
    /// How many members the planner saw.
    pub members: u64,
    /// The planner's sign.
    pub by: String,
}

const FROM: &str = " FROM frist f JOIN bauart b ON b.id = f.bauart_id \
     JOIN installation i ON i.device_id = f.device_id AND upper_inf(i.recorded) AND i.valid @> ";

fn from_installed(qb: &mut QueryBuilder<Postgres>, on: Date) {
    qb.push(FROM).push_bind(on.to_string()).push("::date WHERE f.on_books AND ");
}

/// A grouped row as a lot; `None` for a row without a Stichprobe (or a Bauart without a row).
fn group_row(r: &sqlx::postgres::PgRow) -> Option<LotGroup> {
    let row: String = r.get::<Option<String>, _>(4).filter(|x| ROWS.contains(&x.as_str()))?;
    let years: Vec<i16> = r.get::<Option<Vec<i16>>, _>(9).unwrap_or_default();
    let last: String = r.get(7);
    let id = LotId { bauart: r.get(0), year: r.get(5), prior: u8::try_from(r.get::<i16, _>(6)).ok()? };
    Some(LotGroup {
        group: Group {
            id,
            period_years: period_years(&row)?,
            row,
            last_day: last.parse().ok()?,
            size: u32::try_from(r.get::<i64, _>(8)).unwrap_or(u32::MAX),
            years: if years.is_empty() { vec![id.year] } else { years },
        },
        flag: r.get(1),
        designation: r.get(2),
        approval: r.get(3),
    })
}

// Counted per start year first, then rolled up per lot: a hash aggregate over a million
// rows instead of sorting them all for the distinct years.
const GROUP_SELECT: &str = "WITH g AS (SELECT f.bauart_id, extract(year FROM f.last_day)::int2 AS y, \
     f.extended, f.start_year, min(f.last_day) AS m, count(*) AS n";

const GROUP_BY: &str = " GROUP BY 1, 2, 3, 4) \
     SELECT g.bauart_id, b.flag::text, b.designation, b.approval, b.row, g.y, g.extended, \
     min(g.m)::text, sum(g.n)::int8, \
     array_agg(g.start_year ORDER BY g.start_year) FILTER (WHERE g.start_year IS NOT NULL) \
     FROM g JOIN bauart b ON b.id = g.bauart_id \
     GROUP BY g.bauart_id, b.flag, b.designation, b.approval, b.row, g.y, g.extended";

impl Store {
    /// Every candidate lot on `on`, by id, under the read timeout.
    pub async fn lot_groups(&self, on: Date) -> Result<LotGroups> {
        let mut tx = self.reading().await?;
        let mut qb = QueryBuilder::new(GROUP_SELECT);
        from_installed(&mut qb, on);
        qb.push("f.ended_early_on IS NULL AND f.last_day >= ")
            .push_bind(format!("{}-01-01", on.year()))
            .push("::date")
            .push(GROUP_BY)
            .push(" ORDER BY 1, 6, 7");
        // One pass: the groups of a row with a Stichprobe are lots, the rest form none.
        let rows = qb.build().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let mut out = LotGroups::default();
        for r in &rows {
            match group_row(r) {
                Some(g) => out.lots.push(g),
                None => out.without += u64::try_from(r.get::<i64, _>(8)).unwrap_or(0),
            }
        }
        Ok(out)
    }

    /// One lot on `on` with what its page adds; `None` when it has no member then.
    pub async fn lot_group(&self, id: LotId, on: Date) -> Result<Option<(LotGroup, LotDetail)>> {
        let mut tx = self.reading().await?;
        let mut qb = QueryBuilder::new(GROUP_SELECT);
        from_installed(&mut qb, on);
        push_lot(&mut qb, id, on);
        qb.push(GROUP_BY);
        let Some(g) = qb.build().fetch_optional(&mut *tx).await?.as_ref().and_then(group_row) else {
            return Ok(None);
        };
        // The rest of its Bauart and year: in stock (the same Frist, not installed: all of
        // them but the lot), or ended early.
        let mut qb =
            QueryBuilder::new("SELECT count(*) FILTER (WHERE f.ended_early_on IS NULL AND f.extended = ");
        qb.push_bind(i16::from(id.prior))
            .push("), count(*) FILTER (WHERE f.ended_early_on IS NOT NULL) FROM frist f WHERE f.on_books AND f.bauart_id = ")
            .push_bind(id.bauart)
            .push(" AND f.last_day BETWEEN ")
            .push_bind(format!("{}-01-01", id.year))
            .push("::date AND ")
            .push_bind(format!("{}-12-31", id.year))
            .push("::date");
        let r = qb.build().fetch_one(&mut *tx).await?;
        let mut qb = QueryBuilder::new("SELECT DISTINCT jsonb_array_elements_text(f.lots)");
        from_installed(&mut qb, on);
        push_lot(&mut qb, id, on);
        qb.push(" AND f.lots IS NOT NULL ORDER BY 1");
        let prior_lots: Vec<String> = qb.build_query_scalar().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let n = |i: usize| u64::try_from(r.get::<i64, _>(i)).unwrap_or(0);
        let in_stock = n(0).saturating_sub(u64::from(g.group.size));
        Ok(Some((g, LotDetail { in_stock, ended_early: n(1), prior_lots })))
    }

    /// A lot's members on `on`, as the Losakte lists them.
    pub async fn lot_members(&self, id: LotId, on: Date) -> Result<Vec<AkteRow>> {
        let mut tx = self.reading().await?;
        let mut qb = QueryBuilder::new(
            "SELECT d.number, d.serial, b.flag::text, b.designation, b.approval, f.start_year, \
             f.last_day::text, f.extended, f.lots::text, coalesce(p.melo, p.site)",
        );
        qb.push(
            " FROM frist f JOIN bauart b ON b.id = f.bauart_id JOIN device d ON d.id = f.device_id \
             JOIN installation i ON i.device_id = f.device_id AND upper_inf(i.recorded) AND i.valid @> ",
        )
        .push_bind(on.to_string())
        .push("::date JOIN place p ON p.id = i.place_id WHERE f.on_books AND ");
        push_lot(&mut qb, id, on);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                Some(AkteRow {
                    number: r.get(0),
                    serial: r.get(1),
                    flag: r.get(2),
                    designation: r.get(3),
                    approval: r.get(4),
                    year: r.get(5),
                    last_day: r.get::<String, _>(6).parse().ok()?,
                    extended: u8::try_from(r.get::<i16, _>(7)).unwrap_or(0),
                    lots: r
                        .get::<Option<String>, _>(8)
                        .and_then(|j| serde_json::from_str(&j).ok())
                        .unwrap_or_default(),
                    place: r.get::<Option<String>, _>(9).unwrap_or_default(),
                })
            })
            .collect())
    }

    /// Record a Bescheid: one `lot-extended` fact per member of the lot on `on`, all or
    /// none, under the writers' clock lock. Refused as `lot-changed` when the lot no longer
    /// has the members the planner saw (SR-002 of 006). Returns how many were recorded.
    pub async fn record_bescheid(&self, id: LotId, on: Date, b: &Bescheid) -> Result<usize> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
        let mut qb = QueryBuilder::new("SELECT f.device_id");
        from_installed(&mut qb, on);
        push_lot(&mut qb, id, on);
        qb.push(" ORDER BY f.device_id");
        let members: Vec<Uuid> = qb.build_query_scalar().fetch_all(&mut *tx).await?;
        if members.is_empty() {
            return Err(Error::Refused(Refusal::new(
                "lot-unknown",
                "id",
                "Dieses Los hat am Stichtag keine Geräte.",
            )));
        }
        if members.len() as u64 != b.members {
            return Err(Error::Refused(Refusal::new(
                "lot-changed",
                "members",
                format!(
                    "Das Los hat jetzt {} statt {} Geräte. Lade die Seite neu und prüfe es noch einmal.",
                    members.len(),
                    b.members
                ),
            )));
        }
        let last: String =
            sqlx::query_scalar("SELECT last_recorded::text FROM clock").fetch_one(&mut *tx).await?;
        let now = Timestamp::now().max(last.parse().unwrap_or(Timestamp::UNIX_EPOCH));
        let source = format!("bescheid:{}", b.by);
        let mut out = Outbox::record();
        let mut facts = Vec::with_capacity(members.len());
        for device in members {
            let f = Fact {
                id: Uuid::now_v7(),
                recorded_at: now,
                effective: b.decided,
                source: source.clone(),
                content: Content::LotExtended {
                    device,
                    tests_began: b.tests_began,
                    years: b.years,
                    decided: Some(b.decided),
                    lot: b.lot.clone(),
                },
            };
            facts.push(Fact::parse(&f.to_json())?);
        }
        let recorded = record_extensions(&mut tx, &facts, &mut out).await?;
        out.write(&mut tx).await?;
        tx.commit().await?;
        Ok(recorded)
    }
}
