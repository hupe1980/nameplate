//! The import against the store: a preview writes nothing, a commit records exactly what
//! it showed or nothing, the same file twice is one change set, a device the file does not
//! name stays as it is, the ERP's Frist is never stored, the bulk path leaves what the
//! ordinary path would, and nothing of an unmapped column is kept.
//! [003-abgleich/SR-003] [003-abgleich/SR-004] [003-abgleich/SR-006] [003-abgleich/SR-008]
//! [003-abgleich/SR-010] [005-plaene/SR-005]

mod common;

use jiff::civil::{Date, date};
use nameplate_core::Refusal;
use nameplate_core::import::{Profile, reconcile, stage};
use nameplate_core::register::device::{Bauart, Device};
use nameplate_core::register::frist::frist_of;
use nameplate_core::register::{Content, Fact};
use nameplated::import::{self, Report};
use nameplated::musterstadt::{self, Plan};
use nameplated::store::{Error, Store};
use sqlx::Row as _;
use uuid::Uuid;

const TODAY: Date = date(2026, 12, 7);
const HEAD: &str = "flag;designation;row;serial;number;marking;place;installed;removed;eichfrist\n";

fn standard() -> Profile {
    Profile::built_in("standard").unwrap()
}

fn file(rows: &str) -> Vec<u8> {
    format!("{HEAD}{rows}").into_bytes()
}

async fn preview(store: &Store, bytes: &[u8]) -> Report {
    import::preview(store, &standard(), bytes, TODAY).await.unwrap()
}

async fn commit(store: &Store, bytes: &[u8]) -> Report {
    import::commit(store, &standard(), bytes, TODAY, None, "test").await.unwrap()
}

async fn count(c: &mut sqlx::PgConnection, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned())).fetch_one(c).await.unwrap()
}

const THREE: &str = "EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01;;\n\
                     EMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01;;2028\n\
                     EMH;eHZ;6.3;3;Z-3;M20;GP-3;2024-03-01;;\n";

#[tokio::test]
async fn a_preview_writes_nothing_and_a_commit_records_it() {
    let db = db_or_skip!();
    let bytes = file(&format!("{THREE}EMH;eHZ;6.3;4;Z-4;M19;GP-4;31.02.2024;;\n"));
    let p = preview(&db.store, &bytes).await;
    assert_eq!((p.counts.new, p.counts.refused, p.counts.facts), (3, 1, 7));
    assert_eq!(
        (p.refusals[0].code, p.refusals[0].column.as_str(), p.refusals[0].lines.as_slice()),
        ("date-invalid", "installed", &[5][..])
    );
    let mut owner = common::owner(&db).await;
    assert_eq!(count(&mut owner, "SELECT count(*) FROM fact").await, 0);

    let c = commit(&db.store, &bytes).await;
    let import = c.import.unwrap();
    assert_eq!(import.facts, 7);
    for number in ["Z-1", "Z-2", "Z-3"] {
        let id = db.store.find(number).await.unwrap().unwrap();
        let v = db.store.device(id, None).await.unwrap().unwrap();
        assert_eq!(
            v.frist.due(),
            Some(if number == "Z-3" { date(2028, 12, 31) } else { date(2027, 12, 31) })
        );
    }
    assert!(db.store.find("Z-4").await.unwrap().is_none());
    // Every fact names the import; the import row holds digests and the handle (SR-008).
    let source = format!("import:{}", import.id);
    let sql = format!("SELECT count(*) FROM fact WHERE source = '{source}'");
    assert_eq!(count(&mut owner, &sql).await, 7);
    let row =
        sqlx::query("SELECT committed_by, profile, file_digest, profile_digest, rows, facts FROM import")
            .fetch_one(&mut owner)
            .await
            .unwrap();
    assert_eq!(row.get::<String, _>(0), "test");
    assert_eq!(row.get::<String, _>(1), "standard");
    assert_eq!(row.get::<String, _>(2), c.file.digest);
    assert_eq!(row.get::<String, _>(3), standard().digest);
    assert_eq!((row.get::<i32, _>(4), row.get::<i32, _>(5)), (4, 7));
    // The import record is history.
    let mut app = common::app(&db).await;
    assert!(sqlx::raw_sql("DELETE FROM import").execute(&mut *app).await.is_err());
}

