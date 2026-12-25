//! The text of one table or CSV cell, taken from JSON.

use anstream::adapter::strip_str;
use serde_json::Value;

/// Which format a cell is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Medium {
    /// A human-readable table or card: booleans read `Yes` and `No`.
    Table,
    /// CSV: booleans stay `true` and `false` for scripts.
    Csv,
}

/// The text of `value` in `medium`; blank when it is absent or `null`.
///
/// An array of plain values is joined with `, `. A nested object, or an
/// array holding one, is counted instead of being shown as JSON.
pub(crate) fn cell(value: Option<&Value>, medium: Medium) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Bool(flag)) => boolean(*flag, medium).to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) if items.iter().all(is_plain) => items
            .iter()
            .map(|item| cell(Some(item), medium))
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Array(items)) => count(items.len(), "item"),
        Some(Value::Object(fields)) => count(fields.len(), "field"),
    }
}

/// Whether `value` is shown as text rather than as a nested card or table.
pub(crate) const fn is_plain(value: &Value) -> bool {
    matches!(
        value,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)
    )
}

/// `text` without what would restyle or drive a terminal: escape sequences and
/// control characters, such as a bell or a backspace.
///
/// Line breaks and tabs stay. The C1 control characters go too, because some
/// terminals read them as the start of a sequence.
pub(crate) fn without_escapes(text: &str) -> String {
    strip_str(text)
        .to_string()
        .replace(|c| matches!(c, '\u{80}'..='\u{9f}'), "")
}

const fn boolean(flag: bool, medium: Medium) -> &'static str {
    match (medium, flag) {
        (Medium::Table, true) => "Yes",
        (Medium::Table, false) => "No",
        (Medium::Csv, true) => "true",
        (Medium::Csv, false) => "false",
    }
}

fn count(length: usize, noun: &str) -> String {
    if length == 1 {
        format!("1 {noun}")
    } else {
        format!("{length} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Medium, cell, without_escapes};

    #[test]
    fn only_escape_sequences_and_invisible_controls_are_stripped() {
        for (text, expected) in [
            ("plain [31m] text", "plain [31m] text"),
            ("a\tb\nc\rd", "a\tb\nc\rd"),
            ("\u{1b}[31mred\u{1b}[0m", "red"),
            ("\u{1b}]0;title\u{7}after", "after"),
            ("\u{9b}31mred", "31mred"),
            ("a\0b\u{7}c\u{8}d\u{7f}e\u{85}f", "abcdef"),
            ("Amélie 日本 🎬", "Amélie 日本 🎬"),
        ] {
            assert_eq!(without_escapes(text), expected, "{text:?}");
        }
    }

    #[test]
    fn booleans_read_yes_and_no_only_in_tables() {
        assert_eq!(cell(Some(&json!(true)), Medium::Table), "Yes");
        assert_eq!(cell(Some(&json!(false)), Medium::Table), "No");
        assert_eq!(cell(Some(&json!(true)), Medium::Csv), "true");
        assert_eq!(cell(Some(&json!(false)), Medium::Csv), "false");
    }

    #[test]
    fn absent_and_null_are_blank_and_scalars_are_their_text() {
        assert_eq!(cell(None, Medium::Table), "");
        assert_eq!(cell(Some(&json!(null)), Medium::Csv), "");
        assert_eq!(cell(Some(&json!(7)), Medium::Csv), "7");
        assert_eq!(cell(Some(&json!("a,b")), Medium::Csv), "a,b");
    }

    #[test]
    fn plain_arrays_join_and_nested_values_are_counted() {
        assert_eq!(cell(Some(&json!([1, true])), Medium::Table), "1, Yes");
        assert_eq!(cell(Some(&json!([{}, {}])), Medium::Table), "2 items");
        assert_eq!(cell(Some(&json!([{}])), Medium::Table), "1 item");
        assert_eq!(cell(Some(&json!({"a": 1})), Medium::Table), "1 field");
        assert_eq!(cell(Some(&json!({})), Medium::Table), "0 fields");
    }
}
