//! Stadtwerke Musterstadt: a synthetic estate of 48,000 devices per scale step.
//!
//! Deterministic from a seed (SplitMix64): the same seed, scale and Stichtag give the
//! same facts, byte for byte. The mix mirrors a mid-sized German utility: electricity
//! (Ferraris, electronic meters with the 2017–2019 bulge, gateways; most meters past
//! their period on a lot extension),
//! gas, water at the six-year rhythm, heat — with exchanges, re-verifications, early
//! ends, stock and corrections. Manufacturer codes start with X and the MeLo-IDs with
//! the network operator 999990: both are synthetic and say so.
//!
//! [`load`] writes the facts and their projections by `COPY`, replaying every device
//! through the pure core on the way, so a generator mistake fails the load instead of
//! landing in the register. It emits no events: a seed is a starting state, not news,
//! and 48,000 `fact.recorded` per scale step would bury a receiver.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan as _};
use nameplate_core::register::device::Bauart;
use nameplate_core::register::ids::{ExternalId, PlaceKey, Role};
use nameplate_core::register::{Content, Fact};
use uuid::Uuid;

use crate::bulk::{copy, push_fact, refused, row, write_devices};
use crate::store::{Result, Store};

/// Devices per scale step.
pub const DEVICES: u32 = 48_000;

/// The source every generated fact carries.
pub const SOURCE: &str = "musterstadt";

/// What to generate.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// Scale: ×1 is 48,000 devices.
    pub scale: u32,
    /// The seed.
    pub seed: u64,
    /// The Stichtag the estate is generated up to; nothing happens after it.
    pub on: Date,
}

/// SplitMix64: small, fast, and the same everywhere.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    /// True with `per_mille`/1000.
    fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }

    fn range(&mut self, lo: i16, hi: i16) -> i16 {
        lo + i16::try_from(self.below(u64::from(hi.abs_diff(lo)) + 1)).unwrap_or(0)
    }
}

/// The kinds of device in the estate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ferraris,
    Electronic,
    Gateway,
    GasDiaphragm,
    GasElectronic,
    Water,
    Heat,
}

/// The Bauarten: synthetic manufacturers (X…), real Anlage 7 rows.
const BAUARTEN: [(Kind, &str, &str, &str); 7] = [
    (Kind::Ferraris, "XMA", "Musterzähler F16", "6.1"),
    (Kind::Electronic, "XMB", "Beispielzähler eHZ-B", "6.3"),
    (Kind::Gateway, "XMB", "Beispiel-Gateway G1", "6.8"),
    (Kind::GasDiaphragm, "XMC", "Mustergas BK-G4", "5.6.2"),
    (Kind::GasElectronic, "XMC", "Mustergas eG4", "5.6.1"),
    (Kind::Water, "XMD", "Musterwasser Q3 2,5", "5.5.1"),
    (Kind::Heat, "XME", "Musterwärme WMZ 1", "7.1"),
];

/// A second electronic Bauart, so the bulge is not one type.
const ELECTRONIC_B: (&str, &str, &str) = ("XMA", "Musterzähler E3", "6.3");

/// A Bauart's invented approval in the form of an EU type-examination certificate
/// (`DE-<year>-<MID annex>-<body><number>`), the body `MST` for Musterstadt; a gateway has
/// none, it is certified by the BSI. The field types it from the plate: it finds the Bauart.
fn approval(row: &str, designation: &str) -> Option<String> {
    let annex = match row {
        "6.8" => return None,
        r if r.starts_with('6') => "MI003",
        r if r.starts_with("5.6") => "MI002",
        r if r.starts_with("5.5") => "MI001",
        _ => "MI004",
    };
    let n = BAUARTEN.iter().position(|b| b.2 == designation).map_or(BAUARTEN.len() + 1, |i| i + 1);
    Some(format!("DE-10-{annex}-MST{n:03}"))
}

/// The generated estate: Bauart facts, then each device's facts.
#[derive(Debug, Clone, Default)]
pub struct Estate {
    /// The Bauart facts.
    pub bauarten: Vec<Fact>,
    /// Each device's facts, in record order.
    pub devices: Vec<Vec<Fact>>,
}

