//! Builds asynchronous job requests.

use reqwest::Method;

use crate::Result;
use crate::models::JobId;
use crate::wire::WireRequest;

/// `GET /api/v1/jobs/{id}`
pub(crate) fn get(id: JobId) -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/jobs/{id}", &[&id.to_string()])
}
