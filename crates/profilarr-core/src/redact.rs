//! Redacts credentials from data before it is shown.
//!
//! [`Redacted`] is the way to build presentable output: its constructors
//! serialize a value once and mask every credential they can find in it.
//! Values under credential-like keys, the user information of `http` and
//! `https` URLs, credential query parameters and path segments,
//! `Authorization` and cookie headers, credentials in free text and, through
//! a [`ProfilarrClient`], the configured API key all
//! become [`MASKED_VALUE`]. [`redact_text`] applies the text rules to one
//! string. Redaction does not zero the original allocation.
//!
//! [`ProfilarrClient`]: crate::ProfilarrClient
//! [`Redacted`]: crate::redact::Redacted
//! [`MASKED_VALUE`]: crate::redact::MASKED_VALUE
//! [`redact_text`]: crate::redact::redact_text

mod free_text;
mod json;
mod keys;
mod redacted;
mod secrets;
mod text;
mod url;
mod url_credentials;

#[cfg(test)]
mod tests;

pub use self::keys::MASKED_VALUE;
pub use self::redacted::Redacted;
pub(crate) use self::secrets::LiteralSecret;
pub use self::text::redact_text;
pub(crate) use self::text::redact_text_with;