impl Estate {
    /// Every fact.
    pub fn facts(&self) -> impl Iterator<Item = &Fact> {
        self.bauarten.iter().chain(self.devices.iter().flatten())
    }

    /// The estate as an ERP would export it on `on`, in the published column list (profile
    /// `standard`): one row per device on the books, its current place, and in `eichfrist`
    /// the due day the full history gives. The export carries no re-verification, lot
    /// extension or early end, so importing it shows those devices' Fristen as differing:
    /// shadow mode, with a known cause.
    pub fn export(&self, on: Date) -> Vec<u8> {
        let bauarten: HashMap<Uuid, Bauart> = self
            .bauarten
            .iter()
            .filter_map(|f| Bauart::from_content(&f.content))
            .map(|b| (b.id, b))
            .collect();
        let rows: HashMap<Uuid, &str> = self
            .bauarten
            .iter()
            .filter_map(|f| match &f.content {
                Content::BauartRecorded { bauart, row: Some(r), .. } => Some((*bauart, r.as_str())),
                _ => None,
            })
            .collect();
        let mut w = csv::WriterBuilder::new().delimiter(b';').from_writer(Vec::new());
        let _ = w.write_record([
            "flag",
            "designation",
            "row",
            "serial",
            "number",
            "din",
            "marking",
            "verified",
            "received",
            "place",
            "building",
            "role",
            "installed",
            "eichfrist",
        ]);
        for unit in &self.devices {
            let Some(id) = unit.iter().find_map(|f| match &f.content {
                Content::DeviceReceived { device, .. } => Some(*device),
                _ => None,
            }) else {
                continue;
            };
            let effective = nameplate_core::register::device::effective_facts(unit);
            let Ok(d) =
                nameplate_core::register::device::Device::replay(id, &effective, |b| bauarten.get(&b))
            else {
                continue;
            };
            if d.retired.is_some_and(|r| r <= on) || d.disposed.is_some() {
                continue;
            }
            let Some(b) = bauarten.get(&d.identity.bauart) else { continue };
            let due = nameplate_core::register::frist::frist_of(&d, b).ok().and_then(|f| f.due());
            let i = &d.identity;
            let here = d.installation_on(on);
            let building = here.and_then(|h| {
                unit.iter().rev().find_map(|f| match &f.content {
                    Content::Installed { place, building, .. } if *place == h.place => building.as_deref(),
                    _ => None,
                })
            });
            let s = |x: Option<Date>| x.map(|d| d.to_string()).unwrap_or_default();
            let _ = w.write_record([
                b.flag.as_str(),
                &b.designation,
                rows.get(&b.id).copied().unwrap_or_default(),
                &i.serial,
                &i.number,
                i.din.as_deref().unwrap_or_default(),
                i.marking.as_deref().unwrap_or_default(),
                &s(i.verified),
                &i.received.to_string(),
                &here.map(|h| h.place.to_string()).unwrap_or_default(),
                building.unwrap_or_default(),
                here.map(|h| h.role.as_str()).unwrap_or_default(),
                &s(here.map(|h| h.from)),
                &s(due),
            ]);
        }
        w.into_inner().unwrap_or_default()
    }
}

/// Streets of Musterstadt: invented, as every address of the estate.
const STREETS: [&str; 24] = [
    "Lindenstraße",
    "Am Wasserturm",
    "Zählerweg",
    "Eichgasse",
    "Bahnhofstraße",
    "Kastanienallee",
    "Am Umspannwerk",
    "Mühlenweg",
    "Schulstraße",
    "Gartenstraße",
    "Ringstraße",
    "Am Markt",
    "Birkenweg",
    "Hafenstraße",
    "Kirchplatz",
    "Feldstraße",
    "Brunnenweg",
    "Am Stadtwerk",
    "Ahornweg",
    "Talstraße",
    "Sonnenhang",
    "Werkstraße",
    "Uferweg",
    "Rosenstraße",
];

