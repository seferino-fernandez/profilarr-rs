//! Loads client configuration from files and environment variables.
//!
//! [`Config::load`] applies explicit [`ConfigOverrides`] (the CLI layer) before
//! `PROFILARR_*` environment variables, `PROFILARR_*_FILE` variables,
//! `config.toml`, and built-in defaults. For the API key only the winning layer
//! is read, so a lower layer's secret file is never opened, and a winning
//! layer that is blank is an error rather than a reason to fall through.
//! Secret files are read at load time and have leading and trailing whitespace
//! removed.

use crate::BaseUrl;
use crate::Result;
use crate::client::{DEFAULT_BASE_URL, DEFAULT_TIMEOUT, DEFAULT_TRANSFER_TIMEOUT};
use crate::env::{self, Env, SystemEnv, env_non_empty, env_parse, env_text};
use crate::error::{ConfigError, Error};
use secrecy::ExposeSecret;
use secrecy::SecretString;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::num::NonZeroU64;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

const SECONDS: &str = "a whole number of seconds above zero";

/// Configures the Profilarr API endpoint, credentials, logging, and timeouts.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use profilarr_core::Config;
///
/// let config = Config::default();
/// assert_eq!(config.base_url.as_str(), "http://localhost:6868/");
/// assert!(config.api_key.is_none());
/// assert_eq!(config.http.timeout, Duration::from_secs(30));
/// assert_eq!(config.http.transfer_timeout, Duration::from_secs(300));
/// ```
#[derive(Debug, Clone)]
pub struct Config {
    /// Identifies the upstream Profilarr API base URL.
    pub base_url: BaseUrl,
    /// Holds the API key sent in the `X-Api-Key` header, if configured.
    pub api_key: Option<SecretString>,
    /// Configures application logging.
    pub log: LogConfig,
    /// Configures HTTP transport timeouts.
    pub http: HttpConfig,
}

/// Configures the tracing level used by Profilarr clients.
#[derive(Debug, Clone, Default)]
pub struct LogConfig {
    /// The configured `trace`, `debug`, `info`, `warn`, or `error` level, as
    /// written; `None` when neither `PROFILARR_LOG_LEVEL` nor `[log] level`
    /// sets one, so each binary applies its own default.
    pub level: Option<String>,
}

/// Configures total-request and transfer timeouts.
///
/// [`Config::load`] reads each limit as whole seconds above zero from the `[http]` keys
/// `timeout_secs` and `transfer_timeout_secs`, or from
/// `PROFILARR_HTTP_TIMEOUT_SECS` and `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS`.
/// Code that builds a [`Config`] directly can set any [`Duration`].
/// Establishing a connection is limited to a fixed 10 s.
#[derive(Debug, Clone)]
pub struct HttpConfig {
    /// Limits the total duration of each request, including its response body.
    /// Defaults to 30 s.
    pub timeout: Duration,
    /// Limits the total duration of backup downloads, backup uploads, and
    /// database creation, replacing `timeout` for those operations. Defaults
    /// to 300 s.
    pub transfer_timeout: Duration,
}

#[expect(
    clippy::expect_used,
    reason = "DEFAULT_BASE_URL is a constant http URL without userinfo, which BaseUrl::parse accepts"
)]
fn default_base_url() -> BaseUrl {
    BaseUrl::parse(DEFAULT_BASE_URL).expect("the default base URL is valid")
}

impl Default for Config {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: None,
            log: LogConfig::default(),
            http: HttpConfig {
                timeout: DEFAULT_TIMEOUT,
                transfer_timeout: DEFAULT_TRANSFER_TIMEOUT,
            },
        }
    }
}

/// Explicit values that sit above every other layer, typically CLI flags.
///
/// `base_url` and `api_key` beat `PROFILARR_*` environment variables,
/// `PROFILARR_*_FILE` variables, and `config.toml`; a winning `api_key` means
/// no lower layer's secret file is read. `config_path` names the file to load
/// in place of `PROFILARR_CONFIG` and the default locations.
///
/// # Examples
///
/// ```
/// use profilarr_core::env::MapEnv;
/// use profilarr_core::{BaseUrl, Config, ConfigOverrides, ExposeSecret, SecretString};
///
/// let config_file = tempfile::NamedTempFile::new()?;
/// let overrides = ConfigOverrides {
///     config_path: Some(config_file.path().to_path_buf()),
///     base_url: Some(BaseUrl::parse("https://profilarr.example.test")?),
///     api_key: Some(SecretString::from("cli-key")),
/// };
/// let env = MapEnv::new().with("PROFILARR_API_KEY_FILE", "/nonexistent/api-key");
/// let config = Config::load_with_env(overrides, &env)?;
/// assert_eq!(config.base_url.as_str(), "https://profilarr.example.test/");
/// assert_eq!(config.api_key.unwrap().expose_secret(), "cli-key");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Default, Clone)]
pub struct ConfigOverrides {
    /// Names the configuration file, which must then exist.
    pub config_path: Option<PathBuf>,
    /// Overrides the upstream Profilarr API base URL.
    pub base_url: Option<BaseUrl>,
    /// Overrides the API key sent in the `X-Api-Key` header.
    pub api_key: Option<SecretString>,
}

/// Identifies which layer named the configuration file path.
///
/// A file named by [`ConfigPathSource::Explicit`] or [`ConfigPathSource::Env`]
/// must exist. A [`ConfigPathSource::Default`] location means there is no
/// configuration file unless [`Path::exists`] confirms one, so a lookup that
/// fails, for example on permission denied, also falls back to defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigPathSource {
    /// The caller passed the path, typically from a `--config` flag.
    Explicit,
    /// `PROFILARR_CONFIG` named the path.
    Env,
    /// The path is a default location: the platform configuration directory or
    /// `~/.config/profilarr/config.toml`.
    Default,
}

