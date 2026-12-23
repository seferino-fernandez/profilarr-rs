//! Masks credentials in JSON values.

use std::borrow::Cow;

use super::keys::{MASKED_VALUE, is_authorization_name, is_sensitive_key};

/// Masks every credential in `value` in place.
///
/// Under a sensitive key or an `Authorization` header name, every string,
/// at any depth, becomes [`MASKED_VALUE`], while booleans, numbers and
/// `null` keep their value and type. Every other string goes through
/// `redact_string`.
pub(super) fn redact_json(
    value: &mut serde_json::Value,
    redact_string: &impl Fn(&str) -> Cow<'_, str>,
) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                redact_json(item, redact_string);
            }
        }
        serde_json::Value::Object(object) => {
            for (key, member) in object {
                if is_sensitive_key(key) || is_authorization_name(key) {
                    mask_strings(member);
                } else {
                    redact_json(member, redact_string);
                }
            }
        }
        serde_json::Value::String(string) => {
            if let Cow::Owned(redacted) = redact_string(string) {
                *string = redacted;
            }
        }
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) | serde_json::Value::Null => {}
    }
}

/// Replaces every string in `value`, at any depth, with [`MASKED_VALUE`].
fn mask_strings(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(values) => values.iter_mut().for_each(mask_strings),
        serde_json::Value::Object(object) => object.values_mut().for_each(mask_strings),
        serde_json::Value::String(string) => MASKED_VALUE.clone_into(string),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) | serde_json::Value::Null => {}
    }
}
