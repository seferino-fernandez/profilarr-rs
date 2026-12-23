//! Lists and single resources from redacted JSON, in every format.

use std::io::{self, Write};

use profilarr_catalog::Column;
use serde_json::Value;

use super::card::write_card;
use super::cell::{Medium, cell};
use super::csv::write_record;
use super::json::write_json;
use super::table::write_table;
use super::{Look, OutputFormat};

/// Writes a list: a JSON array, a table, or CSV streamed one row at a time.
///
/// A `value` that is not an array is one row.
pub(crate) fn write_list(
    out: &mut dyn Write,
    value: &Value,
    columns: &[Column],
    format: OutputFormat,
    look: Look,
) -> io::Result<()> {
    let items = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    match format {
        OutputFormat::Json => write_json(out, value),
        OutputFormat::Csv => {
            write_record(out, columns.iter().map(|column| column.label))?;
            for item in items {
                let row = row(item, columns, Medium::Csv);
                write_record(out, row.iter().map(String::as_str))?;
            }
            Ok(())
        }
        OutputFormat::Table => {
            let headers: Vec<&str> = columns.iter().map(|column| column.label).collect();
            let rows = items
                .iter()
                .map(|item| row(item, columns, Medium::Table))
                .collect();
            write_table(out, &headers, rows, look)
        }
    }
}

/// Writes one resource: JSON, a card, or one CSV row.
pub(crate) fn write_detail(
    out: &mut dyn Write,
    value: &Value,
    columns: &[Column],
    format: OutputFormat,
    look: Look,
) -> io::Result<()> {
    match format {
        OutputFormat::Table => write_card(out, value, columns, look),
        OutputFormat::Json | OutputFormat::Csv => write_list(out, value, columns, format, look),
    }
}

fn row(item: &Value, columns: &[Column], medium: Medium) -> Vec<String> {
    columns
        .iter()
        .map(|column| cell(item.pointer(column.pointer), medium))
        .collect()
}

#[cfg(test)]
mod tests {
    use profilarr_catalog::Column;
    use serde_json::{Value, json};

    use super::{write_detail, write_list};
    use crate::output::{OutputFormat, PLAIN};

    const COLUMNS: [Column; 2] = [Column::new("/name", "Name"), Column::new("/on", "On")];

    fn list(value: &Value, format: OutputFormat) -> String {
        let mut out = Vec::new();
        write_list(&mut out, value, &COLUMNS, format, PLAIN).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn csv_has_a_header_and_one_row_per_item() {
        let value = json!([{"name": "a\rb", "on": true}, {"name": "c"}]);
        assert_eq!(
            list(&value, OutputFormat::Csv),
            "Name,On\n\"a\rb\",true\nc,\n"
        );
        assert_eq!(list(&json!([]), OutputFormat::Csv), "Name,On\n");
    }

    #[test]
    fn tables_say_yes_and_no_and_json_keeps_booleans() {
        let value = json!([{"name": "a", "on": false}]);
        assert_eq!(
            list(&value, OutputFormat::Table),
            "+------+----+\n| Name | On |\n+===========+\n| a    | No |\n+------+----+\n"
        );
        assert_eq!(
            list(&value, OutputFormat::Json),
            "[\n  {\n    \"name\": \"a\",\n    \"on\": false\n  }\n]\n"
        );
    }

    #[test]
    fn a_detail_is_one_csv_row_and_a_card_in_tables() {
        let value = json!({"name": "a", "on": true});
        let mut csv = Vec::new();
        write_detail(&mut csv, &value, &COLUMNS, OutputFormat::Csv, PLAIN).unwrap();
        assert_eq!(csv, b"Name,On\na,true\n");
        let mut card = Vec::new();
        write_detail(&mut card, &value, &COLUMNS, OutputFormat::Table, PLAIN).unwrap();
        assert_eq!(card, b"Name  a\nOn    Yes\n");
    }
}
