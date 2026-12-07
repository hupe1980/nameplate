//! The contract `nameplate.rule/1`: refusals by code, bounds, and no panic on any input.
//! [001-eichfrist-regel/SR-002] [001-eichfrist-regel/SR-003]

use nameplate_core::rule::{MAX_REQUEST, answer};
use proptest::prelude::*;
use serde_json::Value;

const CODES: &[&str] = &[
    "request-too-large",
    "request-malformed",
    "unknown-op",
    "unknown-row",
    "row-or-period",
    "marking-unreadable",
    "marking-year-ambiguous",
    "year-out-of-range",
    "date-invalid",
    "period-zero",
    "disuse-too-short",
    "ground-unknown",
    "extension-invalid",
    "calendar",
    "rule-disagreement",
    "unknown-device",
    "unknown-category",
    "unknown-plan",
    "unknown-state",
    "plan-not-allowed",
    "half-only-4-3",
    "category-device",
    "years-empty",
    "years-too-many",
    "size-zero",
    "capacity-zero",
    "lot-too-large",
    "last-day-required",
    "losnummer-malformed",
];

fn refusal(req: &str) -> (String, String) {
    let v: Value = serde_json::from_str(&answer(req)).unwrap();
    let r = &v["refused"];
    (r["code"].as_str().unwrap_or("<answered>").to_owned(), r["field"].as_str().unwrap_or("").to_owned())
}

