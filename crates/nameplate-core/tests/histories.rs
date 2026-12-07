//! Golden histories through the pure register (SC-001), and replay order (SC-002).
//! [002-register/SR-003] [002-register/SR-008]

mod common;

use std::collections::BTreeMap;

use common::histories::{Answers, DeviceAnswer, files, recorded, run};
use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::register::device::{Device, effective_facts};
use nameplate_core::register::ids::PlaceKey;
use nameplate_core::register::{Content, Fact, Register, Subject};
use proptest::prelude::*;
use uuid::Uuid;

#[derive(Default)]
struct Pure(Register);

impl Answers for Pure {
    fn record(&mut self, fact: &str) -> Result<(), String> {
        let before = self.0.facts().len();
        let r = Fact::parse(fact).and_then(|f| self.0.record(f)).map_err(|r| r.code.to_owned());
        assert!(r.is_ok() || self.0.facts().len() == before, "a refusal changed the register");
        r
    }

    fn device(&mut self, id: &str, on: &str, known_at: Option<&str>) -> Option<DeviceAnswer> {
        let view = self.0.view(known_at.map(|k| k.parse::<Timestamp>().unwrap())).unwrap();
        let id: Uuid = id.parse().unwrap();
        let on: Date = on.parse().unwrap();
        let d = view.device(&id)?;
        let f = view.frist(&id);
        let e = f.and_then(|f| f.eichfrist.as_ref());
        let inst = d.installation_on(on);
        Some(DeviceAnswer {
            lifecycle: d.lifecycle(on).map(|l| l.as_str().to_owned()),
            place: inst.map(|i| i.place.to_string()),
            role: inst.map(|i| i.role.as_str().to_owned()),
            last_day: e.and_then(|e| e.last_day).map(|d| d.to_string()),
            due: f.and_then(nameplate_core::register::frist::FristState::due).map(|d| d.to_string()),
            status: f.map(|f| f.status(on).as_str().to_owned()),
            ended_early_on: e.and_then(|e| e.ended_early_on).map(|d| d.to_string()),
            inferred_step: f
                .and_then(|f| f.derivation.as_ref())
                .is_some_and(|d| d.steps.iter().any(|s| s.inference)),
        })
    }

    fn place(&mut self, key: &str, on: &str, known_at: Option<&str>) -> BTreeMap<String, String> {
        let view = self.0.view(known_at.map(|k| k.parse().unwrap())).unwrap();
        let key = PlaceKey::parse(key, "").unwrap();
        view.at_place(&key, on.parse().unwrap())
            .into_iter()
            .map(|(r, d)| (r.as_str().to_owned(), d.to_string()))
            .collect()
    }

    fn find(&mut self, key: &str) -> Option<String> {
        self.0.view(None).unwrap().find(key).map(|d| d.to_string())
    }
}

#[test]
fn every_golden_history_holds() {
    let mut failures = Vec::new();
    for path in files() {
        for f in run(&path, &mut Pure::default()) {
            failures.push(format!("{}: {f}", path.file_name().unwrap().to_string_lossy()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn facts_of(path: &std::path::Path) -> Vec<Fact> {
    recorded(path).iter().map(|v| Fact::parse(&v.to_string()).unwrap()).collect()
}

/// A fact sent again with the same content is accepted and changes nothing, so a caller
/// can retry a batch whose answer it lost; other content under its id is refused.
#[test]
fn a_fact_sent_again_changes_nothing() {
    for path in files() {
        let facts = facts_of(&path);
        let mut register = Register::default();
        for f in &facts {
            register.record(f.clone()).unwrap();
        }
        for f in &facts {
            register.record(f.clone()).unwrap();
        }
        assert_eq!(register.facts().len(), facts.len(), "{}", path.display());
        if let Some(f) = facts.first() {
            let mut other = f.clone();
            other.source = format!("{}-anders", other.source);
            assert_eq!(register.record(other).unwrap_err().code, "fact-known");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// SC-002: the order facts are presented in never changes a device's replay.
    #[test]
    fn presentation_order_does_not_matter(seed in any::<u64>()) {
        for path in files() {
            let facts = facts_of(&path);
            let mut shuffled = facts.clone();
            let mut x = seed;
            for i in (1..shuffled.len()).rev() {
                x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                shuffled.swap(i, usize::try_from(x >> 33).unwrap() % (i + 1));
            }
            let mut register = Register::default();
            for f in &facts {
                register.record(f.clone()).unwrap();
            }
            let view = register.view(None).unwrap();
            let effective = effective_facts(shuffled.iter());
            for (id, device) in &view.devices {
                let subjects: BTreeMap<Uuid, Subject> = facts.iter().map(|f| (f.id, f.content.subject())).collect();
                let mine: Vec<Fact> = effective
                    .iter()
                    .filter(|f| matches!(subjects.get(&f.id), Some(Subject::Device(d)) if d == id))
                    .rev()
                    .cloned()
                    .collect();
                let again = Device::replay(*id, &mine, |b| view.bauarten.get(&b)).unwrap();
                prop_assert_eq!(&again, device);
            }
        }
    }

    /// No input panics the fact decoder or the register.
    #[test]
    fn no_fact_panics(json in ".{0,400}", kind in prop::sample::select(vec![
        "bauart-recorded", "device-received", "installed", "removed", "eichung", "eichung-applied",
        "early-end", "lot-extended", "retired", "disposed", "corrected",
    ])) {
        let _ = Fact::parse(&json);
        let shaped = format!(
            r#"{{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-01T00:00:00Z","effective":"2024-01-01","source":"p","kind":"{kind}",{json}}}"#
        );
        if let Ok(f) = Fact::parse(&shaped) {
            let _ = Register::default().record(f);
        }
    }
}

#[test]
fn no_name_or_address_field_exists() {
    // SR-006: the contract has no field a name or an address could go in.
    for field in ["name", "customer", "address", "street", "owner_name", "email"] {
        let json = format!(
            r#"{{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-01T00:00:00Z","effective":"2024-01-01","source":"p","kind":"removed","device":"00000000-0000-7000-8000-000000000002","{field}":"x"}}"#
        );
        assert_eq!(Fact::parse(&json).unwrap_err().code, "fact-malformed", "{field}");
    }
    let _ = Content::Removed { device: Uuid::nil() };
}
