//! Holds data that has been redacted exactly once.

use std::borrow::Cow;
use std::marker::PhantomData;

use serde::Serialize;

use super::json::redact_json;
use super::text::redact_text;
use crate::ProfilarrClient;

/// Data of type `T` that has passed through redaction exactly once.
///
/// [`Redacted::new`] and [`Redacted::with_client`] are the only
/// constructors. Each serializes the data and redacts the resulting JSON, so
/// a `Redacted<T>` can never hold unredacted data. It serializes as that
/// redacted JSON and, with the `schema` feature, has exactly `T`'s JSON
/// schema.
///
/// Under a sensitive key every string becomes
/// [`MASKED_VALUE`](super::MASKED_VALUE), while booleans, numbers and `null`
/// keep their value and type; every other string gets the rules of
/// [`redact_text`].
///
/// # Examples
///
/// ```
/// use profilarr_core::redact::Redacted;
///
/// # fn main() -> Result<(), serde_json::Error> {
/// let data = serde_json::json!({
///     "repositoryUrl": "https://ghp_example@github.com/o/r",
///     "hasPat": true,
///     "pat": "ghp_example",
/// });
/// let redacted = Redacted::new(&data)?;
///
/// assert_eq!(
///     redacted.as_value(),
///     &serde_json::json!({
///         "repositoryUrl": "https://********@github.com/o/r",
///         "hasPat": true,
///         "pat": "********",
///     })
/// );
/// # Ok(())
/// # }
/// ```
///
/// Nothing builds one from data that skipped redaction:
///
/// ```compile_fail
/// use profilarr_core::redact::Redacted;
///
/// let forged: Redacted<serde_json::Value> = Redacted::from(serde_json::json!({"pat": "s"}));
/// ```
///
/// ```compile_fail
/// use profilarr_core::redact::Redacted;
///
/// let forged: Redacted<serde_json::Value> = serde_json::from_str(r#"{"pat": "s"}"#).unwrap();
/// ```
pub struct Redacted<T> {
    value: serde_json::Value,
    _type: PhantomData<fn() -> T>,
}

impl<T: Serialize> Redacted<T> {
    /// Serializes `data` once and redacts the result once.
    ///
    /// This does not know the configured API key; use
    /// [`Redacted::with_client`] to mask that too.
    ///
    /// # Errors
    ///
    /// Returns the [`serde_json::Error`] when `data` cannot be serialized to
    /// JSON, such as a map with non-string keys.
    pub fn new(data: &T) -> Result<Self, serde_json::Error> {
        Self::redacting(data, &redact_text)
    }

    /// Serializes `data` once and redacts the result once, masking the API
    /// key `client` was configured with as well.
    ///
    /// # Errors
    ///
    /// Returns the [`serde_json::Error`] when `data` cannot be serialized to
    /// JSON, such as a map with non-string keys.
    pub fn with_client(data: &T, client: &ProfilarrClient) -> Result<Self, serde_json::Error> {
        Self::redacting(data, &|text| client.redact_text(text))
    }

    fn redacting(
        data: &T,
        redact_string: &impl Fn(&str) -> Cow<'_, str>,
    ) -> Result<Self, serde_json::Error> {
        let mut value = serde_json::to_value(data)?;
        redact_json(&mut value, redact_string);
        Ok(Self {
            value,
            _type: PhantomData,
        })
    }
}

impl<T> Redacted<T> {
    /// Erases the original type without serializing or redacting the value
    /// again.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::redact::Redacted;
    ///
    /// # fn main() -> Result<(), serde_json::Error> {
    /// let redacted = Redacted::new(&"token=secret")?;
    /// let erased: Redacted<serde_json::Value> = redacted.erase();
    /// assert_eq!(erased.as_value(), "token=********");
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn erase(self) -> Redacted<serde_json::Value> {
        Redacted {
            value: self.value,
            _type: PhantomData,
        }
    }

    /// Borrows the redacted JSON.
    #[must_use]
    pub const fn as_value(&self) -> &serde_json::Value {
        &self.value
    }

    /// Moves the redacted JSON out without copying, serializing or redacting
    /// it again.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::redact::Redacted;
    ///
    /// # fn main() -> Result<(), serde_json::Error> {
    /// let redacted = Redacted::new(&serde_json::json!({"password": "hunter2"}))?;
    /// let value: serde_json::Value = redacted.into_value();
    /// assert_eq!(value["password"], "********");
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn into_value(self) -> serde_json::Value {
        self.value
    }
}

impl<T> std::fmt::Debug for Redacted<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("Redacted")
            .field(&self.value)
            .finish()
    }
}

impl<T> Serialize for Redacted<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.value.serialize(serializer)
    }
}

#[cfg(feature = "schema")]
impl<T: schemars::JsonSchema> schemars::JsonSchema for Redacted<T> {
    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn schema_id() -> Cow<'static, str> {
        T::schema_id()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        T::json_schema(generator)
    }

    fn inline_schema() -> bool {
        T::inline_schema()
    }
}