/// On-disk TOML shape. All fields optional; missing fields use defaults.
///
/// Top-level names it does not know are ignored, because an extension can own
/// them; an unknown key inside `[log]` or `[http]` is an error.
#[derive(Debug, Default, Deserialize)]
struct ConfigFile {
    base_url: Option<String>,
    api_key: Option<String>,
    api_key_file: Option<String>,
    #[serde(default)]
    log: LogFile,
    #[serde(default)]
    http: HttpFile,
}

/// Extension used when a caller wants only [`Config`]. Braced so it deserializes
/// from a table and ignores every key.
#[derive(Default, Deserialize)]
struct NoExtension {}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogFile {
    level: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HttpFile {
    timeout_secs: Option<NonZeroU64>,
    transfer_timeout_secs: Option<NonZeroU64>,
}

impl Config {
    /// Loads configuration from `overrides`, the process environment, and a file.
    ///
    /// `overrides` is the top layer, above environment variables. When
    /// `overrides.api_key` is set, no environment or file secret is read.
    ///
    /// When `overrides.config_path` is `None`, the loader checks
    /// `PROFILARR_CONFIG`, the platform configuration directory, and
    /// `~/.config/profilarr/config.toml` in that order. A file named by
    /// `config_path` or `PROFILARR_CONFIG` must exist. A missing file at a
    /// default location is treated as an empty configuration.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] with:
    ///
    /// - [`ConfigError::FileNotFound`] when the file named by `config_path` or
    ///   `PROFILARR_CONFIG` does not exist, and [`ConfigError::Read`] when the
    ///   configuration file cannot be read.
    /// - [`ConfigError::Parse`] when the file is not valid TOML for the
    ///   expected shape, or `[log]` or `[http]` holds a key that does not
    ///   exist.
    /// - [`ConfigError::InvalidEnv`] when `PROFILARR_HTTP_TIMEOUT_SECS` or
    ///   `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS` is not a whole number of
    ///   seconds above zero, or a variable that is read is not UTF-8.
    /// - [`ConfigError::ApiKeySourceConflict`] when the file sets both
    ///   `api_key` and `api_key_file` and no higher layer supplies the key.
    /// - [`ConfigError::SecretFile`] when the winning secret file cannot be
    ///   read, and [`ConfigError::EmptyApiKey`] when the winning API key is
    ///   empty or whitespace-only.
    /// - [`ConfigError::InvalidBaseUrl`], [`ConfigError::BaseUrlNotHttp`] or
    ///   [`ConfigError::BaseUrlHasUserInfo`] when the winning base URL is not a
    ///   valid [`BaseUrl`].
    pub fn load(overrides: ConfigOverrides) -> Result<Self> {
        Self::load_with_env(overrides, &SystemEnv)
    }

    /// Loads configuration using an explicit environment source.
    ///
    /// This method has the same precedence as [`Config::load`] but reads
    /// variables through `env`, which is useful for embedding and tests.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Config::load`].
    pub fn load_with_env(overrides: ConfigOverrides, env: &impl Env) -> Result<Self> {
        Self::load_with_extension::<NoExtension>(overrides, env).map(|(config, _)| config)
    }

    /// Loads configuration and an extension table `X` from one parse of the file.
    ///
    /// `X` is decoded from the same TOML document as the core fields, so a caller
    /// can own a table such as `[mcp]` without reading the file a second time.
    /// A top-level name that neither knows is ignored. An unknown key inside `[log]`
    /// or `[http]` is an error; `X` decides the same for its own tables, for example
    /// with `#[serde(deny_unknown_fields)]`. Precedence and environment layering are the same as
    /// [`Config::load_with_env`]. When no file is found at a default location,
    /// `X::default()` is returned with the default configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::env::MapEnv;
    /// use profilarr_core::{Config, ConfigOverrides};
    /// use serde::Deserialize;
    ///
    /// #[derive(Default, Deserialize)]
    /// #[serde(default)]
    /// struct Extension {
    ///     greeting: String,
    /// }
    ///
    /// let directory = tempfile::tempdir()?;
    /// let path = directory.path().join("config.toml");
    /// std::fs::write(
    ///     &path,
    ///     "base_url = \"https://profilarr.example.test\"\ngreeting = \"hello\"\n",
    /// )?;
    /// let overrides = ConfigOverrides {
    ///     config_path: Some(path),
    ///     ..ConfigOverrides::default()
    /// };
    /// let (config, extension): (Config, Extension) =
    ///     Config::load_with_extension(overrides, &MapEnv::new())?;
    /// assert_eq!(config.base_url.as_str(), "https://profilarr.example.test/");
    /// assert_eq!(extension.greeting, "hello");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Config::load`]; a value in `X`'s keys that
    /// does not decode is a [`ConfigError::Parse`].
    pub fn load_with_extension<X: DeserializeOwned + Default>(
        overrides: ConfigOverrides,
        env: &impl Env,
    ) -> Result<(Self, X)> {
        if overrides.config_path.is_none() {
            env_text(env, env::CONFIG)?;
        }
        let resolved = Self::resolve_config_path(overrides.config_path.as_deref(), env);
        Self::load_resolved(resolved, overrides, env)
    }

    /// Loads configuration and extension `X` from an already resolved file path.
    fn load_resolved<X: DeserializeOwned + Default>(
        resolved: Option<(PathBuf, ConfigPathSource)>,
        overrides: ConfigOverrides,
        env: &impl Env,
    ) -> Result<(Self, X)> {
        let (file, extension) = match read_resolved_config(resolved)? {
            Some((path, text)) => parse_config_document::<X>(&path, &text)?,
            None => (ConfigFile::default(), X::default()),
        };
        let ConfigFile {
            base_url,
            api_key,
            api_key_file,
            log,
            http,
        } = file;

        let mut config = Config::default();
        config.log.level = non_empty_text(env, env::LOG_LEVEL)?.or(log.level);
        if let Some(secs) = env_parse(env, env::HTTP_TIMEOUT_SECS, SECONDS)?.or(http.timeout_secs) {
            config.http.timeout = Duration::from_secs(secs.get());
        }
        if let Some(secs) =
            env_parse(env, env::HTTP_TRANSFER_TIMEOUT_SECS, SECONDS)?.or(http.transfer_timeout_secs)
        {
            config.http.transfer_timeout = Duration::from_secs(secs.get());
        }
        config.api_key = resolve_api_key(overrides.api_key, api_key, api_key_file, env)?;
        // Only the winning layer is validated, so a bad value a higher layer
        // overrides never fails the load.
        if let Some(url) = overrides.base_url {
            config.base_url = url;
        } else if let Some(url) = non_empty_text(env, env::BASE_URL)?.or(base_url) {
            config.base_url = BaseUrl::parse(&url)?;
        }
        Ok((config, extension))
    }

