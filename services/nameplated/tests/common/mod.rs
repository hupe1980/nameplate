//! One fresh database per test: the owner applies the schema, the store runs as the
//! runtime role. Skipped (returns `None`) without `NAMEPLATE_TEST_DATABASE_URL`, the
//! owner's URL of a server with the role `nameplate_app` (see `compose.yaml`).

#![allow(dead_code)]

use nameplated::store::Store;
use sqlx::Connection as _;
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};

/// A test database; left for the sweep, not dropped, so a failure can be looked at.
pub struct TestDb {
    pub store: Store,
    pub owner: PgConnectOptions,
    pub name: String,
}

pub async fn fresh() -> Option<TestDb> {
    let url = std::env::var("NAMEPLATE_TEST_DATABASE_URL").ok()?;
    let admin: PgConnectOptions = url.parse().expect("NAMEPLATE_TEST_DATABASE_URL");
    let name = format!("np_test_{}", uuid::Uuid::now_v7().simple());
    let mut c = PgConnection::connect_with(&admin).await.expect("connect as owner");
    sweep(&mut c).await;
    // The name is ours: a fixed prefix and a UUID in hex.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&mut c)
        .await
        .expect("create database");
    let owner = admin.clone().database(&name);
    let mut o = PgConnection::connect_with(&owner).await.expect("connect to the test database");
    sqlx::raw_sql(nameplated::store::SCHEMA).execute(&mut o).await.expect("apply the schema");
    let password = std::env::var("NAMEPLATE_TEST_APP_PASSWORD").unwrap_or_else(|_| "nameplate_app".into());
    let app = owner.clone().username("nameplate_app").password(&password);
    let pool =
        PgPoolOptions::new().max_connections(4).connect_with(app).await.expect("connect as nameplate_app");
    Some(TestDb { store: Store::from_pool(pool), owner, name })
}

/// Skip a test without a database, loudly.
#[macro_export]
macro_rules! db_or_skip {
    () => {
        match common::fresh().await {
            Some(db) => db,
            None => {
                eprintln!("skipped: NAMEPLATE_TEST_DATABASE_URL is not set (just db-up, then just test-db)");
                return;
            }
        }
    };
}

/// Drop test databases older than an hour; the UUIDv7 in the name carries the time.
async fn sweep(c: &mut PgConnection) {
    let names: Vec<String> =
        sqlx::query_scalar("SELECT datname FROM pg_database WHERE datname LIKE 'np\\_test\\_%'")
            .fetch_all(&mut *c)
            .await
            .unwrap_or_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    for name in names {
        let Some(ms) =
            name.strip_prefix("np_test_").and_then(|h| u128::from_str_radix(h.get(..12)?, 16).ok())
        else {
            continue;
        };
        if now.saturating_sub(ms) > 3_600_000 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            let _ =
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")))
                    .execute(&mut *c)
                    .await;
        }
    }
}

/// A connection of the owner to the test database: to bypass the code, or to plant drift.
pub async fn owner(db: &TestDb) -> PgConnection {
    PgConnection::connect_with(&db.owner).await.expect("connect as owner")
}

/// A connection of the runtime role to the test database.
pub async fn app(db: &TestDb) -> sqlx::pool::PoolConnection<sqlx::Postgres> {
    db.store.pool().acquire().await.expect("connect as nameplate_app")
}
