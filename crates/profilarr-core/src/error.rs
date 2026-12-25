//! Defines failures returned by Profilarr configuration and API operations.

use std::borrow::Cow;
use std::error::Error as StdError;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::models::JobId;

/// Represents an operation that can fail with an [`Error`](enum@Error).
pub type Result<T> = std::result::Result<T, Error>;

/// Default retry delay for HTTP 429 when `Retry-After` is missing or is
/// neither delta-seconds nor an HTTP-date.
pub(crate) const DEFAULT_RETRY_AFTER: Duration = Duration::from_mins(1);

const REDIRECT_HINT: &str =
    "check the base URL and any reverse proxy or authentication gateway in front of Profilarr";

/// Identifies which total-timeout limit an HTTP operation exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutKind {
    /// The general request limit, set by `PROFILARR_HTTP_TIMEOUT_SECS`.
    Request,
    /// The transfer limit for backup download, backup upload, and database
    /// creation, set by `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS`.
    Transfer,
}

impl TimeoutKind {
    /// Returns the environment variable that raises this limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::TimeoutKind;
    ///
    /// assert_eq!(TimeoutKind::Request.env_var(), "PROFILARR_HTTP_TIMEOUT_SECS");
    /// ```
    #[must_use]
    pub const fn env_var(self) -> &'static str {
        match self {
            Self::Request => "PROFILARR_HTTP_TIMEOUT_SECS",
            Self::Transfer => "PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS",
        }
    }

    /// Maps a transport failure into [`Error::Timeout`] when it was caused by
    /// this limit, and into [`Error::Http`] otherwise.
    ///
    /// A timeout hit while reading a body can surface as a body-decode error
    /// whose cause is only visible deeper in the source chain;
    /// [`reqwest::Error::is_timeout`] walks that whole chain, including nested
    /// reqwest errors and `std::io::Error`s of kind `TimedOut`. Connection
    /// failures, including connect timeouts, are deliberately left as
    /// [`Error::Http`], because the connect limit is not the request or
    /// transfer limit that [`Error::Timeout`] names.
    pub(crate) fn classify(self, error: reqwest::Error) -> Error {
        if !error.is_connect() && error.is_timeout() {
            Error::Timeout { kind: self }
        } else {
            Error::Http(HttpError::new(error))
        }
    }
}

/// The cause of an [`HttpError`], as far as it can be told without the
/// transport's own types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpCause {
    Refused,
    Dns,
    Tls,
    ConnectTimeout,
    Connect,
    Body,
    Builder,
    Other,
}

impl HttpCause {
    fn of(error: &reqwest::Error) -> Self {
        if error.is_builder() {
            Self::Builder
        } else if error.is_connect() {
            if error.is_timeout() {
                Self::ConnectTimeout
            } else {
                Self::connect_cause(error)
            }
        } else if error.is_body() || error.is_decode() {
            Self::Body
        } else {
            Self::Other
        }
    }

    /// Walks the source chain of a connect failure.
    ///
    /// A TLS failure arrives as an `InvalidData` I/O error that the HTTP stack
    /// wraps in a second I/O error.
    fn connect_cause(error: &reqwest::Error) -> Self {
        if error.is_dns() {
            return Self::Dns;
        }
        let mut cause = error.source();
        while let Some(current) = cause {
            if let Some(io) = current.downcast_ref::<std::io::Error>() {
                if io.kind() == std::io::ErrorKind::ConnectionRefused {
                    return Self::Refused;
                }
                let wrapped_kind = io
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<std::io::Error>())
                    .map(std::io::Error::kind);
                if wrapped_kind == Some(std::io::ErrorKind::InvalidData) {
                    return Self::Tls;
                }
            }
            cause = current.source();
        }
        Self::Connect
    }

    const fn is_connect(self) -> bool {
        matches!(
            self,
            Self::Refused | Self::Dns | Self::Tls | Self::ConnectTimeout | Self::Connect
        )
    }

    const fn describe(self) -> &'static str {
        match self {
            Self::Refused => "connection refused",
            Self::Dns => "DNS lookup failed",
            Self::Tls => "TLS handshake failed",
            Self::ConnectTimeout => "connection timed out",
            Self::Connect => "connection failed",
            Self::Body => "failed to read the response body",
            Self::Builder => "the request could not be built",
            Self::Other => "the request failed",
        }
    }
}

/// Describes an HTTP failure that occurred before a response was decoded.
///
/// The request URL is removed, because it can carry credentials. Display
/// names only the kind of cause, such as `connection refused`; the
/// underlying transport error is reachable only through
/// [`source`](std::error::Error::source).
#[derive(Debug)]
pub struct HttpError {
    cause: HttpCause,
    inner: reqwest::Error,
}

impl HttpError {
    pub(crate) fn new(error: reqwest::Error) -> Self {
        Self {
            cause: HttpCause::of(&error),
            inner: error.without_url(),
        }
    }

    /// Returns true when the connection to Profilarr could not be
    /// established, so no request reached it.
    #[must_use]
    pub const fn is_connect(&self) -> bool {
        self.cause.is_connect()
    }

    const fn outcome_unknown(&self) -> bool {
        !self.cause.is_connect() && !matches!(self.cause, HttpCause::Builder)
    }

    /// Names the failure and, unless that already says everything, what the
    /// HTTP stack gives as its innermost cause.
    fn describe(&self) -> String {
        let kind = self.cause.describe();
        match self.cause {
            HttpCause::Refused
            | HttpCause::Dns
            | HttpCause::ConnectTimeout
            | HttpCause::Builder => kind.to_string(),
            HttpCause::Tls | HttpCause::Connect | HttpCause::Body => {
                format!("{kind}: {}", self.root_cause())
            }
            HttpCause::Other => self.root_cause(),
        }
    }

