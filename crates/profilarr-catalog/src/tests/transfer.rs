//! The transfer operations' local file handling: atomic downloads and
//! uploads checked before any request.

use std::path::Path;

use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_core::{Error, Method};

use super::operations::client;
use crate::Operation;
use crate::ops::backups::{Download, DownloadParams, Upload, UploadParams};

const BACKUP: &str = "backup-2026-07-21.tar.gz";

fn archive(body: &'static [u8]) -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups/{filename}",
        Canned::status(StatusCode::OK).with_body(body),
    );
    upstream
}

async fn download(
    upstream: &InMemory,
    destination: &Path,
    force: bool,
) -> profilarr_core::Result<u64> {
    Download::call(
        &client(upstream),
        DownloadParams {
            filename: BACKUP.parse().unwrap(),
            dest: Some(destination.to_path_buf()),
            force,
        },
    )
    .await
    .map(|downloaded| downloaded.bytes)
}

#[tokio::test(flavor = "multi_thread")]
async fn download_keeps_an_existing_destination_unless_forced() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("local.tar.gz");
    tokio::fs::write(&destination, b"original").await.unwrap();
    let upstream = archive(b"replacement");

    let error = download(&upstream, &destination, false).await.unwrap_err();
    assert!(
        matches!(&error, Error::InvalidInput { field: "dest", message } if message.contains("--force")),
        "{error:?}"
    );
    assert_eq!(upstream.requests(), []);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"original");

    assert_eq!(download(&upstream, &destination, true).await.unwrap(), 11);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"replacement");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_download_leaves_the_destination_alone() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("local.tar.gz");
    tokio::fs::write(&destination, b"original").await.unwrap();
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups/{filename}",
        Canned::status(StatusCode::INTERNAL_SERVER_ERROR).with_body("failed"),
    );

    download(&upstream, &destination, true).await.unwrap_err();
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"original");
}

async fn upload(path: &Path) -> profilarr_core::Result<()> {
    let upstream = InMemory::new();
    let result = Upload::call(
        &client(&upstream),
        UploadParams {
            path: path.to_path_buf(),
        },
    )
    .await;
    assert_eq!(upstream.requests(), [], "{path:?} reached Profilarr");
    result.map(drop)
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_rejects_what_is_not_a_backup_archive_before_any_request() {
    let directory = tempfile::tempdir().unwrap();
    let zip = directory.path().join("backup.zip");
    tokio::fs::write(&zip, b"archive").await.unwrap();
    let wrong_extension = upload(&zip).await.unwrap_err();
    assert!(
        wrong_extension.to_string().contains(".tar.gz"),
        "{wrong_extension}"
    );

    let folder = directory.path().join("folder.tar.gz");
    tokio::fs::create_dir(&folder).await.unwrap();
    let directory_error = upload(&folder).await.unwrap_err();
    assert!(
        matches!(&directory_error, Error::InvalidInput { field: "path", message } if message.ends_with("is not a regular file")),
        "{directory_error:?}"
    );

    let missing = directory.path().join("missing.tar.gz");
    let missing_error = upload(&missing).await.unwrap_err();
    let source = std::error::Error::source(&missing_error).map(ToString::to_string);
    assert!(
        matches!(missing_error, Error::Io(_))
            && source
                .as_deref()
                .is_some_and(|source| source.starts_with("failed to inspect upload")),
        "{source:?}"
    );
}
