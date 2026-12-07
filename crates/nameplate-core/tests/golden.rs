//! The golden cases: the worked cases of the Eichrecht note, the acceptance scenarios, the
//! independently hand-computed set (IND-*) and the GM-VA SPV's own examples. One file,
//! `tests/golden/cases.json`, read here and by `scripts/wasm-parity.mjs`.
//! [001-eichfrist-regel/SR-004]

use serde_json::Value;

fn cases() -> Vec<Value> {
    let text = include_str!("golden/cases.json");
    serde_json::from_str::<Value>(text).unwrap().as_array().unwrap().clone()
}

#[test]
fn every_golden_case_holds() {
    let mut failures = Vec::new();
    for case in cases() {
        let id = case["id"].as_str().unwrap();
        let answer: Value =
            serde_json::from_str(&nameplate_core::rule::answer(&case["request"].to_string())).unwrap();
        if let Some(r) = answer.get("refused") {
            failures.push(format!("{id}: refused {r}"));
            continue;
        }
        for (pointer, expected) in case["expect"].as_object().unwrap() {
            let got = answer.pointer(pointer).cloned().unwrap_or(Value::Null);
            if &got != expected {
                failures.push(format!("{id}: {pointer} = {got}, expected {expected}"));
            }
        }
        // Constitution VI: the last dated step is the answer's date.
        let h = &answer["derivation"];
        if h.is_null() {
            continue;
        }
        let last_dated = h["steps"].as_array().unwrap().iter().rev().find_map(|s| s["date"].as_str());
        if let Some(v) = h["value"].as_str()
            && last_dated != Some(v)
        {
            failures.push(format!("{id}: value {v} is not the last dated step {last_dated:?}"));
        }
        if h["steps"].as_array().unwrap().iter().any(|s| s["quote"].as_str().unwrap_or("").is_empty()) {
            failures.push(format!("{id}: a step without a quote"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_answer_is_deterministic() {
    for case in cases() {
        let req = case["request"].to_string();
        assert_eq!(nameplate_core::rule::answer(&req), nameplate_core::rule::answer(&req));
    }
}
