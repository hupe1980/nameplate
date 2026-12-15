//! Requests out: each `ready` work-request@1 Request is `POST`ed to `NAMEPLATE_WORK_URL`.
//!
//! Without the URL nothing is sent (Schattenbetrieb): the requests are built and shown,
//! and `nameplated work export` writes them out. With it, a worker sends one request at a
//! time, its row locked while in flight, so a second `serve` against the same database
//! waits instead of sending twice. Each `POST` carries `Idempotency-Key` (the
//! `client_reference`) and a bearer token from the operator's OAuth client-credentials
//! grant (`NAMEPLATE_WORK_TOKEN_URL`, `_CLIENT_ID`, `_CLIENT_SECRET[_FILE]`, `_SCOPE`).
//!
//! Answers follow the stack's REF-4. A 2xx marks the request `sent` (and keeps a returned
//! work order id); `400` or `422` marks it `rejected` with the receiver's reason; a `401`
//! drops the token once; a `409` (the first is still being processed) and anything else is
//! tried again after the [`Backoff`], or after `Retry-After` when that is longer. Endpoints are `https://`, or
//! `http://` to this machine or a host in `NAMEPLATE_ALLOW_HOSTS`; redirects are not followed.

use std::time::{Duration, Instant};

use nameplate_service::config::{self, ConfigError, Secret};
use nameplate_service::health::Readiness;
use nameplate_service::shutdown::Shutdown;
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use sqlx::Row as _;
use sqlx::postgres::PgPool;
use tokio::sync::Mutex;

use crate::delivery::{AllowHosts, Backoff, endpoint};
use crate::store::Store;

/// The name under which `/readyz` reports the sender.
pub const INFO: &str = "work";

/// How long one `POST` may take.
pub const TIMEOUT: Duration = Duration::from_secs(15);

/// How often an idle worker looks for ready requests.
pub const POLL: Duration = Duration::from_secs(2);

/// Why the sender's settings do not hold. German.
#[derive(Debug)]
pub enum SettingsError {
    /// A setting could not be read.
    Config(ConfigError),
    /// A URL is not an endpoint ([`endpoint`]).
    Endpoint(&'static str, crate::delivery::EndpointError),
    /// The URL is set, a grant setting is not.
    Missing(&'static str),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Endpoint(key, e) => write!(f, "{}: {e}", config::env_var(key)),
            Self::Missing(key) => {
                write!(f, "{} ist gesetzt, aber {} fehlt.", config::env_var("work-url"), config::env_var(key))
            }
        }
    }
}

impl std::error::Error for SettingsError {}

/// Where requests go and how the sender signs in.
#[derive(Debug, Clone)]
pub struct Sender {
    /// The receiving endpoint.
    pub url: Url,
    /// The token endpoint.
    pub token_url: Url,
    /// The OAuth client.
    pub client_id: String,
    /// Its secret.
    pub client_secret: Secret,
    /// The scope asked for, if any.
    pub scope: Option<String>,
    /// The retry schedule.
    pub backoff: Backoff,
}

impl Sender {
    /// From the environment; `None` without `NAMEPLATE_WORK_URL` (Schattenbetrieb).
    pub fn from_env(allow: &AllowHosts) -> Result<Option<Self>, SettingsError> {
        let get = |k| config::setting(k).map_err(SettingsError::Config);
        let Some(url) = get("work-url")? else { return Ok(None) };
        let url = endpoint(&url, allow).map_err(|e| SettingsError::Endpoint("work-url", e))?;
        let token_url = get("work-token-url")?.ok_or(SettingsError::Missing("work-token-url"))?;
        let token_url =
            endpoint(&token_url, allow).map_err(|e| SettingsError::Endpoint("work-token-url", e))?;
        let client_id = get("work-client-id")?.ok_or(SettingsError::Missing("work-client-id"))?;
        let client_secret = config::secret("work-client-secret")
            .map_err(SettingsError::Config)?
            .ok_or(SettingsError::Missing("work-client-secret"))?;
        Ok(Some(Self {
            url,
            token_url,
            client_id,
            client_secret,
            scope: get("work-scope")?,
            backoff: Backoff::default(),
        }))
    }

    /// The receiving endpoint's origin, for logs and `/readyz`.
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }
}

/// An access token and when to stop using it.
#[derive(Default)]
struct Token(Option<(String, Instant)>);

