//! The `profilarr` binary.

use std::io;
use std::process::ExitCode;

use clap_complete::CompleteEnv;

fn main() -> ExitCode {
    // A completion request is answered and exits here, before any runtime exists.
    CompleteEnv::with_factory(profilarr_cli::command).complete();
    profilarr_cli::run(
        std::env::args_os(),
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
        &mut io::stdin().lock(),
    )
}
