//! Sign-in: the operator's access tokens, checked as a resource server (G8).
//!
//! A daemon validates and never issues. With an issuer, an audience and the issuer's
//! public keys (a JWKS file) it serves on any address, and every request under `/api/` and
//! `/mcp` must carry `Authorization: Bearer` with an RFC 9068 access token: a JWT of `typ`
//! `at+jwt`, signed with RS256, ES256 or EdDSA by one of the keys under that key's own
//! algorithm, with the issuer, the audience, an unexpired `exp`, a reached `nbf` and a
//! `sub`. A read (`GET`, `HEAD`, or any call to a path marked [`SignIn::read_only`]) needs
//! the scope `nameplate:read` or `nameplate:write`, anything else `nameplate:write`. A refusal is `401` with an RFC 6750 challenge naming
//! the RFC 9728 metadata at [`METADATA_PATH`], or `403` `insufficient_scope`.
//!
//! The desk behind sign-in gets its token from the operator's gateway (an OAuth proxy that
//! passes the access token on as `Authorization`). Without sign-in a daemon stays on
//! loopback ([`crate::serve`]).
//!
//! [`guard`] also sets [`CALLER_HEADER`] to the token's `sub` on a request it let through,
//! after removing any value a client sent: a handler can tell a signed-in caller without
//! seeing the token.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use jsonwebtoken::jwk::{AlgorithmParameters, EllipticCurve, Jwk, JwkSet, KeyAlgorithm};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use serde_json::json;

use crate::config::{self, ConfigError};
use crate::problem::Problem;

/// The scope that reads.
pub const READ: &str = "nameplate:read";
/// The scope that also writes.
pub const WRITE: &str = "nameplate:write";
/// Where the protected-resource metadata is served (RFC 9728).
pub const METADATA_PATH: &str = "/.well-known/oauth-protected-resource";
/// The header [`guard`] sets to the caller's `sub`; a client's own value never passes.
pub const CALLER_HEADER: &str = "x-nameplate-caller";
/// Clock skew allowed on `exp` and `nbf`, in seconds.
pub const LEEWAY: u64 = 60;
/// The longest token read.
const MAX_TOKEN: usize = 8192;
/// The longest `sub` kept.
const MAX_SUBJECT: usize = 256;

/// Why sign-in cannot start. German: the operator reads it.
#[derive(Debug)]
pub enum SignInError {
    /// A setting could not be read.
    Config(ConfigError),
    /// Some sign-in settings are set, others not.
    Incomplete(&'static str),
    /// The key file cannot be read or holds no usable key.
    Keys(String),
    /// The resource URL is not an `https` URL (or `http` to this machine).
    Resource(String),
}

impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Incomplete(missing) => write!(
                f,
                "Anmeldung braucht {}, {}, {} und {}; es fehlt {}.",
                config::env_var("auth-issuer"),
                config::env_var("auth-audience"),
                config::env_var("auth-jwks-file"),
                config::env_var("public-url"),
                config::env_var(missing)
            ),
            Self::Keys(why) => write!(f, "{}: {why}", config::env_var("auth-jwks-file")),
            Self::Resource(u) => {
                write!(f, "{} = „{u}“ ist keine https-URL ohne Pfad.", config::env_var("public-url"))
            }
        }
    }
}

impl std::error::Error for SignInError {}

/// A caller a token proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// Its `sub`.
    pub subject: String,
    /// Whether it holds [`WRITE`].
    pub writes: bool,
}

/// Why a token is refused: never the token, never a claim value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// No bearer token.
    Missing,
    /// Not a token of the issuer for this audience, now.
    Invalid,
    /// A token without the scope this request needs.
    Scope,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    scope: String,
}

/// The issuer, audience and keys tokens are checked against.
#[derive(Clone)]
pub struct SignIn {
    issuer: String,
    audience: String,
    resource: String,
    keys: Vec<(Option<String>, Algorithm, DecodingKey)>,
    read_only: Vec<String>,
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignIn")
            .field("issuer", &self.issuer)
            .field("audience", &self.audience)
            .field("resource", &self.resource)
            .field("keys", &self.keys.len())
            .field("read_only", &self.read_only)
            .finish()
    }
}