#[tokio::test]
async fn a_commit_after_another_write_is_refused() {
    let db = db_or_skip!();
    let p = preview(&db.store, &file(THREE)).await;
    let bauart = r#"{"id":"0190a0f0-0000-7000-8000-000000000001","recorded_at":"2026-12-07T08:00:00Z","effective":"2026-12-07","source":"test","kind":"bauart-recorded","bauart":"0190a0f0-0000-7000-8000-00000000000b","flag":"ITF","designation":"x","row":"6.3"}"#;
    db.store.record(&[Fact::parse(bauart).unwrap()]).await.unwrap();
    let e = import::commit(&db.store, &standard(), &file(THREE), TODAY, Some(&p.basis), "test")
        .await
        .unwrap_err();
    assert!(matches!(&e, Error::Refused(r) if r.code == "register-changed"), "{e}");
    let mut owner = common::owner(&db).await;
    assert_eq!(count(&mut owner, "SELECT count(*) FROM device").await, 0);
    assert_eq!(count(&mut owner, "SELECT count(*) FROM import").await, 0);
    // With the current basis it goes through.
    let p = preview(&db.store, &file(THREE)).await;
    import::commit(&db.store, &standard(), &file(THREE), TODAY, Some(&p.basis), "test").await.unwrap();
}

#[tokio::test]
async fn the_same_file_twice_is_one_change_set() {
    let db = db_or_skip!();
    let first = commit(&db.store, &file(THREE)).await;
    let again = preview(&db.store, &file(THREE)).await;
    assert_eq!((again.counts.unchanged, again.counts.facts), (3, 0));
    assert_eq!(again.previously.as_ref().map(|p| p.import), first.import.map(|i| i.id));
    let second = commit(&db.store, &file(THREE)).await;
    assert_eq!(second.import.unwrap().facts, 0);
}

#[tokio::test]
async fn the_sap_profile_reads_its_export_and_is_idempotent() {
    let db = db_or_skip!();
    let text = include_str!("../../../crates/nameplate-core/profiles/sap-isu.toml");
    let profile =
        Profile::parse(&text.replace("[codes.anlage7]\n", "[codes.anlage7]\n\"4711\" = \"6.3\"\n")).unwrap();
    let export = b"EQUNR;GERAET;HERST;TYPBZ;MATNR;BGLJAHR;DEVLOC;EINBDAT;AUSBDAT\n\
                   000000000010001234;12345678;EMH metering;eHZ-B;4711;2019;GP-000123;01.03.2024;00000000\n\
                   000000000010001235;12345679;EMH metering;eHZ-B;4711;2019;GP-000124;20240301;\n\
                   000000000010001236;12345670;M\xfcller GmbH;eHZ-B;4711;2019;GP-000125;20240301;\n";
    let p = import::preview(&db.store, &profile, export, TODAY).await.unwrap();
    assert_eq!((p.counts.new, p.counts.refused), (2, 1));
    assert_eq!(
        (p.refusals[0].code, p.refusals[0].column.as_str(), p.refusals[0].value.as_str()),
        ("code-unknown", "HERST", "Müller GmbH")
    );
    import::commit(&db.store, &profile, export, TODAY, None, "sap").await.unwrap();
    let id = db.store.find("10001234").await.unwrap().unwrap();
    assert_eq!(db.store.find("sap/equipment/10001234").await.unwrap(), Some(id));
    let again = import::preview(&db.store, &profile, export, TODAY).await.unwrap();
    assert_eq!((again.counts.unchanged, again.counts.facts), (2, 0));
}

