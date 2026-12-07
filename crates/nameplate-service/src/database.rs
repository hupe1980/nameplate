//! The PostgreSQL pool, its readiness probe and the schema.
//!
//! A daemon connects as its runtime role, which may read and append but not rewrite
//! history; the schema is applied once through the owner role, which the daemon never
//! holds while it serves.

use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};

use crate::config::Secret;
use crate::health::{Identity, Probe, Readiness};
use crate::shutdown::Shutdown;

/// The probe's name.
pub const PROBE: &str = "postgres";

/// How often the probe asks.
pub const EVERY: Duration = Duration::from_secs(5);

/// A pool on `url`, named after the daemon in `pg_stat_activity`.
pub async fn connect(url: &Secret, identity: Identity, max: u32) -> Result<PgPool, sqlx::Error> {
    let options: PgConnectOptions = url.expose().parse::<PgConnectOptions>()?.application_name(identity.name);
    PgPoolOptions::new()
        .max_connections(max)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
}

/// Keep [`PROBE`] current until shutdown: `SELECT 1` every [`EVERY`].
pub fn watch(pool: PgPool, readiness: Readiness, shutdown: Shutdown) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let probe = match sqlx::query("SELECT 1").execute(&pool).await {
                Ok(_) => Probe::Up,
                Err(e) => Probe::down(e.to_string()),
            };
            if !probe.is_up() {
                tracing::warn!(?probe, "postgres down");
            }
            readiness.set(PROBE, probe);
            tokio::select! {
                () = shutdown.wait() => return,
                () = tokio::time::sleep(EVERY) => {}
            }
        }
    })
}

/// Run `schema` through one connection of the owner role.
pub async fn apply(owner_url: &Secret, schema: &str) -> Result<(), sqlx::Error> {
    use sqlx::Connection as _;
    let mut c = sqlx::PgConnection::connect(owner_url.expose()).await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(schema)).execute(&mut c).await?;
    c.close().await
}
