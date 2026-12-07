//! The eval sets: load them, score a model on them with the judges the API
//! uses, and stand in for a model with their reference answers.
//!
//! A set is `evals/<set>/cases.jsonl`, one case per line, `{id, needle, input, reference}`,
//! written by `evals/make.mjs`. The reference is the answer in the shape the model gives it;
//! the needle is what the reference stand-in finds the case by in the prompt (a photo's is
//! its digest, taken from the file). The stand-in serves the evals, the e2e tests and the
//! screenshots (`NAMEPLATE_MODEL=reference:evals`): one source of truth for all three.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::civil::Date;
use nameplate_core::import::Profile;
use nameplate_core::proposal::{self, Check, Plate, ProfileVerdict, RowVerdict};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::model::{Image, Model, Scripted, hex};
use crate::proposals::{self as ask, BauartAnswer, BauartInput};

/// The reference stand-in.
pub type Reference = Scripted;

/// An eval set: one per proposal kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    /// Questions → queries.
    Fragen,
    /// Type designations → Anlage 7 rows.
    Bauarten,
    /// ERP export dialects → profiles.
    Dialekte,
    /// Plate photos → fields.
    Typenschilder,
}

impl Set {
    /// Every set.
    pub const ALL: [Self; 4] = [Self::Fragen, Self::Bauarten, Self::Dialekte, Self::Typenschilder];

    /// Its folder under `evals/`, and its name on the command line.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fragen => "fragen",
            Self::Bauarten => "bauarten",
            Self::Dialekte => "dialekte",
            Self::Typenschilder => "typenschilder",
        }
    }

    /// A set by name.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.name() == s)
    }

    /// The gate in per cent, per set.
    pub const fn gate(self) -> f64 {
        match self {
            Self::Fragen => 90.0,
            Self::Bauarten | Self::Typenschilder => 95.0,
            Self::Dialekte => 99.0,
        }
    }

    /// What is counted.
    const fn unit(self) -> &'static str {
        match self {
            Self::Fragen => "Fragen als dieselbe Abfrage",
            Self::Bauarten => "Bauarten mit derselben Zeile, Ausnahme oder Rückfrage",
            Self::Dialekte => "Zeilen gleich gelesen",
            Self::Typenschilder => "im schwächsten Feld richtig gelesen",
        }
    }
}

/// One case.
#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    /// Its id.
    pub id: String,
    /// What the reference stand-in finds it by; none for a photo.
    #[serde(default)]
    pub needle: Option<String>,
    /// What the model is given.
    pub input: Value,
    /// The answer it should give.
    pub reference: Value,
}

/// The cases of `set` under `dir`.
///
/// # Errors
///
/// An unreadable file or line, in German.
pub fn cases(dir: &Path, set: Set) -> Result<Vec<Case>, String> {
    let path = dir.join(set.name()).join("cases.jsonl");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            serde_json::from_str(l).map_err(|e| format!("{}, Zeile {}: {e}", path.display(), i + 1))
        })
        .collect()
}

fn photo(dir: &Path, c: &Case) -> PathBuf {
    dir.join(Set::Typenschilder.name()).join(c.input["image"].as_str().unwrap_or_default())
}

fn photo_missing(dir: &Path) -> String {
    format!(
        "Die Fotos der Typenschilder fehlen unter {}: node evals/make.mjs --plates rendert sie.",
        dir.join(Set::Typenschilder.name()).join("img").display()
    )
}

/// The needle of each case: its own, or its photo's digest.
fn needles(dir: &Path, set: Set, cases: &[Case]) -> Result<Vec<String>, String> {
    cases
        .iter()
        .map(|c| match (&c.needle, set) {
            (Some(n), _) => Ok(n.clone()),
            (None, Set::Typenschilder) => {
                std::fs::read(photo(dir, c)).map(|b| hex(&Sha256::digest(b))).map_err(|_| photo_missing(dir))
            }
            (None, _) => Err(format!("{}: ohne needle", c.id)),
        })
        .collect()
}

