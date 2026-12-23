//! Pretty-printed JSON.

use std::io::{self, Write};

use serde::Serialize;

/// Writes `value` as pretty-printed JSON and a line ending.
pub(crate) fn write_json(mut out: &mut dyn Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut out, value).map_err(|error| {
        if error.is_io() {
            io::Error::from(error)
        } else {
            // A data error's message can quote the value.
            io::Error::other("the result could not be serialized for output")
        }
    })?;
    out.write_all(b"\n")
}
