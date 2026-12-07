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

#[test]
fn no_operation_writes_a_befund() {
    // [004-befunde/SR-007] Befunde are derived: the findings and the device lists only read.
    let doc: serde_json::Value = serde_json::from_str(&Doc::openapi().to_json().unwrap()).unwrap();
    let paths = doc["paths"].as_object().unwrap();
    let reading = ["/api/v1/findings", "/api/v1/devices", "/api/v1/devices/{key}"];
    for path in reading {
        let methods: Vec<&String> = paths[path].as_object().unwrap().keys().collect();
        assert_eq!(methods, ["get"], "{path}");
    }
    let other: Vec<&String> =
        paths.keys().filter(|p| p.contains("finding") && !reading.contains(&p.as_str())).collect();
    assert!(other.is_empty(), "{other:?}");
}