impl SignIn {
    /// From `NAMEPLATE_AUTH_ISSUER`, `NAMEPLATE_AUTH_AUDIENCE`, `NAMEPLATE_AUTH_JWKS_FILE`
    /// and `NAMEPLATE_PUBLIC_URL`; `None` when none is set.
    pub fn from_env() -> Result<Option<Self>, SignInError> {
        let get = |k: &'static str| config::setting(k).map_err(SignInError::Config);
        let (issuer, audience, jwks, resource) =
            (get("auth-issuer")?, get("auth-audience")?, get("auth-jwks-file")?, get("public-url")?);
        match (issuer, audience, jwks, resource) {
            (None, None, None, _) => Ok(None),
            (Some(i), Some(a), Some(j), Some(r)) => Self::load(&i, &a, Path::new(&j), &r).map(Some),
            (None, ..) => Err(SignInError::Incomplete("auth-issuer")),
            (_, None, ..) => Err(SignInError::Incomplete("auth-audience")),
            (_, _, None, _) => Err(SignInError::Incomplete("auth-jwks-file")),
            (.., None) => Err(SignInError::Incomplete("public-url")),
        }
    }

    /// The checker with the keys of the JWKS file at `path`.
    pub fn load(issuer: &str, audience: &str, path: &Path, resource: &str) -> Result<Self, SignInError> {
        let meta = std::fs::metadata(path).map_err(|e| SignInError::Keys(e.to_string()))?;
        if !meta.is_file() || meta.len() > 1 << 20 {
            return Err(SignInError::Keys("keine Datei bis 1 MiB".into()));
        }
        let text = std::fs::read_to_string(path).map_err(|e| SignInError::Keys(e.to_string()))?;
        Self::from_jwks(issuer, audience, &text, resource)
    }

    /// The checker with the keys of a JWKS document.
    pub fn from_jwks(issuer: &str, audience: &str, jwks: &str, resource: &str) -> Result<Self, SignInError> {
        if issuer.trim().is_empty() {
            return Err(SignInError::Incomplete("auth-issuer"));
        }
        if audience.trim().is_empty() {
            return Err(SignInError::Incomplete("auth-audience"));
        }
        let resource = resource.trim_end_matches('/');
        let local =
            ["http://127.0.0.1", "http://localhost", "http://[::1]"].iter().any(|p| resource.starts_with(p));
        let rest = resource
            .strip_prefix("https://")
            .or_else(|| local.then(|| resource.split_once("://").map_or("", |x| x.1)));
        if rest.is_none_or(|r| r.is_empty() || r.contains(['/', '#', '?', '@'])) {
            return Err(SignInError::Resource(resource.to_owned()));
        }
        let set: JwkSet =
            serde_json::from_str(jwks).map_err(|e| SignInError::Keys(format!("kein JWK-Set: {e}")))?;
        let keys = set.keys.iter().map(key_of).collect::<Result<Vec<_>, _>>()?;
        if keys.is_empty() {
            return Err(SignInError::Keys("kein Schlüssel".into()));
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            resource: resource.to_owned(),
            keys,
            read_only: Vec::new(),
        })
    }

    /// Every method on `path` only reads (a read-only MCP server's `POST`s): `nameplate:read`
    /// suffices there.
    #[must_use]
    pub fn read_only(mut self, path: &str) -> Self {
        self.read_only.push(path.to_owned());
        self
    }

    /// The caller a token proves (RFC 9068 § 4), or why not.
    pub fn verify(&self, token: &str) -> Result<Caller, Denied> {
        if token.len() > MAX_TOKEN {
            return Err(Denied::Invalid);
        }
        let head = decode_header(token).map_err(|_| Denied::Invalid)?;
        if !matches!(head.typ.as_deref(), Some(t) if t.eq_ignore_ascii_case("at+jwt") || t.eq_ignore_ascii_case("application/at+jwt"))
        {
            return Err(Denied::Invalid);
        }
        let (_, algorithm, key) = match head.kid.as_deref() {
            Some(kid) => {
                self.keys.iter().find(|(id, ..)| id.as_deref() == Some(kid)).ok_or(Denied::Invalid)?
            }
            None if self.keys.len() == 1 => self.keys.first().ok_or(Denied::Invalid)?,
            None => return Err(Denied::Invalid),
        };
        // The key's own algorithm decides, never the token's header.
        if head.alg != *algorithm {
            return Err(Denied::Invalid);
        }
        let mut v = Validation::new(*algorithm);
        v.leeway = LEEWAY;
        v.validate_nbf = true;
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.audience]);
        v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        let claims = decode::<Claims>(token, key, &v).map_err(|_| Denied::Invalid)?.claims;
        if claims.sub.is_empty() || claims.sub.len() > MAX_SUBJECT || claims.sub.chars().any(char::is_control)
        {
            return Err(Denied::Invalid);
        }
        let scopes: Vec<&str> = claims.scope.split(' ').collect();
        let writes = scopes.contains(&WRITE);
        if !writes && !scopes.contains(&READ) {
            return Err(Denied::Scope);
        }
        Ok(Caller { subject: claims.sub, writes })
    }

    /// The RFC 9728 metadata document.
    pub fn metadata(&self) -> serde_json::Value {
        json!({
            "resource": self.resource,
            "authorization_servers": [self.issuer],
            "scopes_supported": [READ, WRITE],
            "bearer_methods_supported": ["header"],
            "resource_signing_alg_values_supported": ["RS256", "ES256", "EdDSA"],
        })
    }

    /// The route serving [`SignIn::metadata`] at [`METADATA_PATH`].
    pub fn metadata_router(self: &Arc<Self>) -> Router {
        let me = Arc::clone(self);
        Router::new().route(METADATA_PATH, get(move || async move { Json(me.metadata()) }))
    }

    fn challenge(&self, error: Option<&str>) -> HeaderValue {
        let at = format!("Bearer resource_metadata=\"{}{METADATA_PATH}\"", self.resource);
        let v = match error {
            Some("insufficient_scope") => format!("{at}, error=\"insufficient_scope\", scope=\"{WRITE}\""),
            Some(e) => format!("{at}, error=\"{e}\""),
            None => at,
        };
        HeaderValue::from_str(&v).unwrap_or_else(|_| HeaderValue::from_static("Bearer"))
    }
}

