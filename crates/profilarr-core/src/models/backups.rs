//! Backup archive metadata, automatic scheduling, and settings updates.
//!
//! [`BackupFile`] describes stored archives, while [`BackupSettings`] reports
//! automatic-backup behavior. [`BackupSettingsUpdate`] changes some of it.
//!
//! Requests take the strict [`BackupName`], [`BackupUploadName`] and
//! [`BackupSchedule`]; responses carry whatever Profilarr sent.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::wire_enum::wire_enum;
use crate::models::JobId;
use crate::{Error, Result};

/// Limits backup uploads to the 1,073,741,824-byte maximum accepted by Profilarr.
pub const MAX_BACKUP_UPLOAD_BYTES: u64 = 1_073_741_824;

wire_enum! {
    request "schedule"
    /// Selects how often Profilarr creates automatic backups.
    ///
    /// Parsing accepts only the exact lowercase wire spelling.
    ///
    /// ```
    /// use std::assert_matches;
    ///
    /// use profilarr_core::{Error, models::BackupSchedule};
    ///
    /// let value = BackupSchedule::Hourly;
    /// assert_eq!(value.to_string().parse::<BackupSchedule>()?, value);
    /// assert_matches!("Hourly".parse::<BackupSchedule>(), Err(Error::InvalidInput { .. }));
    /// # Ok::<(), Error>(())
    /// ```
    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
    pub enum BackupSchedule {
        /// Runs an automatic backup every hour.
        Hourly => "hourly",
        /// Runs an automatic backup every day.
        #[default]
        Daily => "daily",
        /// Runs an automatic backup every week.
        Weekly => "weekly",
        /// Runs an automatic backup every month.
        Monthly => "monthly",
    }
}

wire_enum! {
    open
    /// Reports how often Profilarr creates automatic backups.
    ///
    /// An update takes the strict [`BackupSchedule`] instead; parse one from
    /// [`Self::as_str`] to send a reported schedule back.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum CurrentBackupSchedule {
        /// Runs an automatic backup every hour.
        Hourly => "hourly",
        /// Runs an automatic backup every day.
        #[default]
        Daily => "daily",
        /// Runs an automatic backup every week.
        Weekly => "weekly",
        /// Runs an automatic backup every month.
        Monthly => "monthly",
    }
}

/// Reports whether `value` is one `.tar.gz` path segment that cannot climb
/// out of Profilarr's backup directory and holds no control character.
fn is_tar_gz_segment(value: &str) -> bool {
    value.ends_with(".tar.gz")
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains("..")
        && !value.contains(char::is_control)
}

/// Names a backup archive stored by Profilarr: a single `backup-*.tar.gz`
/// path segment without control characters.
///
/// Download and deletion take this type, so an unsafe name is rejected when
/// it is parsed, before any request is built.
///
/// ```
/// use std::assert_matches;
///
/// use profilarr_core::{Error, models::BackupName};
///
/// let name: BackupName = "backup-2026-07-21.tar.gz".parse()?;
/// assert_eq!(name.as_str(), "backup-2026-07-21.tar.gz");
/// assert_matches!(
///     "backup-../../etc.tar.gz".parse::<BackupName>(),
///     Err(Error::InvalidInput { field: "filename", .. })
/// );
/// # Ok::<(), Error>(())
/// ```
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub struct BackupName(String);

impl BackupName {
    /// Returns the archive name as stored by Profilarr.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for BackupName {
    type Error = Error;

    /// Accepts a single `backup-*.tar.gz` path segment without control
    /// characters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `filename` for any other
    /// value.
    fn try_from(value: String) -> Result<Self> {
        if value.starts_with("backup-") && is_tar_gz_segment(&value) {
            Ok(Self(value))
        } else {
            Err(Error::InvalidInput {
                field: "filename",
                message: "must be a single backup-*.tar.gz path segment without control characters"
                    .to_string(),
            })
        }
    }
}

impl std::str::FromStr for BackupName {
    type Err = Error;

