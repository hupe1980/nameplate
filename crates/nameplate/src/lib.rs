//! The installed base of a utility: which device is installed where, and what is due.
//!
//! `nameplate` will hold the asset register's domain: the device record and its
//! installation history at a site or metering location, due dates (the Eichfrist under
//! MessEG § 37 and MessEV § 34, inspections, maintenance intervals), lots and their
//! sampling decisions, replacement plans and the work requests that carry them out.
//! Nothing of it is in this first release, which reserves the name.
#![no_std]
#![forbid(unsafe_code)]

/// The platform's name, as it appears in event types and configuration.
pub const PLATFORM: &str = "nameplate";

#[cfg(test)]
mod tests {
    #[test]
    fn platform() {
        assert_eq!(super::PLATFORM, "nameplate");
    }
}
