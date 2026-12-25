//! `profilarr-mcp man`: generate man pages for the server and all subcommands.

use std::fs;
use std::path::Path;

use anyhow::Context as _;
use clap::Command;

/// Generates man pages for `cmd` and all subcommands into `out_dir`, creating
/// the directory if it does not exist.
///
/// Needs no config, so this can run before the server loads any configuration.
pub(crate) fn run(cmd: Command, out_dir: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(out_dir)
        .and_then(|()| clap_mangen::generate_to(cmd, out_dir))
        .with_context(|| format!("could not write man pages to {}", out_dir.display()))
}
