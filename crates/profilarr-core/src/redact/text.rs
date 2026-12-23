//! Applies every text rule, in order, to one string.

use std::borrow::Cow;

use super::free_text::redact_free_text;
use super::keys::MASKED_VALUE;
use super::secrets::LiteralSecret;
use super::url_credentials::mask_url_credentials;

/// Masks credentials in free text.
///
/// The value after a sensitive key, or a compound or header name ending in
/// one, and a `=`, `:` or `:=` separator is masked wherever the key starts a
/// word, in a query or `;` pair, a header, a `key: value` pair split by
/// whitespace or an embedded JSON string, and so is the credential after an
/// `Authorization` header, the value of a `Cookie` or `Set-Cookie` header,
/// each path segment after a sensitive path segment, and the user
/// information of `http` and `https` URLs. Text that nothing in it could
/// mask is borrowed without being copied, and the work is linear in the
/// length of the text.
///
/// This does not know the configured API key; use
/// [`crate::ProfilarrClient::redact_text`] to
/// mask that too.
///
/// # Examples
///
/// ```
/// use profilarr_core::redact::redact_text;
///
/// assert_eq!(redact_text("rejected apikey=test-key"), "rejected apikey=********");
/// assert_eq!(redact_text("nothing to hide"), "nothing to hide");
/// ```
#[must_use]
pub fn redact_text(text: &str) -> Cow<'_, str> {
    redact_text_with(text, &[])
}

/// Masks every form of each of `secrets` in `text`, then applies the rules of
/// [`redact_text`].
pub(crate) fn redact_text_with<'a>(text: &'a str, secrets: &[&LiteralSecret]) -> Cow<'a, str> {
    let text = secrets
        .iter()
        .fold(Cow::Borrowed(text), |text, secret| secret.mask(text));
    let text = then(text, redact_free_text);
    then(text, |text| mask_url_credentials(text, MASKED_VALUE))
}

/// Applies `rule` to `text`, staying borrowed while nothing changes.
fn then(text: Cow<'_, str>, rule: impl FnOnce(&str) -> Cow<'_, str>) -> Cow<'_, str> {
    match text {
        Cow::Borrowed(text) => rule(text),
        Cow::Owned(text) => match rule(&text) {
            Cow::Borrowed(_) => Cow::Owned(text),
            Cow::Owned(masked) => Cow::Owned(masked),
        },
    }
}