/// A stand-in that answers the cases of `sets` with their references, or with the next
/// case's reference when `perturbed`, so a wrong model can be scored without a network.
///
/// # Errors
///
/// An unreadable set, or missing photos.
pub fn stand_in(dir: &Path, sets: &[Set], perturbed: bool) -> Result<Scripted, String> {
    let mut answers = Vec::new();
    for &set in sets {
        let cases = cases(dir, set)?;
        let needles = needles(dir, set, &cases)?;
        let n = cases.len();
        for (i, needle) in needles.into_iter().enumerate() {
            let from = if perturbed { (i + 1) % n } else { i };
            answers.push((needle, cases[from].reference.clone()));
        }
    }
    // The longest needle first: a question that contains a shorter one finds its own.
    answers.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    Ok(Scripted::new(answers))
}

impl Scripted {
    /// The reference stand-in over every set under `dir`; a set whose photos are not
    /// rendered is left out.
    ///
    /// # Errors
    ///
    /// When `dir` holds no readable set.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let sets: Vec<Set> = Set::ALL
            .into_iter()
            .filter(|&s| {
                s != Set::Typenschilder || needles(dir, s, &cases(dir, s).unwrap_or_default()).is_ok()
            })
            .collect();
        stand_in(dir, &sets, false)
    }
}

/// The model the reference stand-in plays: a processor, so it reads photos too.
pub fn reference(dir: &Path, sets: &[Set], perturbed: bool) -> Result<Model, String> {
    let s = stand_in(dir, sets, perturbed)?;
    let name = if perturbed { "verfälscht" } else { "evals" };
    Ok(Model::stand_in("reference", name, Arc::new(s), true))
}

/// A set's score.
#[derive(Debug, Clone)]
pub struct Score {
    /// The set.
    pub set: Set,
    /// Units counted.
    pub total: usize,
    /// Units right.
    pub right: usize,
    /// Per field, for plates: (field, right, total).
    pub fields: Vec<(&'static str, usize, usize)>,
    /// The first misses, by case id.
    pub misses: Vec<String>,
}

impl Score {
    fn new(set: Set) -> Self {
        Self { set, total: 0, right: 0, fields: Vec::new(), misses: Vec::new() }
    }

    /// In per cent; for plates the weakest field.
    pub fn percent(&self) -> f64 {
        let f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
        let pct = |r: usize, t: usize| if t == 0 { 0.0 } else { 100.0 * f(r) / f(t) };
        if self.fields.is_empty() {
            pct(self.right, self.total)
        } else {
            self.fields.iter().map(|&(_, r, t)| pct(r, t)).fold(100.0, f64::min)
        }
    }

    /// At or above the gate.
    pub fn passed(&self) -> bool {
        self.total > 0 && self.percent() >= self.set.gate()
    }

    fn miss(&mut self, id: &str, why: impl std::fmt::Display) {
        if self.misses.len() < 10 {
            self.misses.push(format!("{id}: {why}"));
        }
    }

