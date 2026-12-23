//! Builds connected Arr inventory requests.

use reqwest::Method;

use crate::Result;
use crate::wire::WireRequest;

/// `GET /api/v1/arr`
pub(crate) fn list() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/arr", &[])
}
