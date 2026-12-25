//! Durable, atomic file replacement for downloads.
//!
//! Bytes go to a temporary file beside the destination; [`AtomicFile::commit`]
//! syncs it, renames it into place, then fsyncs the parent directory so the
//! new directory entry survives a crash. Every blocking filesystem step runs
//! on tokio's blocking pool.
//!
//! The rename has two effects a plain write would not: on Unix the file is
//! readable and writable by its owner alone (mode 0600), and a destination
//! that is a symbolic link is replaced rather than written through.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use profilarr_core::{Error, Result};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

/// What [`AtomicFile::commit`] does when the destination already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replace {
    /// Replace an existing destination.
    Overwrite,
    /// Refuse to replace an existing destination.
    NoClobber,
}

/// A temporary file that becomes `destination` on [`commit`](Self::commit).
///
/// Dropping it uncommitted removes the temporary file. That removal is a
/// synchronous unlink on the dropping thread, even inside an async task.
pub(crate) struct AtomicFile {
    file: tokio::fs::File,
    temporary: NamedTempFile,
    destination: PathBuf,
    parent: PathBuf,
    replace: Replace,
}

impl AtomicFile {
    /// Creates a temporary file in `destination`'s directory.
    pub(crate) async fn create(destination: &Path, replace: Replace) -> Result<Self> {
        let destination = destination.to_path_buf();
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let (temporary, reopened, destination, parent) =
            tokio::task::spawn_blocking(move || -> Result<_> {
                let temporary = NamedTempFile::new_in(&parent).map_err(|error| {
                    context(
                        error,
                        format!(
                            "failed to create a temporary download beside {}",
                            destination.display()
                        ),
                    )
                })?;
                let reopened = temporary.reopen().map_err(|error| {
                    context(
                        error,
                        format!(
                            "failed to open temporary download for {}",
                            destination.display()
                        ),
                    )
                })?;
                Ok((temporary, reopened, destination, parent))
            })
            .await
            .map_err(|error| Error::Io(io::Error::other(error)))??;
        Ok(Self {
            file: tokio::fs::File::from_std(reopened),
            temporary,
            destination,
            parent,
            replace,
        })
    }

    /// The async writer for the temporary file.
    pub(crate) const fn writer(&mut self) -> &mut tokio::fs::File {
        &mut self.file
    }

    /// Syncs the temporary file, moves it to the destination, then fsyncs
    /// the destination's directory (Unix only).
    ///
    /// An error means the destination is as it was: once the file is in place
    /// it is complete, so a directory that cannot be synced is not one.
    pub(crate) async fn commit(self) -> Result<()> {
        let Self {
            mut file,
            temporary,
            destination,
            parent,
            replace,
        } = self;
        file.flush().await.map_err(Error::Io)?;
        file.sync_all().await.map_err(Error::Io)?;
        drop(file);

        tokio::task::spawn_blocking(move || -> Result<()> {
            let persisted = match replace {
                Replace::Overwrite => temporary.persist(&destination),
                Replace::NoClobber => temporary.persist_noclobber(&destination),
            };
            drop(persisted.map_err(|error| {
                context(
                    error.error,
                    format!("failed to persist download to {}", destination.display()),
                )
            })?);
            #[cfg(unix)]
            if let Err(_unsynced) =
                std::fs::File::open(&parent).and_then(|directory| directory.sync_all())
            {
            }
            #[cfg(not(unix))]
            let _ = parent;
            Ok(())
        })
        .await
        .map_err(|error| Error::Io(io::Error::other(error)))?
    }
}

/// An [`Error::Io`] of `error`'s kind that says what was being done, with
/// `error` as its source.
pub(crate) fn context(error: io::Error, context: String) -> Error {
    Error::Io(io::Error::new(
        error.kind(),
        Context {
            text: context,
            source: error,
        },
    ))
}

/// What was being done when `source` happened.
#[derive(Debug)]
struct Context {
    text: String,
    source: io::Error,
}

impl fmt::Display for Context {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

impl std::error::Error for Context {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicFile, Replace};
    use std::path::Path;
    use tokio::io::AsyncWriteExt;

    async fn entries(directory: &Path) -> Vec<String> {
        let mut names = Vec::new();
        let mut reader = tokio::fs::read_dir(directory).await.unwrap();
        while let Some(entry) = reader.next_entry().await.unwrap() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        names
    }

    async fn write(
        destination: &Path,
        replace: Replace,
        bytes: &[u8],
    ) -> profilarr_core::Result<()> {
        let mut file = AtomicFile::create(destination, replace).await?;
        file.writer()
            .write_all(bytes)
            .await
            .map_err(profilarr_core::Error::Io)?;
        file.commit().await
    }

    #[tokio::test]
    async fn commit_creates_destination_with_written_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("out.bin");

        write(&destination, Replace::NoClobber, b"payload")
            .await
            .unwrap();

        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"payload");
        assert_eq!(entries(directory.path()).await, ["out.bin"]);
    }

    #[tokio::test]
    async fn no_clobber_refuses_existing_destination_and_cleans_up() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("out.bin");
        tokio::fs::write(&destination, b"original").await.unwrap();

        let error = write(&destination, Replace::NoClobber, b"replacement")
            .await
            .unwrap_err();

        let source = std::error::Error::source(&error).map(ToString::to_string);
        assert!(
            source
                .as_deref()
                .is_some_and(|source| source.starts_with("failed to persist download to")),
            "{source:?}"
        );
        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"original");
        assert_eq!(entries(directory.path()).await, ["out.bin"]);
    }

    #[tokio::test]
    async fn overwrite_replaces_existing_destination() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("out.bin");
        tokio::fs::write(&destination, b"original").await.unwrap();

        write(&destination, Replace::Overwrite, b"replacement")
            .await
            .unwrap();

        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"replacement");
        assert_eq!(entries(directory.path()).await, ["out.bin"]);
    }

    #[tokio::test]
    async fn drop_without_commit_removes_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("out.bin");

        let mut file = AtomicFile::create(&destination, Replace::Overwrite)
            .await
            .unwrap();
        file.writer().write_all(b"partial").await.unwrap();
        assert_eq!(entries(directory.path()).await.len(), 1);
        drop(file);

        assert_eq!(entries(directory.path()).await, [] as [String; 0]);
    }
}
