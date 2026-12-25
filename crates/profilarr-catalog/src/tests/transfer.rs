//! The transfer operations' local file handling: atomic downloads and
//! uploads checked before any request.

use std::assert_matches;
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

    assert_matches!(
        download(&upstream, &destination, false).await,
        Err(Error::InvalidInput { field: "dest", message }) if message.contains("--force")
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

#[tokio::test]
async fn a_missing_directory_is_not_a_destination() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing/");
    let upstream = archive(b"archive");

    assert_matches!(
        download(&upstream, &missing, true).await,
        Err(Error::InvalidInput { field: "dest", message })
            if message.ends_with("is not a directory")
    );
    assert_eq!(upstream.requests(), []);
}

/// What stops the look at `file/` is reported, not guessed to be a missing
/// directory.
#[cfg(unix)]
#[tokio::test]
async fn a_destination_that_cannot_be_inspected_says_so() {
    let directory = tempfile::tempdir().unwrap();
    tokio::fs::write(directory.path().join("file"), b"original")
        .await
        .unwrap();
    let upstream = archive(b"archive");

    let error = download(&upstream, &directory.path().join("file/"), true)
        .await
        .unwrap_err();

    let source = std::error::Error::source(&error).map(ToString::to_string);
    assert_matches!(source, Some(source) if source.starts_with("failed to inspect"));
    assert_eq!(upstream.requests(), []);
}

#[cfg(unix)]
#[tokio::test]
async fn a_dangling_link_counts_as_an_existing_destination() {
    let directory = tempfile::tempdir().unwrap();
    let link = directory.path().join("link.tar.gz");
    std::os::unix::fs::symlink(directory.path().join("nowhere"), &link).unwrap();
    let upstream = archive(b"archive");

    assert_matches!(
        download(&upstream, &link, false).await,
        Err(Error::InvalidInput { field: "dest", message }) if message.contains("--force")
    );
    assert_eq!(upstream.requests(), []);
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
    assert_matches!(
        upload(&folder).await,
        Err(Error::InvalidInput { field: "path", message })
            if message.ends_with("is not a regular file")
    );

    let missing = directory.path().join("missing.tar.gz");
    let missing_error = upload(&missing).await.unwrap_err();
    let source = std::error::Error::source(&missing_error).map(ToString::to_string);
    assert_matches!(missing_error, Error::Io(_));
    assert_matches!(source, Some(source) if source.starts_with("failed to inspect upload"));
}
