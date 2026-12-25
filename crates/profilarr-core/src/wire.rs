//! Describes each request as plain data, before any I/O.
//!
//! Every operation builds a [`WireRequest`] with a pure function, and the
//! transport only sends what it is given, so the exact request an operation
//! makes can be checked without a server.

use std::pin::Pin;

use reqwest::Method;
use serde::Serialize;
use tokio::io::AsyncRead;

use crate::{Error, Result};

/// The route label of a raw request, which has no template.
pub(crate) const RAW_ROUTE: &str = "raw request";

/// One request: its method, route template, filled path, query and body.
#[derive(Debug)]
pub(crate) struct WireRequest {
    pub(crate) method: Method,
    /// Names the route in errors and traces, such as
    /// `"/api/v1/databases/{id}"`, or [`RAW_ROUTE`].
    pub(crate) route: &'static str,
    /// Holds the path segments appended to the base URL, each sent as one
    /// encoded segment.
    pub(crate) path: Vec<String>,
    /// Holds the query pairs in send order.
    pub(crate) query: Vec<(String, String)>,
    pub(crate) body: WireBody,
}

/// A request body.
pub(crate) enum WireBody {
    None,
    Json(serde_json::Value),
    /// A `multipart/form-data` body with one file part, streamed from
    /// `reader` rather than held in memory.
    Multipart {
        field: &'static str,
        file_name: String,
        content_type: &'static str,
        length: u64,
        reader: Pin<Box<dyn AsyncRead + Send>>,
    },
}

impl std::fmt::Debug for WireBody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => formatter.write_str("None"),
            Self::Json(_) => formatter.debug_tuple("Json").finish_non_exhaustive(),
            Self::Multipart {
                field,
                file_name,
                content_type,
                length,
                reader: _,
            } => formatter
                .debug_struct("Multipart")
                .field("field", field)
                .field("file_name", file_name)
                .field("content_type", content_type)
                .field("length", length)
                .finish_non_exhaustive(),
        }
    }
}

impl WireRequest {
    /// Describes a request to `route`, a template such as
    /// `"/api/v1/databases/{id}"`, filling each `{...}` segment in order with
    /// the next entry of `values`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`], naming the placeholder, when a value
    /// is empty, `.` or `..` or holds a control character, and for `route`
    /// when the number of values does not match the placeholders.
    pub(crate) fn new(method: Method, route: &'static str, values: &[&str]) -> Result<Self> {
        let mut values = values.iter();
        let mut path = Vec::new();
        for segment in route.trim_start_matches('/').split('/') {
            let Some(field) = segment
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
            else {
                path.push(segment.to_string());
                continue;
            };
            let value = values.next().ok_or_else(|| route_mismatch(route))?;
            if matches!(*value, "" | "." | "..") {
                return Err(Error::InvalidInput {
                    field,
                    message: "must be a non-empty path segment".to_string(),
                });
            }
            reject_control_characters(field, value)?;
            path.push((*value).to_string());
        }
        if values.next().is_some() {
            return Err(route_mismatch(route));
        }
        Ok(Self::with_path(method, route, path))
    }

    /// Describes a raw request to the base URL followed by `segments`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] for `path` when a segment is `.` or
    /// `..`, which a URL would resolve instead of sending, or holds a control
    /// character.
    pub(crate) fn raw<I, S>(method: Method, segments: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let path = segments
            .into_iter()
            .map(|segment| {
                let segment = segment.as_ref();
                if matches!(segment, "." | "..") {
                    Err(Error::InvalidInput {
                        field: "path",
                        message: "`.` and `..` are not allowed as path segments".to_string(),
                    })
                } else {
                    reject_control_characters("path", segment)?;
                    Ok(segment.to_string())
                }
            })
            .collect::<Result<_>>()?;
        Ok(Self::with_path(method, RAW_ROUTE, path))
    }

    const fn with_path(method: Method, route: &'static str, path: Vec<String>) -> Self {
        Self {
            method,
            route,
            path,
            query: Vec::new(),
            body: WireBody::None,
        }
    }

    /// Appends the query pair `key=value`.
    pub(crate) fn query(mut self, key: &str, value: String) -> Self {
        self.query.push((key.to_string(), value));
        self
    }

    /// Sends `body` as JSON, replacing any earlier body.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] for `body` when `body` cannot be
    /// represented as JSON.
    pub(crate) fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Result<Self> {
        let value = serde_json::to_value(body).map_err(|error| Error::InvalidInput {
            field: "body",
            message: error.to_string(),
        })?;
        self.body = WireBody::Json(value);
        Ok(self)
    }

    /// Sends `body`, replacing any earlier body.
    pub(crate) fn body(mut self, body: WireBody) -> Self {
        self.body = body;
        self
    }
}

