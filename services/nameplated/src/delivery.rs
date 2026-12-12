//! The webhook: every event, in order, at least once, signed per Standard Webhooks.
//!
//! One endpoint (`NAMEPLATE_WEBHOOK_URL`) and one key (`NAMEPLATE_WEBHOOK_SECRET` or
//! `NAMEPLATE_WEBHOOK_SECRET_FILE`, `whsec_…`); without both the webhook is off and the
//! feed is the only way out. Each event is one `POST` of its structured CloudEvent
//! (`application/cloudevents+json`) with `webhook-id` (the event id), `webhook-timestamp`
//! and `webhook-signature`. A 2xx answer moves the cursor in `webhook_delivery` past
//! it; anything else (another status, a timeout, a refused connection, a redirect) is
//! retried after 1 s, 2 s, 4 s … up to [`Backoff::cap`], the same event again, so the
//! receiver sees the events in order and deduplicates on `webhook-id`.
//!
//! The cursor lives in the database, so a restart resumes where delivery stopped, and
//! the row is locked while one event is in flight, so a second `serve` against the same
//! database waits instead of sending twice. A slow or absent receiver never makes the
//! register unready: its backlog is reported on `/readyz` under `info.webhook` and logged.
//!
//! An `http://` endpoint is refused unless it is this machine or a host the operator
//! listed in `NAMEPLATE_ALLOW_HOSTS` ([`AllowHosts`]): events leave the host encrypted, or
//! stay inside a private network the operator named. Redirects are not followed.

use std::time::Duration;

use jiff::Timestamp;
use nameplate_service::config::{self, ConfigError};
use nameplate_service::health::Readiness;
use nameplate_service::shutdown::Shutdown;
use nameplate_service::webhook::{self, Key, WebhookError};
use reqwest::Url;
use sqlx::Row as _;
use sqlx::postgres::PgPool;

use crate::store::Store;

/// The name under which `/readyz` reports the webhook.
pub const INFO: &str = "webhook";

/// How long one delivery may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// How often an idle worker looks for new events.
pub const POLL: Duration = Duration::from_secs(1);

/// The retry schedule: `first`, doubled per failure, at most `cap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    /// The wait after the first failure.
    pub first: Duration,
    /// The longest wait.
    pub cap: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self { first: Duration::from_secs(1), cap: Duration::from_secs(600) }
    }
}

impl Backoff {
    /// The wait after `attempts` failures in a row (at least one).
    pub fn after(&self, attempts: u32) -> Duration {
        let factor = 1u32.checked_shl(attempts.saturating_sub(1).min(31)).unwrap_or(u32::MAX);
        self.first.saturating_mul(factor).min(self.cap)
    }
}

/// Why the webhook settings do not hold. German: the operator reads it.
#[derive(Debug)]
pub enum SettingsError {
    /// A setting could not be read.
    Config(ConfigError),
    /// The URL is not an [`endpoint`].
    Endpoint(EndpointError),
    /// The URL without the secret.
    SecretMissing,
    /// The secret without the URL.
    UrlMissing,
    /// The secret is not a `whsec_` key.
    Secret(WebhookError),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (url, secret) = (config::env_var("webhook-url"), config::env_var("webhook-secret"));
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Endpoint(e) => write!(f, "{url}: {e}"),
            Self::SecretMissing => {
                write!(
                    f,
                    "{url} ist gesetzt, aber {secret} (oder {}) fehlt.",
                    config::file_var("webhook-secret")
                )
            }
            Self::UrlMissing => write!(f, "{secret} ist gesetzt, aber {url} fehlt."),
            Self::Secret(e) => write!(f, "{secret}: {e}"),
        }
    }
}

impl std::error::Error for SettingsError {}

/// Why a URL is not an [`endpoint`]; the caller names the setting.
#[derive(Debug, PartialEq, Eq)]
pub enum EndpointError {
    /// It does not parse, or is not `http`/`https`.
    Url(String),
    /// `http://` to another machine.
    Plaintext(String),
    /// It carries a user or a password (not echoed).
    Credentials,
}

