//! Masks the known secrets of one client or request in every form they take
//! in text.

use std::borrow::Cow;

use super::keys::MASKED_VALUE;
use crate::{ExposeSecret, SecretString};

/// Precomputes the distinct forms of one secret used in error and log text.
#[derive(Default)]
pub(crate) struct LiteralSecret(Box<[Box<str>]>);

impl LiteralSecret {
    /// Prepares `secret`; an absent or empty secret masks nothing.
    pub(crate) fn new(secret: Option<&SecretString>) -> Self {
        Self(
            secret
                .filter(|secret| !secret.expose_secret().is_empty())
                .map_or_default(|secret| secret_forms(secret.expose_secret()))
                .into_iter()
                .map(String::into_boxed_str)
                .collect(),
        )
    }

    /// Replaces every form of the secret in `text` with [`MASKED_VALUE`].
    ///
    /// A secret containing `*` can re-form next to the marker: with the
    /// secret `"*`, the text `""*` becomes `"********`, which contains `"*`
    /// again. That is not a leak. The re-formed text is made only of the
    /// marker's own `*` characters and text the reader already had, so it
    /// discloses nothing about the secret, and masking is not repeated until
    /// a fixed point.
    pub(super) fn mask<'a>(&self, text: Cow<'a, str>) -> Cow<'a, str> {
        self.0.iter().fold(text, |text, form| {
            if text.contains(form.as_ref()) {
                Cow::Owned(text.replace(form.as_ref(), MASKED_VALUE))
            } else {
                text
            }
        })
    }
}

/// Lists the distinct forms a secret takes in error and log text, longest
/// first: the literal secret and the forms a JSON string, a Rust `Debug`
/// string and a URL query give it.
///
/// An escaped form is never shorter than the literal, so replacing the longer
/// forms first keeps a match inside one of them from leaving a fragment.
fn secret_forms(secret: &str) -> Vec<String> {
    let mut forms = vec![
        secret.to_string(),
        json_escaped(secret),
        debug_escaped(secret),
        url::form_urlencoded::byte_serialize(secret.as_bytes()).collect(),
    ];
    forms.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    forms.dedup();
    forms
}

/// Escapes a secret the way a JSON string quotes it, without the quotes.
fn json_escaped(secret: &str) -> String {
    serde_json::to_string(secret)
        .map_or_else(|_error| secret.to_string(), |quoted| unquoted(&quoted))
}

/// Escapes a secret the way a Rust `Debug` string quotes it, without the
/// quotes. Besides `\`, `"` and tab, `Debug` escapes some non-ASCII
/// characters a header-legal key can hold, such as U+0085.
fn debug_escaped(secret: &str) -> String {
    unquoted(&format!("{secret:?}"))
}

/// Strips the surrounding double quotes from a quoted string.
fn unquoted(quoted: &str) -> String {
    quoted
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(quoted)
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::LiteralSecret;
    use crate::SecretString;

    #[test]
    fn mask_borrows_when_no_form_matches() {
        for secret in [
            None,
            Some(SecretString::from("")),
            Some(SecretString::from("test-key")),
        ] {
            let literal = LiteralSecret::new(secret.as_ref());
            assert!(matches!(
                literal.mask(Cow::Borrowed("no credential here")),
                Cow::Borrowed("no credential here")
            ));
        }
    }

    #[test]
    fn mask_removes_the_url_encoded_secret() {
        let literal = LiteralSecret::new(Some(&SecretString::from("a b/c&d")));

        assert_eq!(
            literal.mask(Cow::Borrowed("q=a+b%2Fc%26d&x=1")),
            "q=********&x=1"
        );
    }
}