/// The postcodes fieldlink's sample framework covers, so every site can be assigned.
const POSTCODES: [&str; 8] = ["48143", "48144", "48145", "48146", "48147", "48148", "48149", "48151"];

impl Estate {
    /// fieldlink's `sites.csv`: one synthetic address per site a work request can name: every
    /// building key, and every place without one. nameplate keeps no address (spec 009, FR-005);
    /// these are invented from the key, so the same estate gives the same addresses.
    pub fn sites(&self) -> Vec<u8> {
        let mut keys = std::collections::BTreeSet::new();
        for f in self.devices.iter().flatten() {
            if let Content::Installed { place, building, .. } = &f.content {
                keys.insert(building.clone().unwrap_or_else(|| place.to_string()));
            }
        }
        let mut w = csv::WriterBuilder::new().delimiter(b';').from_writer(Vec::new());
        let _ = w.write_record(["site", "street", "house_number", "addition", "postcode", "town"]);
        for k in &keys {
            // FNV-1a: stable across runs and platforms, unlike the std hasher.
            let h = k
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
            let pick = |n: u64, len: usize| usize::try_from(n % len as u64).unwrap_or(0);
            let number = (h >> 8) % 120 + 1;
            let addition = if (h >> 20) % 10 == 0 { "a" } else { "" };
            let _ = w.write_record([
                k.as_str(),
                STREETS[pick(h, STREETS.len())],
                &number.to_string(),
                addition,
                POSTCODES[pick(h >> 32, POSTCODES.len())],
                "Musterstadt",
            ]);
        }
        w.into_inner().unwrap_or_default()
    }
}

struct Gen {
    rng: Rng,
    on: Date,
    seq: u64,
    serial: u64,
    bauart: HashMap<&'static str, Uuid>,
    out: Estate,
    /// The house of the place being generated (its Anschlussobjekt), if the ERP names one.
    building: Option<String>,
}

fn day_in(rng: &mut Rng, year: i16) -> Date {
    jiff::civil::date(year, 1, 1).saturating_add(days(rng.below(365)))
}

fn days(n: u64) -> jiff::Span {
    i64::try_from(n).unwrap_or(0).days()
}

fn midnight(d: Date) -> Timestamp {
    jiff::tz::TimeZone::UTC.to_timestamp(d.at(0, 0, 0, 0)).unwrap_or(Timestamp::UNIX_EPOCH)
}

impl Gen {
    fn id(&mut self, at: Timestamp) -> Uuid {
        let mut bytes = [0u8; 10];
        bytes[..8].copy_from_slice(&self.rng.next().to_be_bytes());
        bytes[8..].copy_from_slice(&self.rng.next().to_be_bytes()[..2]);
        let ms = u64::try_from(at.as_millisecond()).unwrap_or(0);
        uuid::Builder::from_unix_timestamp_millis(ms, &bytes).into_uuid()
    }

    /// A record time on the day after `effective`: offices record the next morning, from
    /// six, a millisecond per fact. Strictly increasing within a day at any scale, so a
    /// device's receipt is always recorded before what follows it on the same day.
    fn at(&mut self, effective: Date) -> Timestamp {
        self.seq += 1;
        let day = effective.saturating_add(1.day()).min(self.on);
        let ms = 6 * 3_600_000 + i64::try_from(self.seq).unwrap_or(i64::MAX / 2);
        midnight(day).saturating_add(ms.milliseconds()).unwrap_or(Timestamp::UNIX_EPOCH)
    }

    fn fact(&mut self, effective: Date, content: Content) -> Fact {
        self.fact_on(effective, effective, content)
    }

    /// A fact about `effective`, learnt on `learnt`.
    fn fact_on(&mut self, effective: Date, learnt: Date, content: Content) -> Fact {
        let recorded_at = self.at(learnt);
        let id = self.id(recorded_at);
        Fact { id, recorded_at, effective, source: SOURCE.into(), content }
    }

    fn clamp(&self, d: Date) -> Date {
        d.min(self.on)
    }