/// Rejects a path segment holding a control character.
///
/// A URL drops tabs and line breaks instead of encoding them, so the request
/// would address another resource than the one named, and no Profilarr name
/// or identifier holds one.
fn reject_control_characters(field: &'static str, segment: &str) -> Result<()> {
    if segment.contains(char::is_control) {
        return Err(Error::InvalidInput {
            field,
            message: "must not contain control characters".to_string(),
        });
    }
    Ok(())
}

/// Reports a route template whose placeholders do not match its values.
fn route_mismatch(route: &'static str) -> Error {
    Error::InvalidInput {
        field: "route",
        message: format!("{route} was given the wrong number of path values"),
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use reqwest::Method;
    use serde::ser::Error as _;

    use super::{RAW_ROUTE, WireBody, WireRequest};
    use crate::Error;

    #[test]
    fn routes_fill_placeholders_in_order_without_encoding() {
        let request =
            WireRequest::new(Method::GET, "/api/v1/{a}/x/{b}", &["a/b?c#d e", "2"]).unwrap();
        assert_eq!(request.route, "/api/v1/{a}/x/{b}");
        assert_eq!(request.path, ["api", "v1", "a/b?c#d e", "x", "2"]);
        assert_eq!(request.query, []);
        assert_matches!(request.body, WireBody::None);
    }

    #[test]
    fn routes_reject_placeholder_value_mismatches() {
        for (route, values) in [("/api/v1/jobs/{id}", &[][..]), ("/api/v1/jobs", &["1"][..])] {
            let error = WireRequest::new(Method::GET, route, values).unwrap_err();
            assert_matches!(error, Error::InvalidInput { field: "route", .. });
            assert_eq!(
                error.to_string(),
                format!("invalid route: {route} was given the wrong number of path values")
            );
        }
    }

    #[test]
    fn routes_reject_empty_and_dot_values() {
        for value in ["", ".", ".."] {
            let error = WireRequest::new(Method::GET, "/api/v1/jobs/{id}", &[value]).unwrap_err();
            assert_matches!(
                &error,
                Error::InvalidInput { field: "id", message }
                    if message == "must be a non-empty path segment"
            );
        }
    }

    #[test]
    fn raw_requests_keep_segments_as_given() {
        let request = WireRequest::raw(Method::POST, ["api", "", "a b"]).unwrap();
        assert_eq!(request.route, RAW_ROUTE);
        assert_eq!(request.path, ["api", "", "a b"]);
    }

    #[test]
    fn raw_requests_reject_dot_segments() {
        for dot in [".", ".."] {
            let error = WireRequest::raw(Method::GET, ["api", dot]).unwrap_err();
            assert_matches!(error, Error::InvalidInput { field: "path", .. });
        }
    }

    #[test]
    fn every_path_segment_rejects_control_characters() {
        for value in ["a\tb", ".\t.", "a\n", "\ra", "a\0", "a\u{7f}", "a\u{85}"] {
            for (error, expected) in [
                (
                    WireRequest::new(Method::GET, "/api/v1/jobs/{id}", &[value]).unwrap_err(),
                    "id",
                ),
                (
                    WireRequest::raw(Method::GET, ["api", value]).unwrap_err(),
                    "path",
                ),
            ] {
                assert_eq!(
                    error.to_string(),
                    format!("invalid {expected}: must not contain control characters"),
                    "{value:?}"
                );
            }
        }
    }

    #[test]
    fn query_pairs_keep_their_order() {
        let request = WireRequest::raw(Method::GET, ["x"])
            .unwrap()
            .query("b", "2".to_string())
            .query("a", "1".to_string());
        assert_eq!(
            request.query,
            [
                ("b".to_string(), "2".to_string()),
                ("a".to_string(), "1".to_string())
            ]
        );
    }

    struct Unserializable;

    impl serde::Serialize for Unserializable {
        fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(S::Error::custom("not representable"))
        }
    }

    #[test]
    fn unserializable_json_bodies_are_invalid_input() {
        let error = WireRequest::raw(Method::POST, ["x"])
            .unwrap()
            .json(&Unserializable)
            .unwrap_err();
        assert_matches!(
            &error,
            Error::InvalidInput { field: "body", message } if message == "not representable"
        );
    }

    #[test]
    fn debug_omits_body_contents() {
        let request = WireRequest::raw(Method::POST, ["x"])
            .unwrap()
            .json(&serde_json::json!({"token": "secret-value"}))
            .unwrap();
        let debug = format!("{request:?}");
        assert!(!debug.contains("secret-value"), "{debug}");
        assert!(debug.contains("Json(..)"), "{debug}");
    }
}