    /// The report, in German.
    pub fn report(&self) -> String {
        let mut s = format!(
            "{}: {:.1} % ({} von {} {}); Schwelle {} % – {}",
            self.set.name(),
            self.percent(),
            self.right,
            self.total,
            self.set.unit(),
            self.set.gate(),
            if self.passed() { "bestanden" } else { "NICHT bestanden" }
        );
        for (f, r, t) in &self.fields {
            let _ = write!(s, "\n  {f}: {r}/{t}");
        }
        for m in &self.misses {
            let _ = write!(s, "\n  daneben: {m}");
        }
        s
    }
}

/// Score `model` on `set`, with the judges the API uses.
///
/// # Errors
///
/// An unreadable set or file: not a miss, the run cannot be scored.
pub async fn run(model: &Model, dir: &Path, set: Set, today: Date) -> Result<Score, String> {
    let cases = cases(dir, set)?;
    let mut score = Score::new(set);
    match set {
        Set::Fragen => fragen(model, &cases, today, &mut score).await?,
        Set::Bauarten => bauarten(model, &cases, &mut score).await?,
        Set::Dialekte => dialekte(model, dir, &cases, &mut score).await?,
        Set::Typenschilder => typenschilder(model, dir, &cases, &mut score).await?,
    }
    Ok(score)
}

async fn fragen(model: &Model, cases: &[Case], today: Date, score: &mut Score) -> Result<(), String> {
    for c in cases {
        score.total += 1;
        let reference = c.reference["query"].as_str().unwrap_or_default();
        let want = terms(reference)
            .ok_or_else(|| format!("{}: die Referenz „{reference}“ ist keine Abfrage", c.id))?;
        match ask::query(model, c.input["question"].as_str().unwrap_or_default(), today).await {
            Ok((text, _)) if terms(&text).as_ref() == Some(&want) => score.right += 1,
            Ok((text, _)) => score.miss(&c.id, format_args!("„{text}“ statt „{reference}“")),
            Err(e) => score.miss(&c.id, format_args!("{e:?}")),
        }
    }
    Ok(())
}

async fn bauarten(model: &Model, cases: &[Case], score: &mut Score) -> Result<(), String> {
    for c in cases {
        score.total += 1;
        let i = &c.input;
        let input = BauartInput {
            flag: i["flag"].as_str().unwrap_or_default().to_owned(),
            designation: i["designation"].as_str().unwrap_or_default().to_owned(),
            approval: i["approval"].as_str().map(str::to_owned),
            dins: i["dins"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| d.as_str().map(str::to_owned))
                .collect(),
            devices: i["devices"].as_u64().unwrap_or(0),
        };
        let want = answer_of(&c.reference).ok_or_else(|| format!("{}: Referenz ohne Antwort", c.id))?;
        match ask::bauart(model, &input).await {
            Ok(p) => {
                let judged = p
                    .judgement
                    .as_ref()
                    .is_none_or(|j| !matches!(j.verdict, RowVerdict::Contradicts | RowVerdict::NotARow));
                if same(&p.answer, &want) && judged {
                    score.right += 1;
                } else {
                    score.miss(&c.id, format_args!("{:?} statt {want:?}", p.answer));
                }
            }
            Err(e) => score.miss(&c.id, format_args!("{e:?}")),
        }
    }
    Ok(())
}

async fn dialekte(model: &Model, dir: &Path, cases: &[Case], score: &mut Score) -> Result<(), String> {
    let standard = Profile::built_in("standard").ok_or("Das Profil standard fehlt.")?;
    for c in cases {
        let file = dir.join(Set::Dialekte.name()).join(c.input["file"].as_str().unwrap_or_default());
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let reference_toml = c.reference["toml"].as_str().unwrap_or_default();
        let reference =
            Profile::parse(reference_toml).map_err(|r| format!("{}: Referenz: {}", c.id, r.message))?;
        let check = proposal::profile(&reference, reference_toml, &bytes);
        if check.refused_before > 0 {
            return Err(format!("{}: die Referenz lehnt {} Zeilen ab", c.id, check.refused_before));
        }
        score.total += check.rows;
        match ask::profile(model, &standard, &bytes).await {
            Ok(p) => {
                // Against the reference: a row is right when it reads the same.
                let j = proposal::profile(&reference, &p.toml, &bytes);
                let wrong = if j.verdict == ProfileVerdict::Invalid {
                    check.rows
                } else {
                    j.worse_count.max(j.refused_after)
                };
                score.right += check.rows.saturating_sub(wrong);
                if wrong > 0 {
                    score.miss(&c.id, format_args!("{wrong} von {} Zeilen anders gelesen", check.rows));
                }
            }
            Err(e) => score.miss(&c.id, format_args!("{e:?}")),
        }
    }
    Ok(())
}

async fn typenschilder(model: &Model, dir: &Path, cases: &[Case], score: &mut Score) -> Result<(), String> {
    const FIELDS: [&str; 6] = ["flag", "designation", "serial", "marking", "approval", "din"];
    let mut right = [0usize; 6];
    for c in cases {
        score.total += 1;
        let bytes = std::fs::read(photo(dir, c)).map_err(|_| photo_missing(dir))?;
        let image = Image { media_type: "image/png", bytes };
        let want = plate_of(&c.reference);
        match ask::plate(model, &image).await {
            Ok(read) => {
                let checks = proposal::plate(&read, &want);
                let mut all = true;
                for (k, f) in FIELDS.iter().enumerate() {
                    let ok = checks.iter().find(|x| x.field == *f).is_some_and(|x| match x.check {
                        Check::Equal => true,
                        // Left empty where the plate has nothing: right.
                        Check::Unread => x.recorded.is_none(),
                        Check::Differs | Check::Inconsistent => false,
                    });
                    right[k] += usize::from(ok);
                    all &= ok;
                }
                score.right += usize::from(all);
                if !all {
                    score.miss(&c.id, "Felder falsch gelesen");
                }
            }
            Err(e) => score.miss(&c.id, format_args!("{e:?}")),
        }
    }
    score.fields = FIELDS.iter().zip(right).map(|(f, r)| (*f, r, score.total)).collect();
    Ok(())
}

/// A query's terms, order aside.
fn terms(q: &str) -> Option<Vec<String>> {
    let mut t: Vec<String> =
        proposal::query(q).ok()?.terms.iter().map(nameplate_core::query::Term::text).collect();
    t.sort();
    Some(t)
}

fn answer_of(r: &Value) -> Option<BauartAnswer> {
    let s = |k: &str| r[k].as_str().map(str::to_owned);
    match (s("row"), s("exempt"), s("question")) {
        (Some(x), None, None) => Some(BauartAnswer::Row(x)),
        (None, Some(x), None) => Some(BauartAnswer::Exempt(x)),
        (None, None, Some(x)) => Some(BauartAnswer::Question(x)),
        _ => None,
    }
}

/// The same row, or both an exemption, or both a question: the wording may differ.
fn same(a: &BauartAnswer, b: &BauartAnswer) -> bool {
    match (a, b) {
        (BauartAnswer::Row(x), BauartAnswer::Row(y)) => x.trim() == y.trim(),
        (BauartAnswer::Exempt(_), BauartAnswer::Exempt(_))
        | (BauartAnswer::Question(_), BauartAnswer::Question(_)) => true,
        _ => false,
    }
}

fn plate_of(r: &Value) -> Plate {
    let s = |k: &str| r[k].as_str().map(str::to_owned);
    Plate {
        flag: s("flag"),
        designation: s("designation"),
        serial: s("serial"),
        marking: s("marking"),
        approval: s("approval"),
        din: s("din"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals")
    }

    fn today() -> Date {
        jiff::civil::date(2026, 11, 2)
    }

    // SC-003: every set at 100 % with its reference, below its gate perturbed.
    #[tokio::test]
    async fn the_references_pass_and_a_wrong_model_fails() {
        let dir = dir();
        let sets: Vec<Set> = Set::ALL
            .into_iter()
            .filter(|&s| s != Set::Typenschilder || needles(&dir, s, &cases(&dir, s).unwrap()).is_ok())
            .collect();
        for set in sets {
            let good = run(&reference(&dir, &[set], false).unwrap(), &dir, set, today()).await.unwrap();
            assert!((good.percent() - 100.0).abs() < f64::EPSILON, "{}", good.report());
            let bad = run(&reference(&dir, &[set], true).unwrap(), &dir, set, today()).await.unwrap();
            assert!(!bad.passed(), "{}", bad.report());
        }
    }

    #[test]
    fn every_set_has_its_size() {
        let dir = dir();
        let n = |s| cases(&dir, s).unwrap().len();
        assert_eq!(
            (n(Set::Fragen), n(Set::Bauarten), n(Set::Dialekte), n(Set::Typenschilder)),
            (200, 500, 5, 300)
        );
    }
}
