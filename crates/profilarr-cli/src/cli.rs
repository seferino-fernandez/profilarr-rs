//! Declares the command-line grammar: the global options, the commands the
//! catalogue generates and the commands that need no server.

use std::path::PathBuf;

use clap::{ArgMatches, Args, FromArgMatches, Parser, Subcommand};
use clap_verbosity_flag::Verbosity;

use crate::catalogue::{self, Invocation};
use crate::commands::completions::CompletionShell;
use crate::connection::Connection;
use crate::output::OutputFormat;

#[derive(Parser)]
#[command(
    name = "profilarr",
    about = "Profilarr from the terminal",
    version,
    subcommand_required = true,
    arg_required_else_help = true
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,

    #[command(flatten)]
    pub(crate) globals: Globals,
}

/// The options every command accepts, before or after its name.
#[derive(Args)]
#[command(next_help_heading = "Global options")]
pub(crate) struct Globals {
    /// Output format.
    #[arg(short, long, global = true, default_value = "table")]
    pub(crate) output: OutputFormat,

    #[command(flatten)]
    pub(crate) connection: Connection,

    // The log level: errors by default, `-v` warn, `-vv` info, `-vvv` debug,
    // `-vvvv` trace; `-q` turns logs off, but a failure is still printed.
    // Without these flags, `PROFILARR_LOG_LEVEL` or `[log] level` applies.
    // `RUST_LOG` overrides all of them. Clap shows its own help for the flags.
    #[command(flatten)]
    pub(crate) verbosity: Verbosity,

    /// Run a destructive command without asking for confirmation.
    #[arg(short, long, global = true)]
    pub(crate) yes: bool,
}

/// Every top-level command.
pub(crate) enum Command {
    /// A command the catalogue declares.
    Operation(Box<dyn Invocation>),
    /// A command that needs no server.
    Local(Local),
}

#[derive(Subcommand)]
pub(crate) enum Local {
    /// Generate a shell completion script (bash, elvish, fish, nushell,
    /// powershell, zsh).
    Completions {
        /// Shell to generate the completion script for.
        shell: CompletionShell,
    },
    /// Generate man pages for the CLI and all subcommands into `DIR`.
    Man {
        /// Directory to write the generated man pages into (created if missing).
        #[arg(value_name = "DIR")]
        out_dir: PathBuf,
    },
}

impl FromArgMatches for Command {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
        match matches.subcommand_name() {
            Some(name) if Local::has_subcommand(name) => {
                Ok(Self::Local(Local::from_arg_matches(matches)?))
            }
            _ => Ok(Self::Operation(catalogue::invocation(matches)?)),
        }
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

impl Subcommand for Command {
    fn augment_subcommands(command: clap::Command) -> clap::Command {
        Local::augment_subcommands(catalogue::augment(command))
    }

    fn augment_subcommands_for_update(command: clap::Command) -> clap::Command {
        Self::augment_subcommands(command)
    }

    fn has_subcommand(name: &str) -> bool {
        catalogue::has_command(name) || Local::has_subcommand(name)
    }
}
