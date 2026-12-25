//! Renders command results as tables, cards, JSON and CSV.

mod buffered;
mod card;
mod cell;
mod csv;
mod document;
mod format;
mod json;
#[cfg(test)]
mod plain;
mod receipt;
mod table;
mod view;

pub(crate) use buffered::write_buffered;
pub(crate) use csv::write_record;
pub(crate) use document::{HEADERS as OPERATION_HEADERS, operations};
pub(crate) use format::{Look, OutputFormat, TableWidth, colour};
pub(crate) use json::write_json;
#[cfg(test)]
pub(crate) use plain::PLAIN;
pub(crate) use receipt::{Noun, Receipt};
pub(crate) use table::write_table;
pub(crate) use view::{write_detail, write_list};
