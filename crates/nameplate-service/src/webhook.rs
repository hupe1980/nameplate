//! Standard Webhooks: signing what a daemon sends, verifying what it receives.
//!
//! A delivery carries three headers ([standardwebhooks.com](https://www.standardwebhooks.com/)):
//! `webhook-id` (the message id, the receiver's deduplication key), `webhook-timestamp`
//! (Unix seconds) and `webhook-signature` (`v1,` and the base64 HMAC-SHA256 of
//! `<id>.<timestamp>.<body>` under the shared key). The key is configured as
//! `whsec_` and the key in base64, 24 to 64 bytes.
//!
//! Both directions are pure: the timestamp and the receiver's clock are parameters, so
//! a signature can be replayed in a test and a verification decided without a clock.
//!
//! ```
//! use nameplate_service::webhook::{Key, sign, verify};
//!
//! let key = Key::parse("whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw")?;
//! let body = br#"{"test": 2432232314}"#;
//! let signature = sign(&key, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1_614_265_330, body);
//! assert_eq!(signature, "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=");
//! verify(&key, "msg_p5jXN8AQM9LWM0D4loKWxJek", "1614265330", &signature, body, 1_614_265_331)?;
//! # Ok::<(), nameplate_service::webhook::WebhookError>(())
//! ```
//!
//! Written over `hmac` and `sha2`, which the graph already holds, rather than the
//! `standardwebhooks` crate, which brings an Ed25519 stack, a second base64 and two more
//! licences for the one symmetric scheme used here.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;

/// The message id header.
pub const ID_HEADER: &str = "webhook-id";
/// The Unix-seconds timestamp header.
pub const TIMESTAMP_HEADER: &str = "webhook-timestamp";
/// The signature header: space-separated `v1,<base64>` entries.
pub const SIGNATURE_HEADER: &str = "webhook-signature";
/// The prefix of a configured secret.
pub const SECRET_PREFIX: &str = "whsec_";
/// How far a delivery's timestamp may be from the receiver's clock, either way, in seconds.
pub const TOLERANCE: i64 = 5 * 60;

/// The shortest and longest key, in bytes (the specification's recommendation).
const KEY_BYTES: std::ops::RangeInclusive<usize> = 24..=64;

/// Why a key does not parse or a delivery does not verify. German: an operator reads
/// the first, a receiver logs the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookError {
    /// The secret is not `whsec_` and base64 of 24 to 64 bytes.
    Secret,
    /// A header is missing or not text.
    MissingHeader(&'static str),
    /// The timestamp is not a number.
    Timestamp,
    /// The timestamp is more than [`TOLERANCE`] before the receiver's clock.
    Stale,
    /// The timestamp is more than [`TOLERANCE`] after the receiver's clock.
    Future,
    /// No `v1` signature matches.
    Signature,
}

impl fmt::Display for WebhookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secret => {
                write!(f, "Das Webhook-Geheimnis ist kein whsec_-Schlüssel (Base64, 24 bis 64 Byte).")
            }
            Self::MissingHeader(h) => write!(f, "Der Kopf {h} fehlt."),
            Self::Timestamp => f.write_str("webhook-timestamp ist keine Zahl."),
            Self::Stale => f.write_str("Die Zustellung ist zu alt."),
            Self::Future => f.write_str("Die Zustellung kommt aus der Zukunft."),
            Self::Signature => f.write_str("Die Signatur stimmt nicht."),
        }
    }
}

impl std::error::Error for WebhookError {}

/// A signing key: its `Debug` does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(Vec<u8>);

impl Key {
    /// A configured secret: `whsec_` and the key in base64, 24 to 64 bytes.
    pub fn parse(secret: &str) -> Result<Self, WebhookError> {
        let encoded = secret.trim().strip_prefix(SECRET_PREFIX).ok_or(WebhookError::Secret)?;
        let bytes = STANDARD.decode(encoded).map_err(|_| WebhookError::Secret)?;
        if !KEY_BYTES.contains(&bytes.len()) {
            return Err(WebhookError::Secret);
        }
        Ok(Self(bytes))
    }

    /// The key as a configured secret, `whsec_…`.
    pub fn to_secret(&self) -> String {
        format!("{SECRET_PREFIX}{}", STANDARD.encode(&self.0))
    }

    fn mac(&self, id: &str, timestamp: &str, body: &[u8]) -> Hmac<Sha256> {
        let mut mac = <Hmac<Sha256>>::new_from_slice(&self.0).expect("HMAC takes a key of any length");
        mac.update(id.as_bytes());
        mac.update(b".");
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(body);
        mac
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(…)")
    }
}

/// The `webhook-signature` value for one delivery: `v1,` and the base64 HMAC-SHA256 of
/// `<id>.<timestamp>.<body>`.
pub fn sign(key: &Key, id: &str, timestamp: i64, body: &[u8]) -> String {
    let tag = key.mac(id, &timestamp.to_string(), body).finalize().into_bytes();
    format!("v1,{}", STANDARD.encode(tag))
}