    fn bauarten(&mut self) {
        let start = jiff::civil::date(2010, 1, 4);
        let rows = BAUARTEN.iter().map(|(_, f, d, r)| (*f, *d, *r)).chain([ELECTRONIC_B]);
        for (flag, designation, row) in rows {
            let id = self.id(midnight(start));
            let content = Content::BauartRecorded {
                bauart: id,
                flag: flag.into(),
                designation: designation.into(),
                approval: approval(row, designation),
                row: Some(row.into()),
                period: None,
                exempt: None,
            };
            let f = self.fact(start, content);
            self.bauart.insert(designation, id);
            self.out.bauarten.push(f);
        }
    }

    /// A device's receipt: what it is, and where its Eichfrist starts.
    fn receive(&mut self, kind: Kind, received: Date, start: Start) -> (Uuid, Fact) {
        let designation = match kind {
            Kind::Electronic if self.rng.chance(400) => ELECTRONIC_B.1,
            _ => BAUARTEN.iter().find(|b| b.0 == kind).map_or("", |b| b.2),
        };
        let flag = BAUARTEN
            .iter()
            .map(|b| (b.1, b.2))
            .chain([(ELECTRONIC_B.0, ELECTRONIC_B.1)])
            .find(|b| b.1 == designation);
        let flag = flag.map_or("XMA", |f| f.0);
        self.serial += 1;
        let serial = format!("{:08}", 10_000_000 + self.serial);
        let medium = match kind {
            Kind::Ferraris | Kind::Electronic | Kind::Gateway => 'E',
            Kind::GasDiaphragm | Kind::GasElectronic => 'G',
            Kind::Water => 'W',
            Kind::Heat => 'H',
        };
        // A gateway's fabrication block is hex (DIN 43863-5 § 2.3): imsys names it so.
        let din = match kind {
            Kind::Electronic | Kind::Ferraris => Some(format!("1{flag}00{serial}")),
            Kind::Gateway => Some(format!("E{flag}0A{serial}")),
            _ => None,
        };
        let at = self.at(received);
        let device = self.id(at);
        // One in a thousand came without a known start: neither marking nor Eichung on
        // record, as old stock often does (the Befund `no-start`).
        let (marking, verified) = match start {
            _ if kind != Kind::Gateway && self.rng.chance(1) => (None, None),
            Start::Marking(y) => (Some(format!("M{:02}", y % 100)), None),
            Start::Verified(d) => (None, Some(d)),
        };
        let content = Content::DeviceReceived {
            device,
            bauart: self.bauart[designation],
            serial,
            number: format!("{medium}-{:07}", self.serial),
            din,
            marking,
            verified,
            placed_on_market: None,
            external_ids: vec![ExternalId {
                owner: "sap".into(),
                kind: "equipment".into(),
                id: format!("{:010}", 4_000_000_000 + self.serial),
            }],
        };
        (device, self.fact(received, content))
    }
}

#[derive(Debug, Clone, Copy)]
enum Start {
    Marking(i16),
    Verified(Date),
}

fn place(kind: Kind, n: u64) -> PlaceKey {
    let key = match kind {
        Kind::Water => format!("WS-{n:07}"),
        Kind::Heat => format!("WM-{n:07}"),
        // A synthetic network operator (999990) and Musterstadt's postcode.
        _ => format!("DE999990{}{:020}", "12345", n),
    };
    PlaceKey::parse(&key, "place").unwrap_or(PlaceKey::Site(key))
}

