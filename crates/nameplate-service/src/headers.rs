//! What every response carries.
//!
//! A content security policy without `unsafe-inline` and without any other origin, so
//! text that came from a fact (a source, an external id, a marking) can never run as
//! script or style even if a view forgot to escape it; `nosniff`, no referrer and no
//! framing. Content-addressed bundles (`text/javascript`, `text/css`, fonts) are
//! cached for a year; everything else is asked again (`no-store`), so a Stichtag
//! answer is never a stale one.
//!
//! A response that set its own policy keeps it: that is how the desk's `index.html`
//! carries its per-response style nonce ([`crate::desk`]).

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use base64::Engine as _;

/// The policy, with the style nonce of an HTML response when there is one.
pub fn policy(nonce: Option<&str>) -> String {
    let style = nonce.map_or_else(|| "'self'".to_owned(), |n| format!("'self' 'nonce-{n}'"));
    format!(
        "default-src 'none'; script-src 'self'; style-src {style}; img-src 'self' data:; font-src 'self'; \
         connect-src 'self'; manifest-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
    )
}

/// 128 random bits, base64: a fresh one per response.
///
/// # Panics
///
/// When the operating system has no random source: there is no safe nonce then.
pub fn nonce() -> String {
    let mut bytes = [0u8; 16];
    // The operating system's generator; without it there is no safe nonce to send.
    getrandom::fill(&mut bytes).expect("the operating system's random source");
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The middleware: `router.layer(axum::middleware::from_fn(harden))`.
///
/// # Panics
///
/// Never: the policy is ASCII.
pub async fn harden(request: Request, next: Next) -> Response {
    let mut r = next.run(request).await;
    let immutable = r.headers().get(header::CONTENT_TYPE).is_some_and(|t| {
        let t = t.as_bytes();
        t.starts_with(b"text/javascript") || t.starts_with(b"text/css") || t.starts_with(b"font/")
    });
    let h = r.headers_mut();
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&policy(None)).expect("the policy is ASCII"),
        );
    }
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::HeaderName::from_static("cross-origin-opener-policy"), "same-origin"),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    if !h.contains_key(header::CACHE_CONTROL) {
        let cache = if immutable { "public, max-age=31536000, immutable" } else { "no-store" };
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_allows_nothing_inline_and_nothing_foreign() {
        let p = policy(None);
        assert!(!p.contains("unsafe"), "{p}");
        assert!(!p.contains("http"), "{p}");
        assert!(policy(Some("abc")).contains("style-src 'self' 'nonce-abc';"));
    }

    #[test]
    fn a_nonce_is_fresh_and_128_bits() {
        let (a, b) = (nonce(), nonce());
        assert_ne!(a, b);
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(&a).expect("base64").len(), 16);
    }
}
