//! Decides which key names hold credentials.

use std::borrow::Cow;

/// The single value that replaces every credential in redacted output.
pub const MASKED_VALUE: &str = "********";

/// The sensitive keys, in lower case, without `-` or `_`.
///
/// Compound names match through their last parts, so `access_token` needs
/// no entry of its own; camelCase names have no part boundary and are
/// listed whole.
const SENSITIVE_KEYS: [&str; 9] = [
    "apikey",
    "password",
    "passwd",
    "secret",
    "token",
    "accesstoken",
    "personalaccesstoken",
    "pat",
    "cookie",
];

/// The length of the longest of the [`SENSITIVE_KEYS`], checked when the
/// crate compiles.
const LONGEST_SENSITIVE_KEY: usize = "personalaccesstoken".len();

const _: () = {
    let mut rest = SENSITIVE_KEYS.as_slice();
    while let [key, after @ ..] = rest {
        assert!(key.len() <= LONGEST_SENSITIVE_KEY);
        rest = after;
    }
};

/// Matches a sensitive key, or a compound or header name that ends in one.
///
/// This is the one rule wherever a key name decides masking: object members
/// in structured JSON, URL query and path components, and free text.
///
/// `%5F` and `%2D` are read as `_` and `-`, and the name is split into
/// parts at `-` and `_`. The name matches when its parts, or some trailing
/// run of them, joined, are a sensitive key, compared in any case. So
/// `X-Api-Key` ends in `apikey`, and `access_token` and `X-Auth-Token` end
/// in `token`, but `mytoken` and `hasPat` have no part boundary before
/// `token` or `pat`.
///
/// The name is read backwards, without `-` and `_`, into a buffer as long as
/// the longest sensitive key, and each trailing run that starts a part is
/// compared as it is read.
///
/// `Authorization` is not a sensitive key here, because in free text its
/// scheme stays visible; see [`is_authorization_name`].
pub(super) fn is_sensitive_key(key: &str) -> bool {
    let name = decode_separators(key);
    let bytes = name.as_bytes();
    let mut tail = [0_u8; LONGEST_SENSITIVE_KEY];
    let mut tail_start = tail.len();
    for (index, &byte) in bytes.iter().enumerate().rev() {
        if is_part_separator(byte) {
            continue;
        }
        let Some(start) = tail_start.checked_sub(1) else {
            return false;
        };
        tail_start = start;
        if let Some(slot) = tail.get_mut(start) {
            *slot = byte;
        }
        let starts_part = index
            .checked_sub(1)
            .and_then(|before| bytes.get(before))
            .is_none_or(|&before| is_part_separator(before));
        if starts_part
            && tail.get(start..).is_some_and(|run| {
                SENSITIVE_KEYS
                    .iter()
                    .any(|sensitive| sensitive.as_bytes().eq_ignore_ascii_case(run))
            })
        {
            return true;
        }
    }
    false
}

/// Whether `name` is an `Authorization` or `Proxy-Authorization` header name.
pub(super) fn is_authorization_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("Authorization") || name.eq_ignore_ascii_case("Proxy-Authorization")
}

/// Replaces each percent-encoded `_` or `-` in `key` with the character.
fn decode_separators(key: &str) -> Cow<'_, str> {
    if !key.contains('%') {
        return Cow::Borrowed(key);
    }
    let mut decoded = String::with_capacity(key.len());
    let mut rest = key;
    while let Some(percent) = rest.find('%') {
        decoded.push_str(rest.get(..percent).unwrap_or_default());
        let encoded = rest.get(percent..).unwrap_or_default();
        if let Some(separator) = encoded_separator(encoded.as_bytes()) {
            decoded.push(char::from(separator));
            rest = encoded.get(3..).unwrap_or_default();
        } else {
            decoded.push('%');
            rest = encoded.get(1..).unwrap_or_default();
        }
    }
    decoded.push_str(rest);
    Cow::Owned(decoded)
}

/// Reads the `_` or `-` that `bytes` starts with in percent-encoded form.
pub(super) fn encoded_separator(bytes: &[u8]) -> Option<u8> {
    match bytes.get(..3)? {
        [b'%', b'5', b'f' | b'F'] => Some(b'_'),
        [b'%', b'2', b'd' | b'D'] => Some(b'-'),
        _ => None,
    }
}

/// Whether `byte` separates the parts of a compound key: `-` or `_`.
pub(super) const fn is_part_separator(byte: u8) -> bool {
    matches!(byte, b'-' | b'_')
}

pub(super) fn starts_with_ignore_ascii_case(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(prefix))
}