/// Generate the estate.
pub fn generate(plan: Plan) -> Estate {
    let mut g = Gen {
        rng: Rng(plan.seed),
        on: plan.on,
        seq: 0,
        serial: 0,
        bauart: HashMap::new(),
        out: Estate::default(),
        building: None,
    };
    // Houses draw from their own stream, so the devices are the same with or without them.
    let mut houses = Rng(plan.seed ^ 0x4155_5345);
    let (mut left, mut house) = (0u64, 0u64);
    g.bauarten();
    let year = plan.on.year();
    let places = u64::from(DEVICES) * u64::from(plan.scale.max(1));
    for n in 0..places {
        let kind = match g.rng.below(1000) {
            0..75 => Kind::Ferraris,
            75..625 => Kind::Electronic,
            625..783 => Kind::GasDiaphragm,
            783..800 => Kind::GasElectronic,
            800..950 => Kind::Water,
            _ => Kind::Heat,
        };
        let at = place(kind, n);
        if left == 0 {
            // Four in ten are a family house with one or two places; the rest are blocks
            // of three to thirty. One house in twenty has no Anschlussobjekt in the ERP.
            left = if houses.chance(400) { 1 + houses.below(2) } else { 3 + houses.below(28) };
            house += 1;
            g.building = (!houses.chance(50)).then(|| format!("MS-{house:06}"));
        }
        left -= 1;
        // About one place in ten had a device before this one.
        let exchanged = g.rng.chance(100);
        let current_start = start_for(&mut g.rng, kind, year);
        let installed_from = if exchanged {
            let old_start = start_for(&mut g.rng, kind, year - 6);
            let (a, b) = (g.rng.below(200), 400 + g.rng.below(1500));
            let old_in = g.clamp(first_day(old_start).saturating_add(days(a)));
            let removed = g.clamp(old_in.saturating_add(days(b))).max(first_day(current_start));
            let removed = g.clamp(removed);
            old_device(&mut g, kind, old_start, old_in, removed, &at);
            removed
        } else {
            let a = 10 + g.rng.below(200);
            g.clamp(first_day(current_start).saturating_add(days(a)))
        };
        current_device(&mut g, kind, current_start, installed_from, &at);
        if kind == Kind::Electronic && g.rng.chance(80) {
            let s = Start::Marking(g.rng.range(2021, year.min(2025)));
            current_device(&mut g, Kind::Gateway, s, installed_from, &at);
        }
        // Two in a hundred: a spare in stock.
        if g.rng.chance(20) {
            // Spares are new: nobody stocks Ferraris meters any more.
            let kind = if kind == Kind::Ferraris { Kind::Electronic } else { kind };
            let s = Start::Marking(g.rng.range((year - 2).min(2024), (year - 1).min(2025)));
            let received = g.clamp(first_day(s).saturating_add(30.days()));
            let (_, f) = g.receive(kind, received, s);
            g.out.devices.push(vec![f]);
        }
    }
    g.out
}

fn start_for(rng: &mut Rng, kind: Kind, year: i16) -> Start {
    match kind {
        Kind::Ferraris => {
            let y = rng.range(2007, 2011);
            Start::Verified(day_in(rng, y))
        }
        Kind::Electronic => {
            // The rollout bulge: four in ten carry 2017–2019.
            let y =
                if rng.chance(400) { rng.range(2017, 2019) } else { rng.range(2016, (year - 1).min(2025)) };
            Start::Marking(y)
        }
        Kind::Gateway => Start::Marking(rng.range(2021, (year - 1).min(2025))),
        Kind::GasDiaphragm => Start::Marking(rng.range(2016, (year - 1).min(2025))),
        Kind::GasElectronic => Start::Marking(rng.range(2019, (year - 1).min(2025))),
        Kind::Water | Kind::Heat => Start::Marking(rng.range(2020, (year - 1).min(2025))),
    }
}

fn first_day(s: Start) -> Date {
    match s {
        Start::Marking(y) => jiff::civil::date(y, 3, 1),
        Start::Verified(d) => d,
    }
}

fn role(kind: Kind) -> Role {
    if kind == Kind::Gateway { Role::Gateway } else { Role::Meter }
}

/// The device a place had before: removed, then re-verified into stock or retired.
fn old_device(g: &mut Gen, kind: Kind, start: Start, installed: Date, removed: Date, at: &PlaceKey) {
    let received = installed.saturating_sub(7.days()).max(first_day(start));
    let (device, receipt) = g.receive(kind, received, start);
    let mut facts = vec![receipt];
    facts.push(g.fact(
        installed,
        Content::Installed { device, place: at.clone(), role: role(kind), building: g.building.clone() },
    ));
    facts.push(g.fact(removed, Content::Removed { device }));
    if g.rng.chance(500) {
        let on = g.clamp(removed.saturating_add(60.days()));
        facts.push(g.fact(on, Content::Eichung { device, unused_over_a_year: false }));
    } else {
        let retired = g.clamp(removed.saturating_add(14.days()));
        facts.push(g.fact(retired, Content::Retired { device }));
        if g.rng.chance(700) {
            let disposed = g.clamp(retired.saturating_add(90.days()));
            facts.push(g.fact(disposed, Content::Disposed { device }));
        }
    }
    g.out.devices.push(facts);
}