    /// Resolves the configuration file path and the layer that named it.
    ///
    /// An explicit `path` wins, followed by `PROFILARR_CONFIG`, an existing file
    /// in the platform configuration directory, and the home-directory fallback.
    /// A file from `path` or `PROFILARR_CONFIG` must exist when loaded; a file
    /// at either default location is optional.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::{Path, PathBuf};
    /// use profilarr_core::env::MapEnv;
    /// use profilarr_core::{Config, ConfigPathSource};
    ///
    /// let env = MapEnv::new().with("PROFILARR_CONFIG", "/tmp/profilarr.toml");
    /// assert_eq!(
    ///     Config::resolve_config_path(None, &env),
    ///     Some((PathBuf::from("/tmp/profilarr.toml"), ConfigPathSource::Env)),
    /// );
    /// assert_eq!(
    ///     Config::resolve_config_path(Some(Path::new("explicit.toml")), &env),
    ///     Some((PathBuf::from("explicit.toml"), ConfigPathSource::Explicit)),
    /// );
    /// ```
    pub fn resolve_config_path(
        path: Option<&Path>,
        env: &impl Env,
    ) -> Option<(PathBuf, ConfigPathSource)> {
        if let Some(p) = path {
            return Some((p.to_path_buf(), ConfigPathSource::Explicit));
        }
        if let Some(p) = env_non_empty(env, env::CONFIG) {
            return Some((PathBuf::from(p), ConfigPathSource::Env));
        }
        default_config_path(dirs::config_dir(), dirs::home_dir())
            .map(|p| (p, ConfigPathSource::Default))
    }
}

/// Reads `key` as text, treating an empty value as unset.
fn non_empty_text(env: &impl Env, key: &str) -> Result<Option<String>> {
    Ok(env_text(env, key)?.filter(|value| !value.is_empty()))
}

/// Resolves the API key from the highest layer that supplies one.
///
/// The order is the override, `PROFILARR_API_KEY`, `PROFILARR_API_KEY_FILE`,
/// then `api_key` or `api_key_file`. A layer that is set wins even when it is
/// blank, so a blank key is reported against its layer instead of silently
/// handing over to a lower one.
fn resolve_api_key(
    override_key: Option<SecretString>,
    file_key: Option<String>,
    file_key_path: Option<String>,
    env: &impl Env,
) -> Result<Option<SecretString>> {
    let (key, layer) = if let Some(key) = override_key {
        (key, "--api-key")
    } else if let Some(key) = env_text(env, env::API_KEY)? {
        (SecretString::from(key), env::API_KEY)
    } else if let Some(path) = env_text(env, env::API_KEY_FILE)? {
        (
            read_secret_file(env::API_KEY_FILE, path)?,
            env::API_KEY_FILE,
        )
    } else {
        match (file_key, file_key_path) {
            (Some(_), Some(_)) => return Err(Error::Config(ConfigError::ApiKeySourceConflict)),
            (Some(key), None) => (SecretString::from(key), "api_key"),
            (None, Some(path)) => (read_secret_file("api_key_file", path)?, "api_key_file"),
            (None, None) => return Ok(None),
        }
    };
    if key.expose_secret().trim().is_empty() {
        return Err(Error::Config(ConfigError::EmptyApiKey { layer }));
    }
    Ok(Some(key))
}

/// Chooses the default configuration file from the platform and home directories.
///
/// Returns `config_dir/profilarr/config.toml` when that file exists, and
/// otherwise `home_dir/.config/profilarr/config.toml` whether or not it exists.
fn default_config_path(config_dir: Option<PathBuf>, home_dir: Option<PathBuf>) -> Option<PathBuf> {
    let platform_path = config_dir.map(|dir| dir.join("profilarr").join("config.toml"));
    match platform_path {
        Some(p) if p.exists() => Some(p),
        _ => home_dir.map(|dir| dir.join(".config").join("profilarr").join("config.toml")),
    }
}

/// Parses `text` once, then deserializes the core fields and `X` from that table.
///
/// The core fields are deserialized first, so a bad core value is reported before
/// a bad extension value.
fn parse_config_document<X: DeserializeOwned>(path: &Path, text: &str) -> Result<(ConfigFile, X)> {
    let parse_error = |error: &toml::de::Error| {
        Error::Config(ConfigError::Parse {
            path: path.to_path_buf(),
            position: error.span().map(|span| line_and_column(text, span.start)),
            message: publishable(error.message()),
        })
    };
    let table = toml::de::DeTable::parse(text).map_err(|error| parse_error(&error))?;
    let file = ConfigFile::deserialize(toml::de::Deserializer::from(table.clone()))
        .map_err(|error| parse_error(&error))?;
    let extension =
        X::deserialize(toml::de::Deserializer::from(table)).map_err(|error| parse_error(&error))?;
    Ok((file, extension))
}

/// Returns the one-based line and column of byte `offset` in `text`.
fn line_and_column(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    // `split` yields one more piece than there are newlines, so the count is
    // already the one-based line number.
    let line = before.split('\n').count();
    let current_line = before.rsplit('\n').next().unwrap_or(before);
    (line, current_line.chars().count().saturating_add(1))
}

/// Returns a parser message that is safe to show: an unknown key is named,
/// since that message quotes only key names, and every other quoted text is
/// masked.
fn publishable(message: &str) -> String {
    if message.starts_with("unknown field `") {
        message.to_string()
    } else {
        mask_quoted_values(message)
    }
}

/// Replaces the content of every `"..."` and `` `...` `` span with `********`.
///
/// The TOML parser quotes the offending value in type and value errors, and a
/// config value can be the API key. Serde quotes strings with `Debug`, so a
/// `"` inside a `"..."` span is escaped as `\"`; a backslash there skips the next
/// character instead of letting an embedded quote end the span early. An
/// unterminated span is masked to the end.
fn mask_quoted_values(message: &str) -> String {
    let mut masked = String::with_capacity(message.len());
    let mut open: Option<char> = None;
    let mut escaped = false;
    for c in message.chars() {
        match open {
            None => {
                masked.push(c);
                if c == '"' || c == '`' {
                    masked.push_str("********");
                    open = Some(c);
                }
            }
            Some(_) if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(delimiter) if c == delimiter => {
                masked.push(c);
                open = None;
            }
            Some(_) => {}
        }
    }
    masked
}

/// Reads a resolved configuration file, treating only a missing default as absent.
fn read_resolved_config(
    resolved: Option<(PathBuf, ConfigPathSource)>,
) -> Result<Option<(PathBuf, String)>> {
    let Some((path, path_source)) = resolved else {
        return Ok(None);
    };
    let var = match path_source {
        // Any failed lookup at a default location, such as permission denied or
        // a symlink loop, means there is no file.
        ConfigPathSource::Default if !path.exists() => return Ok(None),
        ConfigPathSource::Default => {
            return match std::fs::read_to_string(&path) {
                Ok(text) => Ok(Some((path, text))),
                Err(source) => Err(Error::Config(ConfigError::Read { path, source })),
            };
        }
        ConfigPathSource::Explicit => None,
        ConfigPathSource::Env => Some(env::CONFIG),
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some((path, text))),
        // A path under a regular file (ENOTDIR) does not exist either.
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Err(Error::Config(ConfigError::FileNotFound { path, var }))
        }
        Err(source) => Err(Error::Config(ConfigError::Read { path, source })),
    }
}