    /// Parses a single `backup-*.tar.gz` path segment without control
    /// characters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `filename` for any other
    /// value.
    fn from_str(value: &str) -> Result<Self> {
        Self::try_from(value.to_string())
    }
}

impl From<BackupName> for String {
    fn from(value: BackupName) -> Self {
        value.0
    }
}

impl std::fmt::Display for BackupName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Names a backup archive to upload: a single `*.tar.gz` path segment without
/// control characters.
///
/// Profilarr accepts uploads under any archive name and may store them under
/// a different one, so this rule is looser than [`BackupName`].
///
/// ```
/// use std::assert_matches;
///
/// use profilarr_core::{Error, models::BackupUploadName};
///
/// let name: BackupUploadName = "Source-Backup.tar.gz".parse()?;
/// assert_eq!(name.as_str(), "Source-Backup.tar.gz");
/// assert_matches!(
///     "archive.zip".parse::<BackupUploadName>(),
///     Err(Error::InvalidInput { field: "filename", .. })
/// );
/// # Ok::<(), Error>(())
/// ```
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub struct BackupUploadName(String);

impl BackupUploadName {
    /// Returns the archive name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for BackupUploadName {
    type Error = Error;

    /// Accepts a single `*.tar.gz` path segment without control
    /// characters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `filename` for any other
    /// value.
    fn try_from(value: String) -> Result<Self> {
        if is_tar_gz_segment(&value) {
            Ok(Self(value))
        } else {
            Err(Error::InvalidInput {
                field: "filename",
                message: "must be a single .tar.gz path segment without control characters"
                    .to_string(),
            })
        }
    }
}

impl std::str::FromStr for BackupUploadName {
    type Err = Error;

    /// Parses a single `*.tar.gz` path segment without control
    /// characters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `filename` for any other
    /// value.
    fn from_str(value: &str) -> Result<Self> {
        Self::try_from(value.to_string())
    }
}

impl From<BackupUploadName> for String {
    fn from(value: BackupUploadName) -> Self {
        value.0
    }
}

impl std::fmt::Display for BackupUploadName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Describes a backup archive available from Profilarr.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    /// Names the stored archive as Profilarr reports it. Parse it as a
    /// [`BackupName`] to download or delete the archive.
    pub filename: Option<String>,
    /// Records the archive modification time used as its creation time.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub created: Timestamp,
    /// Measures the archive size in bytes.
    pub size: i64,
    /// Provides the server-formatted archive size for display.
    pub size_formatted: String,
}

/// Identifies the asynchronous job queued to create a backup.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupCreateResponse {
    /// Identifies the job to poll through the jobs API.
    pub job_id: Option<JobId>,
}

/// Describes the archive stored after a successful backup upload.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupUploadResponse {
    /// Names the stored archive, which may differ from the uploaded name. Parse
    /// it as a [`BackupName`] to download or delete the archive.
    pub filename: Option<String>,
    /// Measures the stored archive size in bytes.
    pub size: i64,
    /// Provides the server-formatted archive size for display.
    pub size_formatted: String,
}

/// Reports whether Profilarr deleted the requested backup archive.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DeleteBackupResponse {
    /// Indicates that the requested archive was deleted.
    pub success: bool,
}

/// Describes Profilarr's active automatic-backup policy.
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    /// Reports the cadence used when automatic backups are enabled.
    pub schedule: CurrentBackupSchedule,
    /// Sets how many days archives remain before automatic cleanup.
    pub retention_days: i64,
    /// Controls whether Profilarr creates backups automatically.
    pub enabled: bool,
    /// Controls whether generated archives include the Profilarr database.
    pub include_database: bool,
    /// Controls whether Profilarr compresses generated archives.
    pub compression_enabled: bool,
}

/// Changes only the automatic-backup settings whose fields are present.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupSettingsUpdate {
    /// Replaces the automatic-backup cadence when present.
    pub schedule: Option<BackupSchedule>,
    /// Replaces the retention duration with a value from 1 through 365 days.
    pub retention_days: Option<i64>,
    /// Enables or disables automatic backups when present.
    pub enabled: Option<bool>,
}

