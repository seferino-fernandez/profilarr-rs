//! Owned command results and the one emitter that writes them.

use std::io::Write;
use std::process::ExitCode;

use anstream::{AutoStream, ColorChoice};
use profilarr_catalog::{Column, View};
use profilarr_core::ProfilarrClient;
use profilarr_core::redact::Redacted;
use serde::Serialize;
use serde_json::Value;

use crate::error::CliError;
use crate::output::{
    Look, OPERATION_HEADERS, OutputFormat, Receipt, operations, write_buffered, write_detail,
    write_json, write_list, write_record, write_table,
};

/// What a command produced: a body for stdout and whether the run failed.
pub(crate) struct Outcome {
    body: Body,
    failure: Option<CliError>,
}

enum Body {
    List(Redacted<Value>, &'static [Column]),
    Detail(Redacted<Value>, &'static [Column]),
    Document(Redacted<Value>),
    Receipt(Receipt),
    Bytes(Vec<u8>),
    Empty,
}

impl Outcome {
    /// The redacted `value` in `view`: a list when it is an array, otherwise
    /// one resource, shown as a card in tables and one row in CSV; a
    /// document view shows an OpenAPI document's operations.
    pub(crate) fn shown(
        client: &ProfilarrClient,
        value: &impl Serialize,
        view: View,
    ) -> Result<Self, CliError> {
        let redacted = Redacted::with_client(value, client)?.erase();
        let body = match view {
            View::Document => Body::Document(redacted),
            View::Table(columns) if redacted.as_value().is_array() => Body::List(redacted, columns),
            View::Table(columns) => Body::Detail(redacted, columns),
        };
        Ok(Self::from_body(body))
    }

    /// A write's receipt.
    pub(crate) fn receipt(receipt: Receipt) -> Self {
        Self::from_body(Body::Receipt(receipt))
    }

    /// Bytes written to stdout as they are.
    pub(crate) fn bytes(bytes: Vec<u8>) -> Self {
        Self::from_body(Body::Bytes(bytes))
    }

    /// Nothing for stdout.
    pub(crate) const fn empty() -> Self {
        Self::from_body(Body::Empty)
    }

    /// Keeps the body but makes the run fail with `error` once it is written.
    pub(crate) fn failing(mut self, error: CliError) -> Self {
        self.failure = Some(error);
        self
    }

    const fn from_body(body: Body) -> Self {
        Self {
            body,
            failure: None,
        }
    }

    fn write(&self, out: &mut dyn Write, format: OutputFormat, look: Look) -> std::io::Result<()> {
        if let Body::Bytes(bytes) = &self.body {
            return out.write_all(bytes);
        }
        if format != OutputFormat::Table {
            return self.render(out, format, look);
        }
        // Tables are the only styled output; anstream strips the styling
        // when colour is off, whatever produced it.
        let choice = if look.colour {
            ColorChoice::AlwaysAnsi
        } else {
            ColorChoice::Never
        };
        let mut table = AutoStream::new(Vec::new(), choice);
        self.render(&mut table, format, look)?;
        out.write_all(&table.into_inner())
    }

    fn render(&self, out: &mut dyn Write, format: OutputFormat, look: Look) -> std::io::Result<()> {
        match &self.body {
            Body::List(value, columns) => write_list(out, value.as_value(), columns, format, look),
            Body::Detail(value, columns) => {
                write_detail(out, value.as_value(), columns, format, look)
            }
            Body::Document(document) => match format {
                OutputFormat::Json => write_json(out, document),
                OutputFormat::Csv => {
                    write_record(out, OPERATION_HEADERS)?;
                    for row in operations(document.as_value()) {
                        write_record(out, row.iter().map(String::as_str))?;
                    }
                    Ok(())
                }
                OutputFormat::Table => write_table(
                    out,
                    &OPERATION_HEADERS,
                    operations(document.as_value()),
                    look,
                ),
            },
            Body::Receipt(receipt) => receipt.write(out, format, look),
            Body::Bytes(bytes) => out.write_all(bytes),
            Body::Empty => Ok(()),
        }
    }
}

/// Writes `outcome` to `out`, then any failure to `err`, and returns the exit
/// code.
///
/// Stdout is complete and flushed before anything reaches stderr. A broken
/// pipe ends the output successfully; any other write error fails the run.
pub(crate) fn emit(
    outcome: &Outcome,
    format: OutputFormat,
    look: Look,
    out: &mut impl Write,
    err: &mut impl Write,
) -> ExitCode {
    if let Err(error) = write_buffered(out, |writer| outcome.write(writer, format, look)) {
        return report(err, &CliError::from(error));
    }
    match &outcome.failure {
        Some(error) => report(err, error),
        None => ExitCode::SUCCESS,
    }
}

/// Writes `profilarr: <error>` and returns the error's exit code.
pub(crate) fn report(err: &mut impl Write, error: &CliError) -> ExitCode {
    // Stderr is the last channel; a failure to write it cannot be reported.
    if let Err(_unreported) = writeln!(err, "profilarr: {error}") {}
    error.exit_code()
}
