//! How the CLI shows an operation's redacted output as a table or CSV.
//!
//! A view is data, not a renderer, and only ever describes the redacted
//! JSON, never the typed result.

/// The default table and CSV presentation of an operation's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// One row per item of an array, or one row for an object, with one
    /// cell per column.
    Table(&'static [Column]),
    /// The whole output as JSON; it has no table form.
    Document,
}

/// One table column: where its cell comes from and its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    /// JSON Pointer to the cell's value within one row, such as `/name` or
    /// `/latestRun/status`.
    pub pointer: &'static str,
    /// The column header.
    pub label: &'static str,
}

impl Column {
    /// A column showing the value at `pointer` under `label`.
    pub const fn new(pointer: &'static str, label: &'static str) -> Self {
        Self { pointer, label }
    }
}
