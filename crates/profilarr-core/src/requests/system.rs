//! Builds system health, status and API-description requests.

use reqwest::Method;

use crate::Result;
use crate::wire::WireRequest;

/// `GET /api/v1/health`
pub(crate) fn health() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/health", &[])
}

/// `GET /api/v1/status`
pub(crate) fn status() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/status", &[])
}

/// `GET /api/v1/openapi.json`
pub(crate) fn openapi() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/openapi.json", &[])
}
