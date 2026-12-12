//! The daemon's command line, run as a process.

use std::process::Command;

/// 002-register/SR-011: without sign-in, `serve` refuses any address but loopback, from the
/// flag or the environment, before it reads a database setting or connects to anything.
#[test]
fn serve_refuses_an_address_that_is_not_loopback() {
    for (flag, env) in [(Some("0.0.0.0:8080"), None), (None, Some("0.0.0.0:8080")), (Some("[::]:8080"), None)]
    {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nameplated"));
        cmd.arg("serve").env_remove("NAMEPLATE_HTTP_BIND").env_remove("NAMEPLATE_DATABASE_URL");
        if let Some(addr) = flag {
            cmd.args(["--bind", addr]);
        }
        if let Some(addr) = env {
            cmd.env("NAMEPLATE_HTTP_BIND", addr);
        }
        let out = cmd.output().expect("nameplated runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{flag:?} {env:?}: {stderr}");
        assert!(stderr.contains("nur auf dieser Maschine"), "{stderr}");
    }
}

/// The development switch is `true` or `false`, nothing else (009-zusammenspiel/SR-006).
#[test]
fn serve_takes_only_true_for_the_dev_switch() {
    let out = Command::new(env!("CARGO_BIN_EXE_nameplated"))
        .arg("serve")
        .env("NAMEPLATE_HTTP_BIND", "0.0.0.0:8080")
        .env("NAMEPLATE_DEV_PUBLIC", "yes")
        .env_remove("NAMEPLATE_DATABASE_URL")
        .output()
        .expect("nameplated runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("NAMEPLATE_DEV_PUBLIC"), "{stderr}");
}

mod common;

/// The app role's URL of a test database.
fn app_url(db: &common::TestDb) -> String {
    let mut u = url::Url::parse(&std::env::var("NAMEPLATE_TEST_DATABASE_URL").unwrap()).unwrap();
    let password = std::env::var("NAMEPLATE_TEST_APP_PASSWORD").unwrap_or_else(|_| "nameplate_app".into());
    u.set_username("nameplate_app").unwrap();
    u.set_password(Some(&password)).unwrap();
    u.set_path(&db.name);
    u.to_string()
}

/// `find --json` prints the API's document; a malformed query exits 2 with a caret under
/// its position. [004-befunde/SR-001]
#[tokio::test]
async fn find_answers_what_the_api_answers() {
    let db = db_or_skip!();
    let facts = nameplate_core::register::parse_batch(
        r#"[{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"},
            {"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}]"#,
    )
    .unwrap();
    db.store.record(&facts).await.map_err(|(_, e)| e.to_string()).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nameplated"))
            .args(args)
            .env("NAMEPLATE_DATABASE_URL", app_url(&db))
            .output()
            .expect("nameplated runs")
    };
    let a = nameplated::api::Api {
        today: Some("2026-11-02".parse().unwrap()),
        ..nameplated::api::Api::new(db.store.clone())
    };
    for (cmd, q) in [("find", "sparte:strom ist:lager"), ("findings", "")] {
        let out = if cmd == "find" {
            run(&["--json", "find", q, "--on", "2026-11-02"])
        } else {
            run(&["--json", "findings", "--on", "2026-11-02"])
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let cli: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let api = if cmd == "find" {
            let p = nameplated::api::ListParams { q: Some(q.into()), ..Default::default() };
            serde_json::to_value(nameplated::api::read_devices(&a, &p).await.unwrap()).unwrap()
        } else {
            serde_json::to_value(
                nameplated::api::read_findings(&a, &nameplated::api::OnParam::default()).await.unwrap(),
            )
            .unwrap()
        };
        // Today differs (the CLI's is the real one); everything the Stichtag decides is equal.
        let strip = |mut v: serde_json::Value| {
            v["as_of"]["today"] = serde_json::Value::Null;
            v
        };
        assert_eq!(strip(cli), strip(api), "{cmd}");
    }
    let out = run(&["find", "ist:eingebaut frsit:2027"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("query-invalid") && stderr.contains("Meintest du „frist“?"), "{stderr}");
    assert!(stderr.contains("\n                ^"), "the caret under position 15: {stderr}");
}

/// `plan new` previews or saves, `plan commit` freezes, `plans` lists, each `--json` the
/// API's document; a refused setting exits 2. [005-plaene/SR-006]
#[tokio::test]
async fn plans_from_the_command_line() {
    let db = db_or_skip!();
    let mut estate = nameplated::musterstadt::generate(nameplated::musterstadt::Plan {
        scale: 1,
        seed: 7,
        on: "2026-11-02".parse().unwrap(),
    });
    estate.devices.truncate(500);
    nameplated::musterstadt::load(&db.store, &estate).await.unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nameplated"))
            .args(args)
            .env("NAMEPLATE_DATABASE_URL", app_url(&db))
            .output()
            .expect("nameplated runs")
    };
    let new =
        ["plan", "new", "--title", "Gas", "--scope", "sparte:gas", "--start", "2099-01", "--capacity", "5"];
    let out = run(&new);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("Januar 2099") && text.contains("Szenarien"), "{text}");
    let out = run(&[&new[..], &["--save", "--json"]].concat());
    let saved: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(saved["state"], "draft");
    let id = saved["id"].as_str().unwrap();
    let out = run(&["plan", "commit", id, "--by", "mk", "--json"]);
    let committed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(committed["number"], "P-1", "{}", String::from_utf8_lossy(&out.stderr));
    let out = run(&["plans"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("P-1"));
    let out = run(&[
        "plan",
        "new",
        "--title",
        "x",
        "--scope",
        "frsit:2027",
        "--start",
        "2099-01",
        "--capacity",
        "5",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("query-invalid"));
}
