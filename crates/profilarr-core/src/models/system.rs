//! Health checks and aggregate system-status models.
//!
//! [`HealthCheckResponse`] reports overall availability. [`StatusResponse`]
//! preserves the aggregate API response, and [`StatusReport`] renames queued
//! scheduler work for operator-facing output.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::wire_enum::wire_enum;
use super::{ArrInstanceId, ArrType, DatabaseId};

wire_enum! {
    open
    /// Summarizes whether Profilarr and its required subsystems are available.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum HealthStatus {
        /// Indicates that all required subsystems are healthy.
        #[default]
        Healthy => "healthy",
        /// Indicates that Profilarr is available with reduced functionality.
        Degraded => "degraded",
        /// Indicates that Profilarr cannot provide healthy service.
        Unhealthy => "unhealthy",
    }
}

/// Reports Profilarr's aggregate health at a specific server time.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckResponse {
    /// Records the aggregate health of Profilarr's required subsystems.
    pub status: HealthStatus,
    /// Records the server time at which health was reported.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub timestamp: Timestamp,
}

wire_enum! {
    open
    /// Indicates whether a linked database requires manual or automatic synchronization.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum StatusSyncStrategy {
        /// Runs synchronization only after an explicit request.
        #[default]
        Manual => "manual",
        /// Allows Profilarr to schedule synchronization automatically.
        Auto => "auto",
    }
}

/// Aggregates runtime, integration, scheduler, backup, and announcement status.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusResponse {
    /// Identifies the running Profilarr version.
    pub version: String,
    /// Measures server uptime in seconds.
    pub uptime: i64,
    /// Names the server's configured IANA timezone.
    pub timezone: String,
    /// Summarizes every linked configuration database.
    pub databases: Vec<StatusDatabase>,
    /// Summarizes every connected Radarr or Sonarr instance.
    pub arrs: Vec<StatusArr>,
    /// Summarizes active and queued jobs.
    pub jobs: StatusJobs,
    /// Summarizes automatic-backup state.
    pub backups: StatusBackups,
    /// Summarizes visible unread announcements.
    pub announcements: StatusAnnouncements,
}

/// Summarizes synchronization and entity counts for one linked database.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusDatabase {
    /// Identifies the linked database in Profilarr's local store.
    pub id: Option<DatabaseId>,
    /// Provides the operator-facing database name.
    pub name: String,
    /// Indicates whether the database participates in synchronization.
    pub enabled: bool,
    /// Records the last successful synchronization, or remains absent before success.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub last_synced_at: Option<Timestamp>,
    /// Indicates whether synchronization is manual or automatic.
    pub sync_strategy: StatusSyncStrategy,
    /// Counts configuration entities available from the database.
    pub counts: StatusDatabaseCounts,
}

/// Counts each configuration entity category in a linked database.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusDatabaseCounts {
    /// Counts custom formats available from the database.
    pub custom_formats: i64,
    /// Counts quality profiles available from the database.
    pub quality_profiles: i64,
    /// Counts regular expressions available from the database.
    pub regular_expressions: i64,
    /// Counts delay profiles available from the database.
    pub delay_profiles: i64,
}

/// Summarizes synchronization and drift for one connected Arr instance.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArr {
    /// Identifies the Arr instance in Profilarr's local store.
    pub id: Option<ArrInstanceId>,
    /// Provides the operator-facing instance name.
    pub name: String,
    /// Identifies the connected Arr application family using [`ArrType`];
    /// families beyond Radarr and Sonarr are represented by [`ArrType::Other`].
    #[serde(rename = "type")]
    pub arr_type: ArrType,
    /// Indicates whether the instance participates in synchronization.
    pub enabled: bool,
    /// Summarizes synchronization for each supported configuration section.
    pub sync: StatusArrSync,
    /// Holds the latest drift result, or remains absent before detection runs.
    pub drift: Option<StatusArrDrift>,
}

/// Groups synchronization state for the supported Arr configuration sections.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArrSync {
    /// Summarizes synchronized quality profiles and their latest state.
    pub quality_profiles: StatusArrSyncQualityProfiles,
    /// Summarizes delay-profile configuration and synchronization.
    pub delay_profiles: StatusArrSyncSection,
    /// Summarizes media-management configuration and synchronization.
    pub media_management: StatusArrSyncSection,
}

/// Summarizes quality-profile synchronization for one Arr instance.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArrSyncQualityProfiles {
    /// Counts synchronized quality profiles.
    pub count: i64,
    /// Contains the wire status: `idle`, `pending`, `in_progress`, or `failed`.
    pub status: String,
    /// Records the last successful synchronization, or remains absent before success.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub last_synced_at: Option<Timestamp>,
}

/// Summarizes configuration and synchronization for one Arr section.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArrSyncSection {
    /// Indicates whether Profilarr has configured this synchronization section.
    pub configured: bool,
    /// Contains the wire status: `idle`, `pending`, `in_progress`, or `failed`.
    pub status: String,
    /// Records the last successful synchronization, or remains absent before success.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub last_synced_at: Option<Timestamp>,
}

