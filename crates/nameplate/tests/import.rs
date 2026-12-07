//! `nameplate import` and `nameplate profile` as a person runs them: the JSON is the golden
//! files' (the same staging as the server's preview), the exit code says whether rows were
//! refused, and a proposed profile reads the file it was proposed for.

use std::path::{Path, PathBuf};
use std::process::Command;

fn golden(case: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../nameplate-core/tests/golden/import").join(case)
}

fn nameplate(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nameplate")).args(args).env("NO_COLOR", "1").output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn the_json_is_the_golden_summary_and_refused_rows_exit_1() {
    for (case, profile) in [("standard", "standard"), ("sap-isu", "sap-isu")] {
        let input = golden(case).join("input.csv");
        let (code, out, _) = nameplate(&["import", input.to_str().unwrap(), "--profile", profile, "--json"]);
        assert_eq!(code, 1, "{case}: rows are refused");
        let got: serde_json::Value = serde_json::from_str(&out).unwrap();
        let want: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(golden(case).join("expected.json")).unwrap())
                .unwrap();
        assert_eq!(got, want, "{case}");
    }
    let (code, out, _) =
        nameplate(&["import", golden("sap-isu").join("input.csv").to_str().unwrap(), "--profile", "sap-isu"]);
    assert_eq!(code, 1);
    assert!(out.contains("1× code-unknown in MATNR: „M-100“ steht nicht in der Codetabelle"), "{out}");
    assert!(out.contains("eHZ Drehstromzähler"), "Windows-1252 read as such: {out}");
}

#[test]
fn a_file_or_profile_that_cannot_be_read_exits_2() {
    let input = golden("standard").join("input.csv");
    let (code, _, err) = nameplate(&["import", input.to_str().unwrap(), "--profile", "../../etc/passwd"]);
    assert_eq!(code, 2);
    assert!(err.contains("profile-unknown"), "{err}");
    let (code, out, _) = nameplate(&["import", "/no/such/file.csv", "--json"]);
    assert_eq!(code, 2);
    assert!(out.contains("file-unreadable"), "{out}");
}

#[test]
fn a_proposed_profile_reads_its_file() {
    let dir = std::env::temp_dir().join(format!("nameplate-profile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("export.csv");
    std::fs::write(&csv, "Zählernummer;Hersteller;Typ;Seriennummer;Kennzeichnung;Einbaudatum;Kunde\nZ-1;EMH;eHZ;1;M19;01.03.2024;Erika\n").unwrap();
    let (code, toml, err) = nameplate(&["profile", csv.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("Nicht gelesen (bleibt außen vor): Kunde"), "{err}");
    let profile = dir.join("vorschlag.toml");
    std::fs::write(&profile, toml).unwrap();
    let (code, out, err) =
        nameplate(&["import", csv.to_str().unwrap(), "--profile", profile.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("1 lesbar · 0 abgewiesen"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