/// The device at a place now, with what happened to it since.
fn current_device(g: &mut Gen, kind: Kind, start: Start, from: Date, at: &PlaceKey) {
    let received = from.saturating_sub(7.days()).max(first_day(start)).min(from);
    // Three in a thousand had a mistyped marking, corrected later.
    let typo = matches!(start, Start::Marking(_)) && g.rng.chance(3);
    let recorded = if typo {
        let Start::Marking(y) = start else { unreachable!() };
        Start::Marking(y - 1)
    } else {
        start
    };
    let (device, receipt) = g.receive(kind, received, recorded);
    let mut facts = vec![receipt.clone()];
    facts.push(g.fact(
        from,
        Content::Installed { device, place: at.clone(), role: role(kind), building: g.building.clone() },
    ));
    let year = g.on.year();
    // Meters past their period stay on through a lot extension (Stichprobe), mostly;
    // water and heat meters are exchanged instead, which is the horizon's wave.
    let end_year = match (kind, start) {
        (Kind::Ferraris, Start::Verified(d)) => Some(d.year() + 16),
        (Kind::Electronic | Kind::GasDiaphragm, Start::Marking(y)) => Some(y + 8),
        (Kind::GasElectronic, Start::Marking(y)) => Some(y + 5),
        _ => None,
    };
    // A lot extension counts from the end of the year its tests began (GM-VA SPV) and
    // must begin before the period ends; one extension carries a meter past today. Only
    // what ended lately was missed: that is where a planner finds the stragglers.
    if let Some(end) = end_year
        && end <= year
        && !(end >= year - 1 && g.rng.chance(300))
    {
        let began = end - 1;
        let needed = u8::try_from(year - began + 1).unwrap_or(5);
        let years = u8::try_from(g.rng.range(3, 5)).unwrap_or(4).max(needed);
        let effective = g.clamp(jiff::civil::date(began, 10, 1).max(from));
        let lot = format!("MS-{began}-{:03}", g.rng.below(40) + 1);
        facts.push(g.fact(
            effective,
            Content::LotExtended {
                device,
                tests_began: began,
                years,
                decided: Some(effective),
                lot: Some(lot),
            },
        ));
    }
    if g.rng.chance(2) {
        let a = g.rng.below(500);
        let on = g.clamp(jiff::civil::date(year - 1, 1, 1).saturating_add(days(a)).max(from));
        let ground = u8::try_from(g.rng.below(5) + 1).unwrap_or(1);
        facts.push(g.fact(on, Content::EarlyEnd { device, ground }));
    }
    if typo {
        let mut content = receipt.content.clone();
        if let Content::DeviceReceived { marking, .. } = &mut content {
            let Start::Marking(y) = start else { unreachable!() };
            *marking = Some(format!("M{:02}", y % 100));
        }
        let a = 30 + g.rng.below(300);
        let later = g.clamp(from.saturating_add(days(a)));
        // A correction is about the day of the fact it corrects; only its record time is later.
        let correction = Content::Corrected { corrects: receipt.id, replacement: Some(Box::new(content)) };
        facts.push(g.fact_on(receipt.effective, later, correction));
    }
    facts.sort_by_key(|f| (f.recorded_at, f.id));
    g.out.devices.push(facts);
}

/// How many devices and facts a load wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Devices.
    pub devices: u64,
    /// Facts.
    pub facts: u64,
}

/// Devices per COPY batch.
const CHUNK: usize = 20_000;

