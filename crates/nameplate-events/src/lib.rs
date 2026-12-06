//! The CloudEvents catalogue of the nameplate asset register.
//!
//! Every event the register emits has a `type` under [`TYPE_PREFIX`]. The catalogue
//! entries, their payloads and the envelope follow; this first release holds the prefix
//! and the rule that recognises the register's own types.
#![no_std]
#![forbid(unsafe_code)]

/// The prefix of every event type the register emits, ending with a dot.
pub const TYPE_PREFIX: &str = "de.nameplate.";

/// Whether `ty` is one of the register's own event types: the prefix followed by at
/// least one non-empty, dot-separated segment of lower-case ASCII letters, digits or `-`.
pub fn is_own_type(ty: &str) -> bool {
    let Some(rest) = ty.strip_prefix(TYPE_PREFIX) else {
        return false;
    };
    !rest.is_empty()
        && rest.split('.').all(|seg| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_types() {
        assert!(is_own_type("de.nameplate.device.installed"));
        assert!(is_own_type("de.nameplate.lot.sampled"));
        for no in ["de.nameplate.", "de.nameplate", "de.nameplate..x", "de.nameplate.Device", "de.mako.x", ""]
        {
            assert!(!is_own_type(no), "{no}");
        }
    }
}
