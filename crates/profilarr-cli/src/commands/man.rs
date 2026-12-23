//! Generate man pages for a binary and all its subcommands.

use std::fs;
use std::path::Path;

use clap::Command;

/// Generates man pages for `cmd` and all subcommands into `out_dir`, creating
/// the directory if it does not exist.
///
/// Needs no config, so this can run before any configuration is loaded.
pub(crate) fn run(cmd: Command, out_dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(out_dir)?;
    clap_mangen::generate_to(cmd, out_dir)?;
    Ok(())
}
