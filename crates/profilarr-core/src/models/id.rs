//! Validated identifiers for Profilarr resources.
//!
//! Integer identifiers are positive: decoding, [`TryFrom<i64>`] and
//! [`FromStr`](std::str::FromStr) all reject zero and negative values, so an
//! identifier is valid wherever it appears. Each serializes as a plain JSON
//! integer.

use serde::{Deserialize, Serialize};

use super::positive_id::positive_id;
use crate::Error;

/// Converts a signed identifier into its non-zero form, naming `field` when
/// the value is zero or negative.
pub(crate) fn non_zero_id(field: &'static str, value: i64) -> crate::Result<std::num::NonZeroU64> {
    u64::try_from(value)
        .ok()
        .and_then(std::num::NonZeroU64::new)
        .ok_or_else(|| Error::InvalidInput {
            field,
            message: format!("{value} is not greater than zero"),
        })
}

/// Parses a positive decimal identifier, naming `field` when the text is not
/// a positive integer.
pub(crate) fn parse_non_zero_id(
    field: &'static str,
    value: &str,
) -> crate::Result<std::num::NonZeroU64> {
    value
        .parse()
        .map_err(|_error: std::num::ParseIntError| Error::InvalidInput {
            field,
            message: format!("{value:?} is not a positive integer"),
        })
}

positive_id!(
    /// Identifies a Profilarr queue entry; always greater than zero.
    ///
    /// ```
    /// use profilarr_core::{Error, models::JobId};
    ///
    /// let id: JobId = "45".parse()?;
    /// assert_eq!(id, JobId::try_from(45)?);
    /// assert_eq!(id.to_string(), "45");
    /// assert!(matches!(JobId::try_from(0), Err(Error::InvalidInput { field: "job id", .. })));
    /// # Ok::<(), Error>(())
    /// ```
    JobId,
    "job id"
);

positive_id!(
    /// Identifies a linked database in Profilarr's local store; always greater than zero.
    ///
    /// ```
    /// use profilarr_core::{Error, models::DatabaseId};
    ///
    /// let id: DatabaseId = "7".parse()?;
    /// assert_eq!(id, DatabaseId::try_from(7)?);
    /// assert_eq!(id.to_string(), "7");
    /// assert!(matches!(DatabaseId::try_from(0), Err(Error::InvalidInput { field: "database id", .. })));
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// Nothing builds one around the positive check:
    ///
    /// ```compile_fail
    /// use profilarr_core::models::DatabaseId;
    ///
    /// let forged = DatabaseId(std::num::NonZeroU64::MIN);
    /// ```
    DatabaseId,
    "database id"
);

positive_id!(
    /// Identifies a connected Arr instance in Profilarr's local store; always
    /// greater than zero.
    ///
    /// ```
    /// use profilarr_core::{Error, models::ArrInstanceId};
    ///
    /// let id: ArrInstanceId = "4".parse()?;
    /// assert_eq!(id, ArrInstanceId::try_from(4)?);
    /// assert!(matches!(ArrInstanceId::try_from(0), Err(Error::InvalidInput { field: "arr instance id", .. })));
    /// # Ok::<(), Error>(())
    /// ```
    ArrInstanceId,
    "arr instance id"
);

positive_id!(
    /// Identifies a custom format in Profilarr's database; always greater than zero.
    ///
    /// ```
    /// use profilarr_core::{Error, models::CustomFormatId};
    ///
    /// let id: CustomFormatId = "12".parse()?;
    /// assert_eq!(id, CustomFormatId::try_from(12)?);
    /// assert!(matches!(CustomFormatId::try_from(-1), Err(Error::InvalidInput { field: "custom format id", .. })));
    /// # Ok::<(), Error>(())
    /// ```
    CustomFormatId,
    "custom format id"
);

