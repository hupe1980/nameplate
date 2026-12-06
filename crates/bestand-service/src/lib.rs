//! The service shell of the bestand asset register.
//!
//! A daemon built on this crate reads its configuration, serves its probes and reports
//! telemetry exactly as the register's own daemon does, so it can sit beside it. This
//! first release holds the configuration naming rule: every setting is an environment
//! variable `BESTAND_<KEY>`, and a secret may come from a file named in
//! `BESTAND_<KEY>_FILE`.
#![forbid(unsafe_code)]

/// The prefix of every environment variable the shell reads.
pub const ENV_PREFIX: &str = "BESTAND_";

/// The environment variable that holds `key`: `BESTAND_` and the key in upper case,
/// with `-` and `.` written as `_`.
pub fn env_var(key: &str) -> String {
    let mut name = String::with_capacity(ENV_PREFIX.len() + key.len());
    name.push_str(ENV_PREFIX);
    name.extend(key.chars().map(|c| match c {
        '-' | '.' => '_',
        c => c.to_ascii_uppercase(),
    }));
    name
}

/// The environment variable that names a file holding `key`'s value: [`env_var`] with
/// `_FILE` appended.
pub fn file_var(key: &str) -> String {
    let mut name = env_var(key);
    name.push_str("_FILE");
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(env_var("database-url"), "BESTAND_DATABASE_URL");
        assert_eq!(env_var("ops.port"), "BESTAND_OPS_PORT");
        assert_eq!(file_var("database-url"), "BESTAND_DATABASE_URL_FILE");
    }
}