    fn root_cause(&self) -> String {
        let mut cause: &dyn StdError = &self.inner;
        while let Some(deeper) = cause.source() {
            cause = deeper;
        }
        cause.to_string()
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "HTTP transport error: {}", self.cause.describe())
    }
}

impl StdError for HttpError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.inner)
    }
}

/// Describes a non-success Profilarr response not covered by another
/// [`Error`](enum@Error) variant.
///
/// Only this crate can build one, so its message always respects the
/// response-size cap.
///
/// ```compile_fail
/// let error = profilarr_core::ApiError {
///     status: 500,
///     message: String::new(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    pub(crate) const fn new(status: u16, message: String) -> Self {
        Self { status, message }
    }

    /// Returns the HTTP status code.
    #[must_use]
    pub const fn status(&self) -> u16 {
        self.status
    }

    /// Returns Profilarr's explanation of the failure, as Profilarr sent it.
    ///
    /// See [`Error`](enum@Error#profilarrs-explanation) for where the text
    /// comes from.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "API error ({}){}",
            self.status,
            explained(&self.message)
        )
    }
}

/// Profilarr's explanation as it follows what failed: `: <message>`, or
/// nothing when `message` is blank.
fn explained(message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        String::new()
    } else {
        format!(": {message}")
    }
}

fn display_redirected(status: u16, location: Option<&str>) -> String {
    match location {
        Some(location) => format!(
            "Profilarr redirected the request to {location} (HTTP {status}); {REDIRECT_HINT}"
        ),
        None => format!(
            "Profilarr redirected the request (HTTP {status}) without a Location header; \
             {REDIRECT_HINT}"
        ),
    }
}

fn display_setup_incomplete(location: Option<&str>) -> String {
    match location {
        Some(location) => {
            format!("Profilarr has not finished first-run setup (redirected to {location})")
        }
        None => "Profilarr has not finished first-run setup (redirected)".to_string(),
    }
}

/// Describes invalid settings or failures reading configuration inputs.
///
/// No message quotes a configured value, because a value can be the API key or
/// a URL with credentials. A variant with an inner error names its subject in
/// Display and exposes the inner error only through
/// [`source`](std::error::Error::source).
///
/// # Examples
///
/// ```
/// use profilarr_core::ConfigError;
///
/// let error = ConfigError::EmptyApiKey {
///     source: "PROFILARR_API_KEY",
/// };
/// assert_eq!(error.to_string(), "the API key from PROFILARR_API_KEY is empty");
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum ConfigError {
    /// The configuration file sets both `api_key` and `api_key_file`.
    ApiKeySourceConflict,
    /// The configuration file named by a path argument or `PROFILARR_CONFIG`
    /// does not exist.
    FileNotFound {
        /// Missing configuration path.
        path: PathBuf,
        /// Selection context, empty for a path the caller passed.
        named_by: &'static str,
    },
    /// The configuration file is not valid TOML for the expected shape.
    Parse {
        /// Configuration path.
        path: PathBuf,
        /// One-based line of the error, or zero when unknown.
        line: usize,
        /// One-based column of the error, or zero when unknown.
        column: usize,
        /// Parser message with every quoted value masked; never the line text.
        message: String,
    },
    /// An environment variable is set to a value that does not have the
    /// expected form.
    InvalidEnv {
        /// Variable name.
        var: String,
        /// Description of the accepted values.
        expected: &'static str,
    },
    /// The secret file that supplies the API key cannot be read.
    SecretFile {
        /// Setting that named the file: `PROFILARR_API_KEY_FILE` or
        /// `api_key_file`.
        var: &'static str,
        /// Secret file path.
        path: PathBuf,
        /// Underlying filesystem failure.
        source: std::io::Error,
    },
    /// The configuration file exists but cannot be read.
    Read {
        /// File that could not be read.
        path: PathBuf,
        /// Underlying filesystem failure.
        source: std::io::Error,
    },
    /// The base URL cannot be parsed.
    InvalidBaseUrl {
        /// URL parser failure.
        source: url::ParseError,
    },
    /// The base URL is not an `http` or `https` URL that can host API routes.
    BaseUrlNotHttp,
    /// The base URL carries a username or password.
    BaseUrlHasUserInfo,
    /// The layer that supplies the API key holds an empty or whitespace-only
    /// value.
    EmptyApiKey {
        /// The layer: `--api-key`, `PROFILARR_API_KEY`,
        /// `PROFILARR_API_KEY_FILE`, `api_key` or `api_key_file`.
        source: &'static str,
    },
    /// An API key cannot be used as a header value.
    InvalidApiKey {
        /// Header validation failure.
        reason: &'static str,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKeySourceConflict => {
                formatter.write_str("set either api_key or api_key_file, not both")
            }
            Self::FileNotFound { path, named_by } => write!(
                formatter,
                "config file {}{named_by} does not exist",
                path.display()
            ),
            Self::Parse {
                path,
                line,
                column,
                message,
            } => {
                write!(formatter, "invalid config file {}: ", path.display())?;
                if *line > 0 {
                    write!(formatter, "line {line}, column {column}: ")?;
                }
                formatter.write_str(message)
            }
            Self::InvalidEnv { var, expected } => {
                write!(formatter, "invalid {var}: expected {expected}")
            }
            Self::SecretFile { var, path, .. } => write!(
                formatter,
                "failed to read the API key file {} named by {var}",
                path.display()
            ),
            Self::Read { path, .. } => write!(formatter, "failed to read {}", path.display()),
            Self::InvalidBaseUrl { .. } => formatter.write_str("invalid base URL"),
            Self::BaseUrlNotHttp => {
                formatter.write_str("base URL must be an HTTP(S) URL that can host API routes")
            }
            Self::BaseUrlHasUserInfo => {
                formatter.write_str("base URL must not contain username or password userinfo")
            }
            Self::EmptyApiKey { source } => {
                write!(formatter, "the API key from {source} is empty")
            }
            Self::InvalidApiKey { reason } => formatter.write_str(reason),
        }
    }
}

