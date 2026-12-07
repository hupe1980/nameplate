//! The published JSON Schemas (`site/static/schemas/events/v1/`) hold the payloads as
//! the types write them: every golden fact, every kind and every shape of a Frist change
//! validates, and what the types would refuse the schemas refuse too.
//!
//! The validator below covers the part of JSON Schema 2020-12 the two schemas use
//! (`type`, `const`, `enum`, `properties`, `required`, `additionalProperties: false`,
//! `items`, `maxItems`, `oneOf`, local `$ref`, string lengths, `minimum`/`maximum`, the
//! `date`, `date-time` and `uuid` formats), so the test needs no schema engine.
#![cfg(feature = "serde")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use nameplate_core::register::Fact;
use nameplate_events::payload::{Cause, Frist, FristChanged, Status};
use nameplate_events::{CATALOGUE, SCHEMA_BASE};
use serde_json::{Value, json};
use uuid::Uuid;

fn schema_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/static/schemas/events/v1")
}

fn schema(kind: &str) -> Value {
    let path = schema_dir().join(format!("{kind}.json"));
    serde_json::from_str(
        &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
    )
    .unwrap()
}

/// The errors of `v` against `s` (empty when it validates); `root` resolves `$ref`.
fn check(root: &Value, s: &Value, v: &Value, at: &str, out: &mut Vec<String>) {
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        let name = r.strip_prefix("#/$defs/").expect("a local $ref");
        return check(root, &root["$defs"][name], v, at, out);
    }
    if let Some(t) = s.get("type") {
        let types: Vec<&str> = match t {
            Value::String(t) => vec![t.as_str()],
            Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
            _ => panic!("type"),
        };
        let ok = types.iter().any(|t| match *t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "integer" => v.is_i64() || v.is_u64(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            other => panic!("type {other}"),
        });
        if !ok {
            out.push(format!("{at}: not {types:?}: {v}"));
            return;
        }
    }
    if let Some(c) = s.get("const")
        && c != v
    {
        out.push(format!("{at}: not {c}"));
    }
    if let Some(e) = s.get("enum").and_then(Value::as_array)
        && !e.contains(v)
    {
        out.push(format!("{at}: {v} not in {e:?}"));
    }
    if let Some(text) = v.as_str() {
        let len = text.chars().count() as u64;
        if s.get("minLength").and_then(Value::as_u64).is_some_and(|m| len < m)
            || s.get("maxLength").and_then(Value::as_u64).is_some_and(|m| len > m)
        {
            out.push(format!("{at}: length {len}"));
        }
        let well_formed = match s.get("format").and_then(Value::as_str) {
            Some("date") => text.parse::<Date>().is_ok() && text.len() == 10,
            Some("date-time") => text.parse::<jiff::Timestamp>().is_ok(),
            Some("uuid") => text.parse::<Uuid>().is_ok() && text.len() == 36,
            _ => true,
        };
        if !well_formed {
            out.push(format!("{at}: {text} is not a {}", s["format"]));
        }
    }
    if let Some(n) = v.as_i64()
        && (s.get("minimum").and_then(Value::as_i64).is_some_and(|m| n < m)
            || s.get("maximum").and_then(Value::as_i64).is_some_and(|m| n > m))
    {
        out.push(format!("{at}: {n} out of range"));
    }
    if let (Some(props), Some(obj)) = (s.get("properties").and_then(Value::as_object), v.as_object()) {
        for (k, sub) in props {
            if let Some(x) = obj.get(k) {
                check(root, sub, x, &format!("{at}.{k}"), out);
            }
        }
        if s.get("additionalProperties") == Some(&Value::Bool(false)) {
            for k in obj.keys().filter(|k| !props.contains_key(*k)) {
                out.push(format!("{at}: unknown key {k}"));
            }
        }
    }
    if let (Some(req), Some(obj)) = (s.get("required").and_then(Value::as_array), v.as_object()) {
        for k in req.iter().filter_map(Value::as_str).filter(|k| !obj.contains_key(*k)) {
            out.push(format!("{at}: missing {k}"));
        }
    }
    if let (Some(items), Some(arr)) = (s.get("items"), v.as_array()) {
        if s.get("maxItems").and_then(Value::as_u64).is_some_and(|m| arr.len() as u64 > m) {
            out.push(format!("{at}: too many items"));
        }
        for (i, x) in arr.iter().enumerate() {
            check(root, items, x, &format!("{at}[{i}]"), out);
        }
    }
    if let Some(alts) = s.get("oneOf").and_then(Value::as_array) {
        let mut errs = Vec::new();
        let passing = alts
            .iter()
            .filter(|alt| {
                let mut e = Vec::new();
                check(root, alt, v, at, &mut e);
                errs.extend(e.iter().cloned());
                e.is_empty()
            })
            .count();
        if passing != 1 {
            out.push(format!("{at}: {passing} of oneOf match ({})", errs.join("; ")));
        }
    }
}

fn errors(schema: &Value, v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    check(schema, schema, v, "$", &mut out);
    out
}

fn golden_facts() -> Vec<Fact> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nameplate-core/tests/golden/histories");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut out = Vec::new();
    for path in files.iter().filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let h: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for step in h["steps"].as_array().unwrap().iter().filter(|s| s.get("refused").is_none()) {
            out.push(
                Fact::parse(&step.to_string())
                    .unwrap_or_else(|r| panic!("{}: {}", path.display(), r.message)),
            );
        }
    }
    out
}