/// The three headers of one delivery, in the order they are sent.
pub fn headers(key: &Key, id: &str, timestamp: i64, body: &[u8]) -> [(&'static str, String); 3] {
    [
        (ID_HEADER, id.to_owned()),
        (TIMESTAMP_HEADER, timestamp.to_string()),
        (SIGNATURE_HEADER, sign(key, id, timestamp, body)),
    ]
}

/// Verify one delivery from its header values, as received at `now` (Unix seconds).
///
/// The timestamp must lie within [`TOLERANCE`] of `now`; one of the space-separated
/// signatures must be a `v1` one that matches, compared in constant time. Entries of
/// other versions are skipped.
pub fn verify(
    key: &Key,
    id: &str,
    timestamp: &str,
    signatures: &str,
    body: &[u8],
    now: i64,
) -> Result<(), WebhookError> {
    let ts: i64 = timestamp.trim().parse().map_err(|_| WebhookError::Timestamp)?;
    if now.saturating_sub(ts) > TOLERANCE {
        return Err(WebhookError::Stale);
    }
    if ts.saturating_sub(now) > TOLERANCE {
        return Err(WebhookError::Future);
    }
    let mac = key.mac(id, timestamp.trim(), body);
    let matches = signatures
        .split(' ')
        .filter_map(|s| s.strip_prefix("v1,"))
        .filter_map(|b| STANDARD.decode(b).ok())
        .any(|tag| mac.clone().verify_slice(&tag).is_ok());
    if matches { Ok(()) } else { Err(WebhookError::Signature) }
}

/// [`verify`] over a request's headers; the `webhook-id` to deduplicate on.
pub fn verify_headers(
    key: &Key,
    headers: &axum::http::HeaderMap,
    body: &[u8],
    now: i64,
) -> Result<String, WebhookError> {
    let get = |name: &'static str| {
        headers.get(name).and_then(|v| v.to_str().ok()).ok_or(WebhookError::MissingHeader(name))
    };
    let id = get(ID_HEADER)?;
    verify(key, id, get(TIMESTAMP_HEADER)?, get(SIGNATURE_HEADER)?, body, now)?;
    Ok(id.to_owned())
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue};

    use super::*;

    /// The specification's own example: what makes "Standard Webhooks" checkable.
    const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
    const ID: &str = "msg_p5jXN8AQM9LWM0D4loKWxJek";
    const TS: i64 = 1_614_265_330;
    const BODY: &[u8] = br#"{"test": 2432232314}"#;
    const SIG: &str = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";

    fn key() -> Key {
        Key::parse(SECRET).unwrap()
    }

    #[test]
    fn the_reference_vector_signs_and_verifies() {
        assert_eq!(sign(&key(), ID, TS, BODY), SIG);
        assert_eq!(verify(&key(), ID, "1614265330", SIG, BODY, TS), Ok(()));
        assert_eq!(key().to_secret(), SECRET);
    }

    #[test]
    fn the_signature_covers_id_timestamp_and_body() {
        let k = key();
        assert_eq!(verify(&k, "msg_other", "1614265330", SIG, BODY, TS), Err(WebhookError::Signature));
        assert_eq!(verify(&k, ID, "1614265331", SIG, BODY, TS), Err(WebhookError::Signature));
        assert_eq!(verify(&k, ID, "1614265330", SIG, b"{}", TS), Err(WebhookError::Signature));
        let other = Key::parse(&format!("{SECRET_PREFIX}{}", STANDARD.encode([7u8; 32]))).unwrap();
        assert_eq!(verify(&other, ID, "1614265330", SIG, BODY, TS), Err(WebhookError::Signature));
    }

    #[test]
    fn the_clock_window_is_five_minutes_either_way() {
        let k = key();
        for skew in [-TOLERANCE, 0, TOLERANCE] {
            assert_eq!(verify(&k, ID, "1614265330", SIG, BODY, TS + skew), Ok(()), "{skew}");
        }
        assert_eq!(verify(&k, ID, "1614265330", SIG, BODY, TS + TOLERANCE + 1), Err(WebhookError::Stale));
        assert_eq!(verify(&k, ID, "1614265330", SIG, BODY, TS - TOLERANCE - 1), Err(WebhookError::Future));
        assert_eq!(verify(&k, ID, "soon", SIG, BODY, TS), Err(WebhookError::Timestamp));
        assert_eq!(verify(&k, ID, &i64::MIN.to_string(), SIG, BODY, i64::MAX), Err(WebhookError::Stale));
    }

    #[test]
    fn several_signatures_and_other_versions() {
        let k = key();
        assert_eq!(verify(&k, ID, "1614265330", &format!("v1a,xyz v1,AAAA {SIG}"), BODY, TS), Ok(()));
        assert_eq!(
            verify(&k, ID, "1614265330", "v1a,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=", BODY, TS),
            Err(WebhookError::Signature)
        );
        assert_eq!(verify(&k, ID, "1614265330", "", BODY, TS), Err(WebhookError::Signature));
    }

    #[test]
    fn only_a_whsec_key_of_24_to_64_bytes_is_a_key() {
        for bad in ["", "whsec_", "MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw", "whsec_%%%", "whsec_AQID"] {
            assert_eq!(Key::parse(bad), Err(WebhookError::Secret), "{bad}");
        }
        let long = format!("{SECRET_PREFIX}{}", STANDARD.encode([1u8; 65]));
        assert_eq!(Key::parse(&long), Err(WebhookError::Secret));
        assert_eq!(format!("{:?}", key()), "Key(…)");
    }

    #[test]
    fn verify_headers_names_what_is_missing_and_returns_the_id() {
        let mut h = HeaderMap::new();
        for (name, value) in headers(&key(), ID, TS, BODY) {
            h.insert(name, HeaderValue::from_str(&value).unwrap());
        }
        assert_eq!(h[SIGNATURE_HEADER], SIG);
        assert_eq!(verify_headers(&key(), &h, BODY, TS + 10), Ok(ID.to_owned()));
        for name in [ID_HEADER, TIMESTAMP_HEADER, SIGNATURE_HEADER] {
            let mut m = h.clone();
            m.remove(name);
            assert_eq!(verify_headers(&key(), &m, BODY, TS), Err(WebhookError::MissingHeader(name)));
        }
    }
}