impl StdError for ConfigError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::SecretFile { source, .. } | Self::Read { source, .. } => Some(source),
            Self::InvalidBaseUrl { source } => Some(source),
            Self::ApiKeySourceConflict
            | Self::FileNotFound { .. }
            | Self::Parse { .. }
            | Self::InvalidEnv { .. }
            | Self::BaseUrlNotHttp
            | Self::BaseUrlHasUserInfo
            | Self::EmptyApiKey { .. }
            | Self::InvalidApiKey { .. } => None,
        }
    }
}

/// Describes a configuration, transport, API, decoding, or job failure.
///
/// A variant either shows its inner error in its message or returns it from
/// [`source`](std::error::Error::source), never both, so a chain printer such
/// as anyhow's `{:#}` prints each cause once. [`Error::public_message`] gives
/// the text to show to a user or an agent.
///
/// # Shared request errors
///
/// Every operation that sends a request to Profilarr can fail in these ways,
/// so each operation documents only the errors particular to it:
///
/// - [`Error::Http`] when the request cannot be sent or a response body
///   cannot be read.
/// - [`Error::Timeout`] when the operation's total timeout elapses, including
///   while the response body is read. Most operations run under the request
///   timeout ([`TimeoutKind::Request`]); the ones that document it run under
///   the transfer timeout ([`TimeoutKind::Transfer`]) instead.
/// - [`Error::SetupIncomplete`] for a redirect to Profilarr's first-run setup
///   page and [`Error::Redirected`] for any other 3xx response. No request
///   follows redirects, because the `X-Api-Key` header would be forwarded to
///   the redirect target.
/// - [`Error::ApiKeyExpired`] for HTTP 401 with Profilarr's expired-key
///   error, [`Error::Authentication`] for any other HTTP 401,
///   [`Error::Forbidden`] for HTTP 403, and [`Error::RateLimited`] for HTTP
///   429.
/// - [`Error::NotFound`] for HTTP 404 from an operation that addresses one
///   resource by its identifier.
/// - [`Error::Api`] for any other unsuccessful status.
/// - [`Error::Deserialization`] when a successful response does not hold the
///   expected JSON.
///
/// Callers that mutate should check [`Error::outcome_unknown`] before retrying.
///
/// # Profilarr's explanation
///
/// An error for an unsuccessful status carries Profilarr's explanation as
/// Profilarr sent it. When the response holds a single `message`, `detail` or
/// `error` string, the explanation is its text; otherwise it is the whole
/// response body as lossy UTF-8. A body over 8192 bytes is cut there, and the
/// text says so.
///
/// # Other failures
///
/// Configuration loading and client construction return [`Error::Config`]
/// with a structured [`ConfigError`]; file diagnostics name the affected path.
/// Backup downloads can also return [`Error::Io`] for a local writer failure.
///
/// # Examples
///
/// The enum is non-exhaustive, so a `match` ends with a catch-all arm:
///
/// ```no_run
/// use profilarr_core::models::DatabaseId;
/// use profilarr_core::{Error, ProfilarrClient, SecretString};
///
/// # #[tokio::main]
/// # async fn main() -> Result<(), Error> {
/// let client = ProfilarrClient::builder()
///     .api_key(SecretString::from("profilarr-api-key"))
///     .build()?;
/// let id = DatabaseId::try_from(7)?;
///
/// match client.databases().get(id).await {
///     Ok(database) => println!("database {id} is {}", database.name),
///     Err(error) if error.is_not_found() => println!("no database {id} is linked"),
///     Err(Error::Authentication { .. } | Error::ApiKeyExpired) => println!("check the API key"),
///     Err(error) => return Err(error),
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Reports an HTTP failure that occurred before a response was decoded.
    #[error(transparent)]
    Http(HttpError),

    /// Reports that an HTTP operation, including its response body, exceeded
    /// its total timeout.
    #[error("request timed out (raise {})", kind.env_var())]
    Timeout {
        /// Limit that was exceeded.
        kind: TimeoutKind,
    },

    /// Reports a 3xx response that does not point at first-run setup.
    ///
    /// No request this crate sends follows redirects, because reqwest would
    /// forward the `X-Api-Key` header to the redirect target. A redirect
    /// usually means the base URL is wrong or a reverse proxy or
    /// authentication gateway answered instead of Profilarr.
    #[error("{}", display_redirected(*status, location.as_deref()))]
    Redirected {
        /// HTTP redirect status code.
        status: u16,
        /// Redirect target from the `Location` header, if present.
        location: Option<String>,
    },

    /// Reports that Profilarr redirected a request to its first-run setup page.
    ///
    /// Until first-run setup is complete, Profilarr redirects every request to
    /// its setup page. No request this crate sends follows redirects, so a 3xx
    /// response whose `Location` resolves to a path ending in `/auth/setup` is
    /// reported here instead of as an error decoding the setup page.
    #[error("{}", display_setup_incomplete(location.as_deref()))]
    SetupIncomplete {
        /// HTTP redirect status code.
        status: u16,
        /// Redirect target from the `Location` header, if present.
        location: Option<String>,
    },

    /// Reports that Profilarr rejected the configured API key with HTTP 401
    /// for any reason other than the key having expired.
    #[error(
        "authentication failed (401){}; check your Profilarr API key",
        explained(message)
    )]
    Authentication {
        /// Profilarr's explanation, empty when it gave none.
        message: String,
    },

    /// Reports an HTTP 401 response stating that the configured API key has
    /// expired.
    #[error("API key has expired (401): renew your Profilarr API key")]
    ApiKeyExpired,

    /// Reports an HTTP 403 response, which Profilarr sends when a scoped API
    /// key lacks access to the requested permission area.
    #[error("permission denied (403): {message}")]
    Forbidden {
        /// Profilarr's explanation, or a fixed fallback when it gave none.
        message: String,
    },

    /// Reports an HTTP 404 response to an operation that addresses one
    /// resource by its identifier.
    #[error("{kind} {id} not found (404){}", explained(message))]
    NotFound {
        /// Kind of resource, such as `database`, `job`, `backup` or
        /// `announcement`.
        kind: &'static str,
        /// Identifier the operation was called with.
        id: String,
        /// Profilarr's explanation, empty when it gave none.
        message: String,
    },

    /// Reports a non-success Profilarr response not covered by another variant.
    #[error("{0}")]
    Api(ApiError),

    /// Reports an HTTP 429 response and the applicable retry delay.
    ///
    /// `Retry-After` is read as delta-seconds (for example `17`) or as an
    /// HTTP-date, which gives the time left until that date, or zero when it
    /// has passed. A missing header or any other value falls back to the
    /// default delay of 60 seconds.
    #[error("rate limited (429){}; retry after {} s", explained(message), retry_after.as_secs())]
    RateLimited {
        /// Delay before retrying.
        retry_after: Duration,
        /// Profilarr's explanation, empty when it gave none.
        message: String,
    },

    /// Reports an input value rejected before sending an API request.
    #[error("invalid {field}: {message}")]
    InvalidInput {
        /// Input field name.
        field: &'static str,
        /// Validation failure.
        message: String,
    },

    /// Reports a successful response that did not match the expected schema.
    #[error("failed to decode response from {endpoint}")]
    Deserialization {
        /// Route template being decoded, such as `/api/v1/databases/{id}`.
        endpoint: &'static str,
        /// JSON decoding failure, which can quote the value it failed on.
        source: serde_json::Error,
    },

    /// Reports invalid configuration content or conflicting settings.
    #[error(transparent)]
    Config(ConfigError),

    /// Reports a backup stream writer failure.
    #[error("I/O error")]
    Io(#[source] std::io::Error),

    /// Reports that an operation needs an API key and its client was built
    /// without one.
    #[error(
        "no API key configured; set PROFILARR_API_KEY, PROFILARR_API_KEY_FILE, \
         --api-key, or api_key in config.toml"
    )]
    MissingApiKey,

    /// Reports an asynchronous job that completed with a failure.
    #[error("job {job_id} failed: {message}")]
    JobFailed {
        /// Profilarr job identifier.
        job_id: JobId,
        /// Best available failure context.
        message: String,
    },

    /// Reports an asynchronous job that Profilarr cancelled.
    #[error("job {job_id} was cancelled")]
    JobCancelled {
        /// Profilarr job identifier.
        job_id: JobId,
    },

    /// Reports that job polling exceeded the caller-selected deadline.
    #[error("timed out waiting {timeout:?} for job {job_id}")]
    JobTimedOut {
        /// Profilarr job identifier.
        job_id: JobId,
        /// Caller-selected timeout.
        timeout: Duration,
    },
}

