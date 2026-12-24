//! Sends every request this crate makes and maps every response it reads.
//!
//! [`Transport`] validates and normalizes the base URL once, and builds one
//! [`reqwest::Client`] that carries the user agent, the `X-Api-Key` header
//! (when a key is configured), the request timeout, and a redirect policy that
//! never follows redirects. Endpoint code names each route once, as a
//! `&'static str` template, and [`Response`] decodes successful bodies and
//! turns every unsuccessful status into an [`Error`].

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use tracing::{debug, instrument};
use url::{Host, Url};

use crate::error::{ApiError, DEFAULT_RETRY_AFTER, HttpError};
use crate::wire::{WireBody, WireRequest};
use crate::{BaseUrl, ConfigError, Error, ExposeSecret, Result, SecretString, TimeoutKind};

const USER_AGENT: &str = concat!("profilarr-rs/", env!("CARGO_PKG_VERSION"));
const API_KEY_HEADER: HeaderName = HeaderName::from_static("x-api-key");
const USER_AGENT_HEADER: HeaderName = reqwest::header::USER_AGENT;
const MAX_ERROR_BODY_BYTES: usize = 8_192;
const CUT_NOTICE: &str = "… (cut at 8192 bytes)";
/// The fields that can hold the explanation in an error response.
const EXPLANATION_FIELDS: [&str; 3] = ["message", "detail", "error"];
const EXPIRED_API_KEY_ERROR: &str = "API key has expired";
const FORBIDDEN_FALLBACK_MESSAGE: &str = "the API key does not have access to this permission area";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Holds the connection, authentication, and timeout state shared by every
/// request from one client.
pub(crate) struct Transport {
    base_url: Url,
    backend: Backend,
    has_key: bool,
    timeout: Duration,
    transfer_timeout: Duration,
}

/// Where a transport sends its requests.
enum Backend {
    Http {
        http: reqwest::Client,
        /// Headers a supplied HTTP client does not carry by default.
        per_request: HeaderMap,
    },
    #[cfg(feature = "test-util")]
    InMemory(crate::testing::InMemory),
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Transport")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("transfer_timeout", &self.transfer_timeout)
            .finish_non_exhaustive()
    }
}

/// Everything a [`Transport`] is built from.
pub(crate) struct Settings<'a> {
    pub(crate) base_url: &'a BaseUrl,
    pub(crate) api_key: Option<&'a SecretString>,
    pub(crate) timeout: Duration,
    pub(crate) transfer_timeout: Duration,
    pub(crate) http_client: Option<reqwest::Client>,
    #[cfg(feature = "test-util")]
    pub(crate) in_memory: Option<crate::testing::InMemory>,
}

impl Transport {
    /// Builds a transport that sends `X-Api-Key` only when an API key is set.
    ///
    /// A transport builds its own HTTP client, with the key as a sensitive
    /// default header, unless `http_client` supplies one; then the key and the
    /// user agent are attached to each request instead.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the API key is empty, whitespace-only,
    /// or not a valid HTTP header value. Returns [`Error::Http`] when the HTTP
    /// client cannot be built.
    pub(crate) fn new(settings: Settings<'_>) -> Result<Self> {
        let key = settings.api_key.map(api_key_header).transpose()?;
        let has_key = key.is_some();
        #[cfg(feature = "test-util")]
        let backend = match settings.in_memory {
            Some(in_memory) => Backend::InMemory(in_memory),
            None => http_backend(
                settings.base_url,
                key,
                settings.http_client,
                settings.timeout,
            )?,
        };
        #[cfg(not(feature = "test-util"))]
        let backend = http_backend(
            settings.base_url,
            key,
            settings.http_client,
            settings.timeout,
        )?;
        Ok(Self {
            base_url: settings.base_url.as_url().clone(),
            backend,
            has_key,
            timeout: settings.timeout,
            transfer_timeout: settings.transfer_timeout,
        })
    }