#[test]
fn refusals_name_their_reason() {
    let cases = [
        ("not json", "request-malformed"),
        (r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M19"},"x":1}"#, "request-malformed"),
        (r#"{"op":"wetter"}"#, "unknown-op"),
        (r#"{"op":"eichfrist","row":"9.9","start":{"marking":"M19"}}"#, "unknown-row"),
        (r#"{"op":"eichfrist","start":{"marking":"M19"}}"#, "row-or-period"),
        (r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M1x"}}"#, "marking-unreadable"),
        (r#"{"op":"eichfrist","row":"6.3","start":{"marking":"1850"}}"#, "year-out-of-range"),
        (r#"{"op":"eichfrist","row":"6.3","start":{"verified":"2019-02-30"}}"#, "date-invalid"),
        (
            r#"{"op":"eichfrist","period":{"months":0,"basis":"X"},"start":{"verified":"2019-02-03"}}"#,
            "period-zero",
        ),
        (
            r#"{"op":"eichfrist","row":"6.3","start":{"reverified":{"on":"2021-06-01","previous_last_day":"2020-12-31","unused_over_a_year":true}}}"#,
            "disuse-too-short",
        ),
        (
            r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M19"},"early_end":{"on":"2025-01-01","ground":6}}"#,
            "ground-unknown",
        ),
        (
            r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M19"},"extensions":[{"tests_began":2030,"years":2}]}"#,
            "extension-invalid",
        ),
        (
            r#"{"op":"eichfrist","row":"6.8","start":{"marking":"M19"},"extensions":[{"tests_began":2020,"years":2}]}"#,
            "extension-invalid",
        ),
        (
            r#"{"op":"stichprobe","device":"x","category":"4.1","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "unknown-device",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"5","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "unknown-category",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"XX"}"#,
            "unknown-state",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.2","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW","plan":"A"}"#,
            "plan-not-allowed",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW","extension":"half"}"#,
            "half-only-4-3",
        ),
        (
            r#"{"op":"stichprobe","device":"electricity-induction","category":"4.2","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "category-device",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "years-empty",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":0,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "size-zero",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[2016],"period_years":8,"capacity_per_day":0,"state":"NW"}"#,
            "capacity-zero",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":150001,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#,
            "lot-too-large",
        ),
        (
            r#"{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW","prior_extension_years":4}"#,
            "last-day-required",
        ),
        (r#"{"op":"losnummer","value":"E19-00057-03-01"}"#, "losnummer-malformed"),
        (
            r#"{"op":"eichfrist","period":{"months":18,"basis":"PTB 1"},"start":{"marking":"M19"}}"#,
            "marking-year-ambiguous",
        ),
    ];
    for (req, code) in cases {
        let (got, _) = refusal(req);
        assert_eq!(got, code, "{req}");
        assert!(CODES.contains(&got.as_str()));
    }
}

#[test]
fn a_request_over_64_kib_is_refused_before_parsing() {
    let big = format!(r#"{{"op":"anlage7","pad":"{}"}}"#, "x".repeat(MAX_REQUEST));
    assert_eq!(refusal(&big).0, "request-too-large");
}

#[test]
fn too_many_member_years_are_refused() {
    let years: Vec<String> = (0..1001).map(|_| "2016".to_owned()).collect();
    let req = format!(
        r#"{{"op":"stichprobe","device":"gas","category":"4.1","size":100,"years":[{}],"period_years":8,"capacity_per_day":1,"state":"NW"}}"#,
        years.join(",")
    );
    assert_eq!(refusal(&req).0, "years-too-many");
}

#[test]
fn the_largest_slowest_lot_returns_promptly() {
    let req = r#"{"op":"stichprobe","device":"gas","category":"4.1","size":150000,"years":[2016],"period_years":8,"capacity_per_day":1,"state":"NW"}"#;
    let t = std::time::Instant::now();
    let v: Value = serde_json::from_str(&answer(req)).unwrap();
    assert_eq!(v["stichprobe"]["verdict"], "not-savable");
    assert!(t.elapsed().as_secs() < 2);
}

#[test]
fn control_characters_in_echoed_input_are_escaped() {
    let v: Value = serde_json::from_str(&answer(
        "{\"op\":\"eichfrist\",\"row\":\"6.3\",\"start\":{\"marking\":\"M\\u001b[2J\"}}",
    ))
    .unwrap();
    let msg = v["refused"]["message"].as_str().unwrap();
    assert!(!msg.contains('\u{1b}'), "{msg}");
    assert!(msg.contains("\\u{1b}"), "{msg}");
}

proptest! {
    #[test]
    fn no_input_panics(s in "\\PC{0,300}") {
        let a = answer(&s);
        prop_assert!(serde_json::from_str::<Value>(&a).is_ok());
    }

    #[test]
    fn no_well_formed_eichfrist_panics(
        row in prop::sample::select(nameplate_core::rule::rows()),
        year in -50i32..2300, m in 0u8..14, d in 0u8..32, g in 0u8..7, t in 1800i32..2300, n in 0u8..30,
    ) {
        let req = format!(
            r#"{{"op":"eichfrist","row":"{row}","start":{{"verified":"{year:04}-{m:02}-{d:02}"}},"early_end":{{"on":"{t}-01-01","ground":{g}}},"extensions":[{{"tests_began":{t},"years":{n}}}],"application":{{"applied":"{t}-06-30"}}}}"#
        );
        let v: Value = serde_json::from_str(&answer(&req)).unwrap();
        if let Some(code) = v["refused"]["code"].as_str() {
            prop_assert!(CODES.contains(&code), "{}", code);
        }
    }

    #[test]
    fn no_well_formed_lot_panics(
        size in 0u32..200_000, cap in 0u32..500, y1 in 1890i16..2210, y2 in 1890i16..2210,
        period in 0u8..20, prior in 0u8..10, cat in prop::sample::select(vec!["4.1","4.2","4.3"]),
        plan in prop::sample::select(vec!["A","A2","B"]),
    ) {
        let req = format!(
            r#"{{"op":"stichprobe","device":"electricity-electronic","category":"{cat}","size":{size},"years":[{y1},{y2}],"period_years":{period},"capacity_per_day":{cap},"state":"BY","prior_extension_years":{prior},"last_day":"2030-12-31","plan":"{plan}"}}"#
        );
        let v: Value = serde_json::from_str(&answer(&req)).unwrap();
        if let Some(code) = v["refused"]["code"].as_str() {
            prop_assert!(CODES.contains(&code), "{}", code);
        }
    }
}

#[test]
fn anlage7_period_is_singular_for_one_year() {
    let a: serde_json::Value = serde_json::from_str(&answer(r#"{"op":"anlage7"}"#)).unwrap();
    let rows = a["anlage7"].as_array().unwrap();
    let one = rows.iter().find(|r| r["row"] == "10.1").unwrap();
    assert_eq!(one["period"], "1 Jahr");
    assert!(rows.iter().all(|r| !r["period"].as_str().unwrap().starts_with("1 Jahre")));
}
