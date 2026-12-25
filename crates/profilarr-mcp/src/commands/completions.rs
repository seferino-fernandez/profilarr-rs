//! `profilarr-mcp completions`: generate a shell completion script file.

use std::io::{self, ErrorKind, Write};

use clap::{Command, ValueEnum};
use clap_complete::{Shell, generate};
use clap_complete_nushell::Nushell;

/// Shells a completion script file can be generated for.
///
/// Extends `clap_complete`'s built-in [`Shell`] set with Nushell (via
/// `clap_complete_nushell`), which `clap_complete` does not ship.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum CompletionShell {
    Bash,
    Elvish,
    Fish,
    Nushell,
    #[value(name = "powershell")]
    PowerShell,
    Zsh,
}

impl CompletionShell {
    /// The shell in `clap_complete`'s own set, which lacks Nushell.
    fn built_in(self) -> Option<Shell> {
        match self {
            Self::Bash => Some(Shell::Bash),
            Self::Elvish => Some(Shell::Elvish),
            Self::Fish => Some(Shell::Fish),
            Self::Nushell => None,
            Self::PowerShell => Some(Shell::PowerShell),
            Self::Zsh => Some(Shell::Zsh),
        }
    }
}

/// Writes a shell completion script file for `cmd` to `out`.
///
/// Static completion scripts need no config, so this can run before the server
/// loads any configuration. A reader that is gone has all it asked for, so a
/// broken pipe is a success.
pub(crate) fn run(shell: CompletionShell, cmd: Command, out: &mut impl Write) -> io::Result<()> {
    match out
        .write_all(&script(shell, cmd))
        .and_then(|()| out.flush())
    {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        written => written,
    }
}

/// The script, built in memory because `clap_complete` panics on a writer
/// that fails.
fn script(shell: CompletionShell, mut cmd: Command) -> Vec<u8> {
    let name = cmd.get_name().to_string();
    let mut out = Vec::new();
    match shell.built_in() {
        Some(built_in) => generate(built_in, &mut cmd, name, &mut out),
        None => generate(Nushell, &mut cmd, name, &mut out),
    }
    out
}
