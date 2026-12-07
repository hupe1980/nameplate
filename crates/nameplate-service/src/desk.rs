//! A built single-page desk next to the API.
//!
//! Its assets are served as they are; a missing file (a path with an extension) is a
//! 404, never the page, so a stale bundle name fails loudly instead of as HTML. Every
//! other path gets `index.html`, so a link into the desk (`/geraet/…`) opens it. The
//! page is read on every request (a rebuild needs no restart) and sent with
//! `__CSP_NONCE__` replaced by a fresh nonce and the same nonce in the policy's
//! `style-src`: the one inline `<style>` a component library injects (React Aria reads
//! the nonce from `<meta property="csp-nonce">`) runs, and nothing else inline does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tower_http::services::ServeDir;

use crate::headers::{nonce, policy};

/// The placeholder `index.html` carries where the nonce goes.
pub const PLACEHOLDER: &str = "__CSP_NONCE__";

/// A built desk.
#[derive(Debug, Clone)]
pub struct Desk {
    dir: PathBuf,
    /// A page held in memory (tests); else `dir/index.html`, read per request.
    fixed: Option<Arc<str>>,
}

impl Desk {
    /// The desk built into `dir`, or `None` when it holds no `index.html`.
    pub fn open(dir: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::metadata(dir.join("index.html")) {
            Ok(_) => Ok(Some(Self { dir: dir.to_owned(), fixed: None })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// A desk from a page held in memory, for tests.
    pub fn from_index(dir: &Path, index: &str) -> Self {
        Self { dir: dir.to_owned(), fixed: Some(index.into()) }
    }

    /// `index.html` with a fresh nonce, and its policy.
    ///
    /// # Panics
    ///
    /// When the operating system has no random source ([`nonce`]).
    pub fn page(&self) -> Response {
        let index = match &self.fixed {
            Some(i) => i.to_string(),
            None => match std::fs::read_to_string(self.dir.join("index.html")) {
                Ok(i) => i,
                Err(e) => return crate::Problem::unavailable(&e).into_response(),
            },
        };
        let n = nonce();
        let body = index.replace(PLACEHOLDER, &n);
        let mut r = ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response();
        let h = r.headers_mut();
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy(Some(&n))).expect("ASCII"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        r
    }

    /// The routes: `/` and `/index.html` give the page, a file under the directory is
    /// served, any other path gives the page.
    pub fn router(self) -> Router {
        let page = {
            let d = self.clone();
            move || {
                let d = d.clone();
                async move { d.page() }
            }
        };
        // A route opens the page; a file that is not there is a 404.
        let fallback = get({
            let page = page.clone();
            move |uri: axum::http::Uri| {
                let page = page.clone();
                async move {
                    let last = uri.path().rsplit('/').next().unwrap_or_default();
                    if last.contains('.') {
                        crate::Problem::not_found("not-found", "Diese Datei gibt es nicht.").into_response()
                    } else {
                        page().await
                    }
                }
            }
        })
        .with_state(());
        Router::new().route("/", get(page.clone())).route("/index.html", get(page)).fallback_service(
            ServeDir::new(&self.dir).append_index_html_on_directories(false).fallback(fallback),
        )
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt as _;

    use super::*;

    async fn get(router: Router, path: &str) -> Response {
        router.oneshot(Request::get(path).body(Body::empty()).expect("request")).await.expect("response")
    }

    #[tokio::test]
    async fn every_page_gets_its_own_nonce_in_the_body_and_the_policy() {
        let desk = Desk::from_index(
            Path::new("/nonexistent"),
            "<meta property=\"csp-nonce\" content=\"__CSP_NONCE__\">",
        );
        let mut seen = Vec::new();
        for path in ["/", "/index.html", "/geraet/abc"] {
            let r = get(desk.clone().router(), path).await;
            let csp = r.headers()[header::CONTENT_SECURITY_POLICY].to_str().expect("ascii").to_owned();
            let body = axum::body::to_bytes(r.into_body(), 1024).await.expect("body");
            let body = String::from_utf8(body.to_vec()).expect("utf-8");
            assert!(!body.contains(PLACEHOLDER), "{path}");
            let n =
                body.split("content=\"").nth(1).and_then(|s| s.split('"').next()).expect("nonce").to_owned();
            assert!(csp.contains(&format!("'nonce-{n}'")), "{path}: {csp}");
            seen.push(n);
        }
        seen.dedup();
        assert_eq!(seen.len(), 3, "a nonce is never reused");
    }

    #[tokio::test]
    async fn a_missing_asset_is_a_404_not_the_page() {
        let desk = Desk::from_index(Path::new("/nonexistent"), "<html>");
        let r = get(desk.router(), "/assets/index-stale.js").await;
        assert_eq!(r.status(), axum::http::StatusCode::NOT_FOUND);
        assert_eq!(r.headers()[header::CONTENT_TYPE], crate::problem::MEDIA_TYPE);
    }
}