    /// Returns the normalized Profilarr base URL.
    pub(crate) const fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Starts an authenticated request under the request timeout.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingApiKey`] when the transport has no API key,
    /// before any request is sent.
    pub(crate) fn request(&self, wire: WireRequest) -> Result<Request<'_>> {
        if !self.has_key {
            return Err(Error::MissingApiKey);
        }
        Ok(self.public_request(wire))
    }

    /// Starts a request like [`Self::request`], but one Profilarr serves
    /// without an API key, so a keyless transport sends it too.
    pub(crate) fn public_request(&self, wire: WireRequest) -> Request<'_> {
        Request {
            transport: self,
            wire,
            timeout: TimeoutKind::Request,
            not_found: None,
        }
    }

    /// Returns the base URL followed by the path and query of `wire`.
    fn url(&self, wire: &WireRequest) -> Result<Url> {
        let mut url = self.base_url.clone();
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|()| Error::Config(ConfigError::BaseUrlNotHttp))?;
            segments.pop_if_empty();
            segments.extend(&wire.path);
        }
        if !wire.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&wire.query);
        }
        Ok(url)
    }
}

/// Builds the HTTP backend, using `http_client` when one is supplied.
fn http_backend(
    base_url: &BaseUrl,
    key: Option<HeaderValue>,
    http_client: Option<reqwest::Client>,
    timeout: Duration,
) -> Result<Backend> {
    let mut per_request = HeaderMap::new();
    let http = if let Some(http) = http_client {
        per_request.insert(USER_AGENT_HEADER, HeaderValue::from_static(USER_AGENT));
        if let Some(key) = key {
            per_request.insert(API_KEY_HEADER, key);
        }
        http
    } else {
        let mut headers = HeaderMap::new();
        if let Some(key) = key {
            headers.insert(API_KEY_HEADER, key);
        }
        configure_client(reqwest::Client::builder(), base_url, headers, timeout)
            .build()
            .map_err(|error| Error::Http(HttpError::new(error)))?
    };
    Ok(Backend::Http { http, per_request })
}

/// Builds the reqwest request for `wire`.
fn http_request(
    http: &reqwest::Client,
    per_request: &HeaderMap,
    url: Url,
    wire: WireRequest,
    timeout: Duration,
) -> Result<RequestBuilder> {
    let origin = url.origin().ascii_serialization();
    let builder = http
        .request(wire.method, url)
        .headers(per_request.clone())
        .timeout(timeout);
    Ok(match wire.body {
        WireBody::None => builder,
        WireBody::Json(value) => builder.json(&value),
        WireBody::Multipart {
            field,
            file_name,
            content_type,
            length,
            reader,
        } => {
            let body = reqwest::Body::wrap_stream(ReaderStream::new(reader));
            let part = reqwest::multipart::Part::stream_with_length(body, length)
                .file_name(file_name)
                .mime_str(content_type)
                .map_err(|error| Error::Http(HttpError::new(error)))?;
            // Profilarr treats a multipart POST whose `Origin` is not its own as
            // a cross-site form submission and answers 403.
            builder
                .header(reqwest::header::ORIGIN, origin)
                .multipart(reqwest::multipart::Form::new().part(field, part))
        }
    })
}

/// Counts transferred bytes without treating numeric overflow as invalid input.
fn download_byte_count(written: u64, chunk_len: usize) -> u64 {
    written.saturating_add(u64::try_from(chunk_len).unwrap_or(u64::MAX))
}

/// Configures the one HTTP client a transport sends every request through.
fn configure_client(
    builder: reqwest::ClientBuilder,
    base_url: &BaseUrl,
    headers: HeaderMap,
    timeout: Duration,
) -> reqwest::ClientBuilder {
    // reqwest forwards default headers, including `X-Api-Key`, to a redirect
    // target, even on another origin, so redirects are never followed.
    let builder = builder
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout);
    // Loading the system's root certificates takes milliseconds and fails where
    // there are none, such as a minimal container image.
    let builder = if needs_root_certificates(base_url) {
        builder
    } else {
        builder.tls_certs_only([])
    };
    // A proxy cannot reach this machine's loopback address on the caller's
    // behalf, so routing a local Profilarr through one only breaks requests.
    if is_loopback(base_url) {
        builder.no_proxy()
    } else {
        builder
    }
}

/// Reports whether requests to `base_url` verify a server certificate.
///
/// Redirects are never followed, so an `http` base URL stays on `http`. The
/// one certificate it could meet is that of an `https` proxy, which is
/// therefore not trusted.
fn needs_root_certificates(base_url: &BaseUrl) -> bool {
    base_url.as_url().scheme() == "https"
}

/// Reports whether `base_url` names `localhost` or a loopback IP address.
fn is_loopback(base_url: &BaseUrl) -> bool {
    match base_url.as_url().host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn api_key_header(api_key: &SecretString) -> Result<HeaderValue> {
    if api_key.expose_secret().trim().is_empty() {
        return Err(Error::Config(ConfigError::InvalidApiKey {
            reason: "API key must not be empty",
        }));
    }
    // Bytes, not `from_str`: since http 1.6 `from_str` rejects non-ASCII,
    // while `from_bytes` keeps accepting the opaque bytes a key may contain.
    let mut value =
        HeaderValue::from_bytes(api_key.expose_secret().as_bytes()).map_err(|_invalid| {
            Error::Config(ConfigError::InvalidApiKey {
                reason: "API key contains characters not allowed in an HTTP header",
            })
        })?;
    value.set_sensitive(true);
    Ok(value)
}

/// Pairs a request with its timeout and its not-found mapping.
pub(crate) struct Request<'t> {
    transport: &'t Transport,
    wire: WireRequest,
    timeout: TimeoutKind,
    not_found: Option<(&'static str, String)>,
}

impl Request<'_> {
    /// Replaces the request timeout with the transfer timeout.
    pub(crate) const fn transfer(mut self) -> Self {
        self.timeout = TimeoutKind::Transfer;
        self
    }

    /// Reports HTTP 404 as [`Error::NotFound`] for the resource `kind` named
    /// by `id`, instead of as [`Error::Api`].
    pub(crate) fn not_found(mut self, kind: &'static str, id: &str) -> Self {
        self.not_found = Some((kind, id.to_string()));
        self
    }

    /// Sends the request without following redirects.
    ///
    /// The send runs in a span that records the method and the route
    /// template, never the filled path, query or body, and ends with one
    /// debug event carrying the status, or `failed` and the error, and the
    /// elapsed milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Timeout`] when the applied limit elapses, and
    /// [`Error::Http`] for any other transport failure.
    #[instrument(level = "debug", skip_all, fields(method = %self.wire.method, route = self.wire.route))]
    pub(crate) async fn send(self) -> Result<Response> {
        let Self {
            transport,
            wire,
            timeout,
            not_found,
        } = self;
        let route = wire.route;
        let started = Instant::now();
        let sent = transport.dispatch(wire, timeout).await;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let (url, response) = match sent {
            Ok(sent) => {
                debug!(status = sent.1.status().as_u16(), elapsed_ms);
                sent
            }
            Err(error) => {
                debug!(status = "failed", %error, elapsed_ms);
                return Err(error);
            }
        };
        Ok(Response {
            upstream: response,
            url,
            route,
            timeout,
            not_found,
        })
    }
}

