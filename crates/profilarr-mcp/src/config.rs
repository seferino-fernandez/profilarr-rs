//! Server configuration: core client config + MCP-specific settings.
//!
//! [`ServerConfig`] embeds the core [`Config`] and adds an [`McpConfig`] for
//! the MCP server's tool behaviour. Both are loaded from the same
//! `config.toml`: core fields at the top level, MCP fields under `[mcp]`.
//! Environment overrides use the `PROFILARR_MCP_*` prefix. CLI flags arrive as
//! [`ServerOverrides`], the top layer above all of these.

use std::str::FromStr;

use profilarr_core::env::{Env, SystemEnv, env_parse, env_parse_bool};
use profilarr_core::{Config, ConfigOverrides};
use serde::Deserialize;

const ENV_MCP_MAX_RESPONSE_BYTES: &str = "PROFILARR_MCP_MAX_RESPONSE_BYTES";
const ENV_MCP_READ_ONLY: &str = "PROFILARR_MCP_READ_ONLY";
const ENV_MCP_CONFIRM_DESTRUCTIVE: &str = "PROFILARR_MCP_CONFIRM_DESTRUCTIVE";

/// Default cap on the serialized size of a whole tool result: 64 KiB. A
/// larger result crowds an agent's context, so the agent is told to narrow
/// the call instead.
const DEFAULT_MAX_RESPONSE_BYTES: usize = 65_536;

/// When destructive tools ask the client for confirmation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfirmDestructive {
    /// Confirm when the client can elicit, otherwise run.
    #[default]
    Auto,
    /// Confirm when the client can elicit, otherwise refuse.
    Require,
    /// Never confirm.
    Off,
}

/// Every spelling of a [`ConfirmDestructive`], as an error names them.
const CONFIRM_MODES: &str = "one of auto, require, off";

/// The error of parsing a [`ConfirmDestructive`] from any other text. It does
/// not repeat the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("expected {CONFIRM_MODES}")]
pub struct ParseConfirmDestructiveError;

impl FromStr for ConfirmDestructive {
    type Err = ParseConfirmDestructiveError;

    /// Parses `auto`, `require` or `off`, in any case.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "require" => Ok(Self::Require),
            "off" => Ok(Self::Off),
            _ => Err(ParseConfirmDestructiveError),
        }
    }
}

/// MCP-server-specific settings: the `[mcp]` table, in which an unknown key
/// is an error.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpConfig {
    /// Maximum size in bytes of a whole serialized tool result. A larger
    /// successful result becomes a `response_too_large` tool error.
    /// Defaults to 64 KiB.
    pub max_response_bytes: usize,
    /// When destructive tools ask the client for confirmation.
    pub confirm_destructive: ConfirmDestructive,
    /// Restrict discovery and calls to read-only tools.
    pub read_only: bool,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            confirm_destructive: ConfirmDestructive::default(),
            read_only: false,
        }
    }
}

/// CLI overrides applied above file and environment settings.
#[derive(Debug, Clone, Default)]
pub(crate) struct ServerOverrides {
    /// Upstream API client overrides.
    pub core: ConfigOverrides,
    /// Enable read-only mode; an absent flag preserves lower layers.
    pub read_only: bool,
}

/// Full server configuration.
#[derive(Debug, Clone, Default)]
pub(crate) struct ServerConfig {
    /// Upstream API client config.
    pub core: Config,
    /// MCP server settings.
    pub mcp: McpConfig,
}

/// On-disk extension holding the `[mcp]` table. [`Config::load_with_extension`]
/// parses it from the same file as the core fields, in one pass.
#[derive(Debug, Default, Deserialize)]
struct McpConfigFile {
    #[serde(default)]
    mcp: McpConfig,
}

impl ServerConfig {
    /// Loads core config + `[mcp]` from the configuration file, then env, then
    /// `overrides`.
    ///
    /// A file named by `overrides.core.config_path` or `PROFILARR_CONFIG` must
    /// exist, as in [`Config::load`]; a missing file at a default location
    /// means defaults.
    ///
    /// Reads environment variables from the real process environment via
    /// [`SystemEnv`]. For test injection, see [`ServerConfig::load_with_env`].
    pub(crate) fn load(overrides: ServerOverrides) -> profilarr_core::Result<Self> {
        Self::load_with_env(overrides, &SystemEnv)
    }

