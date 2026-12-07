//! The events the register emits, written in the transaction that commits their cause.
//!
//! Recording facts and applying a re-derivation collect their events in an `Outbox`
//! and append them to `event_outbox` before the commit, so an event exists exactly when
//! what it reports does (a transactional outbox). Every writer holds the `clock` lock
//! while it appends, so `seq` is also the commit order: a reader paging by
//! `seq > cursor` never skips an event that commits later with a smaller one.
//!
//! The feed (`GET /api/v1/events`) and the webhook read the same table, as CloudEvents
//! of `nameplate-events`. The Musterstadt seed writes by `COPY` and emits none: it
//! loads an estate, it does not report one.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nameplate_core::derivation::RULE_VERSION;
use nameplate_core::register::Fact;
use nameplate_core::register::frist::FristState;
use nameplate_events::envelope::{self, Event, Refusal};
use nameplate_events::payload::{Cause, Frist, FristChanged};
use nameplate_events::{FACT_RECORDED, FRIST_CHANGED, SUBJECT_BAUART, SUBJECT_DEVICE};
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;

use crate::store::{Cached, Result, Store};

/// One event, not yet appended.
#[derive(Debug, Clone)]
struct New {
    id: Uuid,
    ty: &'static str,
    subject: String,
    time: String,
    data: String,
}

/// The events of one transaction, in the order they happened.
#[derive(Debug)]
pub(crate) struct Outbox {
    events: Vec<New>,
    cause: Cause,
    time: Timestamp,
    on: Date,
}

/// The day of `t` in Europe/Berlin.
fn berlin_day(t: Timestamp) -> Date {
    t.to_zoned_datetime(TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)).date()
}

impl Outbox {
    /// An outbox for a re-derivation applied at `now`.
    pub(crate) fn rederive(now: Timestamp) -> Self {
        Self { events: Vec::new(), cause: Cause::Rederive, time: now, on: berlin_day(now) }
    }

    /// An outbox for recording facts; each [`Outbox::fact_recorded`] sets the cause.
    pub(crate) fn record() -> Self {
        Self::rederive(Timestamp::now())
    }

    /// A fact was recorded about a device or a Bauart: its event, and it is the cause of
    /// every Frist change until the next.
    pub(crate) fn fact_recorded(&mut self, f: &Fact, device: Option<Uuid>, bauart: Option<Uuid>) {
        let subject = match (device, bauart) {
            (Some(d), _) => format!("{SUBJECT_DEVICE}{d}"),
            (_, Some(b)) => format!("{SUBJECT_BAUART}{b}"),
            _ => return,
        };
        self.cause = Cause::Fact { fact: f.id };
        self.time = f.recorded_at;
        self.on = berlin_day(f.recorded_at);
        self.push(FACT_RECORDED.kind, subject, f.to_json());
    }

    /// A device's Frist went from `before` to `after` (`None`: none derived, or no
    /// longer on the books); an event only if its due day, last day or status differs.
    pub(crate) fn frist_changed(
        &mut self,
        device: Uuid,
        number: &str,
        before: Option<&Cached>,
        after: Option<&FristState>,
    ) {
        let before = before.map(|c| Frist { due: c.due, last_day: c.last_day, status: c.status(self.on) });
        let after = after.map(|f| Frist {
            due: f.due(),
            last_day: f.eichfrist.as_ref().and_then(|e| e.last_day),
            status: f.status(self.on),
        });
        if before == after {
            return;
        }
        let data = FristChanged {
            device,
            number: number.to_owned(),
            on: self.on,
            before,
            after,
            rule_version: RULE_VERSION.into(),
            cause: self.cause,
        };
        self.push(
            FRIST_CHANGED.kind,
            format!("{SUBJECT_DEVICE}{device}"),
            serde_json::to_string(&data).unwrap_or_default(),
        );
    }