#[derive(Deserialize)]
struct Granted {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

/// Ask the token endpoint for a client-credentials token (RFC 6749 § 4.4, client
/// authentication by HTTP Basic as § 2.3.1 describes).
async fn grant(client: &reqwest::Client, s: &Sender) -> Result<(String, Instant), String> {
    let enc = |v: &str| url::form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>();
    let body = {
        let mut b = url::form_urlencoded::Serializer::new(String::new());
        b.append_pair("grant_type", "client_credentials");
        if let Some(scope) = &s.scope {
            b.append_pair("scope", scope);
        }
        b.finish()
    };
    let r = client
        .post(s.token_url.clone())
        .basic_auth(enc(&s.client_id), Some(enc(s.client_secret.expose())))
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(reqwest::header::ACCEPT, "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Token: {}", e.without_url()))?;
    if !r.status().is_success() {
        return Err(format!("Token: HTTP {}", r.status().as_u16()));
    }
    let g: Granted = r.json().await.map_err(|e| format!("Token: {}", e.without_url()))?;
    // Renewed a little early; a token without a lifetime is used for five minutes.
    let life = Duration::from_secs(g.expires_in.unwrap_or(300).saturating_sub(30).max(10));
    Ok((g.access_token, Instant::now() + life))
}

/// Send until shutdown, in the background.
pub fn spawn(
    store: Store,
    sender: Sender,
    readiness: Readiness,
    shutdown: Shutdown,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(store, sender, readiness, shutdown))
}

/// What one turn did.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    Sent,
    Rejected,
    Idle,
    Failed { reference: String, attempts: u32, error: String },
}

/// The sender's client: no redirects, bounded in time.
fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(TIMEOUT)
        .user_agent(concat!("nameplated/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Send until shutdown.
pub async fn run(store: Store, sender: Sender, readiness: Readiness, shutdown: Shutdown) {
    let client = match client() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "work: no HTTP client; sending is off");
            return;
        }
    };
    let pool = store.pool().clone();
    let token = Mutex::new(Token::default());
    tracing::info!(endpoint = %sender.origin(), "work: sending requests");
    loop {
        let turn = tokio::select! {
            () = shutdown.wait() => return,
            t = turn(&pool, &client, &sender, &token) => t,
        };
        let wait = match &turn {
            Ok(Turn::Sent | Turn::Rejected) => Duration::ZERO,
            Ok(Turn::Idle) => POLL,
            Ok(Turn::Failed { reference, attempts, error }) => {
                tracing::warn!(%reference, attempts, error = %error, "work: not sent");
                Duration::ZERO
            }
            Err(e) => {
                tracing::warn!(error = %e, "work: the store did not answer");
                POLL
            }
        };
        if !matches!(turn, Ok(Turn::Sent | Turn::Rejected))
            && let Ok(info) = report(&pool, &sender).await
        {
            readiness.inform(INFO, info);
        }
        if !wait.is_zero() {
            tokio::select! {
                () = shutdown.wait() => return,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }
}

/// What the receiver answered.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Taken(Option<String>),
    Refused(String),
    Unauthorized,
    /// Try again: the receiver's words, and its `Retry-After` when it gave one.
    Retry(String, Option<Duration>),
}

/// The longest `Retry-After` honoured: a receiver cannot park a request for longer.
const RETRY_AFTER_CAP: Duration = Duration::from_secs(3600);

#[derive(Deserialize)]
struct Taken {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    work_order: Option<TakenOrder>,
}

#[derive(Deserialize)]
struct TakenOrder {
    id: String,
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

/// Text from another system, kept: one line, at most `max` characters.
fn clip(s: &str, max: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect::<String>().trim().to_owned()
}

async fn post(client: &reqwest::Client, s: &Sender, token: &str, reference: &str, document: &str) -> Answer {
    let r = client
        .post(s.url.clone())
        .bearer_auth(token)
        .header("Idempotency-Key", reference)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::ACCEPT, "application/json, application/problem+json")
        .body(document.to_owned())
        .send()
        .await;
    let r = match r {
        Ok(r) => r,
        // Without the URL: its path may hold a token.
        Err(e) => return Answer::Retry(e.without_url().to_string(), None),
    };
    let status = r.status();
    let after = r.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| retry_after(v.as_bytes()));
    let body = r.bytes().await.unwrap_or_default();
    match answer(status, &body) {
        Answer::Retry(why, None)
            if matches!(
                status,
                StatusCode::CONFLICT | StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
            ) =>
        {
            Answer::Retry(why, after)
        }
        a => a,
    }
}

/// `Retry-After` as delta-seconds (RFC 9110 § 10.2.3), at most [`RETRY_AFTER_CAP`]. The
/// date form and anything else is ignored: the backoff holds.
fn retry_after(v: &[u8]) -> Option<Duration> {
    let v = std::str::from_utf8(v).ok()?.trim();
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // All digits: too large to parse means larger than the cap.
    Some(v.parse::<u64>().map_or(RETRY_AFTER_CAP, Duration::from_secs).min(RETRY_AFTER_CAP))
}

