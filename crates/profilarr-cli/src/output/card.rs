//! Key/value cards for one resource, with nested values as sub-cards and
//! sub-tables rather than JSON.

use std::io::{self, Write};

use anstyle::Style;
use profilarr_catalog::Column;
use serde_json::{Map, Value};

use super::Look;
use super::cell::{Medium, cell, is_plain, without_escapes};
use super::table::table;

const INDENT: &str = "  ";

/// Writes `value` as a card: the view's top-level `columns` first, under
/// their labels, then every other member under a label made from its key.
///
/// `null` members are left out. A nested object becomes an indented
/// sub-card under its label, and an array of objects a sub-table, so a
/// column reaching into a nested value is shown there instead.
pub(crate) fn write_card(
    out: &mut dyn Write,
    value: &Value,
    columns: &[Column],
    look: Look,
) -> io::Result<()> {
    let Some(object) = value.as_object() else {
        return writeln!(
            out,
            "{}",
            without_escapes(&cell(Some(value), Medium::Table))
        );
    };
    let top_level: Vec<(&str, &str)> = columns
        .iter()
        .filter_map(|column| {
            let key = column.pointer.strip_prefix('/')?;
            (!key.contains('/')).then_some((key, column.label))
        })
        .collect();
    let mut entries: Vec<(String, &Value)> = top_level
        .iter()
        .filter_map(|(key, label)| object.get(*key).map(|member| ((*label).to_owned(), member)))
        .collect();
    entries.extend(
        object
            .iter()
            .filter(|(key, _)| !top_level.iter().any(|(column, _)| column == key))
            .map(|(key, member)| (label(key), member)),
    );
    write_entries(out, &entries, "", look)
}

fn write_entries(
    out: &mut dyn Write,
    entries: &[(String, &Value)],
    indent: &str,
    look: Look,
) -> io::Result<()> {
    let width = entries
        .iter()
        .filter(|(_, value)| !value.is_null() && is_inline(value))
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    for (label, value) in entries.iter().filter(|(_, value)| !value.is_null()) {
        let styled = styled(label, look);
        match value {
            Value::Object(members) if !members.is_empty() => {
                writeln!(out, "{indent}{styled}")?;
                write_entries(out, &labelled(members), &format!("{indent}{INDENT}"), look)?;
            }
            Value::Array(items) if !is_inline(value) => {
                write_items(out, label, items, indent, look)?;
            }
            Value::Object(_)
            | Value::Array(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_) => {
                let pad = " ".repeat(width.saturating_sub(label.chars().count()));
                let continuation = format!("\n{indent}{}{INDENT}", " ".repeat(width));
                let text =
                    without_escapes(&cell(Some(value), Medium::Table)).replace('\n', &continuation);
                writeln!(
                    out,
                    "{}",
                    format!("{indent}{styled}{pad}{INDENT}{text}").trim_end()
                )?;
            }
        }
    }
    Ok(())
}

/// Whether `value` sits on its label's line rather than below it.
fn is_inline(value: &Value) -> bool {
    match value {
        Value::Object(members) => members.is_empty(),
        Value::Array(items) => items.iter().all(is_plain),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => true,
    }
}

fn labelled(members: &Map<String, Value>) -> Vec<(String, &Value)> {
    members
        .iter()
        .map(|(key, value)| (label(key), value))
        .collect()
}

/// One row per item, one column per key any item has, in first-seen order.
fn write_sub_table(
    out: &mut dyn Write,
    items: &[&Map<String, Value>],
    indent: &str,
    look: Look,
) -> io::Result<()> {
    let mut keys: Vec<&str> = Vec::new();
    for key in items.iter().flat_map(|item| item.keys()) {
        if !keys.contains(&key.as_str()) {
            keys.push(key);
        }
    }
    let headers: Vec<String> = keys.iter().map(|key| label(key)).collect();
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let rows = items
        .iter()
        .map(|item| {
            keys.iter()
                .map(|key| cell(item.get(*key), Medium::Table))
                .collect()
        })
        .collect();
    let look = Look {
        width: look.width.minus(indent.len()),
        ..look
    };
    for line in table(&headers, rows, look).lines() {
        writeln!(out, "{indent}{line}")?;
    }
    Ok(())
}

/// Writes an array that does not fit on one line: a sub-table when every
/// item is an object of plain values, otherwise one numbered sub-card per
/// item.
fn write_items(
    out: &mut dyn Write,
    label: &str,
    items: &[Value],
    indent: &str,
    look: Look,
) -> io::Result<()> {
    let nested = format!("{indent}{INDENT}");
    let flat: Option<Vec<&Map<String, Value>>> = items
        .iter()
        .map(|item| {
            item.as_object()
                .filter(|members| members.values().all(is_plain))
        })
        .collect();
    if let Some(flat) = flat {
        writeln!(out, "{indent}{}", styled(label, look))?;
        return write_sub_table(out, &flat, &nested, look);
    }
    for (number, item) in (1_usize..).zip(items) {
        let heading = format!("{label} {number}");
        match item.as_object() {
            Some(members) => {
                writeln!(out, "{indent}{}", styled(&heading, look))?;
                write_entries(out, &labelled(members), &nested, look)?;
            }
            None => write_entries(out, &[(heading, item)], indent, look)?,
        }
    }
    Ok(())
}

