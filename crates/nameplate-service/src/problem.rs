//! Refusals and failures as RFC 9457 `application/problem+json`.
//!
//! A problem carries the HTTP `status`, a stable English `code` a program branches on
//! (`device-unknown`, `bad-date`) and a German `detail` a person reads. Nothing else:
//! no stack, no SQL, no input echoed back. What went wrong inside is logged, with the
//! code, and the caller learns only that the register did not answer.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// The media type.
pub const MEDIA_TYPE: &str = "application/problem+json";

/// A refusal: a stable code and a German sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Problem {
    /// The HTTP status.
    #[cfg_attr(feature = "openapi", schema(example = 404))]
    pub status: u16,
    /// The stable reason code.
    #[cfg_attr(feature = "openapi", schema(example = "device-unknown"))]
    pub code: String,
    /// What is wrong, in German.
    #[cfg_attr(feature = "openapi", schema(example = "Ein Gerät mit diesem Schlüssel kenne ich nicht."))]
    pub detail: String,
}

impl Problem {
    /// A problem.
    pub fn new(status: StatusCode, code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { status: status.as_u16(), code: code.into(), detail: detail.into() }
    }

    /// The request names something that is not there (404).
    pub fn not_found(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, detail)
    }

    /// The request is malformed (400).
    pub fn bad_request(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, detail)
    }

    /// The request is well-formed and refused (422).
    pub fn refused(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, code, detail)
    }

    /// A dependency did not answer (503). `cause` is logged, never sent.
    pub fn unavailable(cause: &dyn std::fmt::Display) -> Self {
        tracing::error!(%cause, "store-unavailable");
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "store-unavailable",
            "Das Register antwortet nicht. Versuch es gleich noch einmal.",
        )
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut r = (status, axum::Json(self)).into_response();
        r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(MEDIA_TYPE));
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_problem_is_problem_json_and_says_nothing_inside() {
        let r = Problem::unavailable(&"password authentication failed for user x").into_response();
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(r.headers()[header::CONTENT_TYPE], MEDIA_TYPE);
        let body = axum::body::to_bytes(r.into_body(), 4096).await.expect("body");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["status"], 503);
        assert_eq!(v["code"], "store-unavailable");
        assert!(!String::from_utf8_lossy(&body).contains("password"), "the cause is logged, not sent");
    }
}
