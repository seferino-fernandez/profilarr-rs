//! Provides environment sources and parsers for configuration loading.
//!
//! [`SystemEnv`] reads the process environment, while
//! [`MapEnv`] supplies an in-memory source for embedding and
//! tests. [`env_text`] reads a variable as it is and [`env_non_empty`] treats
//! an empty string as unset. The typed parsers [`env_parse`] and
//! [`env_parse_bool`] trim the value first, treat an
//! empty or whitespace-only value as unset, and return [`Error::Config`] naming
//! the variable and the expected form, never the value, when the value does
//! not parse.

use std::collections::HashMap;
use std::env::VarError;
use std::str::FromStr;

use crate::Result;
use crate::error::{ConfigError, Error};

/// The variable naming the configuration file.
pub const CONFIG: &str = "PROFILARR_CONFIG";
/// The variable holding the upstream base URL.
pub const BASE_URL: &str = "PROFILARR_BASE_URL";
/// The variable holding the API key.
pub const API_KEY: &str = "PROFILARR_API_KEY";
/// The variable naming a file that holds the API key.
pub const API_KEY_FILE: &str = "PROFILARR_API_KEY_FILE";
/// The variable holding the log level.
pub const LOG_LEVEL: &str = "PROFILARR_LOG_LEVEL";
/// The variable holding the request timeout in seconds.
pub const HTTP_TIMEOUT_SECS: &str = "PROFILARR_HTTP_TIMEOUT_SECS";
/// The variable holding the transfer timeout in seconds.
pub const HTTP_TRANSFER_TIMEOUT_SECS: &str = "PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS";

/// Supplies raw configuration values by environment-variable name.
///
/// The production impl ([`SystemEnv`]) reads from the real process
/// environment. Test fakes ([`MapEnv`]) hold an in-memory map.
pub trait Env {
    /// Returns the raw value for `key`, or `None` if unset.
    ///
    /// Mirrors `std::env::var(key).ok()`: empty strings round-trip as
    /// `Some("")`. Call sites that want to treat empty as missing should
    /// layer [`env_non_empty`] on top.
    fn get(&self, key: &str) -> Option<String>;

    /// Returns true when `key` is set to text that is not UTF-8, for which
    /// [`Env::get`] returns `None`.
    ///
    /// Configuration loading reports such a variable instead of treating it as
    /// unset. Defaults to `false`.
    fn is_not_unicode(&self, key: &str) -> bool {
        let _ = key;
        false
    }
}

/// Reads [`Env`] values from the current process environment.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemEnv;

impl Env for SystemEnv {
    fn get(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn is_not_unicode(&self, key: &str) -> bool {
        matches!(std::env::var(key), Err(VarError::NotUnicode(_)))
    }
}

/// Stores [`Env`] values in memory without accessing process state.
///
/// Missing keys return `None`, while inserted empty strings remain present to
/// match [`SystemEnv`].
#[derive(Debug, Default, Clone)]
pub struct MapEnv {
    vars: HashMap<String, String>,
}

impl MapEnv {
    /// Creates an empty environment source.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Maps `key` to `value` and returns the updated source.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::env::{Env, MapEnv};
    ///
    /// let env = MapEnv::new().with("PROFILARR_LOG_LEVEL", "debug");
    /// assert_eq!(env.get("PROFILARR_LOG_LEVEL").as_deref(), Some("debug"));
    /// ```
    #[must_use]
    pub fn with<K, V>(mut self, key: K, value: V) -> Self
    where
        K: Into<String>,
        V: Into<String>,
    {
        self.vars.insert(key.into(), value.into());
        self
    }
}

impl Env for MapEnv {
    fn get(&self, key: &str) -> Option<String> {
        self.vars.get(key).cloned()
    }
}

/// Returns the value of `key` from `env` as it is, if set.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidEnv`] naming `key` when its value is not
/// UTF-8, which [`Env::get`] alone reports as unset.
///
/// # Examples
///
/// ```
/// use profilarr_core::env::{MapEnv, env_text};
///
/// let env = MapEnv::new().with("SET", " value ");
/// assert_eq!(env_text(&env, "SET").unwrap().as_deref(), Some(" value "));
/// assert_eq!(env_text(&env, "UNSET").unwrap(), None);
/// ```
pub fn env_text(env: &impl Env, key: &str) -> Result<Option<String>> {
    let value = env.get(key);
    if value.is_none() && env.is_not_unicode(key) {
        return Err(Error::Config(ConfigError::InvalidEnv {
            var: key.to_owned(),
            expected: "UTF-8 text",
        }));
    }
    Ok(value)
}

/// Returns the value of `key` from `env` if it is set and non-empty.
///
/// Treats empty strings as "unset" so a `FOO=` line in a `.env` file or a
/// cleared-but-not-unset shell variable does not clobber a value coming from
/// TOML or defaults.
///
/// # Examples
///
/// ```
/// use profilarr_core::env::{MapEnv, env_non_empty};
///
/// let env = MapEnv::new().with("SET", "value").with("EMPTY", "");
/// assert_eq!(env_non_empty(&env, "SET").as_deref(), Some("value"));
/// assert_eq!(env_non_empty(&env, "EMPTY"), None);
/// ```
pub fn env_non_empty(env: &impl Env, key: &str) -> Option<String> {
    env.get(key).filter(|value| !value.is_empty())
}

/// Parses the value of `key` from `env` as `T`, if set.
///
/// Trims the value first. An unset, empty, or whitespace-only value returns
/// `Ok(None)`, leaving the caller's current value untouched.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidEnv`] naming `key` and `expected` when the
/// trimmed value does not parse as `T`, or naming `key` when the value is not
/// UTF-8. The value itself is never part of the
/// error, because it can hold a credential.
///
/// # Examples
///
/// ```
/// use profilarr_core::env::{MapEnv, env_parse};
///
/// let env = MapEnv::new()
///     .with("TIMEOUT", " 30 ")
///     .with("BLANK", "  ")
///     .with("INVALID", "soon");
/// let seconds = "a whole number of seconds";
/// assert_eq!(env_parse::<u64>(&env, "TIMEOUT", seconds).unwrap(), Some(30));
/// assert_eq!(env_parse::<u64>(&env, "BLANK", seconds).unwrap(), None);
/// assert_eq!(env_parse::<u64>(&env, "UNSET", seconds).unwrap(), None);
///
/// let err = env_parse::<u64>(&env, "INVALID", seconds).unwrap_err();
/// assert_eq!(err.to_string(), "invalid INVALID: expected a whole number of seconds");
/// ```
pub fn env_parse<T: FromStr>(
    env: &impl Env,
    key: &str,
    expected: &'static str,
) -> Result<Option<T>> {
    parse_trimmed(env, key, expected, |value| value.parse::<T>().ok())
}

/// Parses the value of `key` from `env` as a boolean, if set.
///
/// Trims the value first, then accepts `1`/`true`/`yes`/`on` as `true` and
/// `0`/`false`/`no`/`off` as `false`, case-insensitively. An unset, empty, or
/// whitespace-only value returns `Ok(None)`, leaving the caller's current value
/// untouched.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidEnv`] naming `key` and the accepted spellings
/// for any other value, or naming `key` when the value is not UTF-8.
///
/// # Examples
///
/// ```
/// use profilarr_core::env::{MapEnv, env_parse_bool};
///
/// let env = MapEnv::new()
///     .with("ENABLED", "yes")
///     .with("DISABLED", " OFF ")
///     .with("TYPO", "nope");
/// assert_eq!(env_parse_bool(&env, "ENABLED").unwrap(), Some(true));
/// assert_eq!(env_parse_bool(&env, "DISABLED").unwrap(), Some(false));
/// assert_eq!(env_parse_bool(&env, "UNSET").unwrap(), None);
///
/// let err = env_parse_bool(&env, "TYPO").unwrap_err();
/// assert!(!err.to_string().contains("nope"));
/// ```
pub fn env_parse_bool(env: &impl Env, key: &str) -> Result<Option<bool>> {
    parse_trimmed(
        env,
        key,
        "one of 1, true, yes, on, 0, false, no, off",
        |value| match value.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        },
    )
}