/// `retentionDays` and `retention_days` both read `Retention Days`.
fn label(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut previous_lower = false;
    for character in without_escapes(key).chars() {
        if character == '_' || character == '-' {
            words.push(String::new());
            previous_lower = false;
            continue;
        }
        let starts_word = words.is_empty() || (character.is_uppercase() && previous_lower);
        if starts_word {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            if word.is_empty() {
                word.extend(character.to_uppercase());
            } else {
                word.push(character);
            }
        }
        previous_lower = character.is_lowercase() || character.is_ascii_digit();
    }
    words.retain(|word| !word.is_empty());
    words.join(" ")
}

fn styled(text: &str, look: Look) -> String {
    if look.colour {
        let style = Style::new().bold();
        format!("{}{text}{}", style.render(), style.render_reset())
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use profilarr_catalog::Column;
    use serde_json::{Value, json};

    use super::{label, write_card};
    use crate::output::{Look, PLAIN, TableWidth};

    fn card(value: &Value, columns: &[Column], look: Look) -> String {
        let mut out = Vec::new();
        write_card(&mut out, value, columns, look).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn labels_split_camel_and_snake_case() {
        assert_eq!(label("retentionDays"), "Retention Days");
        assert_eq!(label("repository_url"), "Repository Url");
        assert_eq!(label("hasPat"), "Has Pat");
        assert_eq!(label("id"), "Id");
    }

    #[test]
    fn columns_lead_and_the_rest_follow_aligned() {
        let value = json!({"name": "Data", "enabled": true, "uuid": "u-1", "gone": null});
        let columns = [Column::new("/name", "Name"), Column::new("/enabled", "On")];
        assert_eq!(
            card(&value, &columns, PLAIN),
            "Name  Data\nOn    Yes\nUuid  u-1\n"
        );
    }

    #[test]
    fn nested_values_become_sub_cards_and_sub_tables() {
        let value = json!({
            "version": "2.0.9",
            "jobs": {"active": 1, "nextRunAt": null},
            "arrs": [{"id": 4, "enabled": false}, {"id": 5, "name": "Anime"}],
            "runs": [{"id": 1, "sync": {"ok": true}}, ["a"]],
            "tags": ["a", "b"],
        });
        assert_eq!(
            card(&value, &[], PLAIN),
            concat!(
                "Version  2.0.9\n",
                "Jobs\n",
                "  Active  1\n",
                "Arrs\n",
                "  +----+---------+-------+\n",
                "  | Id | Enabled | Name  |\n",
                "  +======================+\n",
                "  | 4  | No      |       |\n",
                "  |----+---------+-------|\n",
                "  | 5  |         | Anime |\n",
                "  +----+---------+-------+\n",
                "Runs 1\n",
                "  Id  1\n",
                "  Sync\n",
                "    Ok  Yes\n",
                "Runs 2  a\n",
                "Tags     a, b\n",
            )
        );
    }

    #[test]
    fn an_indented_sub_table_stays_within_the_width() {
        let value = json!({"runs": [{"output": "x".repeat(90)}]});
        let look = Look {
            width: TableWidth::Columns(40),
            ..PLAIN
        };
        let rendered = card(&value, &[], look);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
    }

    #[test]
    fn a_column_into_a_nested_value_is_left_to_its_sub_card() {
        let value = json!({"id": 1, "jobs": {"active": 2}});
        let columns = [
            Column::new("/id", "ID"),
            Column::new("/jobs/active", "Active Jobs"),
        ];
        assert_eq!(card(&value, &columns, PLAIN), "ID  1\nJobs\n  Active  2\n");
    }

    #[test]
    fn an_empty_object_stays_on_its_label_line() {
        let value = json!({"extra": {}, "id": 1});
        assert_eq!(card(&value, &[], PLAIN), "Extra  0 fields\nId     1\n");
    }

    #[test]
    fn a_multi_line_value_keeps_its_lines_aligned() {
        let value = json!({"body": "one\ntwo"});
        assert_eq!(card(&value, &[], PLAIN), "Body  one\n      two\n");
    }

    #[test]
    fn labels_are_bold_only_with_colour() {
        let value = json!({"a": 1});
        assert!(!card(&value, &[], PLAIN).contains('\u{1b}'));
        let look = Look {
            colour: true,
            ..PLAIN
        };
        assert!(card(&value, &[], look).contains("\u{1b}[1m"));
    }
}
