//! Provides bulletin announcement reads through [`Announcements`].

use std::sync::Arc;

use crate::models::{AnnouncementDetail, AnnouncementId, AnnouncementSummary};
use crate::requests::announcements as requests;
use crate::transport::Transport;

/// Provides bulletin announcement reads.
#[derive(Clone, Copy, Debug)]
pub struct Announcements<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> Announcements<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches visible announcement summaries.
    ///
    /// `GET /api/v1/announcements`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the listing request
    /// without changing client state.
    pub async fn list(&self) -> crate::Result<Vec<AnnouncementSummary>> {
        self.transport
            .request(requests::list()?)?
            .send()
            .await?
            .json()
            .await
    }

    /// Fetches one announcement; Profilarr marks it read upstream.
    ///
    /// `GET /api/v1/announcements/{id}`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may mark the announcement read
    /// after the request is sent even if the future is dropped.
    pub async fn get(&self, id: &AnnouncementId) -> crate::Result<AnnouncementDetail> {
        self.transport
            .request(requests::get(id)?)?
            .not_found("announcement", id.as_str())
            .send()
            .await?
            .json()
            .await
    }
}
