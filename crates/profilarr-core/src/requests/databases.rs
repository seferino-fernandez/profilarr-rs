//! Builds linked configuration-database requests.

use reqwest::Method;

use crate::models::databases::{check_name, check_personal_access_token, check_sync_strategy};
use crate::models::{CreateDatabaseInput, DatabaseId, UpdateDatabaseInput};
use crate::wire::WireRequest;
use crate::{Error, Result};

/// `GET /api/v1/databases`
pub(crate) fn list() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/databases", &[])
}

/// `GET /api/v1/databases/{id}`
pub(crate) fn get(id: DatabaseId) -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/databases/{id}", &[&id.to_string()])
}

/// `POST /api/v1/databases`
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] when the name contains a control character,
/// the personal access token is blank or the synchronization interval is
/// negative, or when an explicit conflict strategy accompanies a personal
/// access token without local operations enabled.
pub(crate) fn create(input: &CreateDatabaseInput) -> Result<WireRequest> {
    check_name(&input.name)?;
    check_personal_access_token(input.personal_access_token.as_ref())?;
    check_sync_strategy(input.sync_strategy)?;
    if input.conflict_strategy.is_some()
        && input.personal_access_token.is_some()
        && !input.local_ops_enabled
    {
        return Err(Error::InvalidInput {
            field: "conflict_strategy",
            message: "requires local_ops_enabled when personal_access_token is supplied; omit conflict_strategy to use the server default".to_string(),
        });
    }
    WireRequest::new(Method::POST, "/api/v1/databases", &[])?.json(input)
}

/// `PATCH /api/v1/databases/{id}`
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] when `input` changes nothing, or sets a
/// name with a control character, a blank personal access token or a negative
/// synchronization interval.
pub(crate) fn update(id: DatabaseId, input: &UpdateDatabaseInput) -> Result<WireRequest> {
    input.validate()?;
    WireRequest::new(Method::PATCH, "/api/v1/databases/{id}", &[&id.to_string()])?.json(input)
}

/// `DELETE /api/v1/databases/{id}`
pub(crate) fn delete(id: DatabaseId) -> Result<WireRequest> {
    WireRequest::new(Method::DELETE, "/api/v1/databases/{id}", &[&id.to_string()])
}

/// `POST /api/v1/databases/{id}/sync`
pub(crate) fn sync(id: DatabaseId) -> Result<WireRequest> {
    WireRequest::new(
        Method::POST,
        "/api/v1/databases/{id}/sync",
        &[&id.to_string()],
    )
}
