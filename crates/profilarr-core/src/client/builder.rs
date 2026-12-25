//! Defines [`ProfilarrClientBuilder`], the one place a client's connection,
//! credentials and timeouts are chosen.

use std::sync::Arc;
use std::time::Duration;

use super::ProfilarrClient;
use crate::transport::{Settings, Transport};
use crate::{BaseUrl, Result, SecretString};

/// The base URL a client uses when none is set: Profilarr's default port on
/// this machine.
pub(crate) const DEFAULT_BASE_URL: &str = "http://localhost:6868";
/// The request timeout a client uses when none is set.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// The transfer timeout a client uses when none is set.
pub(crate) const DEFAULT_TRANSFER_TIMEOUT: Duration = Duration::from_mins(5);

/// Configures and builds a [`ProfilarrClient`].
///
/// Start one with [`ProfilarrClient::builder`]. Every setting has a default:
/// the base URL is `http://localhost:6868/`, there is no API key, the request
/// timeout is 30 s and the transfer timeout is 300 s.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use profilarr_core::{BaseUrl, ProfilarrClient, SecretString};
///
/// # fn main() -> Result<(), profilarr_core::Error> {
/// let client = ProfilarrClient::builder()
///     .base_url(BaseUrl::parse("http://localhost:6868/profilarr")?)
///     .api_key(SecretString::from("profilarr-api-key"))
///     .timeout(Duration::from_secs(10))
///     .build()?;
///
/// assert_eq!(
///     format!("{client:?}"),
///     r#"ProfilarrClient { base_url: "http://localhost:6868/profilarr/", .. }"#
/// );
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a builder does nothing until build is called"]
pub struct ProfilarrClientBuilder {
    base_url: Option<BaseUrl>,
    api_key: Option<SecretString>,
    timeout: Duration,
    transfer_timeout: Duration,
    http_client: Option<reqwest::ClientBuilder>,
    #[cfg(feature = "test-util")]
    in_memory: Option<crate::testing::InMemory>,
}

impl ProfilarrClientBuilder {
    pub(super) const fn new() -> Self {
        Self {
            base_url: None,
            api_key: None,
            timeout: DEFAULT_TIMEOUT,
            transfer_timeout: DEFAULT_TRANSFER_TIMEOUT,
            http_client: None,
            #[cfg(feature = "test-util")]
            in_memory: None,
        }
    }

    /// Sets the Profilarr base URL. API routes are appended below its path.
    pub fn base_url(mut self, base_url: BaseUrl) -> Self {
        self.base_url = Some(base_url);
        self
    }

    /// Sets the API key sent in the `X-Api-Key` header.
    ///
    /// A client built without one is keyless: [`crate::System::health`]
    /// works, and every operation that needs a key returns
    /// [`crate::Error::MissingApiKey`] without sending a request.
    pub fn api_key(mut self, api_key: SecretString) -> Self {
        self.api_key = Some(api_key);
        self
    }

    /// Limits the total duration of each request, including its response
    /// body.
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Limits the total duration of backup downloads, backup uploads and
    /// database creation, replacing the request timeout for those operations.
    pub const fn transfer_timeout(mut self, transfer_timeout: Duration) -> Self {
        self.transfer_timeout = transfer_timeout;
        self
    }

    /// Builds the HTTP client from `http_client` instead of from this crate's
    /// own connect, certificate and proxy settings.
    ///
    /// The API key, the user agent and this builder's timeouts are set on top.
    /// Redirects are turned off, whatever policy `http_client` has, because
    /// reqwest would forward the API key to the redirect target.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    /// use profilarr_core::ProfilarrClient;
    ///
    /// # fn main() -> Result<(), profilarr_core::Error> {
    /// let client = ProfilarrClient::builder()
    ///     .http_client(reqwest::Client::builder().connect_timeout(Duration::from_secs(2)))
    ///     .build()?;
    /// # drop(client);
    /// # Ok(())
    /// # }
    /// ```
    pub fn http_client(mut self, http_client: reqwest::ClientBuilder) -> Self {
        self.http_client = Some(http_client);
        self
    }

    /// Sends every request to `transport` instead of over HTTP; see
    /// [`InMemory`](crate::testing::InMemory).
    ///
    /// The base URL, API key and timeouts are still validated, and the key
    /// is still required as over HTTP; a supplied HTTP client is not used.
    #[cfg(feature = "test-util")]
    pub fn transport(mut self, transport: crate::testing::InMemory) -> Self {
        self.in_memory = Some(transport);
        self
    }

    /// Builds the client. No request is sent.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::Config`] when the API key is empty,
    /// whitespace-only, or not a valid HTTP header value, and
    /// [`crate::Error::Http`] when the HTTP client cannot be built.
    pub fn build(self) -> Result<ProfilarrClient> {
        let base_url = match self.base_url {
            Some(base_url) => base_url,
            None => BaseUrl::parse(DEFAULT_BASE_URL)?,
        };
        let transport = Transport::new(Settings {
            base_url: &base_url,
            api_key: self.api_key.as_ref(),
            timeout: self.timeout,
            transfer_timeout: self.transfer_timeout,
            http_client: self.http_client,
            #[cfg(feature = "test-util")]
            in_memory: self.in_memory,
        })?;
        Ok(ProfilarrClient::from_transport(Arc::new(transport)))
    }
}