#[tokio::test]
async fn changes_moves_and_removals_and_the_absent_device() {
    let db = db_or_skip!();
    commit(&db.store, &file(THREE)).await;
    let z3 = db.store.find("Z-3").await.unwrap().unwrap();
    let z3_facts = db.store.device(z3, None).await.unwrap().unwrap().facts.len();
    let next = file(
        "EMH;eHZ;6.3;1;Z-9;M19;GP-1;2024-03-01;;\n\
         EMH;eHZ;6.3;2;Z-2;M19;GP-7;2026-10-01;;\n\
         EMH;eHZ;6.3;5;Z-5;M19;;;;\n",
    );
    let p = preview(&db.store, &next).await;
    assert_eq!((p.counts.changed, p.counts.moved, p.counts.new, p.counts.absent), (1, 1, 1, 1));
    let renumbered = p.changes.iter().find(|c| c.class == "changed").unwrap();
    assert_eq!(
        (
            renumbered.fields[0].field,
            renumbered.fields[0].before.as_deref(),
            renumbered.fields[0].after.as_deref()
        ),
        ("number", Some("Z-1"), Some("Z-9"))
    );
    commit(&db.store, &next).await;

    let z1 = db.store.find("Z-9").await.unwrap().unwrap();
    let v = db.store.device(z1, None).await.unwrap().unwrap();
    let receipt = v.facts.iter().find(|f| matches!(f.content, Content::DeviceReceived { .. })).unwrap();
    assert!(
        v.facts
            .iter()
            .any(|f| matches!(&f.content, Content::Corrected { corrects, .. } if *corrects == receipt.id))
    );
    let z2 = db.store.find("Z-2").await.unwrap().unwrap();
    let place = db
        .store
        .device(z2, None)
        .await
        .unwrap()
        .unwrap()
        .device
        .installation_on(TODAY)
        .map(|i| i.place.to_string());
    assert_eq!(place.as_deref(), Some("GP-7"));
    assert_eq!(db.store.device(z3, None).await.unwrap().unwrap().facts.len(), z3_facts);

    // Now the file says Z-2 was removed.
    let removal = file("EMH;eHZ;6.3;2;Z-2;M19;GP-7;2026-10-01;2026-11-15;\n");
    let p = preview(&db.store, &removal).await;
    assert_eq!(p.counts.removed, 1);
    commit(&db.store, &removal).await;
    assert!(db.store.device(z2, None).await.unwrap().unwrap().device.installation_on(TODAY).is_none());
    // And a file that has it nowhere, without a date, is refused, not guessed.
    let p = preview(&db.store, &file("EMH;eHZ;6.3;3;Z-3;M20;;;;\n")).await;
    assert_eq!(p.refusals[0].code, "removal-unknown");
}

#[tokio::test]
async fn the_register_refusals_are_predicted() {
    let db = db_or_skip!();
    commit(&db.store, &file(THREE)).await;
    let p = preview(
        &db.store,
        &file(
            "ITF;x;6.3;1;Z-1;;GP-9;2024-03-01;;\n\
             ITF;x;6.3;2;Z-20;;GP-1;2024-03-01;;\n",
        ),
    )
    .await;
    let codes: Vec<&str> = p.refusals.iter().map(|g| g.code).collect();
    assert_eq!(codes, ["number-taken", "slot-taken"], "{:?}", p.refusals);
    // A device that leaves frees its slot for one that comes in, in the same file.
    let p = preview(
        &db.store,
        &file(
            "EMH;eHZ;6.3;1;Z-1;M19;GP-8;2026-10-01;;\n\
             ITF;x;6.3;2;Z-20;;GP-1;2026-10-02;;\n",
        ),
    )
    .await;
    assert_eq!(p.counts.refused, 0, "{:?}", p.refusals);
    let c = commit(
        &db.store,
        &file("EMH;eHZ;6.3;1;Z-1;M19;GP-8;2026-10-01;;\nITF;x;6.3;2;Z-20;;GP-1;2026-10-02;;\n"),
    )
    .await;
    assert_eq!((c.counts.moved, c.counts.new), (1, 1));
}

