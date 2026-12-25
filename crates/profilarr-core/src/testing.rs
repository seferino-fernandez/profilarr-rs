//! An in-memory transport that records requests and answers them with
//! canned responses, for tests of code built on [`ProfilarrClient`].
//!
//! Available with the `test-util` feature and not covered by semver.
//!
//! [`ProfilarrClient`]: crate::ProfilarrClient

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use tokio::io::AsyncReadExt;

pub use reqwest::StatusCode;

use crate::wire::{WireBody, WireRequest};
use crate::{Error, Method, Result};

/// Records every request a client sends and answers it with the responses
/// registered for its method and route template.
///
/// Give it to [`ProfilarrClientBuilder::transport`]; clones share one set of
/// responses and one request history. Responses are decoded and mapped to
/// errors as they are over HTTP, and the request and transfer timeouts apply,
/// so an answer delayed past its limit fails with [`Error::Timeout`].
///
/// Sending differs from HTTP. Request headers are not recorded. The size
/// declared for an upload is neither recorded nor checked, and an upload
/// `reader` that fails gives [`Error::Io`] instead of [`Error::Http`], so
/// [`Error::outcome_unknown`] is false instead of true.
///
/// A route is the template the operation documents, such as
/// `"/api/v1/databases/{id}"`; every raw [`Request`](crate::Request) has the
/// route `"raw request"`. A request with no registered response is answered
/// with HTTP 404.
///
/// # Examples
///
/// ```
/// use profilarr_core::testing::{Canned, InMemory};
/// use profilarr_core::{Method, ProfilarrClient, SecretString};
/// use serde_json::json;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), profilarr_core::Error> {
/// let upstream = InMemory::new();
/// upstream.respond(Method::GET, "/api/v1/arr", Canned::json(&json!([])));
/// let client = ProfilarrClient::builder()
///     .api_key(SecretString::from("test-key"))
///     .transport(upstream.clone())
///     .build()?;
///
/// assert!(client.arr().list().await?.is_empty());
/// assert_eq!(upstream.requests()[0].path, ["api", "v1", "arr"]);
/// # Ok(())
/// # }
/// ```
///
/// [`ProfilarrClientBuilder::transport`]: crate::ProfilarrClientBuilder::transport
#[derive(Clone, Debug, Default)]
pub struct InMemory {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    responses: HashMap<(Method, &'static str), VecDeque<Canned>>,
    requests: Vec<RecordedRequest>,
}

impl InMemory {
    /// Creates a transport with no responses and no recorded requests.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a response for `method` on `route`.
    ///
    /// Responses for one route are served in the order they were added, and
    /// the last one repeats.
    pub fn respond(&self, method: Method, route: &'static str, response: Canned) {
        self.state()
            .responses
            .entry((method, route))
            .or_default()
            .push_back(response);
    }

    /// Returns every request received so far, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state().requests.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records `request` and returns the response registered for it, after
    /// that response's delay.
    pub(crate) async fn answer(&self, request: WireRequest) -> Result<reqwest::Response> {
        let WireRequest {
            method,
            route,
            path,
            query,
            body,
        } = request;
        let body = match body {
            WireBody::None => RecordedBody::None,
            WireBody::Json(value) => RecordedBody::Json(value),
            WireBody::Multipart {
                field,
                file_name,
                content_type,
                length: _,
                mut reader,
            } => {
                let mut bytes = Vec::new();
                reader.read_to_end(&mut bytes).await.map_err(Error::Io)?;
                RecordedBody::Multipart {
                    field,
                    file_name,
                    content_type,
                    bytes,
                }
            }
        };
        let canned = {
            let mut state = self.state();
            state.requests.push(RecordedRequest {
                method: method.clone(),
                route,
                path,
                query,
                body,
            });
            state
                .responses
                .get_mut(&(method.clone(), route))
                .and_then(|responses| {
                    if responses.len() > 1 {
                        responses.pop_front()
                    } else {
                        responses.front().cloned()
                    }
                })
        }
        .unwrap_or_else(|| {
            Canned::status(StatusCode::NOT_FOUND)
                .with_body(format!("no canned response for {method} {route}"))
        });
        if let Some(delay) = canned.delay {
            tokio::time::sleep(delay).await;
        }
        let mut headers = HeaderMap::new();
        for (name, value) in canned.headers {
            let name = HeaderName::try_from(name).map_err(|error| invalid_header(&error))?;
            let value = HeaderValue::try_from(value).map_err(|error| invalid_header(&error))?;
            headers.append(name, value);
        }
        let mut response = http::Response::new(reqwest::Body::from(canned.body));
        *response.status_mut() = canned.status;
        *response.headers_mut() = headers;
        Ok(reqwest::Response::from(response))
    }
}

/// Reports a canned header that HTTP cannot carry.
fn invalid_header(error: &dyn std::error::Error) -> Error {
    Error::InvalidInput {
        field: "canned header",
        message: error.to_string(),
    }
}

/// A response [`InMemory`] answers with: a status, headers, a body and an
/// optional delay.
#[derive(Clone, Debug)]
pub struct Canned {
    status: StatusCode,
    headers: Vec<(String, String)>,
    body: Bytes,
    delay: Option<Duration>,
}

impl Canned {
    /// Answers with `status`, no headers and an empty body.
    #[must_use]
    pub fn status(status: StatusCode) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Bytes::new(),
            delay: None,
        }
    }

    /// Answers with HTTP 200 and `value` as a JSON body.
    #[must_use]
    pub fn json(value: &serde_json::Value) -> Self {
        Self::status(StatusCode::OK).with_json(value)
    }

    /// Replaces the body with `value` as JSON, and sets `Content-Type`.
    #[must_use]
    pub fn with_json(self, value: &serde_json::Value) -> Self {
        self.with_header(CONTENT_TYPE.as_str(), "application/json")
            .with_body(value.to_string())
    }

    /// Replaces the body with `body`, sent as given.
    #[must_use]
    pub fn with_body(mut self, body: impl Into<Bytes>) -> Self {
        self.body = body.into();
        self
    }

    /// Adds the response header `name: value`.
    ///
    /// A name or value HTTP cannot carry makes the request that receives
    /// this response fail with [`Error::InvalidInput`].
    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Waits `delay`, on the Tokio clock, before answering.
    #[must_use]
    pub const fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }
}

/// One request [`InMemory`] received.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedRequest {
    /// The HTTP method.
    pub method: Method,
    /// The route template, such as `"/api/v1/databases/{id}"`, or
    /// `"raw request"`.
    pub route: &'static str,
    /// The path segments below the base URL, with every placeholder filled,
    /// before percent-encoding.
    pub path: Vec<String>,
    /// The query pairs, in send order.
    pub query: Vec<(String, String)>,
    /// The request body.
    pub body: RecordedBody,
}

/// The body of a [`RecordedRequest`].
#[derive(Clone, Debug, PartialEq)]
pub enum RecordedBody {
    /// No body.
    None,
    /// A JSON body.
    Json(serde_json::Value),
    /// A `multipart/form-data` body with one file part.
    Multipart {
        /// The form field name.
        field: &'static str,
        /// The file name the part declares.
        file_name: String,
        /// The content type the part declares.
        content_type: &'static str,
        /// The file contents.
        bytes: Vec<u8>,
    },
}
