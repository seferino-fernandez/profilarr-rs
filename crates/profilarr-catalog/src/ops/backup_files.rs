//! Backup transfer between Profilarr and local files, which only the CLI
//! runs.

use std::io;
use std::path::{Path, PathBuf};
use std::pin::pin;

use profilarr_core::models::{BackupName, BackupUploadName, BackupUploadResponse};
use profilarr_core::{Error, ProfilarrClient};
use serde::Serialize;

use crate::atomic_file::{AtomicFile, Replace, context};
use crate::cli::ctrl_c;
use crate::macros::spec;
use crate::{Column, Operation, Spec, View};

/// The backup to download, and where to write it.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct DownloadParams {
    /// Server-side backup filename.
    pub filename: BackupName,
    /// Destination file, or a directory to save into under the server-side
    /// filename [default: the current directory].
    #[arg(long)]
    pub dest: Option<PathBuf>,
    /// Atomically replace an existing destination.
    #[arg(long)]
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
        long_about: "Download a sanitized backup archive atomically. The archive streams into a temporary file beside the destination, which replaces the destination only once complete; an existing destination is kept unless forced, and Ctrl-C removes the partial file. On Unix only its owner can read the saved file (mode 0600).",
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
    /// `force` is not set, or ends in a separator without being a directory,
    /// and [`Error::Io`] when the local file cannot be written, or, of kind
    /// [`Interrupted`](io::ErrorKind::Interrupted), when Ctrl-C stops the
    /// transfer. The destination is then left as it was.
    async fn call(
        client: &ProfilarrClient,
        params: DownloadParams,
    ) -> profilarr_core::Result<Self::Output> {
        let DownloadParams {
            filename,
            dest,
            force,
        } = params;
        let destination = match dest {
            Some(directory) if is_directory(&directory).await => directory.join(filename.as_str()),
            Some(file) => file,
            None => PathBuf::from(filename.as_str()),
        };
        // A dangling link exists too: only `force` may replace it.
        let exists = match tokio::fs::symlink_metadata(&destination).await {
            Ok(_metadata) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if destination
                    .to_string_lossy()
                    .ends_with(std::path::is_separator)
                {
                    return Err(Error::InvalidInput {
                        field: "dest",
                        message: format!("{} is not a directory", destination.display()),
                    });
                }
                false
            }
            Err(error) => {
                return Err(context(
                    error,
                    format!("failed to inspect {}", destination.display()),
                ));
            }
        };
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
        let mut interrupt = pin!(ctrl_c());
        // Polled once first, so Ctrl-C is caught from before the temporary
        // file exists.
        tokio::select! {
            biased;
            () = &mut interrupt => return Err(interrupted(&destination)),
            () = std::future::ready(()) => {}
        }
        let backups = client.backups();
        let mut file = AtomicFile::create(&destination, replace).await?;
        let bytes = tokio::select! {
            biased;
            () = &mut interrupt => return Err(interrupted(&destination)),
            received = backups.download(&filename, file.writer()) => received?,
        };
        file.commit().await?;
        Ok(DownloadedBackup {
            filename: filename.to_string(),
            destination: destination.display().to_string(),
            bytes,
        })
    }
}

/// A path that cannot be inspected is left for the write to report.
async fn is_directory(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_dir())
}

fn interrupted(destination: &Path) -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::Interrupted,
        format!("interrupted; {} is unchanged", destination.display()),
    ))
}

/// The local archive to upload.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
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

    fn check(params: &UploadParams) -> profilarr_core::Result<()> {
        upload_name(&params.path).map(drop)
    }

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
                error,
                format!("failed to inspect upload {}", path.display()),
            )
        })?;
        if !metadata.is_file() {
            return Err(Error::InvalidInput {
                field: "path",
                message: format!("{} is not a regular file", path.display()),
            });
        }
        let filename = upload_name(&path)?;
        let unreadable =
            |error| context(error, format!("failed to open upload {}", path.display()));
        let reader = tokio::fs::File::open(&path).await.map_err(unreadable)?;
        // The opened file's size, in case the path was replaced since.
        let size = reader.metadata().await.map_err(unreadable)?.len();
        client.backups().upload(&filename, reader, size).await
    }
}

/// The name the archive at `path` is uploaded under.
fn upload_name(path: &Path) -> profilarr_core::Result<BackupUploadName> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::InvalidInput {
            field: "path",
            message: "the file name must be valid UTF-8".to_string(),
        })?
        .parse::<BackupUploadName>()
        .map_err(|mut error| {
            if let Error::InvalidInput { field, .. } = &mut error {
                *field = "path";
            }
            error
        })
}

impl crate::cli::CliOperation for Download {
    type Args = DownloadParams;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr backups download backup-2026-07-21-120000.tar.gz\n  profilarr backups download backup-2026-07-21-120000.tar.gz --dest latest.tar.gz --force\n  profilarr backups download backup-2026-07-21-120000.tar.gz --dest ~/backups",
    );

    fn params(args: &DownloadParams) -> DownloadParams {
        args.clone()
    }
}

impl crate::cli::CliOperation for Upload {
    type Args = UploadParams;
    const MAY_HAVE_RUN: Option<&'static str> = Some(
        "Profilarr may still have stored the backup; check with `profilarr backups list` before retrying",
    );

    fn params(args: &UploadParams) -> UploadParams {
        args.clone()
    }

    fn report(
        _args: &UploadParams,
        output: &BackupUploadResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Backups(
            output.filename.iter().cloned().collect(),
        )))
    }
}
