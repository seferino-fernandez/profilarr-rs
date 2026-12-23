//! Connected Arr instances and custom-format scoring models.
//!
//! [`ArrInstance`] describes a configured service identified by [`ArrType`].
//! [`CustomFormatRef`] and [`ScoreBreakdownItem`] provide compact custom-format
//! data used by related API responses.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::wire_enum::wire_enum;
use super::{ArrInstanceId, CustomFormatId};

wire_enum! {
    open
    /// Identifies the application family behind a connected Arr instance.
    ///
    /// Radarr and Sonarr are modeled; any other family Profilarr reports decodes
    /// as [`Self::Other`] instead of failing the response.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum ArrType {
        /// Identifies a Radarr movie-management instance.
        #[default]
        Radarr => "radarr",
        /// Identifies a Sonarr series-management instance.
        Sonarr => "sonarr",
    }
}

/// Describes a connected Arr instance with its API secrets removed.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArrInstance {
    /// Identifies the instance in Profilarr's database.
    pub id: Option<ArrInstanceId>,
    /// Provides the operator-facing instance name.
    pub name: String,
    /// Selects the connected application family.
    #[serde(rename = "type")]
    pub arr_type: ArrType,
    /// Provides the URL Profilarr uses for backend API requests.
    pub url: String,
    /// Provides a browser-facing URL when it differs from [`Self::url`].
    pub external_url: Option<String>,
    /// Contains a JSON-encoded tag array when tags are configured.
    pub tags: Option<String>,
    /// Indicates activation; Profilarr sends `0` or `1`, which decode to a `bool`.
    #[serde(deserialize_with = "crate::models::wire::flag::deserialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "crate::models::wire::flag::schema")
    )]
    pub enabled: bool,
    /// Sets the library refresh interval in minutes, with `0` meaning manual refresh.
    pub library_refresh_interval: i64,
    /// Records the last library refresh time, or remains absent before any refresh.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub library_last_refreshed_at: Option<Timestamp>,
    /// Records the version found by the last successful probe, such as `5.0.0.2569`.
    ///
    /// Remains absent before a successful probe; Profilarr v2.3.0 and later report it,
    /// and older v2 servers omit it.
    pub detected_version: Option<String>,
    /// Names the detected application API version, such as `v3` or `v5`.
    ///
    /// Remains absent before a successful probe; Profilarr v2.3.0 and later report it,
    /// and older v2 servers omit it.
    pub detected_api: Option<String>,
    /// Records when the last successful version probe ran.
    ///
    /// Remains absent before a successful probe; Profilarr v2.3.0 and later report it,
    /// and older v2 servers omit it.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub detected_at: Option<Timestamp>,
    /// Records when Profilarr created the instance configuration.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub created_at: Timestamp,
    /// Records when Profilarr last updated the instance configuration.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub updated_at: Timestamp,
}

/// Identifies a custom format without embedding its complete definition.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CustomFormatRef {
    /// Identifies the custom format in Profilarr's database.
    pub id: Option<CustomFormatId>,
    /// Provides the custom format's display name.
    pub name: String,
}

/// Associates a custom format with its contribution to a quality-profile score.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScoreBreakdownItem {
    /// Names the custom format contributing to the score.
    pub name: String,
    /// Records the score assigned by the quality profile.
    pub score: i64,
}

#[cfg(test)]
mod tests {
    use super::ArrType;

    /// An `ArrInstance` as `GET /api/v1/arr` returns it.
    fn arr_wire(enabled: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "id": 4,
            "name": "Series",
            "type": "sonarr",
            "url": "http://sonarr:8989",
            "external_url": "https://sonarr.example.test",
            "tags": "[]",
            "enabled": enabled,
            "library_refresh_interval": 60,
            "library_last_refreshed_at": "2026-07-21T12:30:00.500Z",
            "detected_version": "4.0.0.1",
            "detected_api": "v3",
            "detected_at": "2026-07-21T12:31:00Z",
            "created_at": "2026-07-21T12:00:00Z",
            "updated_at": "2026-07-21T12:00:00Z"
        })
    }

    #[test]
    fn instance_reads_sqlite_timestamps_and_omits_absent_fields() {
        let instance: super::ArrInstance = serde_json::from_value(serde_json::json!({
            "id": 4,
            "name": "Series",
            "type": "sonarr",
            "url": "http://sonarr:8989",
            "external_url": null,
            "enabled": 1,
            "library_refresh_interval": 0,
            "library_last_refreshed_at": null,
            "created_at": "2026-07-21 12:00:00",
            "updated_at": "2026-07-22 08:15:30"
        }))
        .unwrap();
        assert_eq!(instance.id.map(super::ArrInstanceId::get), Some(4));
        assert_eq!(
            serde_json::to_value(&instance).unwrap(),
            serde_json::json!({
                "id": 4,
                "name": "Series",
                "type": "sonarr",
                "url": "http://sonarr:8989",
                "enabled": true,
                "library_refresh_interval": 0,
                "created_at": "2026-07-21T12:00:00Z",
                "updated_at": "2026-07-22T08:15:30Z"
            })
        );
    }

    #[test]
    fn enabled_decodes_zero_and_one_and_serializes_a_boolean() {
        for (wire, value) in [(0, false), (1, true)] {
            let instance: super::ArrInstance =
                serde_json::from_value(arr_wire(&serde_json::json!(wire))).unwrap();
            assert_eq!(instance.enabled, value);
            assert_eq!(
                serde_json::to_value(&instance).unwrap(),
                arr_wire(&serde_json::json!(value))
            );
        }
        for wire in [serde_json::json!(2), serde_json::json!(true)] {
            serde_json::from_value::<super::ArrInstance>(arr_wire(&wire)).unwrap_err();
        }
    }

    #[test]
    fn unknown_type_round_trips_its_raw_value() {
        let arr_type: ArrType = serde_json::from_str("\"lidarr\"").unwrap();
        assert_eq!(arr_type, ArrType::Other("lidarr".into()));
        assert_eq!(arr_type.to_string(), "lidarr");
        assert_eq!(serde_json::to_string(&arr_type).unwrap(), "\"lidarr\"");
    }

    #[test]
    fn known_types_decode_to_their_variants() {
        for (wire, expected) in [("radarr", ArrType::Radarr), ("sonarr", ArrType::Sonarr)] {
            let arr_type: ArrType = serde_json::from_value(serde_json::json!(wire)).unwrap();
            assert_eq!(arr_type, expected);
            assert_eq!(arr_type.to_string(), wire);
            assert_eq!(serde_json::to_value(&arr_type).unwrap(), wire);
        }
    }

    #[cfg(feature = "schema")]
    #[test]
    fn schema_is_a_string() {
        let schema = serde_json::to_value(schemars::schema_for!(ArrType)).unwrap();
        assert_eq!(schema["type"], "string");
    }
}
