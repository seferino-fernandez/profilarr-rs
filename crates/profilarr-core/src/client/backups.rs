//! Provides backup inventory, transfer, and settings workflows through [`Backups`].

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::models::{
    BackupCreateResponse, BackupFile, BackupName, BackupSettings, BackupSettingsUpdate,
    BackupUploadName, BackupUploadResponse, DeleteBackupResponse,
};
use crate::requests::backups as requests;
use crate::transport::Transport;

/// Provides backup reads, transfers, settings, and mutations.
#[derive(Clone, Copy, Debug)]
pub struct Backups<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> Backups<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches backup inventory, newest first.
    ///
    /// `GET /api/v1/backups`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the inventory
    /// request without changing client state.
    pub async fn list(&self) -> crate::Result<Vec<BackupFile>> {
        self.transport
            .request(requests::list()?)?
            .send()
            .await?
            .json()
            .await
    }

    /// Queues backup creation without confirmation or retries.
    ///
    /// `POST /api/v1/backups`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    /// If the response is lost or cannot be decoded, Profilarr may still have
    /// queued the backup; reconcile backup inventory before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may queue the backup after the
    /// request is sent even if the future is dropped.
    pub async fn create(&self) -> crate::Result<BackupCreateResponse> {
        self.transport
            .request(requests::create()?)?
            .send()
            .await?
            .json()
            .await
    }

    /// Streams one sanitized backup archive into a caller-provided writer.
    ///
    /// `GET /api/v1/backups/{filename}`
    ///
    /// Returns the number of bytes written to `writer`. The writer is not
    /// flushed or synced; that is left to the caller.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use profilarr_core::models::BackupName;
    /// use profilarr_core::{ProfilarrClient, SecretString};
    /// use tokio::io::AsyncWriteExt;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let client = ProfilarrClient::builder()
    ///     .api_key(SecretString::from("profilarr-api-key"))
    ///     .build()?;
    /// let name: BackupName = "backup-2026-07-21.tar.gz".parse()?;
    ///
    /// let mut file = tokio::fs::File::create(name.as_str()).await?;
    /// let written = client.backups().download(&name, &mut file).await?;
    /// file.flush().await?;
    /// file.sync_all().await?;
    /// println!("wrote {written} bytes to {name}");
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// A writer failure produces [`crate::Error::Io`]. Otherwise returns the
    /// [shared request errors](crate::Error#shared-request-errors), except that the download
    /// runs under the transfer timeout: [`crate::Error::Timeout`] carries
    /// [`crate::TimeoutKind::Transfer`] when the whole download, including the
    /// archive body, exceeds `transfer_timeout`. After a transport, timeout, or
    /// writer failure, `writer` may contain a partial archive.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe for `writer`. Dropping the future after
    /// streaming begins leaves the bytes already written in place.
    pub async fn download<W>(&self, filename: &BackupName, writer: &mut W) -> crate::Result<u64>
    where
        W: AsyncWrite + Unpin,
    {
        self.transport
            .request(requests::download(filename)?)?
            .not_found("backup", filename.as_str())
            .transfer()
            .send()
            .await?
            .write_to(writer)
            .await
    }

    /// Permanently deletes one backup without confirmation or retries.
    ///
    /// `DELETE /api/v1/backups/{filename}`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    /// If the response is lost or cannot be decoded, the backup may already be
    /// deleted; reconcile backup inventory before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may delete the backup after the
    /// request is sent even if the future is dropped.
    pub async fn delete(&self, filename: &BackupName) -> crate::Result<DeleteBackupResponse> {
        self.transport
            .request(requests::delete(filename)?)?
            .not_found("backup", filename.as_str())
            .send()
            .await?
            .json()
            .await
    }

    /// Streams one backup into Profilarr without confirmation or retries.
    ///
    /// `POST /api/v1/backups/upload`
    ///
    /// `size` is the number of bytes `reader` yields, sent as the archive's
    /// length, and must not exceed [`crate::models::MAX_BACKUP_UPLOAD_BYTES`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use profilarr_core::models::BackupUploadName;
    /// use profilarr_core::{ProfilarrClient, SecretString};
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let client = ProfilarrClient::builder()
    ///     .api_key(SecretString::from("profilarr-api-key"))
    ///     .build()?;
    /// let name: BackupUploadName = "Source-Backup.tar.gz".parse()?;
    ///
    /// let file = tokio::fs::File::open(name.as_str()).await?;
    /// let size = file.metadata().await?.len();
    /// let stored = client.backups().upload(&name, file, size).await?;
    /// if let Some(stored_name) = stored.filename {
    ///     println!("Profilarr stored the archive as {stored_name}");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::InvalidInput`] when `size` exceeds
    /// [`crate::models::MAX_BACKUP_UPLOAD_BYTES`], before sending a request. A
    /// failing `reader` produces [`crate::Error::Http`]. Otherwise returns the
    /// [shared request errors](crate::Error#shared-request-errors), except that
    /// the upload runs under the transfer timeout: [`crate::Error::Timeout`]
    /// carries [`crate::TimeoutKind::Transfer`] when the whole upload exceeds
    /// `transfer_timeout`. Profilarr also answers with
    /// [`crate::Error::Forbidden`] when the client's base URL is not the
    /// address Profilarr's own `ORIGIN` setting names. If the response is lost,
    /// times out, or cannot be decoded, the upload may have completed;
    /// reconcile backup inventory before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may retain uploaded data after
    /// the request begins even if the future is dropped.
    pub async fn upload<R>(
        &self,
        filename: &BackupUploadName,
        reader: R,
        size: u64,
    ) -> crate::Result<BackupUploadResponse>
    where
        R: AsyncRead + Send + 'static,
    {
        self.transport
            .request(requests::upload(filename, reader, size)?)?
            .transfer()
            .send()
            .await?
            .json()
            .await
    }

    /// Fetches automatic-backup settings.
    ///
    /// `GET /api/v1/backups/settings`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the settings
    /// request without changing client state.
    pub async fn settings(&self) -> crate::Result<BackupSettings> {
        self.transport
            .request(requests::settings()?)?
            .send()
            .await?
            .json()
            .await
    }

    /// Partially updates automatic-backup settings without SDK-level retries.
    ///
    /// `PATCH /api/v1/backups/settings`
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::InvalidInput`] when `input` changes no setting or
    /// specifies a retention period outside `1..=365` days, before sending a
    /// request. Otherwise returns the [shared request
    /// errors](crate::Error#shared-request-errors). If the response is lost or
    /// cannot be decoded, the settings may already be updated; fetch them
    /// before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may update the settings after
    /// the request is sent even if the future is dropped.
    pub async fn update_settings(
        &self,
        input: &BackupSettingsUpdate,
    ) -> crate::Result<BackupSettings> {
        self.transport
            .request(requests::update_settings(input)?)?
            .send()
            .await?
            .json()
            .await
    }
}
