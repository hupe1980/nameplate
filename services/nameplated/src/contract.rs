//! The stack's contract `work-request@1`: its names, stamped on what nameplate sends and
//! checked on what it receives.
//!
//! `nameplate_core::work` builds and reads work requests (TMF697 Work Order) without naming
//! any contract; this module is where the Open Utility Stack's names live, so another
//! deployment can speak another contract with the same core.

use nameplate_core::work::{Invalid, Outcome, Request};
use serde::Serialize;

/// The contract's profile name.
pub const PROFILE: &str = "work-request@1";
/// The `dataschema` of an outcome event (G2: the only thing a consumer selects by).
pub const DATASCHEMA: &str = "urn:open-utility-stack:work-request:1";
/// The schema of a request document.
pub const REQUEST_SCHEMA: &str = "urn:open-utility-stack:work-request:1:request";

/// A request as the contract's document: the profile first, then the request.
#[derive(Debug, Serialize)]
pub struct Document<'a> {
    /// Always [`PROFILE`].
    pub profile: &'static str,
    /// The request.
    #[serde(flatten)]
    pub request: &'a Request,
}

impl<'a> Document<'a> {
    /// `request` under the contract's profile.
    pub fn of(request: &'a Request) -> Self {
        Self { profile: PROFILE, request }
    }
}

/// Read an outcome's `data`: the work order's rules (core), then the contract's profile.
///
/// # Errors
///
/// The path and the reason, in German.
pub fn outcome(data: &[u8]) -> Result<Outcome, Invalid> {
    let o = Outcome::parse(data)?;
    if o.profile != PROFILE {
        return Err(Invalid { path: "/profile".into(), message: format!("nicht {PROFILE}") });
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_profile_is_refused() {
        let example = include_str!("../tests/contracts/work-request@1.example.json");
        assert!(outcome(example.as_bytes()).is_ok());
        let other = example.replace("\"work-request@1\"", "\"work-request@2\"");
        assert_eq!(outcome(other.as_bytes()).unwrap_err().path, "/profile");
    }
}