/// Applies `parse` to the trimmed value of `key`, treating blank as unset.
fn parse_trimmed<T>(
    env: &impl Env,
    key: &str,
    expected: &'static str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>> {
    let Some(raw) = env_text(env, key)? else {
        return Ok(None);
    };
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    parse(value).map(Some).ok_or_else(|| {
        Error::Config(ConfigError::InvalidEnv {
            var: key.to_owned(),
            expected,
        })
    })
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    #[test]
    fn system_env_reads_a_variable_cargo_sets_for_the_test_process() {
        assert_eq!(
            SystemEnv.get("CARGO_MANIFEST_DIR"),
            Some(env!("CARGO_MANIFEST_DIR").to_owned())
        );
    }

    #[test]
    fn system_env_returns_none_for_an_unset_variable() {
        assert_eq!(
            SystemEnv.get("PROFILARR_CORE_TEST_VARIABLE_THAT_IS_NEVER_SET"),
            None
        );
    }

    #[test]
    fn bool_accepts_every_spelling_trimmed_and_in_any_case() {
        for (raw, expected) in [
            (" 1 ", true),
            (" True ", true),
            ("\tYES", true),
            ("On\n", true),
            (" 0\t", false),
            (" FaLsE ", false),
            ("No ", false),
            ("\toFF", false),
        ] {
            let env = MapEnv::new().with("FLAG", raw);
            assert_eq!(
                env_parse_bool(&env, "FLAG").unwrap(),
                Some(expected),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn bool_rejects_unrecognized_value_naming_key_and_spellings_but_not_the_value() {
        let env = MapEnv::new().with("FLAG", " maybe ");
        let err = env_parse_bool(&env, "FLAG").unwrap_err();
        assert_matches!(
            &err,
            Error::Config(ConfigError::InvalidEnv { var, .. }) if var == "FLAG"
        );
        assert_eq!(
            err.to_string(),
            "invalid FLAG: expected one of 1, true, yes, on, 0, false, no, off"
        );
    }

    #[test]
    fn unset_empty_and_blank_values_are_unset() {
        let env = MapEnv::new().with("EMPTY", "").with("BLANK", " \t\n");
        for key in ["UNSET", "EMPTY", "BLANK"] {
            assert_eq!(env_parse::<u64>(&env, key, "n").unwrap(), None, "{key}");
            assert_eq!(env_parse_bool(&env, key).unwrap(), None, "{key}");
        }
    }

    #[test]
    fn number_is_trimmed_before_parsing() {
        let env = MapEnv::new().with("PORT", " 8080\n");
        assert_eq!(env_parse(&env, "PORT", "a port").unwrap(), Some(8080_u16));
    }

    #[test]
    fn invalid_number_names_key_and_expected_form_but_not_the_value() {
        let env = MapEnv::new().with("PORT", "300");
        let err = env_parse::<u8>(&env, "PORT", "a number from 0 to 255").unwrap_err();
        assert_matches!(err, Error::Config(ConfigError::InvalidEnv { .. }));
        assert_eq!(
            err.to_string(),
            "invalid PORT: expected a number from 0 to 255"
        );
    }
}