impl std::fmt::Display for EndpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Url(u) => write!(f, "„{u}“ ist keine http- oder https-URL."),
            Self::Plaintext(u) => write!(
                f,
                "„{u}“: unverschlüsselt (http://) nur an diese Maschine (127.0.0.1, ::1, localhost) oder an einen Host aus {}; sonst https://.",
                config::env_var(ALLOW_HOSTS)
            ),
            Self::Credentials => f.write_str("Zugangsdaten gehören nicht in die URL."),
        }
    }
}

impl std::error::Error for EndpointError {}

/// Where the events go and how they are signed.
#[derive(Debug, Clone)]
pub struct Webhook {
    /// The endpoint.
    pub url: Url,
    /// The signing key.
    pub key: Key,
    /// The retry schedule.
    pub backoff: Backoff,
}

impl Webhook {
    /// A webhook to `url`, signed with `secret` (`whsec_…`).
    pub fn new(url: &str, secret: &str, allow: &AllowHosts) -> Result<Self, SettingsError> {
        Ok(Self {
            url: endpoint(url, allow).map_err(SettingsError::Endpoint)?,
            key: Key::parse(secret).map_err(SettingsError::Secret)?,
            backoff: Backoff::default(),
        })
    }

    /// From `NAMEPLATE_WEBHOOK_URL` and `NAMEPLATE_WEBHOOK_SECRET` (or `…_FILE`); `None`
    /// when neither is set.
    pub fn from_env(allow: &AllowHosts) -> Result<Option<Self>, SettingsError> {
        let url = config::setting("webhook-url").map_err(SettingsError::Config)?;
        let secret = config::secret("webhook-secret").map_err(SettingsError::Config)?;
        match (url, secret) {
            (None, None) => Ok(None),
            (Some(_), None) => Err(SettingsError::SecretMissing),
            (None, Some(_)) => Err(SettingsError::UrlMissing),
            (Some(u), Some(s)) => Self::new(&u, s.expose(), allow).map(Some),
        }
    }

    /// The endpoint without path and query, for logs and `/readyz`: a path may hold a token.
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }
}

/// The setting that lists the hosts reachable over plain http.
pub const ALLOW_HOSTS: &str = "allow-hosts";

/// Hosts nameplate may reach over plain `http` besides this machine: the names of a private
/// network the operator controls, such as Compose services (`fieldlinkd,idp`). Each entry
/// is a bare host name or an IP literal, matched exactly; a wildcard, scheme, port, path or
/// user is refused, so a typo cannot turn TLS off for a public name (SR-005).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AllowHosts(Vec<String>);

impl AllowHosts {
    /// Parse a comma-separated list; an empty list allows nothing beyond loopback.
    ///
    /// # Errors
    ///
    /// The first entry that is not a bare host name or IP literal, in German.
    pub fn parse(list: &str) -> Result<Self, String> {
        let mut hosts = Vec::new();
        if list.trim().is_empty() {
            return Ok(Self(hosts));
        }
        for entry in list.split(',') {
            let e = entry.trim().to_ascii_lowercase();
            let label = |l: &str| {
                !l.is_empty()
                    && l.len() <= 63
                    && !l.starts_with('-')
                    && !l.ends_with('-')
                    && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            };
            let name = e.len() <= 253 && e.split('.').all(label);
            if !(name || e.parse::<std::net::IpAddr>().is_ok()) {
                return Err(format!(
                    "{}: „{}“ ist kein Hostname: erwartet wie „fieldlinkd“ oder „10.0.0.7“, ohne Schema, Port, Pfad oder *.",
                    config::env_var(ALLOW_HOSTS),
                    entry.trim().chars().filter(|c| !c.is_control()).take(64).collect::<String>()
                ));
            }
            hosts.push(e);
        }
        Ok(Self(hosts))
    }

