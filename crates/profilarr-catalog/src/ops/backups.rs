//! Backup inventory, transfer and automatic-backup settings.

use profilarr_core::ProfilarrClient;
use profilarr_core::models::{
    BackupCreateResponse, BackupFile, BackupName, BackupSchedule, BackupSettings,
    BackupSettingsUpdate, DeleteBackupResponse,
};
use serde::Deserialize;

use super::NoParams;
#[cfg(feature = "cli")]
pub use super::backup_files::{Download, DownloadParams, DownloadedBackup, Upload, UploadParams};
use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// Lists backup archives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List;

impl Operation for List {
    type Params = NoParams;
    type Output = Vec<BackupFile>;
    const SPEC: Spec = spec! {
        name: "list_backups",
        title: "List Profilarr backups",
        about: "List backup archives.",
        policy: READ,
        view: View::Table(&[
            Column::new("/filename", "Filename"),
            Column::new("/created", "Created"),
            Column::new("/size", "Bytes"),
            Column::new("/sizeFormatted", "Size"),
        ]),
        cli: ("backups", "list"),
        mcp: (
            "profilarr_list_backups",
            "List Profilarr backup archives sorted newest first. Archives cannot be uploaded or downloaded over MCP",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.backups().list().await
    }
}

/// Creates a sanitized backup archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Create;

impl Operation for Create {
    type Params = NoParams;
    type Output = BackupCreateResponse;
    const SPEC: Spec = spec! {
        name: "create_backup",
        title: "Create Profilarr backup",
        about: "Create a sanitized backup archive.",
        long_about: "Create a sanitized backup archive. If automatic backups are disabled, Profilarr cancels a manually created backup job (\"Backups disabled\"); enable automatic backups first, or follow the returned job id to see its outcome.",
        policy: CLOSED_CREATE,
        view: View::Table(&[Column::new("/jobId", "Job ID")]),
        cli: ("backups", "create"),
        mcp: (
            "profilarr_create_backup",
            "Queue creation of a sanitized Profilarr backup; returns a job ID for profilarr_get_job. Profilarr cancels the job when automatic backups are disabled, so check it with profilarr_get_job (profilarr_get_backup_settings shows whether backups are enabled)",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.backups().create().await
    }
}

/// The server-side backup an operation targets.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BackupParams {
    /// Server-side backup filename returned by the backup list.
    pub filename: BackupName,
}

/// Permanently deletes a server-side backup archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Delete;

impl Operation for Delete {
    type Params = BackupParams;
    type Output = DeleteBackupResponse;
    const SPEC: Spec = spec! {
        name: "delete_backup",
        title: "Delete Profilarr backup",
        about: "Permanently delete a server-side backup archive.",
        policy: DELETE,
        view: View::Table(&[Column::new("/success", "Deleted")]),
        cli: ("backups", "delete"),
        mcp: (
            "profilarr_delete_backup",
            "Permanently delete one server-side Profilarr backup archive",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: BackupParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.backups().delete(&params.filename).await
    }
}

/// The columns the automatic-backup settings show.
const SETTINGS: View = View::Table(&[
    Column::new("/schedule", "Schedule"),
    Column::new("/retentionDays", "Retention Days"),
    Column::new("/enabled", "Enabled"),
    Column::new("/includeDatabase", "Database"),
    Column::new("/compressionEnabled", "Compression"),
]);

/// Shows automatic-backup settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings;

impl Operation for Settings {
    type Params = NoParams;
    type Output = BackupSettings;
    const SPEC: Spec = spec! {
        name: "get_backup_settings",
        title: "Get backup settings",
        about: "Show automatic-backup settings.",
        policy: READ,
        view: SETTINGS,
        cli: ("settings", "get"),
        mcp: (
            "profilarr_get_backup_settings",
            "Get Profilarr's automatic backup schedule and retention settings",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.backups().settings().await
    }
}

/// The automatic-backup settings to replace; at least one is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UpdateSettingsParams {
    /// Replacement automatic-backup cadence.
    #[cfg_attr(feature = "cli", arg(long, value_enum))]
    pub schedule: Option<BackupSchedule>,
    /// Replacement retention in days, 1 to 365.
    #[cfg_attr(feature = "cli", arg(long, value_parser = clap::value_parser!(i64).range(1..=365)))]
    #[cfg_attr(feature = "mcp", schemars(range(min = 1, max = 365)))]
    pub retention_days: Option<i64>,
    /// Enable or disable automatic backups.
    #[cfg_attr(feature = "cli", arg(long))]
    pub enabled: Option<bool>,
}

impl From<UpdateSettingsParams> for BackupSettingsUpdate {
    fn from(params: UpdateSettingsParams) -> Self {
        Self {
            schedule: params.schedule,
            retention_days: params.retention_days,
            enabled: params.enabled,
        }
    }
}

/// Partially updates automatic-backup settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdateSettings;

impl Operation for UpdateSettings {
    type Params = UpdateSettingsParams;
    type Output = BackupSettings;
    const SPEC: Spec = spec! {
        name: "update_backup_settings",
        title: "Update backup settings",
        about: "Partially update automatic-backup settings.",
        long_about: "Partially update automatic-backup settings. Lowering retention deletes older backup archives, including manual and uploaded ones, at the next daily cleanup.",
        policy: DESTRUCTIVE_UPDATE,
        view: SETTINGS,
        cli: ("settings", "update"),
        mcp: (
            "profilarr_update_backup_settings",
            "Partially update Profilarr's automatic backup schedule, retention, or enabled state. Lowering retention deletes older backup archives, including manual and uploaded ones, at the next daily cleanup",
        ),
    };

    fn check(params: &UpdateSettingsParams) -> profilarr_core::Result<()> {
        BackupSettingsUpdate::from(*params).validate()
    }

    async fn call(
        client: &ProfilarrClient,
        params: UpdateSettingsParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.backups().update_settings(&params.into()).await
    }
}

mcp_tools!(
    Create => "check with profilarr_list_backups",
    Delete => "check with profilarr_list_backups",
    Settings,
    UpdateSettings => "check with profilarr_get_backup_settings";
    lists: List
);

cli_shows!(List, Settings);

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Create {
    type Args = crate::cli::QueuedArgs<NoParams>;
    const EXAMPLES: Option<&'static str> =
        Some("Examples:\n  profilarr backups create\n  profilarr backups create --wait");
    const MAY_HAVE_RUN: Option<&'static str> = Some(
        "Profilarr may still have queued the backup; check with `profilarr status` and `profilarr backups list` before retrying",
    );

    fn params(args: &Self::Args) -> NoParams {
        args.params
    }

    fn report(
        args: &Self::Args,
        output: &BackupCreateResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Queued {
            job_id: output.job_id,
            wait: args.wait.options()?,
        })
    }
}

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Delete {
    type Args = BackupParams;

    fn params(args: &BackupParams) -> BackupParams {
        args.clone()
    }

    fn report(
        args: &BackupParams,
        _output: &DeleteBackupResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Backups(
            vec![args.filename.to_string()],
        )))
    }
}

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for UpdateSettings {
    type Args = UpdateSettingsParams;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr settings update --schedule weekly --retention-days 30\n  profilarr settings update --enabled false --yes",
    );

    fn params(args: &UpdateSettingsParams) -> UpdateSettingsParams {
        *args
    }

    fn report(
        _args: &UpdateSettingsParams,
        _output: &BackupSettings,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Singleton))
    }
}
