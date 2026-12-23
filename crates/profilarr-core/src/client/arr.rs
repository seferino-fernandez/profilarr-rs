//! Provides connected Radarr and Sonarr inventory reads through [`Arr`].

use std::sync::Arc;

use crate::models::ArrInstance;
use crate::requests::arr as requests;
use crate::transport::Transport;

/// Provides read-only connected Radarr and Sonarr inventory.
#[derive(Clone, Copy, Debug)]
pub struct Arr<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> Arr<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches all connected Arr instances with secrets removed.
    ///
    /// `GET /api/v1/arr`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the inventory
    /// request without changing client state.
    pub async fn list(&self) -> crate::Result<Vec<ArrInstance>> {
        self.transport
            .request(requests::list()?)?
            .send()
            .await?
            .json()
            .await
    }
}
