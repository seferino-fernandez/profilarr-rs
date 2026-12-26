//! Provides linked configuration-database workflows through [`Databases`].

use std::sync::Arc;

use crate::models::{
    CreateDatabaseInput, DatabaseId, DatabaseInstance, SyncTriggerResponse, UpdateDatabaseInput,
};
use crate::requests::databases as requests;
use crate::transport::Transport;

/// Provides linked database reads and mutations.
#[derive(Clone, Copy, Debug)]
pub struct Databases<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> Databases<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches every linked database.
    ///
    /// `GET /api/v1/databases`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the listing request
    /// without changing client state.
    pub async fn list(&self) -> crate::Result<Vec<DatabaseInstance>> {
        self.transport
            .request(requests::list()?)?
            .send()
            .await?
            .json()
            .await
    }

    /// Fetches one linked database.
    ///
    /// `GET /api/v1/databases/{id}`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the database
    /// request without changing client state.
    pub async fn get(&self, id: DatabaseId) -> crate::Result<DatabaseInstance> {
        self.transport
            .request(requests::get(id)?)?
            .not_found("database", &id.to_string())
            .send()
            .await?
            .json()
            .await
    }

    /// Links and clones a database without SDK-level retries.
    ///
    /// `POST /api/v1/databases`
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::InvalidInput`] before sending a request when the
    /// name contains a control character, the personal access token is blank,
    /// the synchronization interval is negative, or an explicit conflict
    /// strategy accompanies a personal access token without local operations
    /// enabled. Otherwise returns the [shared
    /// request errors](crate::Error#shared-request-errors), except that the
    /// request runs under the transfer timeout: [`crate::Error::Timeout`]
    /// carries [`crate::TimeoutKind::Transfer`] when the clone exceeds
    /// `transfer_timeout`. If the response is lost, times out, or cannot be
    /// decoded, the database may already be linked; list databases before
    /// retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may link the database after the
    /// request is sent even if the future is dropped.
    pub async fn create(&self, input: &CreateDatabaseInput) -> crate::Result<DatabaseInstance> {
        self.transport
            .request(requests::create(input)?)?
            .transfer()
            .send()
            .await?
            .json()
            .await
    }

    /// Partially updates a linked database without SDK-level retries.
    ///
    /// `PATCH /api/v1/databases/{id}`
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::InvalidInput`] before sending a request when the
    /// input is empty, the name contains a control character, the personal
    /// access token is blank, or the synchronization interval is negative.
    /// Otherwise returns the [shared
    /// request errors](crate::Error#shared-request-errors). If the response is lost or
    /// cannot be decoded, the database may already be updated; fetch it before
    /// retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may update the database after
    /// the request is sent even if the future is dropped.
    pub async fn update(
        &self,
        id: DatabaseId,
        input: &UpdateDatabaseInput,
    ) -> crate::Result<DatabaseInstance> {
        self.transport
            .request(requests::update(id, input)?)?
            .not_found("database", &id.to_string())
            .send()
            .await?
            .json()
            .await
    }

    /// Permanently unlinks a database without confirmation or retries.
    ///
    /// `DELETE /api/v1/databases/{id}`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors);
    /// the success body is not
    /// read. If the response is lost, the database may already be unlinked;
    /// list databases before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may unlink the database after
    /// the request is sent even if the future is dropped.
    pub async fn delete(&self, id: DatabaseId) -> crate::Result<()> {
        self.transport
            .request(requests::delete(id)?)?
            .not_found("database", &id.to_string())
            .send()
            .await?
            .empty()
            .await
    }

    /// Queues database synchronization without confirmation or retries.
    ///
    /// `POST /api/v1/databases/{id}/sync`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    /// If the response is lost or cannot be decoded, synchronization may already
    /// be queued; check the job counts and the database's last synchronization in
    /// [`System::status`](crate::System::status) before retrying.
    ///
    /// # Cancel safety
    ///
    /// This method is not cancel safe. Profilarr may queue synchronization after
    /// the request is sent even if the future is dropped.
    pub async fn sync(&self, id: DatabaseId) -> crate::Result<SyncTriggerResponse> {
        self.transport
            .request(requests::sync(id)?)?
            .not_found("database", &id.to_string())
            .send()
            .await?
            .json()
            .await
    }
}