/// Reads the API key from the file `var` named, trimming surrounding whitespace.
fn read_secret_file(var: &'static str, path: String) -> Result<SecretString> {
    match std::fs::read_to_string(&path) {
        Ok(raw) => Ok(SecretString::from(raw.trim().to_owned())),
        Err(source) => Err(Error::Config(ConfigError::SecretFile {
            var,
            path: path.into(),
            source,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::MapEnv;
    use std::fmt::Write as _;

    /// Writes `text` as `config.toml` in `directory` and returns its path.
    fn write_config(directory: &tempfile::TempDir, text: &str) -> PathBuf {
        let path = directory.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        path
    }

    /// Returns overrides that load only `path`.
    fn at(path: &Path) -> ConfigOverrides {
        ConfigOverrides {
            config_path: Some(path.to_path_buf()),
            ..ConfigOverrides::default()
        }
    }

    fn load(text: &str, env: &MapEnv) -> Config {
        let directory = tempfile::tempdir().unwrap();
        Config::load_with_env(at(&write_config(&directory, text)), env).unwrap()
    }

    fn failing_config(text: &str, env: &MapEnv) -> Error {
        let directory = tempfile::tempdir().unwrap();
        Config::load_with_env(at(&write_config(&directory, text)), env).unwrap_err()
    }

    /// One source of the API key, from highest to lowest precedence.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Layer {
        Flag,
        Env,
        EnvFile,
        Toml,
        TomlFile,
    }

    const LAYERS: [Layer; 5] = [
        Layer::Flag,
        Layer::Env,
        Layer::EnvFile,
        Layer::Toml,
        Layer::TomlFile,
    ];

    impl Layer {
        const fn is_file(self) -> bool {
            matches!(self, Self::EnvFile | Self::TomlFile)
        }

        const fn name(self) -> &'static str {
            match self {
                Self::Flag => "--api-key",
                Self::Env => env::API_KEY,
                Self::EnvFile => env::API_KEY_FILE,
                Self::Toml => "api_key",
                Self::TomlFile => "api_key_file",
            }
        }
    }

    /// The inputs of one load: the flag layer, the environment and the TOML text.
    #[derive(Default)]
    struct Layers {
        overrides: ConfigOverrides,
        env: MapEnv,
        toml: String,
    }

    impl Layers {
        /// Sets `layer` to `value`: the key itself, or a secret file path.
        fn set(mut self, layer: Layer, value: &str) -> Self {
            match layer {
                Layer::Flag => self.overrides.api_key = Some(SecretString::from(value)),
                Layer::Env | Layer::EnvFile => self.env = self.env.with(layer.name(), value),
                Layer::Toml | Layer::TomlFile => {
                    writeln!(self.toml, "{} = {value:?}", layer.name()).unwrap();
                }
            }
            self
        }

        fn load(self, directory: &tempfile::TempDir) -> Result<Config> {
            let path = write_config(directory, &self.toml);
            let overrides = ConfigOverrides {
                config_path: Some(path),
                ..self.overrides
            };
            Config::load_with_env(overrides, &self.env)
        }
    }

    /// Writes `contents` as a secret file and returns its path.
    fn secret_file(directory: &tempfile::TempDir, name: &str, contents: &str) -> String {
        let path = directory.path().join(name);
        std::fs::write(&path, contents).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn missing(directory: &tempfile::TempDir) -> String {
        directory
            .path()
            .join("missing-secret")
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn higher_api_key_layer_wins_without_opening_a_lower_secret_file() {
        for (index, &high) in LAYERS.iter().enumerate() {
            for &low in LAYERS.iter().skip(index + 1) {
                if (high, low) == (Layer::Toml, Layer::TomlFile) {
                    continue;
                }
                let directory = tempfile::tempdir().unwrap();
                let high_value = if high.is_file() {
                    secret_file(&directory, "high-secret", " high-key\n")
                } else {
                    "high-key".to_string()
                };
                let low_value = if low.is_file() {
                    missing(&directory)
                } else {
                    "low-key".to_string()
                };
                let config = Layers::default()
                    .set(high, &high_value)
                    .set(low, &low_value)
                    .load(&directory)
                    .unwrap_or_else(|error| panic!("{high:?} over {low:?}: {error:?}"));
                assert_eq!(
                    config.api_key.unwrap().expose_secret(),
                    "high-key",
                    "{high:?} over {low:?}"
                );
            }
        }
    }

    #[test]
    fn blank_winning_api_key_names_its_layer_instead_of_falling_through() {
        for layer in LAYERS {
            for blank in ["", " \t\n"] {
                let directory = tempfile::tempdir().unwrap();
                let value = if layer.is_file() {
                    secret_file(&directory, "blank-secret", blank)
                } else {
                    blank.to_string()
                };
                let mut layers = Layers::default().set(layer, &value);
                if layer != Layer::Toml && layer != Layer::TomlFile {
                    layers = layers.set(Layer::Toml, "valid-key");
                }
                if layer == Layer::Flag {
                    layers = layers.set(Layer::Env, "valid-key");
                }
                let error = layers.load(&directory).unwrap_err();
                let Error::Config(ConfigError::EmptyApiKey { layer: named }) = error else {
                    panic!("{layer:?} {blank:?}: {error:?}");
                };
                assert_eq!(named, layer.name(), "{blank:?}");
            }
        }
    }

    #[test]
    fn api_key_file_is_trimmed() {
        let directory = tempfile::tempdir().unwrap();
        let path = secret_file(&directory, "secret", "  secret-key\n\n");
        let config = Layers::default()
            .set(Layer::EnvFile, &path)
            .load(&directory)
            .unwrap();
        assert_eq!(config.api_key.unwrap().expose_secret(), "secret-key");
    }

    #[test]
    fn missing_secret_file_names_the_variable_and_the_path() {
        for layer in [Layer::EnvFile, Layer::TomlFile] {
            let directory = tempfile::tempdir().unwrap();
            let path = missing(&directory);
            let error = Layers::default()
                .set(layer, &path)
                .load(&directory)
                .unwrap_err();
            let message = format!("{:#}", DisplayChain(&error));
            let Error::Config(ConfigError::SecretFile {
                var,
                path: reported,
                source,
            }) = error
            else {
                panic!("{layer:?}: {error:?}");
            };
            assert_eq!(var, layer.name());
            assert_eq!(reported, PathBuf::from(&path));
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            assert!(message.contains(layer.name()), "{message}");
            assert!(message.contains(&path), "{message}");
        }
    }

    #[test]
    fn nonexistent_env_secret_file_is_a_secret_file_error() {
        let env = MapEnv::new().with("PROFILARR_API_KEY_FILE", "/nonexistent/k");
        let error = failing_config("", &env);
        let message = error.to_string();
        assert!(
            matches!(
                error,
                Error::Config(ConfigError::SecretFile {
                    var: "PROFILARR_API_KEY_FILE",
                    ..
                })
            ),
            "{error:?}"
        );
        assert!(message.contains("PROFILARR_API_KEY_FILE"), "{message}");
        assert!(message.contains("/nonexistent/k"), "{message}");
    }

    #[test]
    fn toml_value_and_file_conflict_errors() {
        let error = failing_config("api_key = 'a'\napi_key_file = 'b'", &MapEnv::new());
        assert!(
            matches!(error, Error::Config(ConfigError::ApiKeySourceConflict)),
            "{error:?}"
        );
    }

    /// Renders an error and its source chain the way `{:#}` chain printers do.
    struct DisplayChain<'a>(&'a Error);

    impl std::fmt::Display for DisplayChain<'_> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(formatter, "{}", self.0)?;
            let mut source = std::error::Error::source(self.0);
            while let Some(cause) = source {
                write!(formatter, ": {cause}")?;
                source = cause.source();
            }
            Ok(())
        }
    }

    #[test]
    fn parse_errors_on_the_api_key_line_name_the_place_but_never_the_value() {
        for text in [
            "base_url = \"http://localhost:6868\"\napi_key = 12345678\n",
            "base_url = \"http://localhost:6868\"\napi_key = 12345678 trailing\n",
            "base_url = \"http://localhost:6868\"\napi_key = \"12345678\n",
            "base_url = \"http://localhost:6868\"\napi_key = 12345678x\n",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let path = write_config(&directory, text);
            let error = Config::load_with_env(at(&path), &MapEnv::new()).unwrap_err();
            let rendered = format!("{:#}", DisplayChain(&error));
            let Error::Config(ConfigError::Parse {
                position: Some((line, _column)),
                ..
            }) = &error
            else {
                panic!("{text:?}: {error:?}");
            };
            assert_eq!(*line, 2, "{rendered}");
            assert!(rendered.contains(&path.display().to_string()), "{rendered}");
            assert!(rendered.contains("line 2"), "{rendered}");
            assert!(!rendered.contains("12345678"), "{rendered}");
            assert!(!error.public_message().contains("12345678"));
        }
    }

    #[test]
    fn type_error_reports_its_line_and_column() {
        let error = failing_config("[http]\n\ntimeout_secs = \"x\"\n", &MapEnv::new());
        let Error::Config(ConfigError::Parse { position, .. }) = error else {
            panic!("{error:?}");
        };
        assert_eq!(position, Some((3, 16)));
    }

    #[test]
    fn a_zero_timeout_in_the_file_is_an_error_with_its_place() {
        for key in ["timeout_secs", "transfer_timeout_secs"] {
            let error = failing_config(&format!("[http]\n{key} = 0\n"), &MapEnv::new());
            let Error::Config(ConfigError::Parse {
                position: Some((line, _column)),
                ..
            }) = error
            else {
                panic!("{key}: {error:?}");
            };
            assert_eq!(line, 2, "{key}");
        }
    }

    /// An environment holding `PROFILARR_*` variables that are not UTF-8.
    struct NotUnicode(&'static str);

    impl Env for NotUnicode {
        fn get(&self, _key: &str) -> Option<String> {
            None
        }

        fn is_not_unicode(&self, key: &str) -> bool {
            key == self.0
        }
    }

    #[test]
    fn a_config_path_variable_that_is_not_utf_8_is_an_error_unless_a_path_is_given() {
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(&directory, "");
        let env = NotUnicode(env::CONFIG);
        let error = Config::load_with_env(ConfigOverrides::default(), &env).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid PROFILARR_CONFIG: expected UTF-8 text"
        );
        Config::load_with_env(at(&path), &env).unwrap();
    }

    #[test]
    fn a_variable_that_is_not_utf_8_is_an_error_naming_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(&directory, "");
        for var in [
            env::BASE_URL,
            env::API_KEY,
            env::API_KEY_FILE,
            env::LOG_LEVEL,
            env::HTTP_TIMEOUT_SECS,
            env::HTTP_TRANSFER_TIMEOUT_SECS,
        ] {
            let error = Config::load_with_env(at(&path), &NotUnicode(var)).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("invalid {var}: expected UTF-8 text")
            );
        }
    }

    #[test]
    fn an_unknown_key_in_a_core_table_is_named_with_its_place() {
        for (text, key) in [
            ("[http]\ntimeout_sec = 5\n", "timeout_sec"),
            ("[log]\nlevels = \"debug\"\n", "levels"),
        ] {
            let message = failing_config(text, &MapEnv::new()).to_string();
            assert!(
                message.contains(&format!("line 2, column 1: unknown field `{key}`")),
                "{message}"
            );
        }
    }

    #[test]
    fn unknown_names_outside_the_core_tables_are_ignored() {
        let config = load(
            "basee_url = \"x\"\n[htp]\ntimeout_secs = 5\n[http]\ntimeout_secs = 7\n",
            &MapEnv::new(),
        );
        assert_eq!(config.http.timeout, Duration::from_secs(7));
    }

    #[test]
    fn line_and_column_count_characters_from_one() {
        let text = "a = 1\nbé = 2\n";
        assert_eq!(line_and_column(text, 0), (1, 1));
        assert_eq!(line_and_column(text, 6), (2, 1));
        assert_eq!(line_and_column(text, 10), (2, 4));
    }

    #[test]
    fn mask_quoted_values_masks_both_delimiters_and_an_unterminated_one() {
        assert_eq!(
            mask_quoted_values(r#"invalid type: string "SENTINEL", expected u16"#),
            r#"invalid type: string "********", expected u16"#
        );
        assert_eq!(
            mask_quoted_values("invalid type: integer `123456`, expected a string"),
            "invalid type: integer `********`, expected a string"
        );
        assert_eq!(
            mask_quoted_values(r#"invalid type: string "ab\"cd", expected u16"#),
            r#"invalid type: string "********", expected u16"#
        );
        assert_eq!(
            mask_quoted_values("invalid value: `secret, expected"),
            "invalid value: `********"
        );
    }

    #[test]
    fn invalid_timeout_env_names_the_variable_but_not_the_value() {
        for var in [env::HTTP_TIMEOUT_SECS, env::HTTP_TRANSFER_TIMEOUT_SECS] {
            for raw in ["abc", "-1", "1.5", "0"] {
                let error = failing_config("", &MapEnv::new().with(var, raw));
                let message = error.to_string();
                let Error::Config(ConfigError::InvalidEnv { var: reported, .. }) = &error else {
                    panic!("{var}={raw}: {error:?}");
                };
                assert_eq!(reported, var);
                assert_eq!(
                    message,
                    format!("invalid {var}: expected a whole number of seconds above zero")
                );
                assert!(!message.contains(raw), "{message}");
            }
        }
    }

    #[test]
    fn loaded_invalid_base_urls_are_structured() {
        for (raw, check) in [
            (
                ":bad",
                (|e| matches!(e, ConfigError::InvalidBaseUrl { .. })) as fn(&ConfigError) -> bool,
            ),
            ("ftp://example.com", |e| {
                matches!(e, ConfigError::BaseUrlNotHttp)
            }),
            ("http://user:pass@example.com", |e| {
                matches!(e, ConfigError::BaseUrlHasUserInfo)
            }),
        ] {
            let error = failing_config("", &MapEnv::new().with("PROFILARR_BASE_URL", raw));
            let Error::Config(config_error) = &error else {
                panic!("{raw}: {error:?}");
            };
            assert!(check(config_error), "{raw}: {error:?}");
        }
    }

    #[test]
    fn loaded_invalid_api_key_is_structured() {
        let config = load("", &MapEnv::new().with("PROFILARR_API_KEY", "invalid\nkey"));
        let error = crate::ProfilarrClient::from_config(&config).err().unwrap();
        assert!(matches!(
            error,
            Error::Config(ConfigError::InvalidApiKey { .. })
        ));
    }

    #[test]
    fn base_url_layers_follow_precedence() {
        let toml = "base_url = \"https://toml.example.test\"\n";
        assert_eq!(
            load(toml, &MapEnv::new()).base_url.as_str(),
            "https://toml.example.test/"
        );
        let env = MapEnv::new().with("PROFILARR_BASE_URL", "https://env.example.test");
        assert_eq!(
            load(toml, &env).base_url.as_str(),
            "https://env.example.test/"
        );
        let directory = tempfile::tempdir().unwrap();
        let overrides = ConfigOverrides {
            base_url: Some(BaseUrl::parse("https://cli.example.test").unwrap()),
            ..at(&write_config(&directory, toml))
        };
        assert_eq!(
            Config::load_with_env(overrides, &env)
                .unwrap()
                .base_url
                .as_str(),
            "https://cli.example.test/"
        );
    }

    #[test]
    fn invalid_base_url_in_an_overridden_layer_is_not_validated() {
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(&directory, "base_url = \"ftp://toml.example.test\"\n");
        let env = MapEnv::new().with("PROFILARR_BASE_URL", ":bad");
        let overrides = ConfigOverrides {
            base_url: Some(BaseUrl::parse("https://cli.example.test").unwrap()),
            ..at(&path)
        };
        let config = Config::load_with_env(overrides, &env).unwrap();
        assert_eq!(config.base_url.as_str(), "https://cli.example.test/");
    }

    #[test]
    fn log_level_env_beats_file() {
        let toml = "[log]\nlevel = \"warn\"\n";
        assert_eq!(
            load(toml, &MapEnv::new()).log.level.as_deref(),
            Some("warn")
        );
        let env = MapEnv::new().with("PROFILARR_LOG_LEVEL", "debug");
        assert_eq!(load(toml, &env).log.level.as_deref(), Some("debug"));
    }

    #[test]
    fn missing_explicit_config_file_errors_with_path() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("typo.toml");
        let err = Config::load_with_env(at(&missing), &MapEnv::new()).unwrap_err();
        assert!(matches!(
            &err,
            Error::Config(ConfigError::FileNotFound { var: None, .. })
        ));
        assert_eq!(
            err.to_string(),
            format!("config file {} does not exist", missing.display())
        );
    }

    #[test]
    fn load_reports_a_malformed_explicit_file_with_its_path() {
        // The parse fails before any environment variable is read, so the
        // process environment cannot change the outcome.
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(&directory, "[");
        let error = Config::load(at(&path)).unwrap_err();
        let Error::Config(ConfigError::Parse { path: reported, .. }) = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(reported, path);
    }

    #[test]
    fn missing_env_config_file_errors_with_path() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("typo.toml");
        let env = MapEnv::new().with("PROFILARR_CONFIG", missing.to_string_lossy().into_owned());
        let err = Config::load_with_env(ConfigOverrides::default(), &env).unwrap_err();
        assert!(matches!(
            &err,
            Error::Config(ConfigError::FileNotFound { .. })
        ));
        assert_eq!(
            err.to_string(),
            format!(
                "config file {} set by PROFILARR_CONFIG does not exist",
                missing.display()
            )
        );
    }

    fn load_default_location(path: PathBuf) -> Config {
        Config::load_resolved::<NoExtension>(
            Some((path, ConfigPathSource::Default)),
            ConfigOverrides::default(),
            &MapEnv::new(),
        )
        .unwrap()
        .0
    }

    #[test]
    fn missing_default_config_file_loads_defaults() {
        // The default location is injected so the test never reads the real home config.
        let directory = tempfile::tempdir().unwrap();
        let config = load_default_location(directory.path().join("config.toml"));
        assert_eq!(config.base_url.as_str(), "http://localhost:6868/");
        assert!(config.api_key.is_none());
    }

    #[test]
    fn explicit_config_path_under_a_regular_file_errors_with_path() {
        let directory = tempfile::tempdir().unwrap();
        let missing = write_config(&directory, "").join("x.toml");
        let err = Config::load_with_env(at(&missing), &MapEnv::new()).unwrap_err();
        assert!(matches!(
            &err,
            Error::Config(ConfigError::FileNotFound { .. })
        ));
        assert!(err.to_string().contains(&missing.display().to_string()));
    }

    #[test]
    fn default_config_path_under_a_regular_file_loads_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let config = load_default_location(write_config(&directory, "").join("config.toml"));
        assert_eq!(config.base_url.as_str(), "http://localhost:6868/");
    }

    /// Returns `home/.config/profilarr/config.toml`, the home-directory fallback.
    fn home_fallback(home: &Path) -> PathBuf {
        home.join(".config").join("profilarr").join("config.toml")
    }

    #[test]
    fn default_config_path_prefers_an_existing_file_in_the_config_dir() {
        let config_dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let platform = config_dir.path().join("profilarr").join("config.toml");
        std::fs::create_dir(config_dir.path().join("profilarr")).unwrap();
        std::fs::write(&platform, "").unwrap();
        assert_eq!(
            default_config_path(
                Some(config_dir.path().to_path_buf()),
                Some(home.path().to_path_buf()),
            ),
            Some(platform),
        );
    }

    #[test]
    fn default_config_path_falls_back_to_home_when_the_config_dir_has_no_file() {
        let config_dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let fallback = home_fallback(home.path());
        assert!(!fallback.exists());
        assert_eq!(
            default_config_path(
                Some(config_dir.path().to_path_buf()),
                Some(home.path().to_path_buf()),
            ),
            Some(fallback),
        );
    }

    #[test]
    fn default_config_path_without_a_config_dir_uses_the_home_fallback() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            default_config_path(None, Some(home.path().to_path_buf())),
            Some(home_fallback(home.path())),
        );
    }

    #[test]
    fn default_config_path_without_either_directory_is_none() {
        assert_eq!(default_config_path(None, None), None);
    }

    #[test]
    fn existing_default_config_file_is_read() {
        let directory = tempfile::tempdir().unwrap();
        let contents = "base_url = \"http://existing-default.test:6868\"\n";
        let path = write_config(&directory, contents);
        assert_eq!(
            read_resolved_config(Some((path.clone(), ConfigPathSource::Default))).unwrap(),
            Some((path, contents.to_string())),
        );
    }

    #[cfg(unix)]
    #[test]
    fn default_config_path_under_an_unreadable_directory_loads_defaults() {
        use std::os::unix::fs::PermissionsExt;

        // The default location is injected so the test never reads the real home config.
        let directory = tempfile::tempdir().unwrap();
        let locked = directory.path().join("profilarr");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let restore = || {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        if std::fs::read_dir(&locked).is_ok() {
            // Root ignores the mode, so the lookup cannot fail here.
            restore();
            return;
        }
        let loaded = Config::load_resolved::<NoExtension>(
            Some((locked.join("config.toml"), ConfigPathSource::Default)),
            ConfigOverrides::default(),
            &MapEnv::new(),
        );
        restore();
        let config = loaded.unwrap().0;
        assert_eq!(config.base_url.as_str(), "http://localhost:6868/");
    }

    #[test]
    fn unreadable_explicit_config_file_keeps_io_error() {
        let directory = tempfile::tempdir().unwrap();
        let err = Config::load_with_env(at(directory.path()), &MapEnv::new()).unwrap_err();
        assert!(
            matches!(err, Error::Config(ConfigError::Read { .. })),
            "got {err:?}"
        );
    }

    #[test]
    fn resolver_reports_where_the_path_came_from() {
        let env = MapEnv::new().with("PROFILARR_CONFIG", "/env/config.toml");
        assert_eq!(
            Config::resolve_config_path(Some(Path::new("/flag/config.toml")), &env),
            Some((
                PathBuf::from("/flag/config.toml"),
                ConfigPathSource::Explicit
            ))
        );
        assert_eq!(
            Config::resolve_config_path(None, &env),
            Some((PathBuf::from("/env/config.toml"), ConfigPathSource::Env))
        );
    }

    #[derive(Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    struct Extension {
        extension: Limits,
    }

    #[derive(Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    struct Limits {
        limit: u32,
    }

    #[test]
    fn extension_is_decoded_from_the_same_file_as_core_fields() {
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(
            &directory,
            "base_url = \"https://extension.example.test\"\n\n[extension]\nlimit = 7\n\n[http]\ntimeout_secs = 45\n",
        );
        let (config, extension): (Config, Extension) =
            Config::load_with_extension(at(&path), &MapEnv::new()).unwrap();
        assert_eq!(config.base_url.as_str(), "https://extension.example.test/");
        assert_eq!(config.http.timeout, Duration::from_secs(45));
        assert_eq!(
            extension,
            Extension {
                extension: Limits { limit: 7 }
            }
        );
    }

    #[test]
    fn extension_parse_error_names_the_config_path_and_line() {
        let directory = tempfile::tempdir().unwrap();
        let path = write_config(&directory, "[extension]\nlimit = \"many\"\n");
        let result: Result<(Config, Extension)> =
            Config::load_with_extension(at(&path), &MapEnv::new());
        let err = result.unwrap_err();
        let Error::Config(ConfigError::Parse {
            path: reported,
            position: Some((2, _column)),
            ..
        }) = err
        else {
            panic!("expected ConfigError::Parse, got {err:?}");
        };
        assert_eq!(reported, path);
    }

    #[test]
    fn missing_default_file_with_extension_yields_extension_default() {
        let directory = tempfile::tempdir().unwrap();
        let (config, extension) = Config::load_resolved::<Extension>(
            Some((
                directory.path().join("config.toml"),
                ConfigPathSource::Default,
            )),
            ConfigOverrides::default(),
            &MapEnv::new(),
        )
        .unwrap();
        assert_eq!(config.base_url.as_str(), "http://localhost:6868/");
        assert_eq!(extension, Extension::default());
    }

    fn load_http(file_contents: &str, env: &MapEnv) -> HttpConfig {
        load(file_contents, env).http
    }

    #[test]
    fn timeouts_default_to_thirty_seconds_and_five_minutes() {
        for http in [load_http("", &MapEnv::new()), Config::default().http] {
            assert_eq!(http.timeout, Duration::from_secs(30));
            assert_eq!(http.transfer_timeout, Duration::from_secs(300));
        }
    }

    const TIMEOUT_FILE: &str = "[http]\ntimeout_secs = 45\ntransfer_timeout_secs = 1200\n";

    #[test]
    fn timeouts_are_read_from_file_as_whole_seconds() {
        let http = load_http(TIMEOUT_FILE, &MapEnv::new());
        assert_eq!(http.timeout, Duration::from_secs(45));
        assert_eq!(http.transfer_timeout, Duration::from_mins(20));
    }

    #[test]
    fn timeout_env_beats_file_value() {
        let env = MapEnv::new()
            .with("PROFILARR_HTTP_TIMEOUT_SECS", "60")
            .with("PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS", "1800");
        let http = load_http(TIMEOUT_FILE, &env);
        assert_eq!(http.timeout, Duration::from_secs(60));
        assert_eq!(http.transfer_timeout, Duration::from_mins(30));
    }

    #[test]
    fn blank_timeout_env_keeps_file_value() {
        for blank in ["", " \t "] {
            let env = MapEnv::new()
                .with(env::HTTP_TIMEOUT_SECS, blank)
                .with(env::HTTP_TRANSFER_TIMEOUT_SECS, blank);
            let http = load_http(TIMEOUT_FILE, &env);
            assert_eq!(http.timeout, Duration::from_secs(45), "{blank:?}");
            assert_eq!(http.transfer_timeout, Duration::from_mins(20), "{blank:?}");
        }
    }

    #[test]
    fn example_config_loads_the_defaults() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config.toml.example");
        let config = Config::load_with_env(at(&example), &MapEnv::new()).unwrap();
        let defaults = Config::default();
        assert_eq!(config.base_url, defaults.base_url);
        assert_eq!(config.log.level, defaults.log.level);
        assert_eq!(config.http.timeout, defaults.http.timeout);
        assert_eq!(config.http.transfer_timeout, defaults.http.transfer_timeout);
        assert!(config.api_key.is_none());
    }

    #[test]
    fn timeout_env_is_trimmed() {
        let env = MapEnv::new().with("PROFILARR_HTTP_TIMEOUT_SECS", " 60\n");
        assert_eq!(load_http("", &env).timeout, Duration::from_secs(60));
    }
}