/// Facts of the kinds the golden histories may lack, in canonical form.
fn more_facts() -> Vec<Fact> {
    let base = r#""recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test""#;
    let d = r#""device":"00000000-0000-7000-8000-0000000000a1""#;
    [
        format!(
            r#"{{"id":"00000000-0000-7000-8000-000000000101",{base},"kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000c","flag":"XAB","designation":"Alt","approval":"PTB 1","period":{{"years":8,"basis":"Zulassung"}}}}"#
        ),
        format!(
            r#"{{"id":"00000000-0000-7000-8000-000000000102",{base},"kind":"device-received",{d},"bauart":"00000000-0000-7000-8000-00000000000c","serial":"1","number":"Z-9","din":"1EMH0012345678","marking":"M19","verified":"2023-05-01","placed_on_market":"2023-06-01","external_ids":[{{"owner":"sap","kind":"equipment","id":"4711"}}]}}"#
        ),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000103",{base},"kind":"installed",{d},"place":{{"site":"Pumpwerk 3"}},"role":"meter"}}"#),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000104",{base},"kind":"removed",{d}}}"#),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000105",{base},"kind":"eichung",{d},"unused_over_a_year":true}}"#),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000106",{base},"kind":"eichung-applied",{d},"checked":"2024-02-01"}}"#),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000107",{base},"kind":"early-end",{d},"ground":3}}"#),
        format!(
            r#"{{"id":"00000000-0000-7000-8000-000000000108",{base},"kind":"lot-extended",{d},"tests_began":2023,"years":5,"decided":"2024-01-01","lot":"L-1"}}"#
        ),
        format!(r#"{{"id":"00000000-0000-7000-8000-000000000109",{base},"kind":"retired",{d}}}"#),
        format!(r#"{{"id":"00000000-0000-7000-8000-00000000010a",{base},"kind":"disposed",{d}}}"#),
        format!(
            r#"{{"id":"00000000-0000-7000-8000-00000000010b",{base},"kind":"corrected","corrects":"00000000-0000-7000-8000-000000000107","replacement":{{"kind":"early-end",{d},"ground":2}}}}"#
        ),
        format!(
            r#"{{"id":"00000000-0000-7000-8000-00000000010c",{base},"kind":"corrected","corrects":"00000000-0000-7000-8000-000000000107","replacement":null}}"#
        ),
    ]
    .iter()
    .map(|f| Fact::parse(f).unwrap_or_else(|r| panic!("{f}: {}", r.message)))
    .collect()
}

#[test]
fn every_catalogue_type_has_its_schema_published() {
    for t in CATALOGUE {
        let s = schema(t.kind);
        assert_eq!(s["$id"], format!("{SCHEMA_BASE}{}.json", t.kind));
        assert_eq!(s["$id"], t.dataschema);
        assert_eq!(s["title"], t.kind);
    }
}

#[test]
fn every_fact_validates_against_the_fact_schema() {
    let s = schema("de.nameplate.fact.recorded");
    let mut kinds = BTreeSet::new();
    for f in golden_facts().into_iter().chain(more_facts()) {
        let v: Value = serde_json::from_str(&f.to_json()).unwrap();
        let e = errors(&s, &v);
        assert!(e.is_empty(), "{v}\n{}", e.join("\n"));
        kinds.insert(f.content.kind());
    }
    assert_eq!(kinds.len(), 11, "every kind is covered: {kinds:?}");
}

#[test]
fn the_fact_schema_refuses_what_the_contract_refuses() {
    let s = schema("de.nameplate.fact.recorded");
    let good: Value = serde_json::from_str(&more_facts()[3].to_json()).unwrap();
    assert_eq!(errors(&s, &good), Vec::<String>::new());
    for (key, value) in [
        ("extra", json!(1)),
        ("kind", json!("invented")),
        ("effective", json!("2024-13-01")),
        ("device", json!("nope")),
        ("source", json!("")),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert!(!errors(&s, &bad).is_empty(), "{key} accepted: {bad}");
        assert!(Fact::parse(&bad.to_string()).is_err(), "the contract accepts {key}: {bad}");
    }
}

#[test]
fn every_shape_of_a_frist_change_validates() {
    let s = schema("de.nameplate.frist.changed");
    let frist = |due: Option<Date>, status| Frist { due, last_day: due, status };
    let base = FristChanged {
        device: Uuid::from_u128(0xa1),
        number: "Z-1".into(),
        on: Date::constant(2026, 12, 7),
        before: Some(frist(Some(Date::constant(2027, 12, 31)), Status::Expiring)),
        after: Some(frist(Some(Date::constant(2031, 12, 31)), Status::Valid)),
        rule_version: nameplate_core::derivation::RULE_VERSION.into(),
        cause: Cause::Fact { fact: Uuid::from_u128(7) },
    };
    let shapes = [
        base.clone(),
        FristChanged { before: None, ..base.clone() },
        FristChanged { after: None, cause: Cause::Rederive, ..base.clone() },
        FristChanged { after: Some(frist(None, Status::NoFrist)), ..base.clone() },
        FristChanged {
            after: Some(frist(Some(Date::constant(2026, 1, 1)), Status::EndedEarly)),
            ..base.clone()
        },
        FristChanged { after: Some(frist(Some(Date::constant(2026, 1, 1)), Status::Expired)), ..base },
    ];
    for c in &shapes {
        let v = serde_json::to_value(c).unwrap();
        let e = errors(&s, &v);
        assert!(e.is_empty(), "{v}\n{}", e.join("\n"));
    }
    let mut bad = serde_json::to_value(&shapes[0]).unwrap();
    bad["after"]["status"] = json!("fine");
    assert_ne!(errors(&s, &bad), Vec::<String>::new());
    assert!(serde_json::from_value::<FristChanged>(bad).is_err());
    let mut bad = serde_json::to_value(&shapes[0]).unwrap();
    bad.as_object_mut().unwrap().remove("before");
    assert!(!errors(&s, &bad).is_empty(), "before is required, null or not");
}
