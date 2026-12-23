//! Defines the client that owns the HTTP transport and hands out workflow handles.

use std::borrow::Cow;
use std::sync::Arc;

use super::{
    Announcements, Arr, Backups, Databases, Jobs, ProfilarrClientBuilder, Request, System,
};
use crate::Method;
use crate::transport::Transport;
use crate::wire::WireRequest;
#[cfg(feature = "config")]
use crate::{Config, Result};

/// Provides workflow access to Profilarr's public API.
///
/// Build one with [`ProfilarrClient::builder`].
#[cfg_attr(
    feature = "config",
    doc = "With the `config` feature, [`ProfilarrClient::from_config`] builds one from a loaded [`Config`]."
)]
///
/// Cloning is cheap: every clone shares one HTTP transport, which holds the
/// base URL, connection pool, API key, and timeouts.
///
/// A workflow handle borrows the client it came from, so it cannot outlive
/// that client; clone the client to keep one in a longer-lived place:
///
/// ```compile_fail
/// use profilarr_core::{Error, ProfilarrClient};
///
/// # fn main() -> Result<(), Error> {
/// let databases = {
///     let client = ProfilarrClient::builder().build()?;
///     client.databases()
/// };
/// drop(databases);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct ProfilarrClient {
    transport: Arc<Transport>,
}

impl std::fmt::Debug for ProfilarrClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProfilarrClient")
            .field("base_url", &self.transport.base_url().as_str())
            .finish_non_exhaustive()
    }
}

impl ProfilarrClient {
    /// Starts configuring a client; see [`ProfilarrClientBuilder`].
    ///
    /// The client never follows redirects, because reqwest would forward the
    /// `X-Api-Key` header to the redirect target, even on another origin. When
    /// the base URL names `localhost` or a loopback address, the client it
    /// builds for itself uses no proxy, including one set by `HTTP_PROXY` or
    /// `HTTPS_PROXY`.
    ///
    /// # Examples
    ///
    /// A client without an API key can only check health:
    ///
    /// ```
    /// use profilarr_core::{BaseUrl, Error, ProfilarrClient};
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), Error> {
    /// let client = ProfilarrClient::builder()
    ///     .base_url(BaseUrl::parse("http://localhost:6868")?)
    ///     .build()?;
    ///
    /// assert!(matches!(
    ///     client.databases().list().await,
    ///     Err(Error::MissingApiKey)
    /// ));
    /// # Ok(())
    /// # }
    /// ```
    pub fn builder() -> ProfilarrClientBuilder {
        ProfilarrClientBuilder::new()
    }

    /// Builds a client from resolved application configuration: its base URL,
    /// API key (none makes a keyless client) and timeouts.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::{Config, ProfilarrClient, SecretString};
    ///
    /// # fn main() -> Result<(), profilarr_core::Error> {
    /// let config = Config {
    ///     base_url: "http://localhost:6868/profilarr?ignored=1".parse()?,
    ///     api_key: Some(SecretString::from("profilarr-api-key")),
    ///     ..Config::default()
    /// };
    /// let client = ProfilarrClient::from_config(&config)?;
    ///
    /// assert_eq!(
    ///     format!("{client:?}"),
    ///     r#"ProfilarrClient { base_url: "http://localhost:6868/profilarr/", .. }"#
    /// );
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As [`ProfilarrClientBuilder::build`].
    #[cfg(feature = "config")]
    pub fn from_config(config: &Config) -> Result<Self> {
        let builder = Self::builder()
            .base_url(config.base_url.clone())
            .timeout(config.http.timeout)
            .transfer_timeout(config.http.transfer_timeout);
        match &config.api_key {
            Some(api_key) => builder.api_key(api_key.clone()),
            None => builder,
        }
        .build()
    }

    pub(crate) const fn from_transport(transport: Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Starts a raw request to the base URL followed by `segments`, for a
    /// route this crate has no typed method for; see [`Request`].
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
    /// let arr = client
    ///     .request(Method::GET, ["api", "v1", "arr"])
    ///     .send::<serde_json::Value>()
    ///     .await?;
    /// println!("{arr}");
    /// # Ok(())
    /// # }
    /// ```
    pub fn request<I, S>(&self, method: Method, segments: I) -> Request<'_>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Request::new(&self.transport, WireRequest::raw(method, segments))
    }

    /// Returns system health, status, and API-description workflows.
    #[must_use]
    pub const fn system(&self) -> System<'_> {
        System::new(&self.transport)
    }

    /// Returns connected Arr inventory workflows.
    #[must_use]
    pub const fn arr(&self) -> Arr<'_> {
        Arr::new(&self.transport)
    }

    /// Returns linked configuration-database workflows.
    #[must_use]
    pub const fn databases(&self) -> Databases<'_> {
        Databases::new(&self.transport)
    }

    /// Returns asynchronous-job workflows.
    #[must_use]
    pub const fn jobs(&self) -> Jobs<'_> {
        Jobs::new(&self.transport)
    }

    /// Returns backup inventory, transfer, and settings workflows.
    #[must_use]
    pub const fn backups(&self) -> Backups<'_> {
        Backups::new(&self.transport)
    }

    /// Masks the configured API key, in its literal, JSON-escaped,
    /// `Debug`-escaped and URL-encoded forms, and every credential
    /// [`crate::redact::redact_text`] finds, in `text`.
    ///
    /// Use it for text shown to a user or a model, such as a job's output;
    /// [`crate::redact::Redacted::with_client`] does
    /// the same for structured data.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::{ProfilarrClient, SecretString};
    ///
    /// # fn main() -> Result<(), profilarr_core::Error> {
    /// let client = ProfilarrClient::builder()
    ///     .api_key(SecretString::from("profilarr-api-key"))
    ///     .build()?;
    ///
    /// assert_eq!(
    ///     client.redact_text("sent profilarr-api-key with Authorization: Bearer abc"),
    ///     "sent ******** with Authorization: Bearer ********"
    /// );
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn redact_text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        self.transport.redact(text)
    }

    /// Returns bulletin-announcement workflows.
    #[must_use]
    pub const fn announcements(&self) -> Announcements<'_> {
        Announcements::new(&self.transport)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::ProfilarrClient;
    use crate::SecretString;

    #[test]
    fn debug_omits_api_key() {
        let client = ProfilarrClient::builder()
            .api_key(SecretString::from("test-key"))
            .build()
            .unwrap();
        let debug = format!("{client:?}");
        assert!(!debug.contains("test-key"));
        assert!(debug.contains("ProfilarrClient"));
        assert!(debug.contains("http://localhost:6868/"));
    }

    #[test]
    fn clones_share_one_transport() {
        let client = ProfilarrClient::builder()
            .api_key(SecretString::from("test-key"))
            .build()
            .unwrap();
        let clone = client.clone();
        assert!(Arc::ptr_eq(&client.transport, &clone.transport));
        assert_eq!(Arc::strong_count(&client.transport), 2);
    }
}
