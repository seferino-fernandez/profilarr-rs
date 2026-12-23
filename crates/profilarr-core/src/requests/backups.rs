//! Builds backup inventory, transfer and settings requests.

use reqwest::Method;
use tokio::io::AsyncRead;

use crate::models::{BackupName, BackupSettingsUpdate, BackupUploadName, MAX_BACKUP_UPLOAD_BYTES};
use crate::wire::{WireBody, WireRequest};
use crate::{Error, Result};

/// `GET /api/v1/backups`
pub(crate) fn list() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/backups", &[])
}

/// `POST /api/v1/backups`
pub(crate) fn create() -> Result<WireRequest> {
    WireRequest::new(Method::POST, "/api/v1/backups", &[])
}

/// `GET /api/v1/backups/{filename}`
pub(crate) fn download(filename: &BackupName) -> Result<WireRequest> {
    WireRequest::new(
        Method::GET,
        "/api/v1/backups/{filename}",
        &[filename.as_str()],
    )
}

/// `DELETE /api/v1/backups/{filename}`
pub(crate) fn delete(filename: &BackupName) -> Result<WireRequest> {
    WireRequest::new(
        Method::DELETE,
        "/api/v1/backups/{filename}",
        &[filename.as_str()],
    )
}

/// `POST /api/v1/backups/upload`, with `reader` streamed as a gzip file
/// part named `file`.
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] when `size` exceeds
/// [`MAX_BACKUP_UPLOAD_BYTES`].
pub(crate) fn upload<R>(filename: &BackupUploadName, reader: R, size: u64) -> Result<WireRequest>
where
    R: AsyncRead + Send + 'static,
{
    if size > MAX_BACKUP_UPLOAD_BYTES {
        return Err(Error::InvalidInput {
            field: "size",
            message: format!("must not exceed {MAX_BACKUP_UPLOAD_BYTES} bytes"),
        });
    }
    Ok(
        WireRequest::new(Method::POST, "/api/v1/backups/upload", &[])?.body(WireBody::Multipart {
            field: "file",
            file_name: filename.to_string(),
            content_type: "application/gzip",
            length: size,
            reader: Box::pin(reader),
        }),
    )
}

/// `GET /api/v1/backups/settings`
pub(crate) fn settings() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/backups/settings", &[])
}

/// `PATCH /api/v1/backups/settings`
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] when `input` changes no setting or
/// specifies a retention period outside `1..=365` days.
pub(crate) fn update_settings(input: &BackupSettingsUpdate) -> Result<WireRequest> {
    input.validate()?;
    WireRequest::new(Method::PATCH, "/api/v1/backups/settings", &[])?.json(input)
}