impl BackupSettingsUpdate {
    /// Checks that the update changes a setting and has a valid retention duration.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::assert_matches;
    ///
    /// use profilarr_core::Error;
    /// use profilarr_core::models::BackupSettingsUpdate;
    ///
    /// let update = BackupSettingsUpdate {
    ///     enabled: Some(true),
    ///     ..BackupSettingsUpdate::default()
    /// };
    /// update.validate()?;
    ///
    /// let error = BackupSettingsUpdate::default().validate();
    /// assert_matches!(
    ///     error,
    ///     Err(Error::InvalidInput {
    ///         field: "backup settings",
    ///         ..
    ///     })
    /// );
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] with the field `backup settings` when no
    /// setting is present. Returns the same variant with the field
    /// `retention_days` when the supplied duration is outside 1 through 365.
    pub fn validate(&self) -> Result<()> {
        if self.schedule.is_none() && self.retention_days.is_none() && self.enabled.is_none() {
            return Err(Error::InvalidInput {
                field: "backup settings",
                message: "at least one setting must be provided".to_string(),
            });
        }
        if let Some(retention_days) = self.retention_days
            && !(1..=365).contains(&retention_days)
        {
            return Err(Error::InvalidInput {
                field: "retention_days",
                message: "must be between 1 and 365".to_string(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::{BackupName, BackupSchedule, BackupSettingsUpdate, BackupUploadName};
    use crate::Error;

    /// Names that break exactly one shared segment rule each.
    const UNSAFE_SEGMENTS: [&str; 5] = [
        "backup-2026-07-21.zip",
        "backup-a/b.tar.gz",
        "backup-a\\b.tar.gz",
        "backup-a..b.tar.gz",
        "backup-a\tb.tar.gz",
    ];

    #[test]
    fn backup_name_accepts_a_backup_archive_segment() {
        for value in [
            "backup-2026-07-21.tar.gz",
            "backup-2026-03-15-100005.tar.gz",
        ] {
            let name: BackupName = value.parse().unwrap();
            assert_eq!(name.as_str(), value);
            assert_eq!(name.to_string(), value);
            assert_eq!(String::from(name.clone()), value);
            let wire = serde_json::to_value(&name).unwrap();
            assert_eq!(wire, serde_json::json!(value));
            assert_eq!(serde_json::from_value::<BackupName>(wire).unwrap(), name);
        }
    }

    #[test]
    fn backup_name_rejects_unsafe_and_non_backup_names() {
        for value in UNSAFE_SEGMENTS
            .into_iter()
            .chain(["not-a-backup.tar.gz", "backup-../../etc.tar.gz"])
        {
            let error = value.parse::<BackupName>().unwrap_err();
            assert_matches!(
                &error,
                Error::InvalidInput { field: "filename", message }
                    if message.contains("backup-*.tar.gz"),
                "{value}"
            );
            serde_json::from_value::<BackupName>(serde_json::json!(value)).unwrap_err();
        }
    }

    #[test]
    fn upload_name_accepts_any_archive_segment() {
        for value in ["Source-Backup.tar.gz", "backup-2026-07-21.tar.gz"] {
            let name: BackupUploadName = value.parse().unwrap();
            assert_eq!(name.as_str(), value);
            assert_eq!(name.to_string(), value);
            assert_eq!(String::from(name.clone()), value);
            let wire = serde_json::to_value(&name).unwrap();
            assert_eq!(wire, serde_json::json!(value));
            assert_eq!(
                serde_json::from_value::<BackupUploadName>(wire).unwrap(),
                name
            );
        }
    }

    #[test]
    fn upload_name_rejects_unsafe_names() {
        for value in UNSAFE_SEGMENTS.into_iter().chain(["../../etc/passwd"]) {
            let error = value.parse::<BackupUploadName>().unwrap_err();
            assert_matches!(
                &error,
                Error::InvalidInput { field: "filename", message }
                    if message.contains(".tar.gz path segment"),
                "{value}"
            );
            serde_json::from_value::<BackupUploadName>(serde_json::json!(value)).unwrap_err();
        }
    }

    #[test]
    fn backup_file_reads_a_javascript_iso_creation_time() {
        let file: super::BackupFile = serde_json::from_value(serde_json::json!({
            "filename": "backup-2026-07-21.tar.gz",
            "created": "2026-07-21T12:00:00.250Z",
            "size": 10,
            "sizeFormatted": "10 B"
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(&file).unwrap()["created"],
            "2026-07-21T12:00:00.250Z"
        );
    }

    #[test]
    fn responses_accept_a_file_name_no_request_would_send() {
        for filename in ["../old backup.zip", "backup-a\tb.tar.gz", ""] {
            let listed = serde_json::json!({
                "filename": filename,
                "created": "2026-07-21T12:00:00Z",
                "size": 10,
                "sizeFormatted": "10 B"
            });
            let file: super::BackupFile = serde_json::from_value(listed.clone()).unwrap();
            assert_eq!(serde_json::to_value(&file).unwrap(), listed);

            let stored = serde_json::json!({
                "filename": filename,
                "size": 10,
                "sizeFormatted": "10 B"
            });
            let upload: super::BackupUploadResponse =
                serde_json::from_value(stored.clone()).unwrap();
            assert_eq!(serde_json::to_value(&upload).unwrap(), stored);
        }
    }

    #[test]
    fn settings_keep_a_schedule_this_client_does_not_know() {
        let wire = serde_json::json!({
            "schedule": "fortnightly",
            "retentionDays": 30,
            "enabled": true,
            "includeDatabase": true,
            "compressionEnabled": true
        });
        let settings: super::BackupSettings = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(settings.schedule.to_string(), "fortnightly");
        assert_eq!(serde_json::to_value(&settings).unwrap(), wire);
    }

    #[test]
    fn settings_update_sends_only_present_fields() {
        let update = BackupSettingsUpdate {
            schedule: Some(BackupSchedule::Weekly),
            ..BackupSettingsUpdate::default()
        };
        assert_eq!(
            serde_json::to_value(&update).unwrap(),
            serde_json::json!({"schedule": "weekly"})
        );
    }

    #[test]
    fn settings_update_requires_a_field() {
        let error = BackupSettingsUpdate::default().validate().unwrap_err();
        assert!(error.to_string().contains("at least one"));
    }

    /// An update that changes only the retention duration.
    fn retention(days: i64) -> BackupSettingsUpdate {
        BackupSettingsUpdate {
            retention_days: Some(days),
            ..BackupSettingsUpdate::default()
        }
    }

    #[test]
    fn settings_update_accepts_the_shortest_and_longest_retention() {
        for days in [1, 365] {
            retention(days).validate().unwrap();
        }
    }

    #[test]
    fn settings_update_rejects_retention_just_outside_the_bounds() {
        for days in [0, 366] {
            assert_matches!(
                retention(days).validate(),
                Err(Error::InvalidInput {
                    field: "retention_days",
                    ..
                }),
                "{days}"
            );
        }
    }

    #[test]
    fn schedule_round_trips_every_wire_spelling() {
        for value in [
            BackupSchedule::Hourly,
            BackupSchedule::Daily,
            BackupSchedule::Weekly,
            BackupSchedule::Monthly,
        ] {
            assert_eq!(value.to_string().parse::<BackupSchedule>().unwrap(), value);
            assert_eq!(
                serde_json::to_value(value).unwrap(),
                serde_json::json!(value.as_str())
            );
        }
    }

    #[test]
    fn schedule_rejects_non_wire_spellings() {
        for value in ["Hourly", "", "never"] {
            let error = value.parse::<BackupSchedule>().unwrap_err();
            assert_matches!(
                &error,
                Error::InvalidInput {
                    field: "schedule",
                    ..
                }
            );
            let message = error.to_string();
            assert!(message.contains(&format!("{value:?}")));
            for variant in [
                BackupSchedule::Hourly,
                BackupSchedule::Daily,
                BackupSchedule::Weekly,
                BackupSchedule::Monthly,
            ] {
                assert!(message.contains(variant.as_str()));
            }
        }
    }
}