/// A public key and the one algorithm it verifies; symmetric keys are refused.
fn key_of(jwk: &Jwk) -> Result<(Option<String>, Algorithm, DecodingKey), SignInError> {
    let algorithm = match &jwk.algorithm {
        AlgorithmParameters::RSA(_) => Algorithm::RS256,
        AlgorithmParameters::EllipticCurve(p) if p.curve == EllipticCurve::P256 => Algorithm::ES256,
        AlgorithmParameters::OctetKeyPair(_) => Algorithm::EdDSA,
        _ => return Err(SignInError::Keys("nur öffentliche RSA-, P-256- und Ed25519-Schlüssel".into())),
    };
    if let Some(stated) = jwk.common.key_algorithm {
        let same = matches!(
            (stated, algorithm),
            (KeyAlgorithm::RS256, Algorithm::RS256)
                | (KeyAlgorithm::ES256, Algorithm::ES256)
                | (KeyAlgorithm::EdDSA, Algorithm::EdDSA)
        );
        if !same {
            return Err(SignInError::Keys(format!(
                "ein Schlüssel nennt {stated:?}; angenommen werden RS256, ES256, EdDSA"
            )));
        }
    }
    let key = DecodingKey::from_jwk(jwk).map_err(|e| SignInError::Keys(e.to_string()))?;
    Ok((jwk.common.key_id.clone(), algorithm, key))
}

fn protected(path: &str) -> bool {
    path.starts_with("/api/") || path == "/mcp" || path.starts_with("/mcp/")
}

fn refusal(sign_in: &SignIn, d: Denied) -> Response {
    let (status, code, detail, error) = match d {
        Denied::Missing => (
            StatusCode::UNAUTHORIZED,
            "sign-in-required",
            "Bitte anmelden: Es fehlt ein Zugriffstoken.",
            None,
        ),
        Denied::Invalid => (
            StatusCode::UNAUTHORIZED,
            "token-invalid",
            "Das Zugriffstoken gilt hier nicht: abgelaufen, für einen anderen Dienst oder nicht vom Aussteller.",
            Some("invalid_token"),
        ),
        Denied::Scope => (
            StatusCode::FORBIDDEN,
            "scope-insufficient",
            "Diese Anmeldung darf hier nur lesen.",
            Some("insufficient_scope"),
        ),
    };
    let mut r = Problem::new(status, code, detail).into_response();
    r.headers_mut().insert(header::WWW_AUTHENTICATE, sign_in.challenge(error));
    r
}