/// Reports whether an Arr instance differs from Profilarr's managed configuration.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArrDrift {
    /// Records when Profilarr last checked the instance for drift.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub last_checked_at: Timestamp,
    /// Indicates whether any supported configuration section drifted.
    pub drifted: bool,
    /// Counts drifted entries in each supported configuration section.
    pub details: StatusArrDriftDetails,
}

/// Counts drifted entries by Arr configuration section.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusArrDriftDetails {
    /// Counts drifted quality profiles.
    pub quality_profiles: i64,
    /// Counts drifted delay profiles.
    pub delay_profiles: i64,
    /// Counts drifted media-management configurations.
    pub media_management: i64,
}

/// Summarizes active, queued, and scheduled job activity.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusJobs {
    /// Counts jobs executing when the status response was produced.
    pub active: i64,
    /// Counts queue entries waiting for execution, including scheduled jobs.
    pub queued: i64,
    /// Records the earliest scheduled execution, or remains absent when none exist.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub next_run_at: Option<Timestamp>,
}

/// Summarizes automatic-backup availability and recent activity.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusBackups {
    /// Indicates whether Profilarr creates backups automatically.
    pub enabled: bool,
    /// Records the most recent backup, or remains absent before any backup.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub last_backup_at: Option<Timestamp>,
}

/// Summarizes announcements that are visible to the running Profilarr version.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatusAnnouncements {
    /// Counts unread announcements after expiry, withdrawal, and version filtering.
    pub unread: i64,
}

/// Presents queued scheduler entries as scheduled jobs for operator-facing output.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusJobsReport {
    /// Counts jobs executing when the status response was produced.
    pub active: i64,
    /// Counts queue entries waiting for their next scheduled execution.
    pub scheduled: i64,
    /// Records the earliest scheduled execution, or remains absent when none exist.
    #[serde(serialize_with = "crate::models::timestamp::option::serialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub next_run_at: Option<Timestamp>,
}

/// Presents aggregate system status with operator-facing scheduler terminology.
///
/// Conversion from [`StatusResponse`] preserves every value and renames
/// [`StatusJobs::queued`] to [`StatusJobsReport::scheduled`].
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    /// Identifies the running Profilarr version.
    pub version: String,
    /// Measures server uptime in seconds.
    pub uptime: i64,
    /// Names the server's configured IANA timezone.
    pub timezone: String,
    /// Summarizes every linked configuration database.
    pub databases: Vec<StatusDatabase>,
    /// Summarizes every connected Radarr or Sonarr instance.
    pub arrs: Vec<StatusArr>,
    /// Presents the job queue with scheduled-work terminology.
    pub jobs: StatusJobsReport,
    /// Summarizes automatic-backup state.
    pub backups: StatusBackups,
    /// Summarizes visible unread announcements.
    pub announcements: StatusAnnouncements,
}

impl From<StatusResponse> for StatusReport {
    fn from(status: StatusResponse) -> Self {
        Self {
            version: status.version,
            uptime: status.uptime,
            timezone: status.timezone,
            databases: status.databases,
            arrs: status.arrs,
            jobs: StatusJobsReport {
                active: status.jobs.active,
                scheduled: status.jobs.queued,
                next_run_at: status.jobs.next_run_at,
            },
            backups: status.backups,
            announcements: status.announcements,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{HealthCheckResponse, HealthStatus, StatusDatabase, StatusSyncStrategy};

    #[test]
    fn unknown_health_and_sync_strategy_round_trip_their_raw_values() {
        let health: HealthStatus = serde_json::from_value(json!("starting")).unwrap();
        assert_eq!(health, HealthStatus::Other("starting".into()));
        assert_eq!(serde_json::to_value(&health).unwrap(), json!("starting"));
        let strategy: StatusSyncStrategy = serde_json::from_value(json!("webhook")).unwrap();
        assert_eq!(strategy, StatusSyncStrategy::Other("webhook".into()));
        assert_eq!(serde_json::to_value(&strategy).unwrap(), json!("webhook"));
    }

    #[test]
    fn health_timestamp_reads_a_javascript_iso_string() {
        let health: HealthCheckResponse = serde_json::from_value(json!({
            "status": "healthy",
            "timestamp": "2026-07-21T12:00:00.123Z"
        }))
        .unwrap();
        assert_eq!(
            health.timestamp,
            "2026-07-21T12:00:00.123Z"
                .parse::<jiff::Timestamp>()
                .unwrap()
        );
    }

    #[test]
    fn database_status_reads_a_sqlite_sync_time_and_omits_an_absent_one() {
        let wire = json!({
            "id": 1,
            "name": "Dictionarry",
            "enabled": true,
            "lastSyncedAt": "2026-07-21 12:00:00",
            "syncStrategy": "auto",
            "counts": {
                "customFormats": 1, "qualityProfiles": 2,
                "regularExpressions": 3, "delayProfiles": 4
            }
        });
        let mut database: StatusDatabase = serde_json::from_value(wire).unwrap();
        assert_eq!(
            serde_json::to_value(&database).unwrap()["lastSyncedAt"],
            json!("2026-07-21T12:00:00Z")
        );
        database.last_synced_at = None;
        assert!(
            serde_json::to_value(&database)
                .unwrap()
                .get("lastSyncedAt")
                .is_none()
        );
    }
}
