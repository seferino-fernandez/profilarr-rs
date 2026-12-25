//! Wire models for Profilarr requests and responses.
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
//! Response models keep the field names Profilarr sends. An identifier
//! of `None` means the server omitted the field.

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
pub use arr::{ArrInstance, ArrType};
pub use backups::{
    BackupCreateResponse, BackupFile, BackupName, BackupSchedule, BackupSettings,
    BackupSettingsUpdate, BackupUploadName, BackupUploadResponse, CurrentBackupSchedule,
    DeleteBackupResponse, MAX_BACKUP_UPLOAD_BYTES,
};
pub use databases::{
    ConflictStrategy, CreateDatabaseInput, CurrentConflictStrategy, DatabaseInstance,
    SyncTriggerResponse, UpdateDatabaseInput,
};
pub use id::{AnnouncementId, ArrInstanceId, DatabaseId, JobId};
pub use jobs::{JobResponse, JobRunResult, JobRunStatus, JobSource, JobStatus};
pub use system::{
    HealthCheckResponse, HealthStatus, StatusAnnouncements, StatusArr, StatusArrDrift,
    StatusArrDriftDetails, StatusArrSync, StatusArrSyncQualityProfiles, StatusArrSyncSection,
    StatusBackups, StatusDatabase, StatusDatabaseCounts, StatusJobs, StatusResponse,
    StatusSyncStrategy,
};
