//! Bulletin announcement summaries, details, and severity levels.
//!
//! Use [`AnnouncementSummary`] for list results and [`AnnouncementDetail`] when
//! the lazily fetched Markdown body is needed. Both carry an
//! [`AnnouncementSeverity`] and version bounds that determine applicability.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::AnnouncementId;
use super::wire_enum::wire_enum;

wire_enum! {
    open
    /// Classifies how urgently an announcement should be presented.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum AnnouncementSeverity {
        /// Marks informational content that does not require intervention.
        #[default]
        Info => "info",
        /// Marks a warning that may require operator attention.
        Warning => "warning",
        /// Marks a break-glass message requiring immediate attention.
        Critical => "critical",
    }
}

/// Describes an announcement without fetching its Markdown body.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementSummary {
    /// Identifies the published announcement with an immutable ULID.
    pub id: Option<AnnouncementId>,
    /// Provides the title shown to an operator.
    pub title: String,
    /// Controls the urgency assigned to the announcement.
    pub severity: AnnouncementSeverity,
    /// Records the publication time.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub published_at: Timestamp,
    /// Limits visibility after this time, or never expires when absent.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub expires_at: Option<Timestamp>,
    /// Limits applicability to this minimum Profilarr version when present.
    pub min_version: Option<String>,
    /// Limits applicability to this maximum Profilarr version when present.
    pub max_version: Option<String>,
    /// Points to additional external information when present.
    pub link: Option<String>,
    /// Records when the announcement was opened, or remains absent while unread.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub read_at: Option<Timestamp>,
}

/// Describes an announcement together with its lazily fetched Markdown body.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AnnouncementDetail {
    /// Carries every field the announcement list also returns.
    #[serde(flatten)]
    pub summary: AnnouncementSummary,
    /// Contains raw Markdown, or remains absent when lazy retrieval fails and can be retried.
    pub body: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AnnouncementSeverity, AnnouncementSummary};

    #[test]
    fn unknown_severity_round_trips_its_raw_value() {
        let severity: AnnouncementSeverity = serde_json::from_value(json!("emergency")).unwrap();
        assert_eq!(severity, AnnouncementSeverity::Other("emergency".into()));
        assert_eq!(serde_json::to_value(&severity).unwrap(), json!("emergency"));
    }

    #[test]
    fn summary_decodes_published_timestamps_and_omits_absent_fields() {
        let summary: AnnouncementSummary = serde_json::from_value(json!({
            "id": "01J3Q5Z8X9",
            "title": "News",
            "severity": "warning",
            "publishedAt": "2026-07-21T12:00:00Z",
            "expiresAt": null,
            "readAt": "2026-07-22T08:15:30.250Z"
        }))
        .unwrap();
        assert_eq!(
            summary.published_at,
            "2026-07-21T12:00:00Z".parse::<jiff::Timestamp>().unwrap()
        );
        assert_eq!(summary.expires_at, None);
        assert_eq!(
            serde_json::to_value(&summary).unwrap(),
            json!({
                "id": "01J3Q5Z8X9",
                "title": "News",
                "severity": "warning",
                "publishedAt": "2026-07-21T12:00:00Z",
                "readAt": "2026-07-22T08:15:30.250Z"
            })
        );
    }

    #[test]
    fn severity_displays_its_lowercase_name() {
        assert_eq!(AnnouncementSeverity::Info.to_string(), "info");
        assert_eq!(AnnouncementSeverity::Warning.to_string(), "warning");
        assert_eq!(AnnouncementSeverity::Critical.to_string(), "critical");
    }
}