/// What an answer means, under REF-4: `400` and `422` are final; `409` says the first send
/// is still being processed, so asking again later gets its answer.
fn answer(status: StatusCode, body: &[u8]) -> Answer {
    let why = || {
        let words = serde_json::from_slice::<Refusal>(body).ok().and_then(|p| p.detail.or(p.title));
        let code = format!("HTTP {}", status.as_u16());
        clip(&words.map_or(code.clone(), |w| format!("{code}: {w}")), 300)
    };
    match status {
        s if s.is_success() => {
            let t: Option<Taken> = serde_json::from_slice(body).ok();
            let id = t.and_then(|t| t.work_order.map(|o| o.id).or(t.id)).map(|id| clip(&id, 128));
            Answer::Taken(id.filter(|i| !i.is_empty()))
        }
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
            let words = serde_json::from_slice::<Refusal>(body).ok().and_then(|p| p.detail.or(p.title));
            Answer::Refused(clip(&words.unwrap_or_else(|| format!("HTTP {}", status.as_u16())), 300))
        }
        StatusCode::UNAUTHORIZED => Answer::Unauthorized,
        _ => Answer::Retry(why(), None),
    }
}

/// Send the next ready request, holding its row while it is in flight.
async fn turn(
    pool: &PgPool,
    client: &reqwest::Client,
    s: &Sender,
    token: &Mutex<Token>,
) -> Result<Turn, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query(
        "SELECT reference, document::text, attempts FROM work_request \
         WHERE state = 'ready' AND (next_attempt IS NULL OR next_attempt <= now()) \
         ORDER BY plan_id, visit, part LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Turn::Idle);
    };
    let (reference, document, attempts): (String, String, i32) = (row.get(0), row.get(1), row.get(2));
    let mut answer = Answer::Unauthorized;
    // A token the receiver refused is dropped and asked for once more.
    for _ in 0..2 {
        let mut held = token.lock().await;
        let bearer = match &held.0 {
            Some((t, until)) if *until > Instant::now() => t.clone(),
            _ => match grant(client, s).await {
                Ok(fresh) => {
                    held.0 = Some(fresh.clone());
                    fresh.0
                }
                Err(e) => {
                    answer = Answer::Retry(e, None);
                    break;
                }
            },
        };
        drop(held);
        answer = post(client, s, &bearer, &reference, &document).await;
        if !matches!(answer, Answer::Unauthorized) {
            break;
        }
        token.lock().await.0 = None;
    }
    let turn = match answer {
        Answer::Taken(work_order) => {
            sqlx::query(
                "UPDATE work_request SET state = 'sent', state_at = now(), sent_at = now(), attempts = 0, \
                 next_attempt = NULL, last_error = NULL, work_order = coalesce($2, work_order) WHERE reference = $1",
            )
            .bind(&reference)
            .bind(work_order)
            .execute(&mut *tx)
            .await?;
            tracing::info!(%reference, "work: sent");
            Turn::Sent
        }
        Answer::Refused(reason) => {
            sqlx::query(
                "UPDATE work_request SET state = 'rejected', state_at = now(), reason = $2, \
                 next_attempt = NULL, last_error = NULL WHERE reference = $1",
            )
            .bind(&reference)
            .bind(&reason)
            .execute(&mut *tx)
            .await?;
            tracing::warn!(%reference, %reason, "work: rejected");
            Turn::Rejected
        }
        Answer::Unauthorized | Answer::Retry(..) => {
            let (error, floor) = match answer {
                Answer::Retry(e, after) => (clip(&e, 300), after),
                _ => ("HTTP 401".to_owned(), None),
            };
            let attempts = u32::try_from(attempts).unwrap_or(0).saturating_add(1);
            let wait = s.backoff.after(attempts).max(floor.unwrap_or_default());
            sqlx::query(
                "UPDATE work_request SET attempts = $2, last_error = $3, \
                 next_attempt = now() + make_interval(secs => $4) WHERE reference = $1",
            )
            .bind(&reference)
            .bind(i32::try_from(attempts).unwrap_or(i32::MAX))
            .bind(&error)
            .bind(wait.as_secs_f64())
            .execute(&mut *tx)
            .await?;
            Turn::Failed { reference, attempts, error }
        }
    };
    tx.commit().await?;
    Ok(turn)
}

