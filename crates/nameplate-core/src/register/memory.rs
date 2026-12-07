//! The whole register in memory: the oracle the store is tested against.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use jiff::civil::Date;
use uuid::Uuid;

use super::device::{Bauart, Device, check_correction, effective_facts, subject_of};
use super::frist::{FristState, frist_of};
use super::ids::{PlaceKey, Role};
use super::{Content, Fact, Subject};
use crate::Refusal;
use crate::derivation::de;
use crate::query::Entry;

/// Every fact recorded, in record order.
#[derive(Debug, Clone, Default)]
pub struct Register {
    facts: Vec<Fact>,
    index: HashMap<Uuid, usize>,
}

/// The register as known at a time.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The Bauarten.
    pub bauarten: BTreeMap<Uuid, Bauart>,
    /// The devices.
    pub devices: BTreeMap<Uuid, Device>,
    /// Each device's Eichfrist.
    pub fristen: BTreeMap<Uuid, FristState>,
    /// Each place's building: the latest recorded installation that states one.
    pub buildings: BTreeMap<PlaceKey, String>,
}

impl Register {
    /// Record a fact if the register stays consistent with it; otherwise nothing changes.
    ///
    /// A fact already recorded with the same content is accepted and changes nothing, so
    /// a caller can send a batch again after a lost answer; the same id with other
    /// content is refused (`fact-known`).
    pub fn record(&mut self, fact: Fact) -> Result<(), Refusal> {
        if let Some(&i) = self.index.get(&fact.id) {
            if self.facts.get(i) == Some(&fact) {
                return Ok(());
            }
            return Err(Refusal::new(
                "fact-known",
                "id",
                format!("Unter der Id {} ist schon ein anderer Fakt erfasst.", fact.id),
            ));
        }
        if let Some(last) = self.facts.last().filter(|l| fact.recorded_at < l.recorded_at) {
            return Err(Refusal::new(
                "recorded-backwards",
                "recorded_at",
                format!("Erfasst wird nur vorwärts: der letzte Fakt ist von {}.", last.recorded_at),
            ));
        }
        if let Content::Corrected { corrects, .. } = &fact.content {
            check_correction(self.fact(corrects), &fact)?;
        }
        self.facts.push(fact);
        if let Err(r) = self.view(None) {
            self.facts.pop();
            return Err(r);
        }
        if let Some(f) = self.facts.last() {
            self.index.insert(f.id, self.facts.len() - 1);
        }
        Ok(())
    }

    /// Every fact, in record order.
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// A fact by id.
    pub fn fact(&self, id: &Uuid) -> Option<&Fact> {
        self.index.get(id).and_then(|i| self.facts.get(*i))
    }

    /// The register as known at `known_at` (everything when `None`).
    pub fn view(&self, known_at: Option<Timestamp>) -> Result<View, Refusal> {
        let known: Vec<&Fact> =
            self.facts.iter().filter(|f| known_at.is_none_or(|k| f.recorded_at <= k)).collect();
        let subjects: HashMap<Uuid, Subject> = known.iter().map(|f| (f.id, f.content.subject())).collect();
        let mut by_device: BTreeMap<Uuid, Vec<Fact>> = BTreeMap::new();
        let mut view = View::default();
        let mut effective = effective_facts(known.iter().copied());
        effective.sort_by_key(|f| (f.recorded_at, f.id));
        for f in &effective {
            if let Content::Installed { place, building: Some(b), .. } = &f.content {
                view.buildings.insert(place.clone(), b.clone());
            }
        }
        for f in effective {
            match subject_of(&f, |id| subjects.get(&id).copied()) {
                Some(Subject::Bauart(_)) => view.add_bauart(&f.content)?,
                Some(Subject::Device(d)) => by_device.entry(d).or_default().push(f),
                _ => {}
            }
        }
        for (id, facts) in by_device {
            let device = Device::replay(id, &facts, |b| view.bauarten.get(&b))?;
            if let Some(b) = view.bauarten.get(&device.identity.bauart) {
                view.fristen.insert(id, frist_of(&device, b)?);
            }
            view.devices.insert(id, device);
        }
        view.check_identities()?;
        view.check_slots()?;
        Ok(view)
    }
}

impl View {
    fn add_bauart(&mut self, content: &Content) -> Result<(), Refusal> {
        let Some(b) = Bauart::from_content(content) else { return Ok(()) };
        let same = |o: &Bauart| {
            o.id == b.id || (o.flag, &o.designation, &o.approval) == (b.flag, &b.designation, &b.approval)
        };
        if self.bauarten.values().any(same) {
            return Err(Refusal::new(
                "bauart-known",
                "bauart",
                format!("Die Bauart {} {} ist schon erfasst.", b.flag, b.designation),
            ));
        }
        self.bauarten.insert(b.id, b);
        Ok(())
    }

