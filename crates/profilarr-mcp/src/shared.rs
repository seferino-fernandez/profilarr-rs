use clap::{Parser, Subcommand};
use clap_verbosity_flag::Verbosity;

use crate::commands::completions::CompletionShell;
use crate::config::ServerOverrides;

use profilarr_core::{BaseUrl, ConfigOverrides, SecretString};

/// CLI arguments for the MCP server.
#[derive(Parser)]
#[command(
    name = "profilarr-mcp",
    about = "MCP server exposing the Profilarr API",
    version
)]
pub(crate) struct Args {
    /// Optional subcommand. When omitted, the MCP server runs.
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Path to config.toml.
    #[arg(long, value_name = "PATH")]
    pub config: Option<std::path::PathBuf>,

    /// Logging verbosity. Default reports only errors; `-v` warn, `-vv` info,
    /// `-vvv` debug, `-vvvv` trace; `-q` silences output. When passed, overrides
    /// the configured `log.level`; `RUST_LOG` still overrides everything.
    #[command(flatten)]
    pub verbosity: Verbosity,

    /// Override the upstream base URL.
    #[arg(long)]
    pub base_url: Option<BaseUrl>,

    /// Override the API key.
    #[arg(long)]
    pub api_key: Option<String>,

    /// Restrict the server to read-only tools.
    #[arg(long)]
    pub read_only: bool,
}

/// Subcommands for the MCP server binary.
#[derive(Subcommand)]
pub(crate) enum Command {
    /// Generate a shell completion script (bash, elvish, fish, nushell,
    /// powershell, zsh).
    Completions {
        /// Shell to generate the completion script for.
        shell: CompletionShell,
    },
    /// Generate man pages for the server and all subcommands into `OUT_DIR`.
    Man {
        /// Directory to write the generated man pages into (created if missing).
        out_dir: std::path::PathBuf,
    },
}

impl Args {
    /// Returns the CLI flags as the loader's top layer.
    pub(crate) fn overrides(&self) -> ServerOverrides {
        ServerOverrides {
            core: ConfigOverrides {
                config_path: self.config.clone(),
                base_url: self.base_url.clone(),
                api_key: self.api_key.clone().map(SecretString::from),
            },
            read_only: self.read_only,
        }
    }
}
