//! Defines [`Request`], the raw escape hatch for routes without a typed
//! method.

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Result;
use crate::transport::{self, Transport};
use crate::wire::WireRequest;

/// Builds one raw request to Profilarr, started by
/// [`ProfilarrClient::request`](crate::ProfilarrClient::request).
///
/// The path is the base URL followed by the given segments, each
/// percent-encoded as one segment. A segment `.` or `..` is reported by the
/// finishing call as [`Error::InvalidInput`](crate::Error::InvalidInput) for
/// `path`, and no request is sent.
///
/// The request carries the client's API key, when it has one, and user agent,
/// runs under the request timeout, and never follows redirects. Unsuccessful
/// responses map to the same errors as typed calls, with the API key redacted
/// from error bodies; a decode failure names the endpoint `raw request`, and
/// tracing records the route as `raw request`.
///
/// # Examples
///
/// ```no_run
/// use profilarr_core::{Method, ProfilarrClient, SecretString};
///
/// # #[tokio::main]
/// # async fn main() -> Result<(), profilarr_core::Error> {
/// let client = ProfilarrClient::builder()
///     .api_key(SecretString::from("profilarr-api-key"))
///     .build()?;
/// let arr: serde_json::Value = client
///     .request(Method::GET, ["api", "v1", "arr"])
///     .send()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a Request sends nothing until a send method is awaited"]
pub struct Request<'a> {
    transport: &'a Transport,
    wire: Result<WireRequest>,
}

impl std::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Request").finish_non_exhaustive()
    }
}

impl<'a> Request<'a> {
    pub(crate) const fn new(transport: &'a Transport, wire: Result<WireRequest>) -> Self {
        Self { transport, wire }
    }

    /// Appends the query pair `key=value`, after any pairs already added.
    pub fn query(mut self, key: &str, value: impl std::fmt::Display) -> Self {
        self.wire = self.wire.map(|wire| wire.query(key, value.to_string()));
        self
    }

    /// Sends `body` as a JSON request body, replacing any earlier body.
    ///
    /// A body that cannot be serialized is reported by the finishing call as
    /// [`Error::InvalidInput`](crate::Error::InvalidInput) for `body`, and no
    /// request is sent.
    pub fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Self {
        self.wire = self.wire.and_then(|wire| wire.json(body));
        self
    }

    fn start(self) -> Result<transport::Request<'a>> {
        Ok(self.transport.public_request(self.wire?))
    }

    /// Sends the request and decodes a successful JSON response as `T`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`](crate::Error::InvalidInput) for a `.`
    /// or `..` segment or a body that cannot be serialized, and the [shared
    /// request errors](crate::Error#shared-request-errors) other than
    /// [`Error::NotFound`](crate::Error::NotFound).
    pub async fn send<T: DeserializeOwned>(self) -> Result<T> {
        self.start()?.send().await?.json().await
    }

    /// Sends the request and returns a successful response body as received.
    ///
    /// # Errors
    ///
    /// As [`Self::send`], except that the body is not decoded.
    pub async fn send_bytes(self) -> Result<Bytes> {
        self.start()?.send().await?.bytes().await
    }

    /// Sends the request and accepts any successful status without reading
    /// the response body.
    ///
    /// # Errors
    ///
    /// As [`Self::send`], except that the body is not decoded.
    pub async fn send_empty(self) -> Result<()> {
        self.start()?.send().await?.empty().await
    }
}