    /// From `NAMEPLATE_ALLOW_HOSTS`; empty when unset.
    ///
    /// # Errors
    ///
    /// The setting cannot be read or an entry is refused.
    pub fn from_env() -> Result<Self, String> {
        config::setting(ALLOW_HOSTS)
            .map_err(|e| e.to_string())?
            .map_or_else(|| Ok(Self::default()), |l| Self::parse(&l))
    }

    /// Whether `host` is listed.
    pub fn allows(&self, host: &url::Host<&str>) -> bool {
        self.0.iter().any(|e| match host {
            url::Host::Domain(d) => d.eq_ignore_ascii_case(e),
            url::Host::Ipv4(ip) => {
                e.parse::<std::net::IpAddr>().is_ok_and(|x| x == std::net::IpAddr::V4(*ip))
            }
            url::Host::Ipv6(ip) => {
                e.parse::<std::net::IpAddr>().is_ok_and(|x| x == std::net::IpAddr::V6(*ip))
            }
        })
    }

    /// The listed hosts, for `/readyz`.
    pub fn hosts(&self) -> &[String] {
        &self.0
    }
}

/// An endpoint: `https://`, or `http://` to this machine or a listed host; no credentials.
pub fn endpoint(url: &str, allow: &AllowHosts) -> Result<Url, EndpointError> {
    let u = Url::parse(url.trim()).map_err(|_| EndpointError::Url(url.to_owned()))?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(EndpointError::Credentials);
    }
    let plain_ok = match u.host() {
        Some(url::Host::Domain(d)) => {
            d.eq_ignore_ascii_case("localhost") || allow.allows(&url::Host::Domain(d))
        }
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || allow.allows(&url::Host::Ipv4(ip)),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback() || allow.allows(&url::Host::Ipv6(ip)),
        None => return Err(EndpointError::Url(url.to_owned())),
    };
    match u.scheme() {
        "https" => Ok(u),
        "http" if plain_ok => Ok(u),
        "http" => Err(EndpointError::Plaintext(url.to_owned())),
        _ => Err(EndpointError::Url(url.to_owned())),
    }
}

/// What one turn of the worker did.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    /// An event was delivered.
    Delivered(i64),
    /// Nothing to deliver.
    Idle,
    /// Another worker holds the cursor.
    Elsewhere,
    /// The receiver did not take it; failures in a row so far.
    Failed { seq: i64, attempts: u32, error: String },
}

/// Deliver until shutdown, in the background.
pub fn spawn(
    store: Store,
    hook: Webhook,
    readiness: Readiness,
    shutdown: Shutdown,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(store, hook, readiness, shutdown))
}