impl Transport {
    /// Hands `wire` to the backend and returns the request URL with the
    /// response.
    async fn dispatch(
        &self,
        wire: WireRequest,
        timeout: TimeoutKind,
    ) -> Result<(Url, reqwest::Response)> {
        let url = self.url(&wire)?;
        let limit = match timeout {
            TimeoutKind::Request => self.timeout,
            TimeoutKind::Transfer => self.transfer_timeout,
        };
        match &self.backend {
            Backend::Http { http, per_request } => {
                let response = http_request(http, per_request, url.clone(), wire, limit)?
                    .send()
                    .await
                    .map_err(|error| timeout.classify(error))?;
                Ok((url, response))
            }
            #[cfg(feature = "test-util")]
            Backend::InMemory(in_memory) => {
                let response = tokio::time::timeout(limit, in_memory.answer(wire))
                    .await
                    .map_err(|_elapsed| Error::Timeout { kind: timeout })??;
                Ok((url, response))
            }
        }
    }
}

/// Pairs an upstream response with its route, timeout, and not-found mapping.
///
/// Every method maps a 3xx response before reading its body: a redirect to
/// Profilarr's first-run setup page becomes [`Error::SetupIncomplete`], and
/// any other redirect becomes [`Error::Redirected`].
pub(crate) struct Response {
    upstream: reqwest::Response,
    /// The request URL, which a relative `Location` resolves against.
    url: Url,
    route: &'static str,
    timeout: TimeoutKind,
    not_found: Option<(&'static str, String)>,
}

impl Response {
    /// Decodes a successful response as JSON.
    pub(crate) async fn json<T: DeserializeOwned>(self) -> Result<T> {
        if !self.upstream.status().is_success() {
            return Err(self.into_error().await);
        }
        let timeout = self.timeout;
        let route = self.route;
        let body = self
            .upstream
            .bytes()
            .await
            .map_err(|error| timeout.classify(error))?;
        serde_json::from_slice(&body).map_err(|source| Error::Deserialization {
            endpoint: route,
            source,
        })
    }