#[tokio::test]
async fn the_erp_frist_is_compared_and_kept_as_a_claim_never_as_a_frist() {
    let db = db_or_skip!();
    let bytes = file(
        "EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01;;2099\nEMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01;;2027-12-31\n",
    );
    let p = preview(&db.store, &bytes).await;
    assert_eq!((p.fristen.compared, p.fristen.differing), (2, 1));
    let row = &p.fristen.rows[0];
    assert_eq!((row.line, row.erp.as_str(), row.nameplate.as_deref()), (2, "2099", Some("2027-12-31")));
    commit(&db.store, &bytes).await;
    let mut owner = common::owner(&db).await;
    for sql in [
        "SELECT count(*) FROM fact WHERE body::text LIKE '%2099%'",
        "SELECT count(*) FROM frist WHERE extract(year FROM due) = 2099 OR extract(year FROM last_day) = 2099",
        "SELECT count(*) FROM import WHERE counts::text LIKE '%2099%'",
    ] {
        assert_eq!(count(&mut owner, sql).await, 0, "{sql}");
    }
    // [004-befunde/SR-005] Kept as the ERP's claim, named by its import, and a Befund.
    let import: Uuid = sqlx::query_scalar("SELECT id FROM import").fetch_one(&mut owner).await.unwrap();
    let claims: Vec<(String, Option<i16>, Uuid)> = sqlx::query_as(
        "SELECT d.number, c.year, c.import_id FROM erp_claim c JOIN device d ON d.id = c.device_id ORDER BY 1",
    )
    .fetch_all(&mut owner)
    .await
    .unwrap();
    assert_eq!(claims, [("Z-1".to_owned(), Some(2099), import), ("Z-2".to_owned(), None, import)]);
    let a = nameplated::api::Api { today: Some(TODAY), ..nameplated::api::Api::new(db.store.clone()) };
    let erp = |a: nameplated::api::Api| async move {
        let p = nameplated::api::ListParams { q: Some("befund:erp".into()), ..Default::default() };
        nameplated::api::read_devices(&a, &p)
            .await
            .unwrap()
            .items
            .iter()
            .map(|i| i.number.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(erp(a.clone()).await, ["Z-1"]);
    // A later file that agrees clears it; one without a Frist leaves the claim.
    commit(
        &db.store,
        &file("EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01;;2027\nEMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01;;\n"),
    )
    .await;
    assert_eq!(erp(a.clone()).await, Vec::<String>::new());
    assert_eq!(
        count(&mut owner, "SELECT count(*) FROM erp_claim WHERE day = '2027-12-31'").await,
        1,
        "Z-2 kept"
    );
}

#[tokio::test]
async fn an_unmapped_column_leaves_no_trace() {
    let db = db_or_skip!();
    let bytes = "flag;designation;row;serial;number;Kundenname\n\
                 EMH;eHZ;6.3;1;Z-1;Erika Mustermann\n\
                 EMH;eHZ;6.3;2;;Max Mustermann\n";
    let p = preview(&db.store, bytes.as_bytes()).await;
    let c = commit(&db.store, bytes.as_bytes()).await;
    for text in [serde_json::to_string(&p).unwrap(), serde_json::to_string(&c).unwrap()] {
        assert!(!text.contains("Mustermann"), "{text}");
    }
    let mut owner = common::owner(&db).await;
    for sql in [
        "SELECT count(*) FROM fact WHERE body::text LIKE '%Mustermann%'",
        "SELECT count(*) FROM import WHERE counts::text LIKE '%Mustermann%'",
    ] {
        assert_eq!(count(&mut owner, sql).await, 0, "{sql}");
    }
}

/// The rows of `table`, one string each, with the place as its key.
async fn rows(c: &mut sqlx::PgConnection, sql: &'static str) -> Vec<String> {
    let mut out: Vec<String> = sqlx::query_scalar::<_, String>(sql).fetch_all(c).await.unwrap();
    out.sort();
    out
}

const PROJECTIONS: [&str; 5] = [
    "SELECT d::text FROM device d",
    "SELECT concat_ws('|', coalesce(melo, site), building) FROM place",
    "SELECT concat_ws('|', device_id, last_day, ended_early_on, usable_through, due, rule_version, digest, gap, derivation::text, bauart_id, on_books) FROM frist",
    "SELECT concat_ws('|', i.device_id, coalesce(p.melo, p.site), i.role, i.valid, i.recorded, i.fact_id) FROM installation i JOIN place p ON p.id = i.place_id",
    "SELECT concat_ws('|', device_id, owner, kind, id) FROM external_id",
];

#[tokio::test]
async fn the_bulk_path_leaves_what_the_ordinary_path_would() {
    let Some(bulk) = common::fresh().await else {
        eprintln!("skipped: NAMEPLATE_TEST_DATABASE_URL is not set");
        return;
    };
    let ordinary = common::fresh().await.unwrap();
    let bytes = b"flag;designation;row;serial;number;marking;place;installed;removed;building\n\
         EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01;;AO-1\nEMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01;;\n\
         EMH;eHZ;6.3;4;Z-4;M19;GP-4;2024-03-01;2025-06-30;AO-1\nXYZ;Gas G4;5.6.2;5;G-5;2019;GP-5;2019-05-01;;AO-2\n\
         XYZ;Gas G4;5.6.2;6;G-6;;;;;\n"
        .to_vec();
    commit(&bulk.store, &bytes).await;
    let mut b = common::owner(&bulk).await;
    let bodies: Vec<String> = sqlx::query_scalar("SELECT body::text FROM fact ORDER BY recorded_at, id")
        .fetch_all(&mut b)
        .await
        .unwrap();
    let facts: Vec<Fact> = bodies.iter().map(|x| Fact::parse(x).unwrap()).collect();
    ordinary.store.record(&facts).await.unwrap();
    let mut o = common::owner(&ordinary).await;
    for sql in PROJECTIONS {
        assert_eq!(rows(&mut b, sql).await, rows(&mut o, sql).await, "{sql}");
    }
}

#[tokio::test]
async fn musterstadt_round_trips_through_its_export() {
    let db = db_or_skip!();
    let on = date(2026, 11, 2);
    let mut estate = musterstadt::generate(Plan { scale: 1, seed: 7, on });
    estate.devices.truncate(4_000);
    let bytes = estate.export(on);
    let c = import::commit(&db.store, &standard(), &bytes, on, None, "test").await.unwrap();
    assert_eq!(c.counts.refused, 0, "{:?}", c.refusals);
    // Every device's Frist equals the rule applied to its row alone (SC-005).
    let staged = stage(&standard(), &bytes).unwrap();
    let mut owner = common::owner(&db).await;
    for row in staged.rows.iter().step_by(37) {
        let plan = reconcile(row, true, None, Uuid::nil(), Uuid::nil(), on).unwrap();
        let facts: Vec<Fact> = plan
            .contents
            .into_iter()
            .enumerate()
            .map(|(n, (effective, content))| Fact {
                id: Uuid::from_u128(n as u128 + 1),
                recorded_at: jiff::Timestamp::UNIX_EPOCH,
                effective,
                source: "t".into(),
                content,
            })
            .collect();
        let bauart = Bauart::from_content(&Content::BauartRecorded {
            bauart: Uuid::nil(),
            flag: row.bauart.flag.clone(),
            designation: row.bauart.designation.clone(),
            approval: None,
            row: row.row.clone(),
            period: None,
            exempt: None,
        })
        .unwrap();
        let d =
            Device::replay(Uuid::nil(), &facts, |_| Some(&bauart)).map_err(|r: Refusal| r.message).unwrap();
        let want = frist_of(&d, &bauart).unwrap().due().map(|d| d.to_string());
        let got: Option<String> = sqlx::query_scalar(
            "SELECT f.due::text FROM frist f JOIN device d ON d.id = f.device_id WHERE d.number = $1",
        )
        .bind(&row.number)
        .fetch_one(&mut owner)
        .await
        .unwrap();
        assert_eq!(got, want, "{}", row.number);
    }
}

#[tokio::test]
async fn the_offline_check_and_the_preview_agree_on_the_file() {
    let db = db_or_skip!();
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/nameplate-core/tests/golden/import");
    for case in ["standard", "sap-isu"] {
        let profile = Profile::built_in(case).unwrap();
        let bytes = std::fs::read(golden.join(case).join("input.csv")).unwrap();
        let offline = nameplate_core::import::summary(&profile, &stage(&profile, &bytes).unwrap());
        let p = import::preview(&db.store, &profile, &bytes, TODAY).await.unwrap();
        assert_eq!(offline["file"]["digest"], p.file.digest, "{case}");
        let file_refused = usize::try_from(offline["counts"]["refused"].as_u64().unwrap()).unwrap();
        // On an empty register only a Bauart without a row adds refusals the file alone cannot know.
        let row_missing: usize = p.refusals.iter().filter(|g| g.code == "row-missing").map(|g| g.count).sum();
        assert_eq!(p.counts.refused, file_refused + row_missing, "{case}");
        // And the same groups, each with its code, column, value, count and lines.
        let key = |code: &str, column: &str, value: &str, count: u64, lines: Vec<u64>| {
            format!("{code}|{column}|{value}|{count}|{lines:?}")
        };
        let mut offline_groups: Vec<String> = offline["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                key(
                    g["code"].as_str().unwrap(),
                    g["column"].as_str().unwrap(),
                    g["value"].as_str().unwrap(),
                    g["count"].as_u64().unwrap(),
                    g["lines"].as_array().unwrap().iter().filter_map(serde_json::Value::as_u64).collect(),
                )
            })
            .collect();
        let mut preview_groups: Vec<String> = p
            .refusals
            .iter()
            .filter(|g| g.code != "row-missing")
            .map(|g| {
                key(
                    g.code,
                    &g.column,
                    &g.value,
                    g.count as u64,
                    g.lines.iter().map(|l| u64::from(*l)).collect(),
                )
            })
            .collect();
        offline_groups.sort();
        preview_groups.sort();
        assert_eq!(offline_groups, preview_groups, "{case}");
        assert_eq!(
            p.counts.new + row_missing,
            usize::try_from(offline["counts"]["readable"].as_u64().unwrap()).unwrap(),
            "{case}"
        );
    }
}

