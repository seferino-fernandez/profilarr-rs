//! Provides system health, status, and API-description reads through [`System`].

use std::sync::Arc;

use bytes::Bytes;
use reqwest::StatusCode;

use crate::models::{HealthCheckResponse, StatusReport, StatusResponse};
use crate::requests::system as requests;
use crate::transport::Transport;

/// Provides system health, status, and API-description reads.
#[derive(Clone, Copy, Debug)]
pub struct System<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> System<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches public health status.
    ///
    /// `GET /api/v1/health`
    ///
    /// Profilarr serves its health check to unauthenticated callers, so this
    /// is the one operation a client built without an API key can send; a
    /// configured key is still sent.
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    /// Profilarr answers HTTP 503 when it is unhealthy; a 503 whose body
    /// decodes as a health report is returned as `Ok` with status `unhealthy`,
    /// and only a 503 whose body does not decode produces
    /// [`crate::Error::Api`].
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the health request
    /// without changing client state.
    pub async fn health(&self) -> crate::Result<HealthCheckResponse> {
        self.transport
            .public_request(requests::health()?)
            .send()
            .await?
            .json_allowing_status(StatusCode::SERVICE_UNAVAILABLE)
            .await
    }

    /// Fetches aggregate system status as a [`StatusReport`].
    ///
    /// `GET /api/v1/status`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the status request
    /// without changing client state.
    pub async fn status(&self) -> crate::Result<StatusReport> {
        self.transport
            .request(requests::status()?)?
            .send()
            .await?
            .json::<StatusResponse>()
            .await
            .map(StatusReport::from)
    }

    /// Fetches the OpenAPI document served by Profilarr, as the bytes of the
    /// response body.
    ///
    /// The body is not decoded; parse it with `serde_json::from_slice` or
    /// write it out unchanged.
    ///
    /// `GET /api/v1/openapi.json`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the OpenAPI request
    /// without changing client state.
    pub async fn openapi(&self) -> crate::Result<Bytes> {
        self.transport
            .request(requests::openapi()?)?
            .send()
            .await?
            .bytes()
            .await
    }
}