    /// Returns a successful response body as received.
    pub(crate) async fn bytes(self) -> Result<Bytes> {
        if !self.upstream.status().is_success() {
            return Err(self.into_error().await);
        }
        let timeout = self.timeout;
        self.upstream
            .bytes()
            .await
            .map_err(|error| timeout.classify(error))
    }

    /// Accepts any successful status without reading the response body.
    pub(crate) async fn empty(self) -> Result<()> {
        if self.upstream.status().is_success() {
            Ok(())
        } else {
            Err(self.into_error().await)
        }
    }

    /// Streams a successful response body into `writer` and returns its
    /// length.
    pub(crate) async fn write_to<W>(mut self, writer: &mut W) -> Result<u64>
    where
        W: AsyncWrite + Unpin,
    {
        if !self.upstream.status().is_success() {
            return Err(self.into_error().await);
        }
        let mut written = 0_u64;
        while let Some(chunk) = self
            .upstream
            .chunk()
            .await
            .map_err(|error| self.timeout.classify(error))?
        {
            writer.write_all(&chunk).await.map_err(Error::Io)?;
            written = download_byte_count(written, chunk.len());
        }
        Ok(written)
    }

    /// Decodes a successful response, or one with `allowed` status, as JSON.
    ///
    /// A response whose status equals `allowed` is read under the error-body
    /// cap and returned when it decodes as `T`; otherwise it becomes the same
    /// [`Error::Api`] any other unsuccessful status would.
    pub(crate) async fn json_allowing_status<T: DeserializeOwned>(
        mut self,
        allowed: StatusCode,
    ) -> Result<T> {
        let status = self.upstream.status();
        if status.is_success() {
            return self.json().await;
        }
        if status != allowed {
            return Err(self.into_error().await);
        }
        let body = self.capped_body().await?;
        if body.len() <= MAX_ERROR_BODY_BYTES
            && let Ok(value) = serde_json::from_slice(&body)
        {
            return Ok(value);
        }
        Err(Error::Api(ApiError::new(
            status.as_u16(),
            explanation(&body),
        )))
    }

    /// Maps an unsuccessful response to the error for its status, with
    /// Profilarr's explanation from the body.
    ///
    /// A status with its own variant keeps it, with no explanation, when the
    /// body cannot be read.
    async fn into_error(mut self) -> Error {
        let status = self.upstream.status();
        if status.is_redirection() {
            return self.redirect_error();
        }
        let body = self.capped_body().await;
        let message = body.as_deref().map_or_default(explanation);
        if status == StatusCode::NOT_FOUND
            && let Some((kind, id)) = self.not_found.take()
        {
            return Error::NotFound { kind, id, message };
        }
        match status {
            StatusCode::UNAUTHORIZED if message == EXPIRED_API_KEY_ERROR => Error::ApiKeyExpired,
            StatusCode::UNAUTHORIZED => Error::Authentication { message },
            StatusCode::FORBIDDEN if message.trim().is_empty() => Error::Forbidden {
                message: FORBIDDEN_FALLBACK_MESSAGE.to_string(),
            },
            StatusCode::FORBIDDEN => Error::Forbidden { message },
            StatusCode::TOO_MANY_REQUESTS => Error::RateLimited {
                retry_after: self.retry_after(),
                message,
            },
            _ => match body {
                Ok(_) => Error::Api(ApiError::new(status.as_u16(), message)),
                Err(error) => error,
            },
        }
    }

    /// The delay `Retry-After` asks for, or the default when it is missing or
    /// unreadable.
    fn retry_after(&self) -> Duration {
        self.upstream
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| parse_retry_after(value, SystemTime::now()))
            .unwrap_or(DEFAULT_RETRY_AFTER)
    }

