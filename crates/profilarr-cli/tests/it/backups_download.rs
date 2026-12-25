//! `profilarr backups download` destination and output-format handling, and
//! the atomic transfers behind `backups download` and `backups upload`.

use std::path::{Path, PathBuf};

use profilarr_catalog::Operation;
use profilarr_catalog::ops::backups::{
    Download, DownloadParams, DownloadedBackup, Upload, UploadParams,
};
use profilarr_core::Method;
use profilarr_core::models::BackupName;
use profilarr_core::testing::{Canned, InMemory, StatusCode};

use crate::common::{client, run};

const ARCHIVE: &[u8] = b"\x1f\x8b\x08\x00fake-archive-bytes";

/// An upstream serving `body` as every stored backup.
fn archive_upstream(status: StatusCode, body: &'static [u8]) -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups/{filename}",
        Canned::status(status).with_body(body),
    );
    upstream
}

/// Removes a file written into the working directory, even when the test
/// fails first.
struct Removed(PathBuf);

impl Drop for Removed {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.0));
    }
}

#[test]
fn download_defaults_destination_to_server_side_filename() {
    // The default destination is relative to the working directory, which a
    // test cannot change without affecting the whole process, so the name is
    // unique to this run and removed afterwards.
    let filename = format!("backup-{}-default-destination.tar.gz", std::process::id());
    let written = Removed(PathBuf::from(&filename));
    let upstream = archive_upstream(StatusCode::OK, ARCHIVE);
    let ran = run(
        &["--output", "json", "backups", "download", &filename],
        &upstream,
    );
    ran.assert_code(0);
    assert!(
        ran.out
            .contains(&format!("\"destination\": \"{filename}\"")),
        "{}",
        ran.out
    );
    assert_eq!(std::fs::read(&written.0).unwrap(), ARCHIVE);
    assert_eq!(
        upstream.requests()[0].path,
        ["api", "v1", "backups", filename.as_str()]
    );
}

#[test]
fn download_writes_to_destination_in_every_output_format() {
    for format in ["table", "json", "csv"] {
        let scratch = tempfile::tempdir().unwrap();
        let destination = scratch.path().join("profilarr-backup.tar.gz");
        let upstream = archive_upstream(StatusCode::OK, ARCHIVE);
        run(
            &[
                "--output",
                format,
                "backups",
                "download",
                "backup-2026-07-21.tar.gz",
                "--dest",
                destination.to_str().unwrap(),
            ],
            &upstream,
        )
        .assert_code(0);
        assert_eq!(std::fs::read(&destination).unwrap(), ARCHIVE, "{format}");
    }
}

#[test]
fn a_directory_destination_receives_the_backup_under_its_own_name() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("backup-test.tar.gz");
    let download = |force: &[&str], body| {
        let mut args = vec![
            "--output",
            "json",
            "backups",
            "download",
            "backup-test.tar.gz",
        ];
        args.extend(["--dest", directory.path().to_str().unwrap()]);
        args.extend(force);
        run(&args, &archive_upstream(StatusCode::OK, body))
    };

    let saved = download(&[], b"first");
    saved.assert_code(0);
    let receipt: serde_json::Value = serde_json::from_str(&saved.out).unwrap();
    assert_eq!(receipt["destination"], destination.to_str().unwrap());
    assert_eq!(std::fs::read(&destination).unwrap(), b"first");

    let refused = download(&[], b"second");
    refused.assert_code(2);
    assert!(refused.err.contains("--force"), "{}", refused.err);
    assert_eq!(std::fs::read(&destination).unwrap(), b"first");

    download(&["--force"], b"second").assert_code(0);
    assert_eq!(std::fs::read(&destination).unwrap(), b"second");
}

/// The archive is complete and in place, so a directory that cannot be
/// listed, and so cannot be synced, fails nothing.
#[cfg(unix)]
#[test]
fn a_download_into_an_unreadable_directory_succeeds() {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;

    let scratch = tempfile::tempdir().unwrap();
    let directory = scratch.path().join("drop");
    std::fs::create_dir(&directory).unwrap();
    std::fs::set_permissions(&directory, Permissions::from_mode(0o300)).unwrap();
    let destination = directory.join("local.tar.gz");
    let ran = run(
        &[
            "backups",
            "download",
            "backup-test.tar.gz",
            "--dest",
            destination.to_str().unwrap(),
        ],
        &archive_upstream(StatusCode::OK, ARCHIVE),
    );
    std::fs::set_permissions(&directory, Permissions::from_mode(0o700)).unwrap();

    ran.assert_code(0);
    assert_eq!(std::fs::read(&destination).unwrap(), ARCHIVE);
}

#[test]
fn an_upload_that_is_not_a_backup_archive_is_an_invalid_path() {
    let ran = run(&["backups", "upload", "archive.zip"], &InMemory::new());
    ran.assert_code(2);
    assert!(
        ran.err
            .starts_with("profilarr: invalid path: must be a single .tar.gz"),
        "{}",
        ran.err
    );
}

#[test]
fn download_rejects_destination_on_output_format_flag() {
    let scratch = tempfile::tempdir().unwrap();
    let destination = scratch.path().join("x");
    let upstream = InMemory::new();
    let ran = run(
        &[
            "backups",
            "download",
            "backup-2026-07-21.tar.gz",
            "--output",
            destination.to_str().unwrap(),
        ],
        &upstream,
    );
    ran.assert_code(2);
    assert!(ran.err.contains("invalid value"), "{}", ran.err);
    assert!(ran.err.contains("--output"), "{}", ran.err);
    assert_eq!(upstream.requests(), []);
    assert!(!destination.exists());
}

#[expect(clippy::unwrap_used, reason = "the literal is a valid backup name")]
fn backup_name() -> BackupName {
    "backup-test.tar.gz".parse().unwrap()
}

async fn download(
    upstream: &InMemory,
    destination: &Path,
    force: bool,
) -> profilarr_core::Result<DownloadedBackup> {
    let params = DownloadParams {
        filename: backup_name(),
        dest: Some(destination.to_path_buf()),
        force,
    };
    Download::call(&client(upstream), params).await
}

#[tokio::test]
async fn download_is_atomic_and_requires_force_to_replace() {
    let upstream = archive_upstream(StatusCode::OK, b"replacement");
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("backup-test.tar.gz");
    tokio::fs::write(&destination, b"original").await.unwrap();

    let error = download(&upstream, &destination, false).await.unwrap_err();
    assert!(error.to_string().contains("--force"));
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"original");

    let result = download(&upstream, &destination, true).await.unwrap();
    assert_eq!(result.bytes, 11);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"replacement");
    assert_eq!(
        upstream.requests()[0].path,
        ["api", "v1", "backups", "backup-test.tar.gz"]
    );
}

#[tokio::test]
async fn failed_download_preserves_existing_destination() {
    let upstream = archive_upstream(StatusCode::INTERNAL_SERVER_ERROR, b"failed");
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("backup-test.tar.gz");
    tokio::fs::write(&destination, b"original").await.unwrap();

    download(&upstream, &destination, true).await.unwrap_err();
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"original");
}

#[tokio::test]
async fn upload_rejects_bad_extension_before_network_io() {
    let upstream = InMemory::new();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("backup.zip");
    tokio::fs::write(&path, b"archive").await.unwrap();
    let error = Upload::call(&client(&upstream), UploadParams { path })
        .await
        .unwrap_err();
    assert!(error.to_string().contains(".tar.gz"));
    assert_eq!(upstream.requests(), []);
}
