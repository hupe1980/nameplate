//! Settings from the environment, secrets from files.
//!
//! Every setting is an environment variable `NAMEPLATE_<KEY>`. A secret may instead
//! come from a file named in `NAMEPLATE_<KEY>_FILE`, which is how a container
//! orchestrator mounts one, so it never shows in `ps`, `/proc/<pid>/environ` or a
//! crash dump of the environment. Setting both is refused: two sources for one value
//! is a deployment that will one day read the wrong one.

use std::fmt;

/// The prefix of every environment variable the shell reads.
pub const ENV_PREFIX: &str = "NAMEPLATE_";

/// The environment variable that holds `key`: `NAMEPLATE_` and the key in upper case,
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

/// A value that must not be printed: its `Debug` and `Display` say only that it is
/// there.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wrap a value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value, for the one call that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("…")
    }
}

/// A setting that could not be read. The message is German and names the variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// Both `NAMEPLATE_<KEY>` and `NAMEPLATE_<KEY>_FILE` are set.
    Both {
        /// The value variable.
        var: String,
        /// The file variable.
        file: String,
    },
    /// The file could not be read.
    Unreadable {
        /// The file variable.
        file: String,
        /// Why.
        reason: String,
    },
    /// The value is empty.
    Empty {
        /// The variable it came from.
        var: String,
    },
    /// The value does not parse.
    Invalid {
        /// The variable it came from.
        var: String,
        /// What it holds.
        value: String,
        /// What was expected.
        expected: &'static str,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Both { var, file } => write!(f, "{var} und {file} sind beide gesetzt; setz nur eines."),
            Self::Unreadable { file, reason } => write!(f, "Die Datei aus {file} ist nicht lesbar: {reason}"),
            Self::Empty { var } => write!(f, "{var} ist leer."),
            Self::Invalid { var, value, expected } => write!(f, "{var} = „{value}“ ist keine {expected}."),
        }
    }
}

impl std::error::Error for ConfigError {}

/// `key`'s value, from `NAMEPLATE_<KEY>` or the file named in `NAMEPLATE_<KEY>_FILE`;
/// `None` when neither is set.
pub fn setting(key: &str) -> Result<Option<String>, ConfigError> {
    setting_from(key, |name| std::env::var(name).ok(), |path| std::fs::read_to_string(path))
}

/// [`setting`] as a [`Secret`].
pub fn secret(key: &str) -> Result<Option<Secret>, ConfigError> {
    setting(key).map(|v| v.map(Secret))
}

/// [`setting`], parsed; `expected` names the kind of value in the German message
/// („Socket-Adresse").
pub fn parsed<T: std::str::FromStr>(key: &str, expected: &'static str) -> Result<Option<T>, ConfigError> {
    let Some(value) = setting(key)? else { return Ok(None) };
    value.parse().map(Some).map_err(|_| ConfigError::Invalid { var: env_var(key), value, expected })
}

/// [`setting`] over an environment and a file system of the caller's: what the tests
/// drive.
pub fn setting_from(
    key: &str,
    env: impl Fn(&str) -> Option<String>,
    read: impl Fn(&str) -> std::io::Result<String>,
) -> Result<Option<String>, ConfigError> {
    let (var, file) = (env_var(key), file_var(key));
    let value = match (env(&var), env(&file)) {
        (Some(_), Some(_)) => return Err(ConfigError::Both { var, file }),
        (None, None) => return Ok(None),
        (Some(v), None) => (v, var),
        (None, Some(path)) => {
            let text = read(&path)
                .map_err(|e| ConfigError::Unreadable { file: file.clone(), reason: e.to_string() })?;
            // An editor's or `echo`'s final newline is not part of a password.
            let trimmed =
                text.strip_suffix('\n').map_or(text.as_str(), |t| t.strip_suffix('\r').unwrap_or(t));
            (trimmed.to_owned(), file)
        }
    };
    if value.0.is_empty() {
        return Err(ConfigError::Empty { var: value.1 });
    }
    Ok(Some(value.0))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn lookup(
        vars: &[(&str, &str)],
        files: &[(&str, &str)],
        key: &str,
    ) -> Result<Option<String>, ConfigError> {
        let vars: BTreeMap<String, String> = vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let files: BTreeMap<String, String> = files.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        setting_from(
            key,
            |n| vars.get(n).cloned(),
            |p| files.get(p).cloned().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound)),
        )
    }

    #[test]
    fn names() {
        assert_eq!(env_var("database-url"), "NAMEPLATE_DATABASE_URL");
        assert_eq!(env_var("ops.port"), "NAMEPLATE_OPS_PORT");
        assert_eq!(file_var("database-url"), "NAMEPLATE_DATABASE_URL_FILE");
    }

    #[test]
    fn a_secret_comes_from_the_variable_or_its_file_never_both() {
        assert_eq!(
            lookup(&[("NAMEPLATE_DATABASE_URL", "postgres://a")], &[], "database-url"),
            Ok(Some("postgres://a".into()))
        );
        assert_eq!(
            lookup(
                &[("NAMEPLATE_DATABASE_URL_FILE", "/run/s")],
                &[("/run/s", "postgres://b\r\n")],
                "database-url"
            ),
            Ok(Some("postgres://b".into())),
            "one final newline is the editor's, not the value's"
        );
        assert_eq!(lookup(&[], &[], "database-url"), Ok(None));
        assert!(matches!(
            lookup(
                &[("NAMEPLATE_DATABASE_URL", "a"), ("NAMEPLATE_DATABASE_URL_FILE", "/run/s")],
                &[],
                "database-url"
            ),
            Err(ConfigError::Both { .. })
        ));
        assert!(matches!(
            lookup(&[("NAMEPLATE_DATABASE_URL_FILE", "/nowhere")], &[], "database-url"),
            Err(ConfigError::Unreadable { .. })
        ));
        assert!(matches!(
            lookup(&[("NAMEPLATE_DATABASE_URL", "")], &[], "database-url"),
            Err(ConfigError::Empty { .. })
        ));
    }

    #[test]
    fn a_secret_does_not_print() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?} {s}"), "Secret(…) …");
        assert_eq!(s.expose(), "hunter2");
    }
}
