//! Serde adapters for the UTC timestamps on every model.
//!
//! Profilarr writes JavaScript ISO strings (`2026-07-21T12:00:00.123Z`),
//! second-precision RFC 3339 (`2026-07-21T12:00:00Z`), and raw SQLite
//! `CURRENT_TIMESTAMP` values (`2026-07-21 12:00:00`), which carry no offset
//! but are UTC. Decoding accepts each of these. Encoding writes RFC 3339 in UTC
//! with a `Z` suffix and 0, 3, 6 or 9 fractional digits, the fewest that are
//! exact, so `12:00:00.500Z` keeps its three digits.
//!
//! Use with `#[serde(with = "profilarr_core::models::timestamp")]` on a
//! [`Timestamp`] field, or `timestamp::option` together with `#[serde(default)]`
//! on an `Option<Timestamp>` field. A serialize-only model can name just the
//! `serialize` function with `serialize_with`. Under the `schema` feature, add
//! `#[schemars(with = "String", extend("format" = "date-time"))]`, or
//! `with = "Option<String>"` for an optional field.

use jiff::Timestamp;
use jiff::fmt::strtime;
use jiff::tz::TimeZone;
use serde::de::{Error, Unexpected};
use serde::{Deserialize, Deserializer, Serializer};

const EXPECTED: &str = "an RFC 3339 or `YYYY-MM-DD HH:MM:SS` UTC timestamp";

fn parse(text: &str) -> Option<Timestamp> {
    text.parse::<Timestamp>()
        .or_else(|_offset_error| {
            strtime::parse("%Y-%m-%d %H:%M:%S%.f", text)
                .and_then(|parsed| parsed.to_datetime())
                .and_then(|datetime| TimeZone::UTC.to_timestamp(datetime))
        })
        .ok()
}

/// RFC 3339 text in UTC with 0, 3, 6 or 9 fractional digits, the fewest that
/// are exact.
fn text(timestamp: &Timestamp) -> String {
    let nanos = timestamp.subsec_nanosecond();
    let digits = if nanos == 0 {
        0
    } else if nanos % 1_000_000 == 0 {
        3
    } else if nanos % 1_000 == 0 {
        6
    } else {
        9
    };
    format!("{timestamp:.digits$}")
}

/// Encodes one timestamp as RFC 3339 text.
///
/// # Errors
///
/// Returns the serializer's error.
pub fn serialize<S: Serializer>(timestamp: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&text(timestamp))
}

/// Decodes one required timestamp.
///
/// # Errors
///
/// Returns a decode error for text in none of the accepted spellings.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse(&text).ok_or_else(|| D::Error::invalid_value(Unexpected::Str(&text), &EXPECTED))
}

/// Adapters for an optional timestamp; `null` decodes as `None`.
pub mod option {
    use jiff::Timestamp;
    use serde::de::{Error, Unexpected};
    use serde::{Deserialize, Deserializer, Serializer};

    /// Encodes `Some` as RFC 3339 text and `None` as `null`.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub fn serialize<S: Serializer>(
        timestamp: &Option<Timestamp>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match timestamp {
            Some(timestamp) => serializer.serialize_some(&super::text(timestamp)),
            None => serializer.serialize_none(),
        }
    }

    /// Decodes `null` as `None` and any other value as a timestamp.
    ///
    /// # Errors
    ///
    /// Returns a decode error for text in none of the accepted spellings.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Timestamp>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| {
                super::parse(&text).ok_or_else(|| {
                    D::Error::invalid_value(Unexpected::Str(&text), &super::EXPECTED)
                })
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Stamped {
        #[serde(with = "super")]
        at: Timestamp,
        #[serde(default, with = "super::option")]
        maybe_at: Option<Timestamp>,
    }

    fn utc(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn timestamp_decodes_every_spelling_profilarr_emits_as_utc() {
        for (wire, expected) in [
            ("2026-07-21 12:00:05", "2026-07-21T12:00:05Z"),
            ("2026-07-21T12:00:05Z", "2026-07-21T12:00:05Z"),
            ("2026-07-21T12:00:05.123Z", "2026-07-21T12:00:05.123Z"),
            ("2026-07-21 12:00:05.123456", "2026-07-21T12:00:05.123456Z"),
            ("2026-07-21T14:00:05+02:00", "2026-07-21T12:00:05Z"),
        ] {
            let decoded: Stamped =
                serde_json::from_value(json!({ "at": wire, "maybe_at": wire })).unwrap();
            assert_eq!(decoded.at, utc(expected), "{wire}");
            assert_eq!(decoded.maybe_at, Some(utc(expected)), "{wire}");
            assert_eq!(
                serde_json::to_value(&decoded).unwrap(),
                json!({ "at": expected, "maybe_at": expected })
            );
        }
    }

    #[test]
    fn optional_timestamp_reads_missing_and_null_as_none() {
        for body in [
            json!({ "at": "2026-07-21 12:00:05" }),
            json!({ "at": "2026-07-21 12:00:05", "maybe_at": null }),
        ] {
            let decoded: Stamped = serde_json::from_value(body).unwrap();
            assert_eq!(decoded.maybe_at, None);
        }
    }

    #[test]
    fn timestamp_rejects_other_text() {
        for wire in ["2026-07-21", "yesterday", "2026-07-21T12:00:05"] {
            let error = serde_json::from_value::<Stamped>(json!({ "at": wire })).unwrap_err();
            assert!(error.to_string().contains("RFC 3339"), "{error}");
            let optional_error = serde_json::from_value::<Stamped>(
                json!({ "at": "2026-07-21 12:00:05", "maybe_at": wire }),
            )
            .unwrap_err();
            assert!(
                optional_error.to_string().contains("RFC 3339"),
                "{optional_error}"
            );
        }
    }
}
