//! Golden schedules: hand-computed plans in `tests/golden/plans.json`. A member is
//! `[place, building, due]`, or `[place, building, due, n]` for n members (places numbered
//! when there is no building). Expectations are JSON pointers into the schedule.
//! [005-plaene/SR-003] [005-plaene/SR-004]

use nameplate_core::plan::{Member, PlanSettings, schedule};
use serde_json::Value;
use uuid::Uuid;

#[test]
fn every_golden_schedule_holds() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/plans.json")).unwrap();
    assert!(cases.len() >= 8, "SC-001 asks for at least eight");
    let mut failures = Vec::new();
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let settings: PlanSettings = serde_json::from_value(case["settings"].clone()).unwrap();
        let (settings, _) = settings.validate().unwrap();
        let mut members = Vec::new();
        for m in case["members"].as_array().unwrap() {
            let times = m.get(3).and_then(Value::as_u64).unwrap_or(1);
            for i in 0..times {
                let n = members.len();
                let place = m[0].as_str().unwrap();
                let building = m[1].as_str().map(str::to_owned);
                members.push(Member {
                    device: Uuid::from_u128(n as u128 + 1),
                    number: format!("G-{n}"),
                    place: if times > 1 && building.is_none() {
                        format!("{place}{i:04}")
                    } else {
                        place.to_owned()
                    },
                    building,
                    due: m[2].as_str().map(|d| d.parse().unwrap()),
                });
            }
        }
        let answer = serde_json::to_value(schedule(&settings, &members).unwrap()).unwrap();
        for (pointer, expected) in case["expect"].as_object().unwrap() {
            let got = answer.pointer(pointer).cloned().unwrap_or(Value::Null);
            if &got != expected {
                failures.push(format!("{id}: {pointer} = {got}, expected {expected}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
