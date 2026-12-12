//! What nameplate sends and reads holds against the umbrella's `work-request@1` schema
//! (copied unchanged into `tests/contracts/`, with the common schemas it references), and
//! the core speaks of no contract (F55).

use jsonschema::{Retrieve, Uri};
use nameplate_core::plan::{Month, Reason};
use nameplate_core::register::ids::PlaceKey;
use nameplate_core::work::{self, Member, Visit};
use nameplated::contract::{self, Document};
use serde_json::Value;
use uuid::Uuid;

struct Contracts;

impl Retrieve for Contracts {
    fn retrieve(&self, uri: &Uri<String>) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let file = match uri.as_str() {
            "urn:open-utility-stack:work-request:1" => include_str!("contracts/work-request@1.schema.json"),
            "urn:open-utility-stack:common:time:1" => include_str!("contracts/time.schema.json"),
            "urn:open-utility-stack:common:reference:1" => include_str!("contracts/reference.schema.json"),
            other => return Err(format!("not a contract here: {other}").into()),
        };
        Ok(serde_json::from_str(file)?)
    }
}

fn validator(pointer: &str) -> jsonschema::Validator {
    jsonschema::options()
        .with_retriever(Contracts)
        .should_validate_formats(true)
        .build(&serde_json::json!({ "$ref": format!("urn:open-utility-stack:work-request:1{pointer}") }))
        .expect("the contract compiles")
}

fn check(v: &jsonschema::Validator, doc: &Value) {
    let errors: Vec<String> = v.iter_errors(doc).map(|e| format!("{} at {}", e, e.instance_path())).collect();
    assert!(errors.is_empty(), "{errors:#?}\n{doc:#}");
}

fn member(n: u32, place: &str, row: &str) -> Member {
    Member {
        device: Uuid::from_u128(u128::from(n)),
        number: format!("Z-{n:06}"),
        serial: format!("{n:08}"),
        din: Some(format!("1EMH00{n:08}")),
        flag: "EMH".into(),
        designation: "eHZ-IW8E2A5".into(),
        row: Some(row.into()),
        marking: Some("M19".into()),
        place: PlaceKey::parse(place, "place").expect("place"),
        building: Some("AO-4711".into()),
        deadline: Some("2027-12-31".parse().expect("day")),
    }
}

#[test]
fn every_request_nameplate_builds_is_a_contract_request() {
    let v = validator("#/$defs/Request");
    check(&v, &serde_json::from_str(include_str!("contracts/work-request@1.request.example.json")).unwrap());
    let members: Vec<Member> = (1..=23)
        .map(|n| {
            let place = if n % 2 == 0 { "DE0001234567890000000000000012345" } else { "WA-0815" };
            member(n, place, if n % 3 == 0 { "5.5.1" } else { "6.1" })
        })
        .collect();
    for reason in Reason::ALL {
        for bundle in [true, false] {
            let visit = Visit {
                plan: 12,
                reason,
                bundle,
                n: 7,
                month: Month::parse("2027-04"),
                fallback: Month::parse("2030-12").unwrap(),
                members: &members,
            };
            let (built, left) = work::requests(&visit);
            assert_eq!(left, Vec::<uuid::Uuid>::new());
            for b in built {
                check(&v, &serde_json::to_value(Document::of(&b.request)).unwrap());
            }
        }
    }
}

#[test]
fn the_contracts_outcome_example_reads_and_what_is_kept_still_validates() {
    let v = validator("");
    let example = include_str!("contracts/work-request@1.example.json");
    check(&v, &serde_json::from_str(example).unwrap());
    let outcome = contract::outcome(example.as_bytes()).expect("the example is an outcome");
    check(&v, &outcome.kept());
}

#[test]
fn the_validator_refuses_the_contracts_invalid_requests() {
    let v = validator("#/$defs/Request");
    let base: Value =
        serde_json::from_str(include_str!("contracts/work-request@1.request.example.json")).unwrap();
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("contracts/work-request@1.request.invalid.json")).unwrap();
    assert_ne!(cases, Vec::<Value>::new());
    for case in cases {
        let mut doc = base.clone();
        for (k, x) in case["set"].as_object().into_iter().flatten() {
            doc[k] = x.clone();
        }
        for k in case["drop"].as_array().into_iter().flatten() {
            doc.as_object_mut().unwrap().remove(k.as_str().unwrap());
        }
        assert!(!v.is_valid(&doc), "{}", case["why"]);
    }
}

#[test]
fn the_contracts_invalid_outcomes_are_refused() {
    let example = include_str!("contracts/work-request@1.example.json");
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("contracts/work-request@1.invalid.json")).unwrap();
    for case in cases {
        let mut v: Value = serde_json::from_str(example).unwrap();
        for (k, x) in case["set"].as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        for k in case["drop"].as_array().into_iter().flatten() {
            v.as_object_mut().unwrap().remove(k.as_str().unwrap());
        }
        assert!(contract::outcome(v.to_string().as_bytes()).is_err(), "{}", case["why"]);
    }
}

#[test]
fn the_core_names_no_contract() {
    for (file, src) in [
        ("lib.rs", include_str!("../../../crates/nameplate-core/src/lib.rs")),
        ("work.rs", include_str!("../../../crates/nameplate-core/src/work.rs")),
    ] {
        for name in [contract::PROFILE, contract::DATASCHEMA] {
            assert!(!src.contains(name), "nameplate-core/src/{file} names {name}");
        }
    }
}