/// Deliver until shutdown.
pub async fn run(store: Store, hook: Webhook, readiness: Readiness, shutdown: Shutdown) {
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(TIMEOUT)
        .user_agent(concat!("nameplated/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "webhook: no HTTP client; delivery is off");
            return;
        }
    };
    let pool = store.pool().clone();
    tracing::info!(endpoint = %hook.origin(), "webhook: delivering");
    let mut reported = std::time::Instant::now().checked_sub(Duration::from_secs(60));
    loop {
        let turn = tokio::select! {
            () = shutdown.wait() => return,
            t = turn(&pool, &client, &hook) => t,
        };
        let wait = match &turn {
            Ok(Turn::Delivered(_)) => Duration::ZERO,
            Ok(Turn::Idle | Turn::Elsewhere) => POLL,
            Ok(Turn::Failed { seq, attempts, error }) => {
                let wait = hook.backoff.after(*attempts);
                tracing::warn!(seq, attempts, error = %error, retry_in = ?wait, "webhook: not delivered");
                wait
            }
            Err(e) => {
                tracing::warn!(error = %e, "webhook: the outbox did not answer");
                POLL
            }
        };
        let due = reported.is_none_or(|r| r.elapsed() >= Duration::from_secs(1));
        if !matches!(turn, Ok(Turn::Delivered(_))) || due {
            if let Ok(info) = report(&pool, &hook).await {
                readiness.inform(INFO, info);
            }
            reported = Some(std::time::Instant::now());
        }
        if !wait.is_zero() {
            tokio::select! {
                () = shutdown.wait() => return,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }
}

/// Deliver the next event, holding the cursor row while it is in flight.
async fn turn(pool: &PgPool, client: &reqwest::Client, hook: &Webhook) -> Result<Turn, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(row) =
        sqlx::query("SELECT delivered_seq, attempts FROM webhook_delivery FOR UPDATE SKIP LOCKED")
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(Turn::Elsewhere);
    };
    let (cursor, attempts): (i64, i32) = (row.get(0), row.get(1));
    let Some(next) = sqlx::query(
        "SELECT seq, id, type, subject, \
         to_char(time AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), data::text FROM event_outbox \
         WHERE seq > $1 ORDER BY seq LIMIT 1",
    )
    .bind(cursor)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Turn::Idle);
    };
    let stored = crate::outbox::stored(&next);
    let outcome = match stored.event() {
        Ok(event) => {
            send(client, hook, &stored.id.to_string(), &nameplate_events::envelope::to_json(&event)).await
        }
        Err(e) => Err(format!("event {}: {e}", stored.seq)),
    };
    let turn = match outcome {
        Ok(()) => {
            sqlx::query(
                "UPDATE webhook_delivery SET delivered_seq = $1, delivered_at = now(), attempts = 0, last_error = NULL",
            )
            .bind(stored.seq)
            .execute(&mut *tx)
            .await?;
            Turn::Delivered(stored.seq)
        }
        Err(error) => {
            let attempts = u32::try_from(attempts).unwrap_or(0).saturating_add(1);
            sqlx::query("UPDATE webhook_delivery SET attempts = $1, last_error = $2")
                .bind(i32::try_from(attempts).unwrap_or(i32::MAX))
                .bind(&error)
                .execute(&mut *tx)
                .await?;
            Turn::Failed { seq: stored.seq, attempts, error }
        }
    };
    tx.commit().await?;
    Ok(turn)
}

/// One signed `POST`; the reason it failed.
async fn send(client: &reqwest::Client, hook: &Webhook, id: &str, body: &[u8]) -> Result<(), String> {
    let mut req = client
        .post(hook.url.clone())
        .header(reqwest::header::CONTENT_TYPE, nameplate_events::envelope::CONTENT_TYPE);
    for (name, value) in webhook::headers(&hook.key, id, Timestamp::now().as_second(), body) {
        req = req.header(name, value);
    }
    match req.body(body.to_vec()).send().await {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
        // Without the URL: its path may hold a token.
        Err(e) => Err(e.without_url().to_string()),
    }
}

