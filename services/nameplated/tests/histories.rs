//! The golden histories through the store: the answers the pure register gives (SC-001).
//! [002-register/SR-002] [002-register/SR-003]

mod common;

#[path = "../../../crates/nameplate-core/tests/common/histories.rs"]
mod histories;

use std::collections::BTreeMap;

use histories::{Answers, DeviceAnswer, files, run};
use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::register::Fact;
use nameplate_core::register::ids::PlaceKey;
use nameplated::store::{Error, Store};
use tokio::runtime::Runtime;

struct Db<'a>(&'a Runtime, Store);

impl Answers for Db<'_> {
    fn record(&mut self, fact: &str) -> Result<(), String> {
        let f = Fact::parse(fact).map_err(|r| r.code.to_owned())?;
        self.0.block_on(self.1.record(&[f])).map(drop).map_err(|(_, e)| match e {
            Error::Refused(r) => r.code.to_owned(),
            Error::Db(e) => panic!("database: {e}"),
        })
    }

    fn device(&mut self, id: &str, on: &str, known_at: Option<&str>) -> Option<DeviceAnswer> {
        let known_at = known_at.map(|k| k.parse::<Timestamp>().unwrap());
        let on: Date = on.parse().unwrap();
        let v = self.0.block_on(self.1.device(id.parse().unwrap(), known_at)).unwrap()?;
        let inst = v.device.installation_on(on);
        let e = v.frist.eichfrist.as_ref();
        // Now comes from the cache, which must agree with the facts; then from the facts.
        let (last_day, due, status, ended) = match &v.cached {
            Some(c) => {
                assert_eq!(c.digest, v.frist.digest, "the cache of {id} is stale");
                (c.last_day, c.due, c.status(on), c.ended_early_on)
            }
            None => (
                e.and_then(|e| e.last_day),
                v.frist.due(),
                v.frist.status(on),
                e.and_then(|e| e.ended_early_on),
            ),
        };
        Some(DeviceAnswer {
            lifecycle: v.device.lifecycle(on).map(|l| l.as_str().to_owned()),
            place: inst.map(|i| i.place.to_string()),
            role: inst.map(|i| i.role.as_str().to_owned()),
            last_day: last_day.map(|d| d.to_string()),
            due: due.map(|d| d.to_string()),
            status: Some(status.as_str().to_owned()),
            ended_early_on: ended.map(|d| d.to_string()),
            inferred_step: v.frist.derivation.as_ref().is_some_and(|d| d.steps.iter().any(|s| s.inference)),
        })
    }

    fn place(&mut self, key: &str, on: &str, known_at: Option<&str>) -> BTreeMap<String, String> {
        let key = PlaceKey::parse(key, "").unwrap();
        let known_at = known_at.map(|k| k.parse().unwrap());
        self.0
            .block_on(self.1.place(&key, on.parse().unwrap(), known_at))
            .unwrap()
            .into_iter()
            .map(|(r, d)| (r.as_str().to_owned(), d.to_string()))
            .collect()
    }

    fn find(&mut self, key: &str) -> Option<String> {
        self.0.block_on(self.1.find(key)).unwrap().map(|d| d.to_string())
    }
}

#[test]
fn every_golden_history_holds_in_the_store() {
    let rt = Runtime::new().unwrap();
    let mut failures = Vec::new();
    for path in files() {
        let Some(db) = rt.block_on(common::fresh()) else {
            eprintln!("skipped: NAMEPLATE_TEST_DATABASE_URL is not set");
            return;
        };
        for f in run(&path, &mut Db(&rt, db.store)) {
            failures.push(format!("{}: {f}", path.file_name().unwrap().to_string_lossy()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
