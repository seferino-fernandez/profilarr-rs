//! Backup transfer between Profilarr and local files, which only the CLI
//! runs.

use std::path::PathBuf;

use profilarr_core::models::{BackupName, BackupUploadName, BackupUploadResponse};
use profilarr_core::{Error, ProfilarrClient};
use serde::{Deserialize, Serialize};

use crate::atomic_file::{AtomicFile, Replace, context};
use crate::macros::spec;
use crate::{Column, Operation, Spec, View};

/// The backup to download, and where to write it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[serde(deny_unknown_fields)]
pub struct DownloadParams {
    /// Server-side backup filename.
    pub filename: BackupName,
    /// Destination path; defaults to the server-side filename.
    #[cfg_attr(feature = "cli", arg(long))]
    pub dest: Option<PathBuf>,
    /// Atomically replace an existing destination.
    #[cfg_attr(feature = "cli", arg(long))]
    #[serde(default)]
    pub force: bool,
}

/// A backup archive written to a local file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DownloadedBackup {
    /// The server-side backup filename.
    pub filename: String,
    /// The local file the archive was written to.
    pub destination: String,
    /// The archive's size in bytes.
    pub bytes: u64,
}

/// Downloads a sanitized backup archive atomically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Download;

impl Operation for Download {
    type Params = DownloadParams;
    type Output = DownloadedBackup;
    const SPEC: Spec = spec! {
        name: "download_backup",
        title: "Download Profilarr backup",
        about: "Download a sanitized backup archive atomically.",
        long_about: "Download a sanitized backup archive atomically. The archive streams into a temporary file beside the destination, which replaces the destination only once complete; an existing destination is kept unless forced.",
        policy: READ,
        view: View::Table(&[
            Column::new("/filename", "Filename"),
            Column::new("/destination", "Destination"),
            Column::new("/bytes", "Bytes"),
        ]),
        cli: ("backups", "download"),
        cli_only: "It writes a file on the machine running the command.",
    };

    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] when the destination exists and
    /// `force` is not set, and [`Error::Io`] when the local file cannot be
    /// written; the destination is then left as it was.
    async fn call(
        client: &ProfilarrClient,
        params: DownloadParams,
    ) -> profilarr_core::Result<Self::Output> {
        let DownloadParams {
            filename,
            dest,
            force,
        } = params;
        let destination = dest.unwrap_or_else(|| PathBuf::from(filename.as_str()));
        let exists = tokio::fs::try_exists(&destination).await.map_err(|error| {
            context(
                &error,
                &format!("failed to inspect {}", destination.display()),
            )
        })?;
        if exists && !force {
            return Err(Error::InvalidInput {
                field: "dest",
                message: format!(
                    "{} already exists; pass --force to replace it",
                    destination.display()
                ),
            });
        }
        let replace = if force {
            Replace::Overwrite
        } else {
            Replace::NoClobber
        };
        let mut file = AtomicFile::create(&destination, replace).await?;
        let bytes = client.backups().download(&filename, file.writer()).await?;
        file.commit().await?;
        Ok(DownloadedBackup {
            filename: filename.to_string(),
            destination: destination.display().to_string(),
            bytes,
        })
    }
}

/// The local archive to upload.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[serde(deny_unknown_fields)]
pub struct UploadParams {
    /// Local `.tar.gz` archive path.
    pub path: PathBuf,
}

/// Uploads a local `.tar.gz` backup archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Upload;

impl Operation for Upload {
    type Params = UploadParams;
    type Output = BackupUploadResponse;
    const SPEC: Spec = spec! {
        name: "upload_backup",
        title: "Upload Profilarr backup",
        about: "Upload a local `.tar.gz` backup archive.",
        policy: CLOSED_CREATE,
        view: View::Table(&[
            Column::new("/filename", "Filename"),
            Column::new("/size", "Bytes"),
            Column::new("/sizeFormatted", "Size"),
        ]),
        cli: ("backups", "upload"),
        cli_only: "It reads a file on the machine running the command.",
    };

    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] when the path is not a regular file or
    /// its name is not a valid backup name, and [`Error::Io`] when it cannot
    /// be read, before any request.
    async fn call(
        client: &ProfilarrClient,
        params: UploadParams,
    ) -> profilarr_core::Result<Self::Output> {
        let path = params.path;
        let metadata = tokio::fs::metadata(&path).await.map_err(|error| {
            context(
                &error,
                &format!("failed to inspect upload {}", path.display()),
            )
        })?;
        if !metadata.is_file() {
            return Err(Error::InvalidInput {
                field: "path",
                message: format!("{} is not a regular file", path.display()),
            });
        }
        let filename: BackupUploadName = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::InvalidInput {
                field: "path",
                message: "the file name must be valid UTF-8".to_string(),
            })?
            .parse()?;
        let reader = tokio::fs::File::open(&path).await.map_err(|error| {
            context(&error, &format!("failed to open upload {}", path.display()))
        })?;
        client
            .backups()
            .upload(&filename, reader, metadata.len())
            .await
    }
}

impl crate::cli::CliOperation for Download {
    type Args = DownloadParams;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr backups download backup-2026-07-21-120000.tar.gz\n  profilarr backups download backup-2026-07-21-120000.tar.gz --dest latest.tar.gz --force",
    );

    fn params(args: &DownloadParams) -> DownloadParams {
        args.clone()
    }
}

impl crate::cli::CliOperation for Upload {
    type Args = UploadParams;

    /// A name that is not UTF-8 is left for the upload itself to reject.
    fn check(args: &UploadParams) -> profilarr_core::Result<()> {
        if let Some(name) = args.path.file_name().and_then(std::ffi::OsStr::to_str) {
            name.parse::<BackupUploadName>()?;
        }
        Ok(())
    }

    fn params(args: &UploadParams) -> UploadParams {
        args.clone()
    }

    fn report(
        _args: &UploadParams,
        output: &BackupUploadResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Backups(
            output.filename.iter().map(ToString::to_string).collect(),
        )))
    }
}
