//! What a proposal needs from the register, and the correction a person confirms.
//!
//! A confirmation is an ordinary `corrected` fact (constitution VII): it cites the original
//! `bauart-recorded` or `device-received` fact and carries the source
//! `ki:<kind>:<model>:<handle>`. It is stamped under the writers' clock lock, like a
//! Bescheid, so it never lands behind a fact recorded in between.

use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::Refusal;
use nameplate_core::register::device::effective_facts;
use nameplate_core::register::{Content, Fact};
use uuid::Uuid;

use crate::outbox::Outbox;
use crate::store::{Error, Of, Result, Store, facts_of, record_one};

/// A Bauart as a proposal sees it.
#[derive(Debug, Clone)]
pub struct BauartFacts {
    /// The original `bauart-recorded` fact.
    pub original: Uuid,
    /// Its content as it stands, corrections applied.
    pub content: Content,
    /// Some of its devices' DIN 43863-5 numbers.
    pub dins: Vec<String>,
    /// Its devices on the books.
    pub devices: u64,
}

impl Store {
    /// A Bauart's current content and some of its devices' DIN numbers; `None` when unknown.
    pub async fn bauart_facts(&self, id: Uuid) -> Result<Option<BauartFacts>> {
        let mut c = self.pool().acquire().await?;
        let facts = facts_of(&mut c, Of::Bauart(id), None).await?;
        let Some(current) =
            effective_facts(&facts).into_iter().find(|f| matches!(f.content, Content::BauartRecorded { .. }))
        else {
            return Ok(None);
        };
        let dins: Vec<String> = sqlx::query_scalar(
            "SELECT din FROM device WHERE bauart_id = $1 AND din IS NOT NULL AND disposed IS NULL ORDER BY din LIMIT 50",
        )
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
        let devices: i64 =
            sqlx::query_scalar("SELECT count(*) FROM device WHERE bauart_id = $1 AND disposed IS NULL")
                .bind(id)
                .fetch_one(&mut *c)
                .await?;
        Ok(Some(BauartFacts {
            original: current.id,
            content: current.content,
            dins,
            devices: u64::try_from(devices).unwrap_or(0),
        }))
    }

    /// A device's original `device-received` fact and its content as it stands.
    pub async fn receipt(&self, device: Uuid) -> Result<Option<(Uuid, Content)>> {
        let mut c = self.pool().acquire().await?;
        let facts = facts_of(&mut c, Of::Device(device), None).await?;
        Ok(effective_facts(&facts)
            .into_iter()
            .find(|f| matches!(f.content, Content::DeviceReceived { .. }))
            .map(|f| (f.id, f.content)))
    }

    /// Record a correction of `original` to `replacement` as `source`. It is effective when
    /// the original was: a corrected plate changes what was received, not when.
    pub async fn correct(&self, original: Uuid, replacement: Content, source: &str) -> Result<Uuid> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
        let on: String = sqlx::query_scalar("SELECT effective::text FROM fact WHERE id = $1")
            .bind(original)
            .fetch_one(&mut *tx)
            .await?;
        let on: Date = on.parse().map_err(|_| {
            Error::Refused(Refusal::new("fact-unknown", "corrects", "Der Fakt hat kein lesbares Datum."))
        })?;
        let last: String =
            sqlx::query_scalar("SELECT last_recorded::text FROM clock").fetch_one(&mut *tx).await?;
        let now = Timestamp::now().max(last.parse().unwrap_or(Timestamp::UNIX_EPOCH));
        let fact = Fact {
            id: Uuid::now_v7(),
            recorded_at: now,
            effective: on,
            source: source.to_owned(),
            content: Content::Corrected { corrects: original, replacement: Some(Box::new(replacement)) },
        };
        // Through the parser, as every fact from outside: the same checks, the same limits.
        let fact = Fact::parse(&fact.to_json()).map_err(Error::Refused)?;
        let mut out = Outbox::record();
        record_one(&mut tx, &fact, &mut out).await?;
        out.write(&mut tx).await?;
        tx.commit().await?;
        Ok(fact.id)
    }
}

/// The Bauart's content with the confirmed row, or the confirmed exemption.
pub fn with_row(
    content: &Content,
    row: Option<&str>,
    exempt: Option<&str>,
) -> std::result::Result<Content, Refusal> {
    let Content::BauartRecorded { bauart, flag, designation, approval, .. } = content else {
        return Err(Refusal::new("bauart-unknown", "bauart", "Das ist keine Bauart."));
    };
    Ok(Content::BauartRecorded {
        bauart: *bauart,
        flag: flag.clone(),
        designation: designation.clone(),
        approval: approval.clone(),
        row: row.map(str::to_owned),
        period: None,
        exempt: exempt.map(str::to_owned),
    })
}

/// The receipt with the plate's marking or serial.
pub fn with_plate(
    content: &Content,
    marking: Option<&str>,
    serial: Option<&str>,
) -> std::result::Result<Content, Refusal> {
    let Content::DeviceReceived { .. } = content else {
        return Err(Refusal::new("device-unknown", "device", "Das ist kein Eingang eines Geräts."));
    };
    let mut c = content.clone();
    if let Content::DeviceReceived { marking: m, serial: s, .. } = &mut c {
        if let Some(v) = marking {
            *m = Some(v.to_owned());
        }
        if let Some(v) = serial {
            v.clone_into(s);
        }
    }
    Ok(c)
}
