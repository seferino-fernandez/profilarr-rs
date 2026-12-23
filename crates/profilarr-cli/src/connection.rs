//! CLI connection flags and configuration loading.

use std::path::PathBuf;

use clap::Args;
use profilarr_core::env::{self, Env};
use profilarr_core::{BaseUrl, Config, ConfigOverrides, SecretString};

/// Connection settings supplied on the command line.
///
/// The help names each variable, but core reads them, so a flag and its
/// variable resolve the same way the MCP server's do.
#[derive(Args)]
pub(crate) struct Connection {
    #[arg(
        long,
        global = true,
        help = format!("Path to config.toml [env: {}]", env::CONFIG)
    )]
    config: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        help = format!("Override the upstream base URL [env: {}]", env::BASE_URL)
    )]
    base_url: Option<BaseUrl>,

    #[arg(
        long,
        global = true,
        help = format!("Override the API key [env: {}]", env::API_KEY),
        long_help = format!(
            "Override the API key [env: {}]\n\n\
             Prefer the variable or config: a key on the command line shows in \
             process listings such as `ps`.",
            env::API_KEY
        )
    )]
    api_key: Option<String>,
}

impl Connection {
    /// Loads configuration with the CLI flags as its top layer, reading
    /// environment variables from `env`.
    pub(crate) fn config(&self, env: &impl Env) -> profilarr_core::Result<Config> {
        let overrides = ConfigOverrides {
            config_path: self.config.clone(),
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone().map(SecretString::from),
        };
        Config::load_with_env(overrides, env)
    }
}
