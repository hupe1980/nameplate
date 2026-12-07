//! The golden histories, answered by anything that implements [`Answers`]: the pure
//! register here, the store in `nameplated` (which includes this file by path).

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// What a device looks like on a day, as known at a time.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeviceAnswer {
    pub lifecycle: Option<String>,
    pub place: Option<String>,
    pub role: Option<String>,
    pub last_day: Option<String>,
    pub due: Option<String>,
    pub status: Option<String>,
    pub ended_early_on: Option<String>,
    pub inferred_step: bool,
}

/// One implementation of the register's questions.
pub trait Answers {
    /// Record a fact (JSON); the refusal code on refusal.
    fn record(&mut self, fact: &str) -> Result<(), String>;
    /// A device on `on` as known at `known_at` (now when `None`); `None` if unknown then.
    fn device(&mut self, id: &str, on: &str, known_at: Option<&str>) -> Option<DeviceAnswer>;
    /// What is installed at a place: role → device id.
    fn place(&mut self, key: &str, on: &str, known_at: Option<&str>) -> BTreeMap<String, String>;
    /// A device id by any identity.
    fn find(&mut self, key: &str) -> Option<String>;
}

/// Every golden history file.
pub fn files() -> Vec<PathBuf> {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/nameplate-core/tests/golden/histories");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    out.sort();
    out
}

/// The facts a history records (not the refused ones), as JSON values.
pub fn recorded(path: &Path) -> Vec<Value> {
    let h: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    h["steps"].as_array().unwrap().iter().filter(|s| s.get("refused").is_none()).cloned().collect()
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// Run one history; the list of mismatches (empty when it holds).
pub fn run(path: &Path, a: &mut impl Answers) -> Vec<String> {
    let h: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for (i, step) in h["steps"].as_array().unwrap().iter().enumerate() {
        match step.get("refused").and_then(Value::as_str) {
            Some(code) => match a.record(&step["fact"].to_string()) {
                Err(got) if got == code => {}
                other => out.push(format!("step {i}: expected refusal {code}, got {other:?}")),
            },
            None => {
                if let Err(code) = a.record(&step.to_string()) {
                    out.push(format!("step {i}: refused with {code}"));
                }
            }
        }
    }
    for (i, q) in h["expect"].as_array().unwrap().iter().enumerate() {
        let on = q["on"].as_str().unwrap_or("2024-01-01");
        let known_at = q["known_at"].as_str();
        if let Some(key) = q["find"].as_str() {
            let got = a.find(key);
            if got != s(&q["device"]) {
                out.push(format!("expect {i}: find {key} → {got:?}"));
            }
        } else if let Some(id) = q["device"].as_str() {
            let got = a.device(id, on, known_at);
            let obj = q.as_object().unwrap();
            let check = |name: &str, value: Option<String>, out: &mut Vec<String>| {
                if let Some(want) = obj.get(name)
                    && s(want) != value
                {
                    out.push(format!(
                        "expect {i}: {name} of {id} on {on} at {known_at:?}: want {want}, got {value:?}"
                    ));
                }
            };
            let d = got.clone().unwrap_or_default();
            check("lifecycle", got.as_ref().and(d.lifecycle.clone()), &mut out);
            check("place", d.place.clone(), &mut out);
            check("role", d.role.clone(), &mut out);
            check("last_day", d.last_day.clone(), &mut out);
            check("due", d.due.clone(), &mut out);
            check("status", d.status.clone(), &mut out);
            check("ended_early_on", d.ended_early_on.clone(), &mut out);
            if obj.get("inferred_step").and_then(Value::as_bool) == Some(true) && !d.inferred_step {
                out.push(format!("expect {i}: {id} has no inferred step"));
            }
        } else if let Some(key) = q["place"].as_str() {
            let got = a.place(key, on, known_at);
            let want: BTreeMap<String, String> =
                q["installed"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), s(v).unwrap())).collect();
            if got != want {
                out.push(format!("expect {i}: at {key} on {on}: want {want:?}, got {got:?}"));
            }
        }
    }
    out
}
