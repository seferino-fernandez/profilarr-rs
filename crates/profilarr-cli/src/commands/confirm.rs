//! The gate every destructive command passes before it sends a request.
//!
//! The catalogue policy decides what is destructive. `--yes` skips the gate;
//! otherwise a terminal on stdin is asked on stderr, and without one the
//! command is refused, so a script never destroys anything it did not opt
//! into.

use std::io::{self, Read};

use crate::catalogue::Invocation;
use crate::error::CliError;
use crate::{Input, Output};

/// Lets `invocation` run, or says why it may not.
pub(crate) fn confirm(
    invocation: &dyn Invocation,
    yes: bool,
    stdin: &mut impl Input,
    err: &mut impl Output,
) -> Result<(), CliError> {
    if yes || invocation.policy().destructive != Some(true) {
        return Ok(());
    }
    let (group, leaf) = invocation.path();
    if !stdin.is_terminal() {
        return Err(CliError::usage(format!(
            "{group} {leaf} is destructive; pass --yes to run it without a terminal"
        )));
    }
    write!(
        err,
        "profilarr: {group} {leaf}: {} Proceed? [y/N] ",
        invocation.about()
    )
    .and_then(|()| err.flush())?;
    let answer = read_line(stdin)?;
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err(CliError::runtime("aborted"))
    }
}

/// The most bytes of an answer read; `yes` needs far fewer.
const LONGEST_ANSWER: usize = 64;

/// Reads up to the end of the first line, one byte at a time so nothing
/// after it is consumed, and at most [`LONGEST_ANSWER`] bytes.
fn read_line(stdin: &mut impl Read) -> io::Result<String> {
    let mut line = Vec::new();
    let mut byte = [0_u8; 1];
    for _ in 0..LONGEST_ANSWER {
        match stdin.read(&mut byte)? {
            0 => break,
            _ if byte == *b"\n" => break,
            _ => line.extend_from_slice(&byte),
        }
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}