    fn check_identities(&self) -> Result<(), Refusal> {
        let mut serials = HashMap::new();
        let mut numbers = HashMap::new();
        let mut dins = HashMap::new();
        let mut external = HashMap::new();
        for d in self.devices.values() {
            let id = &d.identity;
            if serials.insert((id.flag.as_str(), id.serial.as_str()), d.id).is_some() {
                return Err(Refusal::new(
                    "device-known",
                    "serial",
                    format!("Ein Gerät {} mit der Seriennummer {} ist schon erfasst.", id.flag, id.serial),
                ));
            }
            if d.disposed.is_none() && numbers.insert(id.number.as_str(), d.id).is_some() {
                return Err(Refusal::new(
                    "number-taken",
                    "number",
                    format!(
                        "Die Gerätenummer {} trägt schon ein anderes Gerät, das nicht entsorgt ist.",
                        id.number
                    ),
                ));
            }
            if let Some(din) = &id.din
                && dins.insert(din.as_str(), d.id).is_some()
            {
                return Err(Refusal::new(
                    "identification-taken",
                    "din",
                    format!("Die Identifikationsnummer {din} trägt schon ein anderes Gerät."),
                ));
            }
            for (i, e) in id.external_ids.iter().enumerate() {
                if external.insert(e, d.id).is_some_and(|o| o != d.id) {
                    return Err(Refusal::new(
                        "external-id-taken",
                        &format!("external_ids.{i}"),
                        format!("Die Id {}/{}/{} trägt schon ein anderes Gerät.", e.owner, e.kind, e.id),
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_slots(&self) -> Result<(), Refusal> {
        let mut slots: HashMap<(&PlaceKey, Role), Vec<&super::device::Installation>> = HashMap::new();
        for d in self.devices.values() {
            for i in &d.installations {
                let taken = slots.entry((&i.place, i.role)).or_default();
                if let Some(o) = taken.iter().find(|o| o.overlaps(i)) {
                    return Err(Refusal::new(
                        "slot-taken",
                        "place",
                        format!(
                            "Bei {} ist die Rolle „{}“ ab dem {} schon besetzt.",
                            i.place,
                            i.role.as_str(),
                            de(Some(o.from.max(i.from)))
                        ),
                    ));
                }
                taken.push(i);
            }
        }
        Ok(())
    }

    /// A device by id.
    pub fn device(&self, id: &Uuid) -> Option<&Device> {
        self.devices.get(id)
    }

    /// A device's Eichfrist.
    pub fn frist(&self, id: &Uuid) -> Option<&FristState> {
        self.fristen.get(id)
    }

    /// Find a device by any identity: its id, its device number (not disposed of),
    /// `FLAG:serial`, its DIN 43863-5 number, or an external id `owner/kind/id`.
    pub fn find(&self, key: &str) -> Option<Uuid> {
        let key = key.trim();
        if let Ok(id) = key.parse::<Uuid>() {
            return self.devices.contains_key(&id).then_some(id);
        }
        let din = super::ids::DinNumber::parse(key, "").ok().map(|d| d.to_string());
        let flag_serial = key.split_once(':').map(|(f, s)| (f.to_ascii_uppercase(), s));
        self.devices.values().find_map(|d| {
            let id = &d.identity;
            let hit = (d.disposed.is_none() && id.number == key)
                || flag_serial.as_ref().is_some_and(|(f, s)| *f == id.flag && *s == id.serial)
                || din.is_some() && id.din == din
                || id.external_ids.iter().any(|e| format!("{}/{}/{}", e.owner, e.kind, e.id) == key);
            hit.then_some(d.id)
        })
    }

    /// Every device as a query sees it on `on`, by id. The ERP's claim is not a fact, so a
    /// store adds it.
    pub fn entries(&self, on: Date) -> Vec<Entry> {
        self.devices
            .values()
            .filter_map(|d| {
                Some(Entry::of(d, self.bauarten.get(&d.identity.bauart)?, self.fristen.get(&d.id), on))
            })
            .collect()
    }

    /// What is installed at a place on `day`, by role.
    pub fn at_place(&self, place: &PlaceKey, day: Date) -> Vec<(Role, Uuid)> {
        let mut out: Vec<(Role, Uuid)> = self
            .devices
            .values()
            .filter_map(|d| d.installation_on(day).filter(|i| &i.place == place).map(|i| (i.role, d.id)))
            .collect();
        out.sort();
        out
    }
}
