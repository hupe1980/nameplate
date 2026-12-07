//! `openapi.json` is the API's document as the code defines it: the desk's client types
//! are generated from it (`npm run gen` in desk/), so a stale copy would type a wrong
//! client. `NAMEPLATE_BLESS=1 cargo test -p nameplated --test openapi` rewrites it.

use nameplated::api::Doc;
use utoipa::OpenApi as _;

#[test]
fn the_committed_document_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    let mut doc = Doc::openapi();
    // The version is the workspace's; the document changes when the API does.
    doc.info.version = env!("CARGO_PKG_VERSION").to_owned();
    let now = doc.to_pretty_json().unwrap() + "\n";
    if std::env::var_os("NAMEPLATE_BLESS").is_some() {
        std::fs::write(&path, &now).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == now,
        "services/nameplated/openapi.json is stale: NAMEPLATE_BLESS=1 cargo test -p nameplated --test openapi, then npm run gen in desk/"
    );
}