    /// Maps an unfollowed 3xx response to [`Error::SetupIncomplete`] when its
    /// `Location` resolves to Profilarr's first-run setup page, and to
    /// [`Error::Redirected`] otherwise.
    ///
    /// A relative `Location` is resolved against the request URL. Both
    /// variants carry the header value as received.
    fn redirect_error(&self) -> Error {
        let status = self.upstream.status().as_u16();
        let location = self
            .upstream
            .headers()
            .get(reqwest::header::LOCATION)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        let is_setup = location.as_deref().is_some_and(|location| {
            self.url
                .join(location)
                .is_ok_and(|target| target.path().ends_with("/auth/setup"))
        });
        if is_setup {
            Error::SetupIncomplete { status, location }
        } else {
            Error::Redirected { status, location }
        }
    }

    /// Buffers at most one byte past the error-body limit so callers can
    /// detect oversized bodies without reading them completely.
    async fn capped_body(&mut self) -> Result<Vec<u8>> {
        let mut body = Vec::with_capacity(MAX_ERROR_BODY_BYTES + 1);
        while body.len() <= MAX_ERROR_BODY_BYTES {
            let chunk = self
                .upstream
                .chunk()
                .await
                .map_err(|error| self.timeout.classify(error))?;
            match chunk {
                Some(chunk) => {
                    let remaining = (MAX_ERROR_BODY_BYTES + 1).saturating_sub(body.len());
                    let take = remaining.min(chunk.len());
                    if let Some(part) = chunk.get(..take) {
                        body.extend_from_slice(part);
                    }
                }
                None => break,
            }
        }
        Ok(body)
    }
}

/// Reads a `Retry-After` value as delta-seconds or as an HTTP-date relative
/// to `now`; a date already past means no wait.
fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let deadline = httpdate::parse_http_date(value).ok()?;
    Some(deadline.duration_since(now).unwrap_or_default())
}