const _: () = {
    const fn assert<T: Send + Sync + 'static>() {}
    assert::<Error>();
};

impl Error {
    /// Returns true when the request may have reached Profilarr without a usable answer.
    ///
    /// - A timeout can expire at any point of the request, so it leaves the
    ///   outcome unknown.
    /// - HTTP failures leave it unknown unless they are connect or builder failures.
    /// - Deserialization failures mean a successful response could not be decoded.
    /// - HTTP 502 and 504 come from a gateway that got no usable answer from
    ///   Profilarr, which may still have handled the request.
    /// - All other errors describe definite answers or failures outside an in-flight request.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::{Error, TimeoutKind};
    ///
    /// let error = Error::Timeout { kind: TimeoutKind::Transfer };
    /// assert!(error.outcome_unknown());
    /// assert!(!Error::ApiKeyExpired.outcome_unknown());
    /// ```
    #[must_use]
    pub const fn outcome_unknown(&self) -> bool {
        match self {
            Self::Timeout { .. } | Self::Deserialization { .. } => true,
            Self::Http(error) => error.outcome_unknown(),
            Self::Api(error) => matches!(error.status, 502 | 504),
            Self::Redirected { .. }
            | Self::SetupIncomplete { .. }
            | Self::Authentication { .. }
            | Self::ApiKeyExpired
            | Self::Forbidden { .. }
            | Self::NotFound { .. }
            | Self::RateLimited { .. }
            | Self::InvalidInput { .. }
            | Self::Config(_)
            | Self::Io(_)
            | Self::MissingApiKey
            | Self::JobFailed { .. }
            | Self::JobCancelled { .. }
            | Self::JobTimedOut { .. } => false,
        }
    }