/// The backlog, for `/readyz`.
async fn report(pool: &PgPool, hook: &Webhook) -> Result<serde_json::Value, sqlx::Error> {
    let r = sqlx::query(
        "SELECT d.delivered_seq, d.attempts, d.last_error, \
                to_char(d.delivered_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                (SELECT count(*) FROM event_outbox e WHERE e.seq > d.delivered_seq), \
                (SELECT extract(epoch FROM now() - min(e.time))::bigint FROM event_outbox e WHERE e.seq > d.delivered_seq) \
         FROM webhook_delivery d",
    )
    .fetch_one(pool)
    .await?;
    Ok(serde_json::json!({
        "endpoint": hook.origin(),
        "delivered_seq": r.get::<i64, _>(0),
        "delivered_at": r.get::<Option<String>, _>(3),
        "pending": r.get::<i64, _>(4),
        "lag_seconds": r.get::<Option<i64>, _>(5).unwrap_or(0).max(0),
        "attempts": r.get::<i32, _>(1),
        "last_error": r.get::<Option<String>, _>(2),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";

    #[test]
    fn plaintext_only_to_this_machine() {
        for ok in [
            "https://erp.example/hooks/nameplate",
            "http://127.0.0.1:9000/x",
            "http://[::1]/",
            "http://localhost:8080/h",
        ] {
            assert!(Webhook::new(ok, SECRET, &AllowHosts::default()).is_ok(), "{ok}");
        }
        for (bad, why) in [
            ("http://erp.example/hook", "plaintext"),
            ("http://10.0.0.1/hook", "plaintext"),
            ("http://127.0.0.1.nip.io/hook", "plaintext"),
            ("ftp://127.0.0.1/", "url"),
            ("file:///etc/passwd", "url"),
            ("erp.example", "url"),
            ("https://user:pw@erp.example/", "credentials"),
        ] {
            let e = Webhook::new(bad, SECRET, &AllowHosts::default()).unwrap_err();
            assert!(!e.to_string().contains("user:pw"), "never echo credentials: {e}");
            let got = match e {
                SettingsError::Endpoint(EndpointError::Plaintext(_)) => "plaintext",
                SettingsError::Endpoint(EndpointError::Url(_)) => "url",
                SettingsError::Endpoint(EndpointError::Credentials) => "credentials",
                _ => "other",
            };
            assert_eq!(got, why, "{bad}: {e}");
        }
        assert!(matches!(
            Webhook::new("https://erp.example/", "geheim", &AllowHosts::default()),
            Err(SettingsError::Secret(_))
        ));
    }

    #[test]
    fn the_origin_hides_the_path() {
        let w =
            Webhook::new("https://erp.example:8443/hooks/t0k3n?x=1", SECRET, &AllowHosts::default()).unwrap();
        assert_eq!(w.origin(), "https://erp.example:8443");
        assert!(!format!("{:?}", w.key).contains("MfKQ"));
    }

    #[test]
    fn the_backoff_doubles_up_to_its_cap() {
        let b = Backoff::default();
        let secs: Vec<u64> =
            [1, 2, 3, 4, 10, 11, 40, u32::MAX].iter().map(|n| b.after(*n).as_secs()).collect();
        assert_eq!(secs, [1, 2, 4, 8, 512, 600, 600, 600]);
        assert_eq!(b.after(0), Duration::from_secs(1));
    }

    #[test]
    fn only_listed_hosts_are_reached_over_plain_http() {
        let allow = AllowHosts::parse(" fieldlinkd, IDP ,10.0.0.7").unwrap();
        for ok in [
            "http://fieldlinkd:8080/api/v1/workOrder",
            "http://idp:8080/demo/token",
            "http://10.0.0.7/h",
            "http://FieldLinkD/x",
        ] {
            assert!(endpoint(ok, &allow).is_ok(), "{ok}");
        }
        for (bad, why) in [
            ("http://fieldlinkd.evil.org/x", "plaintext"),
            ("http://evilfieldlinkd/x", "plaintext"),
            ("http://10.0.0.8/x", "plaintext"),
            ("http://user:pw@fieldlinkd/x", "credentials"),
        ] {
            let e = endpoint(bad, &allow).unwrap_err();
            let got = match e {
                EndpointError::Plaintext(_) => "plaintext",
                EndpointError::Credentials => "credentials",
                EndpointError::Url(_) => "url",
            };
            assert_eq!(got, why, "{bad}");
        }
        let said = EndpointError::Plaintext("http://x/".into()).to_string();
        assert!(said.contains("NAMEPLATE_ALLOW_HOSTS"), "{said}");
        assert!(
            endpoint("http://fieldlinkd/x", &AllowHosts::default()).is_err(),
            "nothing listed: https only"
        );
    }

    #[test]
    fn an_entry_is_a_bare_host_name() {
        for bad in ["*.internal", "http://x", "x:80", "x/y", "u@x", "a,,b", "a, ", "-x", "x y"] {
            let e = AllowHosts::parse(bad).unwrap_err();
            assert!(e.starts_with("NAMEPLATE_ALLOW_HOSTS"), "{bad}: {e}");
        }
        assert_eq!(AllowHosts::parse("").unwrap(), AllowHosts::default());
        assert_eq!(AllowHosts::parse("a-b.c,::1").unwrap().hosts(), ["a-b.c", "::1"]);
    }
}