    fn push(&mut self, ty: &'static str, subject: String, data: String) {
        self.events.push(New { id: Uuid::now_v7(), ty, subject, time: self.time.to_string(), data });
    }

    /// Append the events, in order, inside the caller's transaction.
    pub(crate) async fn write(self, c: &mut PgConnection) -> Result<()> {
        if self.events.is_empty() {
            return Ok(());
        }
        let ids: Vec<Uuid> = self.events.iter().map(|e| e.id).collect();
        let types: Vec<&str> = self.events.iter().map(|e| e.ty).collect();
        let subjects: Vec<&str> = self.events.iter().map(|e| e.subject.as_str()).collect();
        let times: Vec<&str> = self.events.iter().map(|e| e.time.as_str()).collect();
        let data: Vec<&str> = self.events.iter().map(|e| e.data.as_str()).collect();
        sqlx::query(
            "INSERT INTO event_outbox (id, type, subject, time, data) \
             SELECT id, type, subject, time::timestamptz, data::json \
             FROM unnest($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[]) \
                  WITH ORDINALITY AS e(id, type, subject, time, data, n) \
             ORDER BY n",
        )
        .bind(&ids)
        .bind(&types)
        .bind(&subjects)
        .bind(&times)
        .bind(&data)
        .execute(&mut *c)
        .await?;
        Ok(())
    }
}

/// The device numbers of `ids`, for the events of a re-derivation.
pub(crate) async fn numbers(
    c: &mut PgConnection,
    ids: &[Uuid],
) -> Result<std::collections::BTreeMap<Uuid, String>> {
    let rows =
        sqlx::query("SELECT id, number FROM device WHERE id = ANY($1)").bind(ids).fetch_all(&mut *c).await?;
    Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
}

/// One event as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its place in the order: the feed's cursor and the webhook's.
    pub seq: i64,
    /// The CloudEvent `id`.
    pub id: Uuid,
    /// The CloudEvent `type`.
    pub ty: String,
    /// The CloudEvent `subject`.
    pub subject: String,
    /// The CloudEvent `time`, RFC 3339.
    pub time: String,
    /// The `data`, JSON text as written.
    pub data: String,
}

impl Stored {
    /// The CloudEvent, in the catalogue's envelope.
    pub fn event(&self) -> Result<Event, Refusal> {
        let id = self.id.to_string();
        match nameplate_events::find(&self.ty) {
            Some(ty) => envelope::event(ty, &id, &self.subject, &self.time, &self.data),
            // The table admits only catalogue types; this is the envelope without a schema.
            None => Event::builder(id, nameplate_events::SOURCE, self.ty.clone())
                .subject(self.subject.clone())
                .time(self.time.as_str())
                .datacontenttype(envelope::DATA_CONTENT_TYPE)
                .data(envelope::cloudevents_kit::Data::json_text(&self.data)?)
                .build(),
        }
    }
}

/// A row of `SELECT seq, id, type, subject, <time as RFC 3339 text>, data::text`.
pub(crate) fn stored(r: &sqlx::postgres::PgRow) -> Stored {
    let time: String = r.get(4);
    Stored {
        seq: r.get(0),
        id: r.get(1),
        ty: r.get(2),
        subject: r.get(3),
        // RFC 3339 with only the fraction digits needed.
        time: time.parse::<Timestamp>().map_or(time, |t| t.to_string()),
        data: r.get(5),
    }
}

impl Store {
    /// The events after `after` (a `seq`; 0 from the start), oldest first, at most `limit`.
    pub async fn events(&self, after: i64, limit: u32) -> Result<Vec<Stored>> {
        let rows = sqlx::query(
            "SELECT seq, id, type, subject, \
             to_char(time AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), data::text FROM event_outbox \
             WHERE seq > $1 ORDER BY seq LIMIT $2",
        )
        .bind(after)
        .bind(i64::from(limit.max(1)))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(stored).collect())
    }
}
