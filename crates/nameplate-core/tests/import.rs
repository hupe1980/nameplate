//! The import's golden files: an export per built-in profile, with what staging reads
//! from it (`nameplate import --json`). Each case is a directory under
//! `tests/golden/import/` holding `input.csv`, `profile` (a built-in's name) and
//! `expected.json`. `NAMEPLATE_BLESS=1 cargo test -p nameplate-core --test import` rewrites
//! the expectations; review the diff.
//! [003-abgleich/SR-002] [003-abgleich/SR-010]

use std::path::Path;

use nameplate_core::import::{Profile, stage, summary};

#[test]
fn every_golden_export_reads_as_expected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/import");
    let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).collect();
    dirs.sort();
    assert!(dirs.len() >= 2, "a case per built-in profile");
    let bless = std::env::var_os("NAMEPLATE_BLESS").is_some();
    let mut failures = Vec::new();
    for dir in dirs {
        let name = std::fs::read_to_string(dir.join("profile")).unwrap();
        let profile = Profile::built_in(name.trim()).unwrap();
        let bytes = std::fs::read(dir.join("input.csv")).unwrap();
        let staged = stage(&profile, &bytes).unwrap();
        let got = serde_json::to_string_pretty(&summary(&profile, &staged)).unwrap() + "\n";
        // Nothing of an unmapped column reaches the summary.
        for secret in ["Erika", "Muster; Max", "Jürgen", "Größe"] {
            assert!(!got.contains(secret), "{}: {secret}", dir.display());
        }
        let path = dir.join("expected.json");
        if bless {
            std::fs::write(&path, &got).unwrap();
        } else if std::fs::read_to_string(&path).unwrap_or_default() != got {
            failures.push(format!("{}: differs (NAMEPLATE_BLESS=1 to rewrite)\n{got}", dir.display()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