/// Load a generated estate into an empty register, in one transaction.
pub async fn load(store: &Store, estate: &Estate) -> Result<Loaded> {
    let mut tx = store.pool().begin().await?;
    sqlx::query("SELECT 1 FROM clock FOR UPDATE").execute(&mut *tx).await?;
    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM fact").fetch_one(&mut *tx).await?;
    if known > 0 {
        return Err(refused(
            "register-not-empty",
            "Musterstadt wird nur in ein leeres Register geladen.".into(),
        ));
    }
    let mut bauarten: HashMap<Uuid, Bauart> = HashMap::new();
    let (mut facts, mut rows) = (String::new(), String::new());
    for f in &estate.bauarten {
        let b =
            Bauart::from_content(&f.content).ok_or_else(|| refused("fact-malformed", f.id.to_string()))?;
        push_fact(&mut facts, f, None, Some(b.id), None);
        let content = serde_json::to_string(&f.content).unwrap_or_default();
        row(
            &mut rows,
            &[
                Some(&b.id.to_string()),
                Some(b.flag.as_str()),
                Some(&b.designation),
                b.approval.as_deref(),
                Some(&content),
            ],
        );
        bauarten.insert(b.id, b);
    }
    copy(&mut tx, "COPY fact (id, recorded_at, effective, source, kind, device_id, bauart_id, corrects, body) FROM STDIN", facts).await?;
    copy(&mut tx, "COPY bauart (id, flag, designation, approval, content) FROM STDIN", rows).await?;

    let mut places: HashMap<PlaceKey, i64> = HashMap::new();
    let mut loaded = Loaded { devices: 0, facts: estate.bauarten.len() as u64 };
    for chunk in estate.devices.chunks(CHUNK) {
        let w = write_devices(&mut tx, chunk, &bauarten, &mut places, "musterstadt-invalid", None).await?;
        loaded.devices += w.devices;
        loaded.facts += w.facts;
    }
    let last = estate.facts().map(|f| f.recorded_at).max().unwrap_or(Timestamp::UNIX_EPOCH);
    sqlx::query("UPDATE clock SET last_recorded = $1::timestamptz")
        .bind(last.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // The planner needs statistics, and the horizon's index-only scan a visibility map, before
    // the first question, not when autovacuum gets to it.
    sqlx::query("VACUUM (ANALYZE) bauart, device, external_id, place, fact, installation, frist")
        .execute(store.pool())
        .await?;
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_site_has_an_address_fieldlink_can_place() {
        let e = super::generate(super::Plan { scale: 1, seed: 1, on: "2026-11-02".parse().unwrap() });
        let text = String::from_utf8(e.sites()).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("site;street;house_number;addition;postcode;town"));
        let rows: Vec<&str> = lines.collect();
        assert!(rows.len() > 1_000, "{}", rows.len());
        assert!(rows.iter().any(|r| r.starts_with("MS-")), "building keys");
        assert!(rows.iter().any(|r| r.starts_with("DE")), "places without a building");
        for r in &rows {
            let f: Vec<&str> = r.split(';').collect();
            assert_eq!(f.len(), 6, "{r}");
            assert!(super::POSTCODES.contains(&f[4]), "{r}");
        }
        assert_eq!(e.sites(), e.sites(), "the same estate, the same addresses");
    }

    use super::*;

    #[test]
    fn record_times_never_run_backwards_within_a_day() {
        // Musterstadt ×20 records millions of facts; a counter that wraps would record an
        // installation before the receipt it follows.
        let on: Date = "2026-11-02".parse().unwrap();
        let d: Date = "2024-03-01".parse().unwrap();
        for start in [0, 35_998, 1_000_000, 5_000_000] {
            let mut g = Gen {
                rng: Rng(1),
                on,
                seq: start,
                serial: 0,
                bauart: HashMap::new(),
                out: Estate::default(),
                building: None,
            };
            let (a, b, c) = (g.at(d), g.at(d), g.at(d));
            assert!(a < b && b < c, "{start}: {a} {b} {c}");
            assert!(
                midnight(d.tomorrow().unwrap()) < a
                    && c < midnight(d.tomorrow().unwrap().tomorrow().unwrap()),
                "{start}"
            );
        }
    }
}