/// The middleware: strips [`CALLER_HEADER`] from every request; with sign-in, checks the
/// token of every `/api/` and `/mcp` request and sets [`CALLER_HEADER`] when it passes.
pub async fn guard(State(sign_in): State<Option<Arc<SignIn>>>, mut req: Request, next: Next) -> Response {
    req.headers_mut().remove(CALLER_HEADER);
    let Some(sign_in) = sign_in else { return next.run(req).await };
    if !protected(req.uri().path()) {
        return next.run(req).await;
    }
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim);
    let Some(token) = token.filter(|t| !t.is_empty()) else { return refusal(&sign_in, Denied::Missing) };
    let caller = match sign_in.verify(token) {
        Ok(c) => c,
        Err(d) => return refusal(&sign_in, d),
    };
    let read = matches!(*req.method(), Method::GET | Method::HEAD)
        || sign_in.read_only.iter().any(|p| p == req.uri().path());
    if !read && !caller.writes {
        return refusal(&sign_in, Denied::Scope);
    }
    if let Ok(v) = HeaderValue::from_str(&caller.subject) {
        req.headers_mut().insert(CALLER_HEADER, v);
    }
    tracing::debug!(subject = %caller.subject, path = %req.uri().path(), "signed in");
    next.run(req).await
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::body::Body;
    use base64::Engine as _;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use tower::ServiceExt as _;

    use super::*;

    // An Ed25519 key pair made for these tests only.
    const PRIVATE_PKCS8: &str = "MC4CAQAwBQYDK2VwBCIEIPDmhTYg/0oEb5ndzKLIqajmpJIdoRoT4IT/Pnv2dM+P";
    const PUBLIC_X: &str = "pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o";
    const ISSUER: &str = "https://idp.example";
    const AUDIENCE: &str = "nameplate";

    pub(crate) fn sign_in() -> SignIn {
        let jwks = json!({"keys": [{"kty": "OKP", "crv": "Ed25519", "x": PUBLIC_X, "kid": "k1"}]});
        SignIn::from_jwks(ISSUER, AUDIENCE, &jwks.to_string(), "https://nameplate.example").unwrap()
    }

    fn now() -> u64 {
        jsonwebtoken::get_current_timestamp()
    }

    fn claims(scope: &str) -> serde_json::Value {
        json!({"iss": ISSUER, "aud": AUDIENCE, "sub": "planner-7", "exp": now() + 300, "nbf": now() - 10, "scope": scope})
    }

    fn token_typ(claims: &serde_json::Value, typ: Option<&str>) -> String {
        let mut h = Header::new(Algorithm::EdDSA);
        h.kid = Some("k1".into());
        h.typ = typ.map(str::to_owned);
        let der = base64::engine::general_purpose::STANDARD.decode(PRIVATE_PKCS8).unwrap();
        encode(&h, claims, &EncodingKey::from_ed_der(&der)).unwrap()
    }

    pub(crate) fn token(scope: &str) -> String {
        token_typ(&claims(scope), Some("at+jwt"))
    }

    fn b64(s: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s)
    }

    #[test]
    fn a_token_of_the_issuer_proves_its_caller_and_scope() {
        let s = sign_in();
        assert_eq!(
            s.verify(&token("openid nameplate:read")),
            Ok(Caller { subject: "planner-7".into(), writes: false })
        );
        assert_eq!(s.verify(&token("nameplate:write")).map(|c| c.writes), Ok(true));
        assert_eq!(s.verify(&token("openid")), Err(Denied::Scope));
    }

    #[test]
    fn every_other_token_is_refused() {
        let s = sign_in();
        let refused = |t: String| assert_eq!(s.verify(&t), Err(Denied::Invalid));
        for (k, v) in [
            ("exp", json!(now() - 3600)),
            ("nbf", json!(now() + 3600)),
            ("iss", json!("https://other.example")),
            ("aud", json!("esales")),
            ("sub", json!("")),
        ] {
            let mut c = claims(READ);
            c[k] = v;
            refused(token_typ(&c, Some("at+jwt")));
        }
        let mut c = claims(READ);
        c.as_object_mut().unwrap().remove("sub");
        refused(token_typ(&c, Some("at+jwt")));
        // An ID token or a plain JWT is not an access token (RFC 9068 § 4).
        refused(token_typ(&claims(READ), Some("JWT")));
        refused(token_typ(&claims(READ), None));
        // Unsigned, or HMAC with the public key as secret: never.
        refused(format!(
            "{}.{}.",
            b64(r#"{"alg":"none","typ":"at+jwt","kid":"k1"}"#),
            b64(&claims(READ).to_string())
        ));
        let mut h = Header::new(Algorithm::HS256);
        h.kid = Some("k1".into());
        h.typ = Some("at+jwt".into());
        refused(encode(&h, &claims(READ), &EncodingKey::from_secret(PUBLIC_X.as_bytes()).unwrap()).unwrap());
        // A changed payload breaks the signature.
        let good = token(READ);
        let mut parts: Vec<String> = good.split('.').map(str::to_owned).collect();
        parts[1] = b64(&claims(WRITE).to_string());
        refused(parts.join("."));
        refused("x".repeat(MAX_TOKEN + 1));
    }

    #[test]
    fn a_key_set_without_public_keys_is_refused() {
        assert!(SignIn::from_jwks(ISSUER, AUDIENCE, r#"{"keys":[]}"#, "https://n.example").is_err());
        let secret = json!({"keys": [{"kty": "oct", "k": "c2VjcmV0"}]}).to_string();
        assert!(matches!(
            SignIn::from_jwks(ISSUER, AUDIENCE, &secret, "https://n.example"),
            Err(SignInError::Keys(_))
        ));
        let jwks = json!({"keys": [{"kty": "OKP", "crv": "Ed25519", "x": PUBLIC_X}]}).to_string();
        for bad in ["http://nameplate.example", "https://n.example/path", "ftp://n", "https://"] {
            assert!(
                matches!(SignIn::from_jwks(ISSUER, AUDIENCE, &jwks, bad), Err(SignInError::Resource(_))),
                "{bad}"
            );
        }
        assert!(SignIn::from_jwks(ISSUER, AUDIENCE, &jwks, "http://127.0.0.1:8080").is_ok());
        assert!(!format!("{:?}", sign_in()).contains(PUBLIC_X));
    }

    fn app(sign_in: Option<Arc<SignIn>>) -> Router {
        let echo = |req: Request| async move {
            req.headers().get(CALLER_HEADER).map_or("-".to_owned(), |v| v.to_str().unwrap().to_owned())
        };
        Router::new()
            .route("/api/v1/x", get(echo).post(echo))
            .route("/", get(echo))
            .layer(axum::middleware::from_fn_with_state(sign_in, guard))
    }

    /// The caller the handler saw, for a request with a forged caller header.
    async fn seen_caller(app: &Router, token: Option<&str>) -> String {
        let mut b = axum::http::Request::builder().uri("/api/v1/x").header(CALLER_HEADER, "admin");
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let r = app.clone().oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
        String::from_utf8(axum::body::to_bytes(r.into_body(), 4096).await.unwrap().to_vec()).unwrap()
    }

    #[tokio::test]
    async fn the_guard_checks_api_calls_by_method_and_never_passes_a_forged_caller() {
        let guarded = app(Some(Arc::new(sign_in())));
        let status = |method: &'static str, path: &'static str, token: Option<String>| {
            let app = guarded.clone();
            async move {
                let mut b = axum::http::Request::builder().method(method).uri(path);
                if let Some(t) = token {
                    b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
                }
                let r = app.oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
                let challenge =
                    r.headers().get(header::WWW_AUTHENTICATE).map(|v| v.to_str().unwrap().to_owned());
                (r.status(), challenge)
            }
        };
        let (s, c) = status("GET", "/api/v1/x", None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        assert_eq!(
            c.as_deref(),
            Some(
                "Bearer resource_metadata=\"https://nameplate.example/.well-known/oauth-protected-resource\""
            )
        );
        let (s, c) = status("GET", "/api/v1/x", Some("garbage".into())).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        assert!(c.unwrap().contains("error=\"invalid_token\""));
        assert_eq!(status("GET", "/api/v1/x", Some(token(READ))).await.0, StatusCode::OK);
        let (s, c) = status("POST", "/api/v1/x", Some(token(READ))).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert!(c.unwrap().contains("insufficient_scope"));
        assert_eq!(status("POST", "/api/v1/x", Some(token(WRITE))).await.0, StatusCode::OK);
        assert_eq!(status("GET", "/", None).await.0, StatusCode::OK, "the desk's files need no token");
        assert_eq!(seen_caller(&guarded, Some(&token(READ))).await, "planner-7", "the caller is the token's");
        assert_eq!(seen_caller(&app(None), None).await, "-", "without sign-in a forged caller is removed");
    }

    #[test]
    fn the_metadata_names_the_resource_and_the_issuer() {
        let m = sign_in().metadata();
        assert_eq!(m["resource"], "https://nameplate.example");
        assert_eq!(m["authorization_servers"][0], ISSUER);
        assert_eq!(m["scopes_supported"], json!([READ, WRITE]));
    }
}