    /// Like [`ServerConfig::load`], but reads env vars from the given [`Env`].
    pub(crate) fn load_with_env(
        overrides: ServerOverrides,
        env: &impl Env,
    ) -> profilarr_core::Result<Self> {
        let (core, file): (Config, McpConfigFile) =
            Config::load_with_extension(overrides.core, env)?;
        let mut mcp = file.mcp;

        apply_mcp_env(&mut mcp, env)?;
        if overrides.read_only {
            mcp.read_only = true;
        }
        Ok(Self { core, mcp })
    }
}

fn apply_mcp_env(mcp: &mut McpConfig, env: &impl Env) -> profilarr_core::Result<()> {
    if let Some(val) = env_parse::<u64>(env, ENV_MCP_MAX_RESPONSE_BYTES, "a whole number of bytes")?
    {
        // Saturates rather than truncates on 32-bit targets, where a cap above
        // `usize::MAX` is effectively unbounded.
        mcp.max_response_bytes = usize::try_from(val).unwrap_or(usize::MAX);
    }
    if let Some(val) = env_parse(env, ENV_MCP_CONFIRM_DESTRUCTIVE, CONFIRM_MODES)? {
        mcp.confirm_destructive = val;
    }
    if let Some(val) = env_parse_bool(env, ENV_MCP_READ_ONLY)? {
        mcp.read_only = val;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use profilarr_core::env::MapEnv;
    use profilarr_core::{ExposeSecret, SecretString};
    use std::fmt::Write as _;
    use std::fs;

    fn expose_secret_opt(secret: Option<&SecretString>) -> Option<&str> {
        secret.map(ExposeSecret::expose_secret)
    }

    fn isolated_env() -> (tempfile::TempDir, MapEnv) {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("config.toml");
        fs::write(&config, "").unwrap();
        let env = MapEnv::new().with("PROFILARR_CONFIG", config.to_string_lossy().into_owned());
        (directory, env)
    }

    #[test]
    fn invalid_mcp_value_fails_with_config_file_path() {
        let (directory, env) = env_with_toml("[mcp]\nmax_response_bytes = \"x\"\n");
        let path = directory.path().join("config.toml");
        let err = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap_err();
        let profilarr_core::Error::Config(profilarr_core::ConfigError::Parse {
            path: reported,
            ..
        }) = &err
        else {
            panic!("expected ConfigError::Parse, got {err:?}");
        };
        assert_eq!(reported, &path);
    }

    #[test]
    fn invalid_mcp_value_reports_its_line_and_column() {
        let (_directory, env) =
            env_with_toml("[mcp]\nread_only = false\nmax_response_bytes = \"x\"\n");
        let err = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap_err();
        let rendered = err.to_string();
        assert!(rendered.contains("line 3, column 22"), "{rendered}");
        assert!(
            rendered.ends_with(r#"invalid type: string "********", expected usize"#),
            "{rendered}"
        );
    }

    #[test]
    fn an_unknown_mcp_key_is_named_with_its_place() {
        for key in ["readonly", "confirm"] {
            let (_directory, env) = env_with_toml(&format!("[mcp]\n{key} = true\n"));
            let message = ServerConfig::load_with_env(ServerOverrides::default(), &env)
                .unwrap_err()
                .to_string();
            assert!(
                message.contains(&format!("line 2, column 1: unknown field `{key}`")),
                "{message}"
            );
        }
    }

    #[test]
    fn mcp_config_from_toml() {
        let toml_str = r#"
[mcp]
max_response_bytes = 2048
confirm_destructive = "require"
"#;
        let parsed: McpConfigFile = toml::from_str(toml_str).unwrap();
        assert_eq!(parsed.mcp.max_response_bytes, 2048);
        assert_eq!(parsed.mcp.confirm_destructive, ConfirmDestructive::Require);
    }

    const NUMERIC_ENV_VARS: [&str; 1] = [ENV_MCP_MAX_RESPONSE_BYTES];

    /// Reads the setting a bool env var writes.
    type BoolSetting = fn(&McpConfig) -> bool;

    /// Each bool env var paired with its TOML key and the setting it writes.
    const BOOL_ENV_VARS: [(&str, &str, BoolSetting); 1] =
        [(ENV_MCP_READ_ONLY, "read_only", |mcp| mcp.read_only)];

    #[test]
    fn invalid_numeric_env_fails_naming_variable_but_not_value() {
        for var in NUMERIC_ENV_VARS {
            for raw in ["abc", "-1", "1.5"] {
                let (_directory, env) = isolated_env();
                let env = env.with(var, raw);
                let err =
                    ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap_err();
                let message = err.to_string();
                assert_eq!(
                    message,
                    format!("invalid {var}: expected a whole number of bytes"),
                    "{var}={raw}"
                );
            }
        }
    }

    #[test]
    fn invalid_bool_env_fails_naming_variable_but_not_value() {
        for (var, _, _) in BOOL_ENV_VARS {
            let (_directory, env) = isolated_env();
            let env = env.with(var, "maybe");
            let err = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap_err();
            let message = err.to_string();
            assert!(
                message.starts_with(&format!("invalid {var}: ")),
                "{message}"
            );
            assert!(!message.contains("maybe"), "{message}");
        }
    }

    #[test]
    fn bool_env_accepts_every_spelling_trimmed_and_in_any_case() {
        let spellings = [
            (" 1 ", true),
            ("TRUE", true),
            ("\tYes", true),
            ("oN\n", true),
            (" 0\t", false),
            ("False ", false),
            (" nO", false),
            ("OFF", false),
        ];
        for (var, _, setting) in BOOL_ENV_VARS {
            for (raw, expected) in spellings {
                let (_directory, env) = isolated_env();
                let env = env.with(var, raw);
                let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
                assert_eq!(setting(&config.mcp), expected, "{var}={raw:?}");
            }
        }
    }

    #[test]
    fn numeric_env_is_trimmed() {
        let (_directory, env) = isolated_env();
        let env = env.with(ENV_MCP_MAX_RESPONSE_BYTES, "\t4096 ");
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert_eq!(config.mcp.max_response_bytes, 4096);
    }

    #[test]
    fn blank_env_keeps_toml_values() {
        let defaults = McpConfig::default();
        let mut toml =
            String::from("[mcp]\nmax_response_bytes = 2048\nconfirm_destructive = \"off\"\n");
        for (_, key, setting) in BOOL_ENV_VARS {
            writeln!(toml, "{key} = {}", !setting(&defaults)).unwrap();
        }
        for blank in ["", " \t "] {
            let (_directory, env) = env_with_toml(&toml);
            let env = NUMERIC_ENV_VARS
                .into_iter()
                .chain(BOOL_ENV_VARS.map(|(var, _, _)| var))
                .chain([ENV_MCP_CONFIRM_DESTRUCTIVE])
                .fold(env, |env, var| env.with(var, blank));
            let mcp = ServerConfig::load_with_env(ServerOverrides::default(), &env)
                .unwrap()
                .mcp;
            assert_eq!(mcp.max_response_bytes, 2048, "{blank:?}");
            assert_eq!(
                mcp.confirm_destructive,
                ConfirmDestructive::Off,
                "{blank:?}"
            );
            for (var, _, setting) in BOOL_ENV_VARS {
                assert_eq!(setting(&mcp), !setting(&defaults), "{var}={blank:?}");
            }
        }
    }

    #[test]
    fn max_response_bytes_defaults_to_64_kib() {
        let config = ServerConfig::default();
        assert_eq!(config.mcp.max_response_bytes, 65_536);
    }

    #[test]
    fn max_response_bytes_env_override_applies() {
        let (_directory, env) = isolated_env();
        let env = env.with("PROFILARR_MCP_MAX_RESPONSE_BYTES", "4096");
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert_eq!(config.mcp.max_response_bytes, 4096);
    }

    #[test]
    fn confirm_destructive_defaults_to_auto() {
        let (_directory, env) = isolated_env();
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert_eq!(config.mcp.confirm_destructive, ConfirmDestructive::Auto);
    }

    #[test]
    fn confirm_destructive_env_accepts_each_mode_trimmed_and_in_any_case() {
        for (raw, expected) in [
            (" AUTO ", ConfirmDestructive::Auto),
            ("Require", ConfirmDestructive::Require),
            ("off\n", ConfirmDestructive::Off),
        ] {
            let (_directory, env) = env_with_toml("[mcp]\nconfirm_destructive = \"require\"\n");
            let env = env.with(ENV_MCP_CONFIRM_DESTRUCTIVE, raw);
            let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
            assert_eq!(config.mcp.confirm_destructive, expected, "{raw:?}");
        }
    }

    #[test]
    fn an_unknown_confirm_destructive_mode_is_refused_with_the_known_ones() {
        let error = "sometimes".parse::<ConfirmDestructive>().unwrap_err();
        assert_eq!(error.to_string(), "expected one of auto, require, off");
    }

    #[test]
    fn invalid_confirm_destructive_env_names_the_modes_but_not_the_value() {
        let (_directory, env) = isolated_env();
        let env = env.with(ENV_MCP_CONFIRM_DESTRUCTIVE, "true");
        let err = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid PROFILARR_MCP_CONFIRM_DESTRUCTIVE: expected one of auto, require, off"
        );
    }

    #[test]
    fn an_unknown_confirm_destructive_mode_in_toml_fails() {
        let (_directory, env) = env_with_toml("[mcp]\nconfirm_destructive = \"sometimes\"\n");
        let message = ServerConfig::load_with_env(ServerOverrides::default(), &env)
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("line 2, column 23: unknown variant"),
            "{message}"
        );
    }

    /// Writes `toml` as the config file and returns an env pointing at it,
    /// with the temp directory that holds it.
    fn env_with_toml(toml: &str) -> (tempfile::TempDir, MapEnv) {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("config.toml");
        fs::write(&config, toml).unwrap();
        let env = MapEnv::new().with("PROFILARR_CONFIG", config.to_string_lossy().into_owned());
        (directory, env)
    }

    fn missing_file(directory: &tempfile::TempDir) -> String {
        directory
            .path()
            .join("missing-secret")
            .to_string_lossy()
            .into_owned()
    }

    /// Parses `flags` as the server's command line and returns its overrides.
    fn cli_overrides(flags: &[&str]) -> ServerOverrides {
        use clap::Parser;

        let argv = std::iter::once("profilarr-mcp").chain(flags.iter().copied());
        crate::shared::Args::try_parse_from(argv)
            .unwrap()
            .overrides()
    }

    #[test]
    fn read_only_defaults_to_false() {
        let (_directory, env) = isolated_env();
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert!(!config.mcp.read_only);
    }

    #[test]
    fn read_only_toml_beats_default() {
        let (directory, env) = isolated_env();
        fs::write(
            directory.path().join("config.toml"),
            "[mcp]\nread_only = true\n",
        )
        .unwrap();
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert!(config.mcp.read_only);
    }

    #[test]
    fn read_only_env_beats_toml() {
        let (directory, env) = isolated_env();
        fs::write(
            directory.path().join("config.toml"),
            "[mcp]\nread_only = false\n",
        )
        .unwrap();
        let env = env.with(ENV_MCP_READ_ONLY, "true");
        let config = ServerConfig::load_with_env(ServerOverrides::default(), &env).unwrap();
        assert!(config.mcp.read_only);
    }

    #[test]
    fn read_only_flag_beats_env_false() {
        let (_directory, env) = isolated_env();
        let env = env.with(ENV_MCP_READ_ONLY, "false");
        let overrides = cli_overrides(&["--read-only"]);
        let config = ServerConfig::load_with_env(overrides, &env).unwrap();
        assert!(config.mcp.read_only);
    }

    #[test]
    fn cli_api_key_wins_without_reading_env_api_key_file() {
        let (directory, env) = isolated_env();
        let env = env.with("PROFILARR_API_KEY_FILE", missing_file(&directory));
        let overrides = cli_overrides(&["--api-key", "cli-key"]);
        let config = ServerConfig::load_with_env(overrides, &env).unwrap();
        assert_eq!(
            expose_secret_opt(config.core.api_key.as_ref()),
            Some("cli-key")
        );
    }

    #[test]
    fn cli_base_url_beats_env_and_toml_base_url() {
        let (_directory, env) = env_with_toml("base_url = \"https://toml.example.test\"\n");
        let env = env.with("PROFILARR_BASE_URL", "https://env.example.test");
        let overrides = cli_overrides(&["--base-url", "https://cli.example.test"]);
        let config = ServerConfig::load_with_env(overrides, &env).unwrap();
        assert_eq!(config.core.base_url.as_str(), "https://cli.example.test/");
    }
}
