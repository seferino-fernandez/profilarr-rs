//! Wire models for Profilarr requests, responses, and operator-facing reports.
//!
//! The modules mirror the API domains:
//!
//! - [`announcements`] describes bulletin summaries and details.
//! - [`arr`] describes connected Radarr and Sonarr instances.
//! - [`backups`] describes archives, settings, and settings updates.
//! - [`databases`] describes linked databases and mutation inputs.
//! - [`jobs`] describes queue entries and their latest execution results.
//! - [`system`] describes health checks and aggregate status reports.
//!
//! Most response models preserve Profilarr's wire representation. The
//! [`JobReport`] and
//! [`StatusReport`] types provide operator-facing
//! names for queue and scheduler data without changing the underlying values.

pub mod announcements;
pub mod arr;
pub mod backups;
pub mod databases;
mod id;
pub mod jobs;
mod positive_id;
pub mod system;
pub mod timestamp;
mod wire;
mod wire_enum;

pub use announcements::{AnnouncementDetail, AnnouncementSeverity, AnnouncementSummary};
pub use arr::{ArrInstance, ArrType, CustomFormatRef, ScoreBreakdownItem};
pub use backups::{
    BackupCreateResponse, BackupFile, BackupName, BackupSchedule, BackupSettings,
    BackupSettingsUpdate, BackupUploadName, BackupUploadResponse, DeleteBackupResponse,
    MAX_BACKUP_UPLOAD_BYTES,
};
pub use databases::{
    ConflictStrategy, CreateDatabaseInput, DatabaseInstance, SyncTriggerResponse,
    UpdateDatabaseInput,
};
pub use id::{AnnouncementId, ArrInstanceId, CustomFormatId, DatabaseId, JobId};
pub use jobs::{JobReport, JobResponse, JobRunResult, JobRunStatus, JobSource, JobStatus};
pub use system::{
    HealthCheckResponse, HealthStatus, StatusAnnouncements, StatusArr, StatusArrDrift,
    StatusArrDriftDetails, StatusArrSync, StatusArrSyncQualityProfiles, StatusArrSyncSection,
    StatusBackups, StatusDatabase, StatusDatabaseCounts, StatusJobs, StatusJobsReport,
    StatusReport, StatusResponse, StatusSyncStrategy,
};