/// The house a place is in: read from the file, refused when it is no key, stated on the
/// place by an unchanged file too, and left alone by an empty cell (SR-005 of 005).
#[tokio::test]
async fn the_building_reaches_the_place_and_an_address_is_refused() {
    let db = db_or_skip!();
    let head = "flag;designation;row;serial;number;marking;place;installed;building\n";
    let with = |a: &str, b: &str| {
        format!(
            "{head}EMH;eHZ;6.3;1;Z-1;M19;GP-1;2024-03-01;{a}\n\
             EMH;eHZ;6.3;2;Z-2;M19;GP-2;2024-03-01;{b}\n\
             XYZ;Gas G4;5.6.2;3;G-3;2019;GP-4;2019-05-01;{a}\n"
        )
        .into_bytes()
    };
    let p = preview(&db.store, &with("AO-17", "Hauptstraße 5")).await;
    assert_eq!(p.counts.refused, 1);
    assert_eq!((p.refusals[0].code, p.refusals[0].lines.as_slice()), ("building-malformed", &[3][..]));

    commit(&db.store, &file(THREE)).await;
    let mut owner = common::owner(&db).await;
    assert_eq!(rows(&mut owner, HOUSES).await, ["GP-1", "GP-2", "GP-3"]);
    // The same devices, the same places: no fact, yet the houses arrive.
    let c = commit(&db.store, &with("AO-17", "AO-18")).await;
    assert_eq!(rows(&mut owner, HOUSES).await, ["GP-1|AO-17", "GP-2|AO-18", "GP-3", "GP-4|AO-17"]);
    assert_eq!(c.counts.refused, 0);
    // An empty cell says nothing; a new key replaces the old.
    commit(&db.store, &with("", "AO-19")).await;
    assert_eq!(rows(&mut owner, HOUSES).await, ["GP-1|AO-17", "GP-2|AO-19", "GP-3", "GP-4|AO-17"]);
}

const HOUSES: &str = "SELECT concat_ws('|', site, building) FROM place";