/// Profilarr's explanation in an error `body`: the text of its one field when
/// that is one of [`EXPLANATION_FIELDS`], or else the whole body, so nothing
/// Profilarr sent is dropped. A body over the size limit is cut there and
/// ends in [`CUT_NOTICE`].
///
/// The body is read as lossy UTF-8, so invalid bytes inside a string become
/// U+FFFD instead of making the whole body unparsable.
fn explanation(body: &[u8]) -> String {
    if let Some((kept, [_, ..])) = body.split_at_checked(MAX_ERROR_BODY_BYTES) {
        return format!("{}{CUT_NOTICE}", String::from_utf8_lossy(kept));
    }
    let text = String::from_utf8_lossy(body);
    if let Ok(fields) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&text)
        && fields.len() == 1
        && let Some((name, serde_json::Value::String(only))) = fields.into_iter().next()
        && EXPLANATION_FIELDS.contains(&name.as_str())
    {
        return only;
    }
    text.into_owned()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use reqwest::Method;

    use super::{Settings, Transport};
    use crate::wire::WireRequest;
    use crate::{BaseUrl, Error, Result, SecretString};

    fn build(
        base_url: &str,
        key: &str,
        timeout: Duration,
        transfer: Duration,
    ) -> Result<Transport> {
        Transport::new(Settings {
            base_url: &BaseUrl::parse(base_url)?,
            api_key: Some(&SecretString::from(key)),
            timeout,
            transfer_timeout: transfer,
            http_client: None,
            #[cfg(feature = "test-util")]
            in_memory: None,
        })
    }

    #[test]
    fn download_byte_count_saturates() {
        assert_eq!(super::download_byte_count(12, 5), 17);
        assert_eq!(super::download_byte_count(u64::MAX - 1, 2), u64::MAX);
        assert_eq!(super::download_byte_count(u64::MAX, 1), u64::MAX);
    }

    #[test]
    fn urls_join_the_base_path_and_encode_segments_and_query() {
        let transport = build(
            "http://localhost:6868/profilarr?token=x#top",
            "test-key",
            Duration::from_secs(30),
            Duration::from_secs(300),
        )
        .unwrap();
        assert_eq!(
            transport.base_url().as_str(),
            "http://localhost:6868/profilarr/"
        );
        let wire = WireRequest::raw(Method::GET, ["api", "a/b?c#d e"])
            .unwrap()
            .query("q", "x y&z".to_string())
            .query("a", "1".to_string());
        assert_eq!(
            transport.url(&wire).unwrap().as_str(),
            "http://localhost:6868/profilarr/api/a%2Fb%3Fc%23d%20e?q=x+y%26z&a=1"
        );
        let bare = WireRequest::raw(Method::GET, ["api"]).unwrap();
        assert_eq!(
            transport.url(&bare).unwrap().as_str(),
            "http://localhost:6868/profilarr/api"
        );
    }

    #[test]
    fn api_key_must_be_a_valid_header_value() {
        for (key, message) in [
            ("", "API key must not be empty"),
            ("   ", "API key must not be empty"),
            (
                "line\nbreak",
                "API key contains characters not allowed in an HTTP header",
            ),
        ] {
            let error = build(
                "http://localhost:6868",
                key,
                Duration::from_secs(30),
                Duration::from_secs(300),
            )
            .unwrap_err();
            assert!(matches!(error, Error::Config(_)));
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn api_key_header_is_sensitive() {
        let value = super::api_key_header(&SecretString::from("test-key")).unwrap();
        assert!(value.is_sensitive());
    }

    #[test]
    fn debug_shows_base_url_and_timeouts_but_not_the_api_key() {
        let key = "debug-secret-key-7f3a";
        let transport = build(
            "http://localhost:6868/profilarr",
            key,
            Duration::from_secs(17),
            Duration::from_secs(913),
        )
        .unwrap();

        let debug = format!("{transport:?}");

        assert!(debug.starts_with("Transport {"), "{debug}");
        assert!(
            debug.contains(&format!("base_url: {:?}", transport.base_url())),
            "{debug}"
        );
        assert!(debug.contains("/profilarr/"), "{debug}");
        assert!(debug.contains("timeout: 17s"), "{debug}");
        assert!(debug.contains("transfer_timeout: 913s"), "{debug}");
        assert!(!debug.contains(key), "{debug}");
        assert!(!debug.contains("api_key"), "{debug}");
    }

    #[test]
    fn only_https_base_urls_need_root_certificates() {
        for (input, expected) in [
            ("https://example.com", true),
            ("HTTPS://localhost:6868", true),
            ("http://example.com", false),
            ("http://localhost:6868", false),
        ] {
            let base_url = BaseUrl::parse(input).unwrap();
            assert_eq!(
                super::needs_root_certificates(&base_url),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn loopback_hosts_are_detected() {
        for (input, expected) in [
            ("http://localhost:6868", true),
            ("http://LOCALHOST", true),
            ("http://127.0.0.1:6868", true),
            ("http://127.1.2.3", true),
            ("http://[::1]:6868", true),
            ("http://example.com", false),
            ("http://10.0.0.1", false),
            ("http://localhost.example.com", false),
            ("http://[::2]", false),
        ] {
            let base_url = BaseUrl::parse(input).unwrap();
            assert_eq!(super::is_loopback(&base_url), expected, "{input}");
        }
    }

    /// Sends one request to `base_url` through a client whose only proxy is
    /// a local listener, and reports whether the proxy was connected to.
    ///
    /// A proxied request waits for the proxy's answer, so the accept wins;
    /// a direct request to a port nothing listens on is refused first.
    async fn reaches_proxy(base_url: &str) -> bool {
        let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
        let builder = reqwest::Client::builder().proxy(reqwest::Proxy::all(proxy_url).unwrap());
        let client = super::configure_client(
            builder,
            &BaseUrl::parse(base_url).unwrap(),
            reqwest::header::HeaderMap::new(),
            Duration::from_secs(30),
        )
        .build()
        .unwrap();
        tokio::select! {
            accepted = proxy.accept() => {
                accepted.unwrap();
                true
            }
            _response = client.get(base_url).send() => false,
        }
    }

    #[tokio::test]
    async fn loopback_base_urls_bypass_every_proxy() {
        for base_url in ["http://localhost:1", "http://127.1.2.3:1", "http://[::1]:1"] {
            assert!(!reaches_proxy(base_url).await, "{base_url}");
        }
    }

    #[tokio::test]
    async fn other_base_urls_keep_the_configured_proxy() {
        for base_url in [
            "http://example.com",
            "http://10.0.0.1",
            "http://localhost.example.com",
        ] {
            assert!(reaches_proxy(base_url).await, "{base_url}");
        }
    }
}