    /// Returns true when Profilarr reported that the addressed resource does
    /// not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::Error;
    ///
    /// let error = Error::NotFound {
    ///     kind: "database",
    ///     id: "7".to_string(),
    ///     message: "Database not found".to_string(),
    /// };
    /// assert!(error.is_not_found());
    /// assert!(!Error::ApiKeyExpired.is_not_found());
    /// ```
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound { .. })
    }

    /// Returns true when this error is an HTTP operation timeout.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::{Error, TimeoutKind};
    ///
    /// let error = Error::Timeout { kind: TimeoutKind::Transfer };
    /// assert!(error.is_timeout());
    /// assert!(!Error::ApiKeyExpired.is_timeout());
    /// ```
    #[must_use]
    pub const fn is_timeout(&self) -> bool {
        matches!(self, Self::Timeout { .. })
    }

    /// Returns the text to show to a CLI user or an MCP client.
    ///
    /// It says what failed and adds everything Profilarr said about it, as
    /// Profilarr sent it: its explanation, a redirect target, a job's failure
    /// or the value that could not be decoded. That text can span lines.
    ///
    /// A transport failure is named by its kind, such as `connection refused`,
    /// or by what the HTTP stack reports, without the request URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::Error;
    ///
    /// let error = Error::Redirected {
    ///     status: 302,
    ///     location: Some("https://sso.example/login".to_string()),
    /// };
    /// assert!(error.public_message().contains("https://sso.example/login"));
    /// ```
    #[must_use]
    pub fn public_message(&self) -> Cow<'_, str> {
        match self {
            Self::Http(error) => {
                Cow::Owned(format!("Profilarr request failed: {}", error.describe()))
            }
            Self::Api(error) => Cow::Owned(format!(
                "Profilarr rejected the request (HTTP {}){}",
                error.status,
                explained(&error.message)
            )),
            Self::Deserialization { source, .. } => Cow::Owned(format!("{self}: {source}")),
            Self::Config(error) => config_public_message(error),
            Self::Io(error) => Cow::Owned(format!("I/O error: {}", error.kind())),
            // These already show what Profilarr sent.
            Self::Redirected { .. }
            | Self::SetupIncomplete { .. }
            | Self::Authentication { .. }
            | Self::Forbidden { .. }
            | Self::NotFound { .. }
            | Self::RateLimited { .. }
            | Self::JobFailed { .. }
            // These carry nothing from Profilarr.
            | Self::Timeout { .. }
            | Self::ApiKeyExpired
            | Self::InvalidInput { .. }
            | Self::MissingApiKey
            | Self::JobCancelled { .. }
            | Self::JobTimedOut { .. } => Cow::Owned(self.to_string()),
        }
    }
}