/// Identifies a published announcement: one non-empty URL path segment.
///
/// Profilarr uses immutable ULIDs. Any value that is empty, contains `/` or a
/// control character, or is `.` or `..` is rejected when parsed or decoded,
/// before a request is built.
///
/// ```
/// use profilarr_core::{Error, models::AnnouncementId};
///
/// let id: AnnouncementId = "01J3Q5Z8X9".parse()?;
/// assert_eq!(id.as_str(), "01J3Q5Z8X9");
/// assert!(matches!("a/b".parse::<AnnouncementId>(), Err(Error::InvalidInput { field: "announcement id", .. })));
/// # Ok::<(), Error>(())
/// ```
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub struct AnnouncementId(String);

impl AnnouncementId {
    /// Returns the identifier as Profilarr sends it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AnnouncementId {
    type Error = Error;

    /// Accepts one non-empty path segment.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `announcement id` when
    /// `value` is empty, contains `/` or a control character, or is `.` or
    /// `..`.
    fn try_from(value: String) -> crate::Result<Self> {
        if matches!(value.as_str(), "" | "." | "..")
            || value.contains('/')
            || value.contains(char::is_control)
        {
            Err(Error::InvalidInput {
                field: "announcement id",
                message: format!(
                    "{value:?} is not a single non-empty path segment without control characters"
                ),
            })
        } else {
            Ok(Self(value))
        }
    }
}

impl std::str::FromStr for AnnouncementId {
    type Err = Error;

    /// Parses one non-empty path segment.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `announcement id` when
    /// `value` is empty, contains `/` or a control character, or is `.` or
    /// `..`.
    fn from_str(value: &str) -> crate::Result<Self> {
        Self::try_from(value.to_owned())
    }
}

impl From<AnnouncementId> for String {
    fn from(value: AnnouncementId) -> Self {
        value.0
    }
}

impl std::fmt::Display for AnnouncementId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AnnouncementId, ArrInstanceId, CustomFormatId};
    use crate::Error;

    #[test]
    fn new_integer_ids_reject_zero_and_negative_values_and_round_trip() {
        for value in [0, -1] {
            assert!(matches!(
                ArrInstanceId::try_from(value),
                Err(Error::InvalidInput {
                    field: "arr instance id",
                    ..
                })
            ));
            assert!(matches!(
                value.to_string().parse::<CustomFormatId>(),
                Err(Error::InvalidInput {
                    field: "custom format id",
                    ..
                })
            ));
            serde_json::from_value::<ArrInstanceId>(json!(value)).unwrap_err();
            serde_json::from_value::<CustomFormatId>(json!(value)).unwrap_err();
        }
        let arr: ArrInstanceId = serde_json::from_value(json!(4)).unwrap();
        assert_eq!(arr.get(), 4);
        assert_eq!(arr.to_string(), "4");
        assert_eq!(serde_json::to_value(arr).unwrap(), json!(4));
        let format: CustomFormatId = "12".parse().unwrap();
        assert_eq!(format.get(), 12);
    }

    #[test]
    fn announcement_id_accepts_a_path_segment_and_round_trips() {
        let id: AnnouncementId = serde_json::from_value(json!("01J3Q5Z8X9")).unwrap();
        assert_eq!(id.as_str(), "01J3Q5Z8X9");
        assert_eq!(id.to_string(), "01J3Q5Z8X9");
        assert_eq!(String::from(id.clone()), "01J3Q5Z8X9");
        assert_eq!(serde_json::to_value(&id).unwrap(), json!("01J3Q5Z8X9"));
        assert_eq!("01J3Q5Z8X9".parse::<AnnouncementId>().unwrap(), id);
    }

    #[test]
    fn announcement_id_rejects_anything_but_one_non_empty_segment() {
        for value in ["", "a/b", "/", ".", "..", ".\t.", "a\u{7f}"] {
            let error = value.parse::<AnnouncementId>().unwrap_err();
            assert!(
                matches!(&error, Error::InvalidInput { field: "announcement id", message } if message.contains(&format!("{value:?}"))),
                "{value}: {error}"
            );
            serde_json::from_value::<AnnouncementId>(json!(value)).unwrap_err();
        }
        "..a".parse::<AnnouncementId>().unwrap();
    }
}