/// What waits, for `/readyz`.
async fn report(pool: &PgPool, s: &Sender) -> Result<serde_json::Value, sqlx::Error> {
    let r = sqlx::query(
        "SELECT count(*) FILTER (WHERE state = 'ready'), count(*) FILTER (WHERE state = 'ready' AND attempts > 0), \
                (SELECT last_error FROM work_request WHERE state = 'ready' AND last_error IS NOT NULL \
                 ORDER BY next_attempt DESC LIMIT 1) \
         FROM work_request",
    )
    .fetch_one(pool)
    .await?;
    Ok(serde_json::json!({
        "endpoint": s.origin(),
        "shadow": false,
        "ready": r.get::<i64, _>(0),
        "retrying": r.get::<i64, _>(1),
        "last_error": r.get::<Option<String>, _>(2),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_the_receiver_is_one_short_line() {
        assert_eq!(clip("Zähler\nfehlt\u{7}", 300), "Zähler fehlt");
        assert_eq!(clip(&"x".repeat(400), 300).chars().count(), 300);
    }

    #[tokio::test]
    async fn no_secret_in_an_error_and_no_redirect_followed() {
        const SECRET: &str = "s3cr3t-of-the-client";
        let echo =
            || async { (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("bad client {SECRET}")) };
        let away = || async {
            (axum::http::StatusCode::TEMPORARY_REDIRECT, [("location", "https://other.example/")])
        };
        let app = axum::Router::new()
            .route("/token", axum::routing::post(echo))
            .route("/work", axum::routing::post(away));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let s = Sender {
            url: format!("http://{addr}/work").parse().unwrap(),
            token_url: format!("http://{addr}/token").parse().unwrap(),
            client_id: "nameplate".into(),
            client_secret: Secret::new(SECRET),
            scope: None,
            backoff: Backoff::default(),
        };
        let c = client().unwrap();
        assert_eq!(grant(&c, &s).await.unwrap_err(), "Token: HTTP 500");
        assert!(!format!("{s:?}").contains(SECRET));
        assert_eq!(
            post(&c, &s, "t", "nameplate:plan/P-1/0001", "{}").await,
            Answer::Retry("HTTP 307".into(), None)
        );
    }

    /// REF-4: 400 and 422 final, 409 tried again [010-nachweis/SR-002].
    #[test]
    fn each_answer_means_one_thing() {
        let refused =
            |s: u16| answer(StatusCode::from_u16(s).unwrap(), r#"{"detail":"Zähler unbekannt"}"#.as_bytes());
        for s in [400, 422] {
            assert_eq!(refused(s), Answer::Refused("Zähler unbekannt".into()), "{s}");
        }
        // REF-4: the first send is still being processed; ask again later.
        assert_eq!(refused(409), Answer::Retry("HTTP 409: Zähler unbekannt".into(), None));
        assert_eq!(answer(StatusCode::CONFLICT, b""), Answer::Retry("HTTP 409".into(), None));
        assert_eq!(answer(StatusCode::CREATED, br#"{"id":"wo-1"}"#), Answer::Taken(Some("wo-1".into())));
        assert_eq!(answer(StatusCode::ACCEPTED, b""), Answer::Taken(None));
        assert_eq!(answer(StatusCode::UNAUTHORIZED, b""), Answer::Unauthorized);
        for s in [403, 404, 429, 500, 503] {
            assert_eq!(refused(s), Answer::Retry(format!("HTTP {s}: Zähler unbekannt"), None), "{s}");
        }
        assert_eq!(answer(StatusCode::BAD_GATEWAY, b"<html>"), Answer::Retry("HTTP 502".into(), None));
    }

    /// [010-nachweis/SR-003]
    #[test]
    fn a_receivers_words_are_one_short_line() {
        let detail = format!(r#"{{"detail":"<script>{}\nx"}}"#, "a".repeat(500));
        let Answer::Retry(why, _) = answer(StatusCode::CONFLICT, detail.as_bytes()) else { panic!() };
        assert_eq!(why.chars().count(), 300);
        assert!(why.starts_with("HTTP 409: <script>"));
        assert!(!why.chars().any(char::is_control));
    }

    /// [010-nachweis/SR-001]
    #[test]
    fn retry_after_is_seconds_and_bounded() {
        assert_eq!(retry_after(b"30"), Some(Duration::from_secs(30)));
        assert_eq!(retry_after(b" 0 "), Some(Duration::ZERO));
        assert_eq!(retry_after(b"7200"), Some(RETRY_AFTER_CAP));
        assert_eq!(retry_after(b"99999999999999999999999"), Some(RETRY_AFTER_CAP));
        for v in [&b"-5"[..], b"", b"1.5", b"Wed, 21 Oct 2026 07:28:00 GMT", b"soon", b"\xff"] {
            assert_eq!(retry_after(v), None, "{}", String::from_utf8_lossy(v));
        }
    }
}
