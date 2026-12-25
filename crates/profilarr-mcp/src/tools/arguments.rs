//! Checks and decodes a tool call's arguments against the tool's input
//! schema. A refusal names the argument or the expected form; it can repeat a
//! submitted key, cut short when long, but drops a submitted value that serde
//! quotes, because it may be a credential. A type that checks its own text,
//! such as an announcement ID, can still quote it.

use std::borrow::Cow;

use serde::de::DeserializeOwned;
use serde_json::Value;

/// The serde error kinds whose message quotes the submitted value before
/// `, expected ...`.
const VALUE_QUOTING_KINDS: [&str; 5] = [
    "invalid type",
    "invalid value",
    "invalid length",
    "unknown variant",
    "unknown field",
];

/// The refusal of the first argument key the input schema does not declare.
pub(super) fn undeclared_key(arguments: &Value, declared: &[Box<str>]) -> Option<String> {
    let key = arguments
        .as_object()?
        .keys()
        .find(|key| !declared.iter().any(|declared| **declared == ***key))?;
    let key = shortened(key);
    Some(if declared.is_empty() {
        format!("invalid_arguments: unknown argument \"{key}\"; this tool takes no arguments")
    } else {
        format!(
            "invalid_arguments: unknown argument \"{key}\"; expected one of: {}",
            declared.join(", ")
        )
    })
}

/// The most characters of a submitted name that a refusal or a log event
/// repeats.
const NAME_CHARS: usize = 100;

/// `name`, cut to [`NAME_CHARS`] characters and `…` when it is longer.
pub(super) fn shortened(name: &str) -> Cow<'_, str> {
    name.char_indices()
        .nth(NAME_CHARS)
        .and_then(|(end, _next)| name.get(..end))
        .map_or(Cow::Borrowed(name), |start| Cow::Owned(format!("{start}…")))
}

/// Decodes `arguments` into a tool's parameter type.
///
/// # Errors
///
/// Returns an `invalid_arguments` message without the value serde quotes.
pub(super) fn decode<P: DeserializeOwned>(arguments: Value) -> Result<P, String> {
    serde_json::from_value(arguments)
        .map_err(|error| format!("invalid_arguments: {}", reason(&error.to_string())))
}

/// `message` with any quoted submitted value dropped. The value can hold any
/// text, so the last `, expected ` is serde's own.
fn reason(message: &str) -> String {
    let kind = VALUE_QUOTING_KINDS
        .into_iter()
        .find(|kind| message.starts_with(kind));
    match (kind, message.rsplit_once(", expected ")) {
        (Some(kind), Some((_value, expected))) => format!("{kind}; expected {expected}"),
        (Some(kind), None) => kind.to_string(),
        (None, _) => message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{reason, undeclared_key};

    #[test]
    fn a_quoted_value_is_dropped_and_the_expectation_kept() {
        for (message, expected) in [
            (
                "invalid type: string \"SENTINEL\", expected i64",
                "invalid type; expected i64",
            ),
            (
                "invalid value: integer `-1`, expected a positive id",
                "invalid value; expected a positive id",
            ),
            ("invalid length 3, expected 2", "invalid length; expected 2"),
            (
                "unknown variant `SENTINEL`, expected `daily` or `weekly`",
                "unknown variant; expected `daily` or `weekly`",
            ),
            (
                "invalid type: string \"SENTINEL, expected SENTINEL\", expected i64",
                "invalid type; expected i64",
            ),
            ("invalid type: map", "invalid type"),
            ("missing field `id`", "missing field `id`"),
        ] {
            assert_eq!(reason(message), expected);
        }
    }

    #[test]
    fn an_undeclared_key_is_named_with_the_declared_ones() {
        let declared: Vec<Box<str>> = vec!["id".into(), "name".into()];
        assert_eq!(
            undeclared_key(&json!({"id": 1, "title": "x"}), &declared).as_deref(),
            Some("invalid_arguments: unknown argument \"title\"; expected one of: id, name")
        );
        assert_eq!(undeclared_key(&json!({"id": 1}), &declared), None);
        assert_eq!(
            undeclared_key(&json!({"verbose": true}), &[]).as_deref(),
            Some("invalid_arguments: unknown argument \"verbose\"; this tool takes no arguments")
        );
    }

    #[test]
    fn a_very_long_undeclared_key_is_cut() {
        let refusal = undeclared_key(&json!({"é".repeat(70_000): 1}), &[]).unwrap();
        assert_eq!(
            refusal,
            format!(
                "invalid_arguments: unknown argument \"{}…\"; this tool takes no arguments",
                "é".repeat(100)
            )
        );
    }
}
