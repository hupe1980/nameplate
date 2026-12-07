//! The Herleitung: why a date is what it is.
//!
//! Every answer of the rule carries one. Its steps run in order; each names the rule it
//! applied, quotes it verbatim ([`Citation`]), lists the inputs it used and states its
//! result. The last step that yields a date yields the answer's date (constitution VI).

use jiff::civil::Date;
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};

/// A paragraph, quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Citation {
    /// The short citation, e.g. „MessEV § 34 Abs. 2 Satz 1".
    #[serde(rename = "rule")]
    pub reference: &'static str,
    /// The sentence as it stands in the stored text.
    #[serde(rename = "quote")]
    pub wording: &'static str,
    /// The source text it was copied from, by its short name.
    #[serde(rename = "source")]
    pub source: &'static str,
}

/// The inputs a step used, in the order it used them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inputs(pub Vec<(&'static str, String)>);

impl Serialize for Inputs {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// One rule applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    /// What the step did, as a German sentence.
    pub text: String,
    /// The paragraph it applied.
    #[serde(flatten)]
    pub citation: Citation,
    /// The inputs it used.
    #[serde(rename = "inputs")]
    pub inputs: Inputs,
    /// Its result, for display („8 Jahre", „31.12.2027").
    #[serde(rename = "result")]
    pub result: String,
    /// The date it yields, if any.
    #[serde(rename = "date", serialize_with = "iso_opt")]
    pub date: Option<Date>,
    /// The step rests on an inference, not on the text alone.
    #[serde(rename = "inference")]
    pub inference: bool,
}

impl Step {
    /// A step without inputs, date or inference.
    pub(crate) fn new(citation: Citation, text: impl Into<String>, result: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            citation,
            inputs: Inputs::default(),
            result: result.into(),
            date: None,
            inference: false,
        }
    }

    pub(crate) fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.inputs.0.push((name, value.into()));
        self
    }

    pub(crate) fn on(mut self, date: Date) -> Self {
        self.date = Some(date);
        self
    }

    pub(crate) fn inferred(mut self) -> Self {
        self.inference = true;
        self
    }
}

/// The rule's version: which code and which texts made an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RuleVersion {
    /// This crate's version.
    pub nameplate: &'static str,
    /// The `metering` release whose Eichfrist rule computed the § 34 dates.
    pub metering: &'static str,
    /// MessEG as last amended.
    #[serde(rename = "MessEG")]
    pub messeg: &'static str,
    /// MessEV as last amended.
    #[serde(rename = "MessEV")]
    pub messev: &'static str,
    /// GM-VA SPV as of.
    #[serde(rename = "GM-VA SPV")]
    pub gm_va_spv: &'static str,
}

/// The rule's version of this build.
pub const RULE_VERSION: RuleVersion = RuleVersion {
    nameplate: env!("CARGO_PKG_VERSION"),
    metering: "0.33",
    messeg: "2024-10-23",
    messev: "2024-12-11",
    gm_va_spv: "2023-11-07",
};

/// Why a date is what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Derivation {
    /// The answer's date, if it has one.
    #[serde(rename = "value", serialize_with = "iso_opt")]
    pub value: Option<Date>,
    /// The answer in one German sentence.
    #[serde(rename = "summary")]
    pub summary: String,
    /// The steps, in order.
    #[serde(rename = "steps")]
    pub steps: Vec<Step>,
    /// The code and texts that made it.
    pub rule_version: RuleVersion,
}

impl Derivation {
    /// A Herleitung whose value is the last dated step's date.
    pub(crate) fn from_steps(steps: Vec<Step>, summary: String) -> Self {
        let value = steps.iter().rev().find_map(|s| s.date);
        Self { value, summary, steps, rule_version: RULE_VERSION }
    }

    /// A Herleitung with an explicit value and no date-bearing invariant on later steps.
    pub(crate) fn without_value(steps: Vec<Step>, summary: String) -> Self {
        Self { value: None, summary, steps, rule_version: RULE_VERSION }
    }
}

/// A date in German form, „31.12.2027".
#[must_use]
pub fn de(d: Option<Date>) -> String {
    d.map_or_else(|| "—".to_owned(), |d| format!("{:02}.{:02}.{:04}", d.day(), d.month(), d.year()))
}

/// Serialise a date as ISO 8601 (serde passes fields by reference).
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(crate) fn iso<S: Serializer>(d: &Date, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(d)
}

/// Serialise an optional date as ISO 8601 or `null`.
#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
pub(crate) fn iso_opt<S: Serializer>(d: &Option<Date>, s: S) -> Result<S::Ok, S::Error> {
    match d {
        Some(d) => s.collect_str(d),
        None => s.serialize_none(),
    }
}