/// Adds the cause to a message that names only its subject; a file failure
/// gives just its kind.
fn config_public_message(error: &ConfigError) -> Cow<'_, str> {
    match error {
        ConfigError::Read { source, .. } | ConfigError::SecretFile { source, .. } => {
            Cow::Owned(format!("{error}: {}", source.kind()))
        }
        ConfigError::InvalidBaseUrl { source } => Cow::Owned(format!("{error}: {source}")),
        ConfigError::ApiKeySourceConflict
        | ConfigError::FileNotFound { .. }
        | ConfigError::Parse { .. }
        | ConfigError::InvalidEnv { .. }
        | ConfigError::BaseUrlNotHttp
        | ConfigError::BaseUrlHasUserInfo
        | ConfigError::EmptyApiKey { .. }
        | ConfigError::InvalidApiKey { .. } => Cow::Owned(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::error::Error as _;
    use std::time::Duration;

    use super::{ApiError, ConfigError, Error, HttpError, JobId, TimeoutKind};

    const SECRET_URL: &str = "http://user-secret.invalid/api/v1/x?apikey=abc";
    const BODY: &str = "sentinel-body-text";

    fn variant_name(error: &Error) -> &'static str {
        match error {
            Error::Http(_) => "Http",
            Error::Timeout { .. } => "Timeout",
            Error::Redirected { .. } => "Redirected",
            Error::SetupIncomplete { .. } => "SetupIncomplete",
            Error::Authentication { .. } => "Authentication",
            Error::ApiKeyExpired => "ApiKeyExpired",
            Error::Forbidden { .. } => "Forbidden",
            Error::NotFound { .. } => "NotFound",
            Error::Api(_) => "Api",
            Error::RateLimited { .. } => "RateLimited",
            Error::InvalidInput { .. } => "InvalidInput",
            Error::Deserialization { .. } => "Deserialization",
            Error::Config(_) => "Config",
            Error::Io(_) => "Io",
            Error::MissingApiKey => "MissingApiKey",
            Error::JobFailed { .. } => "JobFailed",
            Error::JobCancelled { .. } => "JobCancelled",
            Error::JobTimedOut { .. } => "JobTimedOut",
        }
    }

    async fn transport_error(url: &str) -> reqwest::Error {
        reqwest::Client::new()
            .get(url)
            .send()
            .await
            .expect_err("the request must fail before a response")
    }

    fn job_id() -> JobId {
        JobId::try_from(45).unwrap()
    }

    /// Builds one error per variant, each carrying the URL and body text
    /// wherever the variant can hold them.
    async fn every_variant() -> Vec<Error> {
        let sent = format!("{BODY} {SECRET_URL}");
        vec![
            Error::Http(HttpError::new(transport_error(SECRET_URL).await)),
            Error::Timeout {
                kind: TimeoutKind::Request,
            },
            Error::Redirected {
                status: 302,
                location: Some(SECRET_URL.to_string()),
            },
            Error::SetupIncomplete {
                status: 303,
                location: Some(SECRET_URL.to_string()),
            },
            Error::Authentication {
                message: sent.clone(),
            },
            Error::ApiKeyExpired,
            Error::Forbidden {
                message: sent.clone(),
            },
            Error::NotFound {
                kind: "database",
                id: "7".to_string(),
                message: sent.clone(),
            },
            Error::Api(ApiError::new(500, sent.clone())),
            Error::RateLimited {
                retry_after: Duration::from_secs(17),
                message: sent.clone(),
            },
            Error::InvalidInput {
                field: "name",
                message: "must not be empty".to_string(),
            },
            Error::Deserialization {
                endpoint: "/api/v1/databases/{id}",
                source: serde_json::from_str::<u32>(&format!("\"{BODY}\"")).unwrap_err(),
            },
            Error::Config(ConfigError::SecretFile {
                var: "PROFILARR_API_KEY_FILE",
                path: "/run/secrets/key".into(),
                source: std::io::Error::new(std::io::ErrorKind::NotFound, sent.clone()),
            }),
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                sent.clone(),
            )),
            Error::MissingApiKey,
            Error::JobFailed {
                job_id: job_id(),
                message: sent,
            },
            Error::JobCancelled { job_id: job_id() },
            Error::JobTimedOut {
                job_id: job_id(),
                timeout: Duration::from_secs(5),
            },
        ]
    }

    #[tokio::test]
    async fn every_variant_is_covered() {
        let names: BTreeSet<_> = every_variant().await.iter().map(variant_name).collect();
        assert_eq!(names.len(), 18, "{names:?}");
    }

    #[tokio::test]
    async fn chain_prints_each_cause_once() {
        for error in every_variant().await {
            let mut chain = error.to_string();
            let mut causes = Vec::new();
            let mut source = error.source();
            while let Some(cause) = source {
                chain.push_str(": ");
                chain.push_str(&cause.to_string());
                causes.push(cause.to_string());
                source = cause.source();
            }
            for cause in causes.iter().filter(|cause| !cause.is_empty()) {
                assert_eq!(
                    chain.matches(cause.as_str()).count(),
                    1,
                    "{cause:?} repeats in {chain:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn public_message_says_what_failed_and_what_profilarr_sent() {
        let expected = [
            ("Http", "Profilarr request failed: DNS lookup failed"),
            (
                "Timeout",
                "request timed out (raise PROFILARR_HTTP_TIMEOUT_SECS)",
            ),
            (
                "Redirected",
                "Profilarr redirected the request to \
                 http://user-secret.invalid/api/v1/x?apikey=abc (HTTP 302); check the base URL and \
                 any reverse proxy or authentication gateway in front of Profilarr",
            ),
            (
                "SetupIncomplete",
                "Profilarr has not finished first-run setup (redirected to \
                 http://user-secret.invalid/api/v1/x?apikey=abc)",
            ),
            (
                "Authentication",
                "authentication failed (401): sentinel-body-text \
                 http://user-secret.invalid/api/v1/x?apikey=abc; check your Profilarr API key",
            ),
            (
                "ApiKeyExpired",
                "API key has expired (401): renew your Profilarr API key",
            ),
            (
                "Forbidden",
                "permission denied (403): sentinel-body-text \
                 http://user-secret.invalid/api/v1/x?apikey=abc",
            ),
            (
                "NotFound",
                "database 7 not found (404): sentinel-body-text \
                 http://user-secret.invalid/api/v1/x?apikey=abc",
            ),
            (
                "Api",
                "Profilarr rejected the request (HTTP 500): sentinel-body-text \
                 http://user-secret.invalid/api/v1/x?apikey=abc",
            ),
            (
                "RateLimited",
                "rate limited (429): sentinel-body-text \
                 http://user-secret.invalid/api/v1/x?apikey=abc; retry after 17 s",
            ),
            ("InvalidInput", "invalid name: must not be empty"),
            (
                "Deserialization",
                "failed to decode response from /api/v1/databases/{id}: invalid type: string \
                 \"sentinel-body-text\", expected u32 at line 1 column 20",
            ),
            (
                "Config",
                "failed to read the API key file /run/secrets/key named by \
                 PROFILARR_API_KEY_FILE: entity not found",
            ),
            ("Io", "I/O error: broken pipe"),
            (
                "MissingApiKey",
                "no API key configured; set PROFILARR_API_KEY, PROFILARR_API_KEY_FILE, \
                 --api-key, or api_key in config.toml",
            ),
            (
                "JobFailed",
                "job 45 failed: sentinel-body-text http://user-secret.invalid/api/v1/x?apikey=abc",
            ),
            ("JobCancelled", "job 45 was cancelled"),
            ("JobTimedOut", "timed out waiting 5s for job 45"),
        ];
        let errors = every_variant().await;
        assert_eq!(errors.len(), expected.len());
        for (error, (name, message)) in errors.iter().zip(expected) {
            assert_eq!(variant_name(error), name);
            assert_eq!(error.public_message(), message, "{name}");
        }
    }

    #[tokio::test]
    async fn http_error_names_refused_connection_and_hides_the_url() {
        // Bound but never listening, so the port cannot be reused and every
        // connection is refused.
        let reserved = tokio::net::TcpSocket::new_v4().unwrap();
        reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = reserved.local_addr().unwrap();
        let error =
            HttpError::new(transport_error(&format!("http://{address}/x?apikey=abc")).await);
        drop(reserved);
        assert_eq!(
            error.to_string(),
            "HTTP transport error: connection refused"
        );
        assert!(error.is_connect());
        let source = error.source().unwrap().to_string();
        assert!(!source.contains("apikey"), "{source}");
        assert!(!source.contains(&address.to_string()), "{source}");
    }

    #[tokio::test]
    async fn http_error_names_dns_failure() {
        let error = HttpError::new(transport_error(SECRET_URL).await);
        assert_eq!(error.to_string(), "HTTP transport error: DNS lookup failed");
        assert!(error.is_connect());
        assert!(!Error::Http(error).outcome_unknown());
    }

    #[tokio::test]
    async fn http_error_names_tls_failure() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        // A plain HTTP answer to a TLS client hello fails the handshake.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut hello = [0_u8; 1024];
            let _read = socket.read(&mut hello).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let error = HttpError::new(transport_error(&format!("https://{address}")).await);
        server.await.unwrap();
        assert_eq!(
            error.to_string(),
            "HTTP transport error: TLS handshake failed"
        );
        assert!(error.is_connect());
        let message = Error::Http(error).public_message().into_owned();
        assert!(
            message.starts_with("Profilarr request failed: TLS handshake failed: "),
            "{message}"
        );
    }

    #[tokio::test]
    async fn http_error_names_body_read_failure() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _read = socket.read(&mut request).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc")
                .await
                .unwrap();
        });
        let response = reqwest::get(format!("http://{address}/x")).await.unwrap();
        server.await.unwrap();
        let error = HttpError::new(response.bytes().await.unwrap_err());
        assert_eq!(
            error.to_string(),
            "HTTP transport error: failed to read the response body"
        );
        assert!(!error.is_connect());
        assert!(Error::Http(error).outcome_unknown());
    }

    /// Sends one request to a server that answers it with `answer` and hangs
    /// up, and returns the failure.
    async fn answered_with(answer: &'static [u8]) -> Error {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _read = socket.read(&mut request).await.unwrap();
            socket.write_all(answer).await.unwrap();
        });
        let error = transport_error(&format!("http://{address}/x?apikey=abc")).await;
        server.await.unwrap();
        Error::Http(HttpError::new(error))
    }

    #[tokio::test]
    async fn a_transport_failure_without_a_name_of_its_own_shows_its_cause() {
        for (answer, cause) in [
            (&b""[..], "connection closed before message completed"),
            (b"not HTTP\r\n\r\n", "invalid HTTP version parsed"),
        ] {
            let error = answered_with(answer).await;
            assert_eq!(
                error.public_message(),
                format!("Profilarr request failed: {cause}")
            );
            assert!(error.outcome_unknown());
        }
    }

    #[tokio::test]
    async fn an_invalid_base_url_shows_why() {
        let error = Error::Config(ConfigError::InvalidBaseUrl {
            source: url::ParseError::RelativeUrlWithoutBase,
        });
        assert_eq!(
            error.public_message(),
            "invalid base URL: relative URL without a base"
        );
    }

    #[test]
    fn only_a_gateway_failure_leaves_the_outcome_of_an_answered_request_unknown() {
        for (status, unknown) in [(500, false), (502, true), (503, false), (504, true)] {
            assert_eq!(
                Error::Api(ApiError::new(status, String::new())).outcome_unknown(),
                unknown,
                "{status}"
            );
        }
    }

    #[test]
    fn http_error_names_builder_failure_and_its_outcome_is_known() {
        let error = HttpError::new(
            reqwest::Client::new()
                .get("not a URL")
                .build()
                .expect_err("an invalid URL fails to build"),
        );
        assert_eq!(
            error.to_string(),
            "HTTP transport error: the request could not be built"
        );
        assert!(!error.is_connect());
        assert!(!Error::Http(error).outcome_unknown());
    }

    #[test]
    fn outcome_unknown_classifies_request_errors() {
        assert!(
            Error::Timeout {
                kind: TimeoutKind::Request,
            }
            .outcome_unknown()
        );
        assert!(
            Error::Deserialization {
                endpoint: "/api/v1/databases",
                source: serde_json::from_str::<serde_json::Value>("not JSON").unwrap_err(),
            }
            .outcome_unknown()
        );
        for error in [
            Error::Api(ApiError::new(500, String::new())),
            Error::NotFound {
                kind: "job",
                id: "1".to_string(),
                message: String::new(),
            },
            Error::ApiKeyExpired,
            Error::InvalidInput {
                field: "name",
                message: String::new(),
            },
        ] {
            assert!(!error.outcome_unknown());
        }
    }

    #[test]
    fn timeouts_name_the_setting_to_raise() {
        assert_eq!(
            Error::Timeout {
                kind: TimeoutKind::Request
            }
            .to_string(),
            "request timed out (raise PROFILARR_HTTP_TIMEOUT_SECS)"
        );
        assert_eq!(
            Error::Timeout {
                kind: TimeoutKind::Transfer
            }
            .to_string(),
            "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS)"
        );
    }

    #[test]
    fn is_timeout_only_matches_timeout() {
        for kind in [TimeoutKind::Request, TimeoutKind::Transfer] {
            assert!(Error::Timeout { kind }.is_timeout());
        }
        assert!(!Error::ApiKeyExpired.is_timeout());
        assert!(
            !Error::JobTimedOut {
                job_id: job_id(),
                timeout: Duration::from_secs(1)
            }
            .is_timeout()
        );
    }

    #[test]
    fn setup_incomplete_names_redirect_target() {
        let error = Error::SetupIncomplete {
            status: 303,
            location: Some("/auth/setup".to_string()),
        };
        assert_eq!(
            error.to_string(),
            "Profilarr has not finished first-run setup (redirected to /auth/setup)"
        );
    }

    #[test]
    fn setup_incomplete_without_location_still_reads_as_setup() {
        let error = Error::SetupIncomplete {
            status: 303,
            location: None,
        };
        assert_eq!(
            error.to_string(),
            "Profilarr has not finished first-run setup (redirected)"
        );
    }

    #[test]
    fn redirected_points_at_base_url_and_proxy() {
        let error = Error::Redirected {
            status: 302,
            location: Some("https://sso.example/login".to_string()),
        };
        let message = error.to_string();
        assert_eq!(
            message,
            "Profilarr redirected the request to https://sso.example/login (HTTP 302); check the \
             base URL and any reverse proxy or authentication gateway in front of Profilarr"
        );
        assert!(!message.contains("first-run setup"));
    }

    #[test]
    fn redirected_without_location_points_at_base_url_and_proxy() {
        let error = Error::Redirected {
            status: 307,
            location: None,
        };
        let message = error.to_string();
        assert_eq!(
            message,
            "Profilarr redirected the request (HTTP 307) without a Location header; check the \
             base URL and any reverse proxy or authentication gateway in front of Profilarr"
        );
        assert!(!message.contains("first-run setup"));
    }

    #[test]
    fn forbidden_names_permission_and_message() {
        let error = Error::Forbidden {
            message: "API key does not have read access to Arr".to_string(),
        };
        assert_eq!(
            error.to_string(),
            "permission denied (403): API key does not have read access to Arr"
        );
    }

    #[test]
    fn api_key_expired_asks_for_renewal() {
        assert_eq!(
            Error::ApiKeyExpired.to_string(),
            "API key has expired (401): renew your Profilarr API key"
        );
    }

    #[test]
    fn api_error_displays_its_message_verbatim() {
        let api = ApiError::new(409, r#"{"error":"Database busy"}"#.to_string());
        assert_eq!(api.status(), 409);
        assert_eq!(api.message(), r#"{"error":"Database busy"}"#);
        assert_eq!(
            Error::Api(api).to_string(),
            r#"API error (409): {"error":"Database busy"}"#
        );
    }

    #[test]
    fn a_blank_explanation_leaves_only_what_failed() {
        for (error, text) in [
            (
                Error::Api(ApiError::new(500, " ".to_string())),
                "API error (500)",
            ),
            (
                Error::Authentication {
                    message: String::new(),
                },
                "authentication failed (401); check your Profilarr API key",
            ),
            (
                Error::NotFound {
                    kind: "job",
                    id: "1".to_string(),
                    message: String::new(),
                },
                "job 1 not found (404)",
            ),
            (
                Error::RateLimited {
                    retry_after: Duration::from_secs(17),
                    message: String::new(),
                },
                "rate limited (429); retry after 17 s",
            ),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn is_not_found_only_matches_not_found() {
        assert!(
            Error::NotFound {
                kind: "backup",
                id: "b.tar.gz".to_string(),
                message: String::new(),
            }
            .is_not_found()
        );
        assert!(!Error::Api(ApiError::new(400, String::new())).is_not_found());
        assert!(!Error::ApiKeyExpired.is_not_found());
    }

    /// One value of every [`ConfigError`] variant, each carrying `BODY` wherever
    /// it can hold free text.
    fn every_config_error() -> Vec<ConfigError> {
        let io = || std::io::Error::new(std::io::ErrorKind::PermissionDenied, BODY);
        vec![
            ConfigError::ApiKeySourceConflict,
            ConfigError::FileNotFound {
                path: "/etc/profilarr.toml".into(),
                named_by: " set by PROFILARR_CONFIG",
            },
            ConfigError::Parse {
                path: "config.toml".into(),
                line: 2,
                column: 11,
                message: "invalid type: integer `********`, expected a string".to_string(),
            },
            ConfigError::InvalidEnv {
                var: "PROFILARR_HTTP_TIMEOUT_SECS".to_string(),
                expected: "a whole number of seconds",
            },
            ConfigError::SecretFile {
                var: "api_key_file",
                path: "/run/secrets/key".into(),
                source: io(),
            },
            ConfigError::Read {
                path: "config.toml".into(),
                source: io(),
            },
            ConfigError::InvalidBaseUrl {
                source: url::ParseError::RelativeUrlWithoutBase,
            },
            ConfigError::BaseUrlNotHttp,
            ConfigError::BaseUrlHasUserInfo,
            ConfigError::EmptyApiKey {
                source: "--api-key",
            },
            ConfigError::InvalidApiKey {
                reason: "API key contains characters not allowed in an HTTP header",
            },
        ]
    }

    #[test]
    fn config_errors_print_each_cause_once() {
        for error in every_config_error() {
            let display = error.to_string();
            if let Some(source) = error.source() {
                let source = source.to_string();
                assert!(!display.contains(&source), "{display:?} repeats {source:?}");
            }
        }
    }

    #[test]
    fn config_error_messages() {
        let expected = [
            "set either api_key or api_key_file, not both",
            "config file /etc/profilarr.toml set by PROFILARR_CONFIG does not exist",
            "invalid config file config.toml: line 2, column 11: invalid type: integer \
             `********`, expected a string",
            "invalid PROFILARR_HTTP_TIMEOUT_SECS: expected a whole number of seconds",
            "failed to read the API key file /run/secrets/key named by api_key_file",
            "failed to read config.toml",
            "invalid base URL",
            "base URL must be an HTTP(S) URL that can host API routes",
            "base URL must not contain username or password userinfo",
            "the API key from --api-key is empty",
            "API key contains characters not allowed in an HTTP header",
        ];
        let errors = every_config_error();
        assert_eq!(errors.len(), expected.len());
        for (error, message) in errors.iter().zip(expected) {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn config_error_sources_are_the_inner_errors() {
        let sources: Vec<_> = every_config_error()
            .iter()
            .map(|error| error.source().map(ToString::to_string))
            .collect();
        let body = Some(BODY.to_string());
        let url = Some(url::ParseError::RelativeUrlWithoutBase.to_string());
        assert_eq!(
            sources,
            [
                None,
                None,
                None,
                None,
                body.clone(),
                body,
                url,
                None,
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn parse_error_without_a_location_prints_the_message_alone() {
        let error = ConfigError::Parse {
            path: "config.toml".into(),
            line: 0,
            column: 0,
            message: "unexpected end of input".to_string(),
        };
        assert_eq!(
            error.to_string(),
            "invalid config file config.toml: unexpected end of input"
        );
    }

    #[test]
    fn config_public_message_adds_the_file_failure_kind() {
        let messages: Vec<_> = every_config_error()
            .into_iter()
            .map(|error| Error::Config(error).public_message().into_owned())
            .collect();
        assert_eq!(
            messages[4],
            "failed to read the API key file /run/secrets/key named by api_key_file: \
             permission denied"
        );
        assert_eq!(messages[5], "failed to read config.toml: permission denied");
        for (index, message) in messages.iter().enumerate() {
            assert!(!message.contains(BODY), "{message}");
            if !(4..=6).contains(&index) {
                let display = Error::Config(every_config_error().remove(index)).to_string();
                assert_eq!(message, &display);
            }
        }
    }
}
