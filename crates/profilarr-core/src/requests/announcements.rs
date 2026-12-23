//! Builds bulletin announcement requests.

use reqwest::Method;

use crate::Result;
use crate::models::AnnouncementId;
use crate::wire::WireRequest;

/// `GET /api/v1/announcements`
pub(crate) fn list() -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/announcements", &[])
}

/// `GET /api/v1/announcements/{id}`
pub(crate) fn get(id: &AnnouncementId) -> Result<WireRequest> {
    WireRequest::new(Method::GET, "/api/v1/announcements/{id}", &[id.as_str()])
}
