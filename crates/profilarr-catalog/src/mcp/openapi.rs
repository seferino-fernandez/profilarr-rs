//! The summary of the OpenAPI document an MCP tool returns in place of the
//! whole document.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// A summary of Profilarr's served OpenAPI document, small enough for an
/// agent's context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct OpenApiSummary {
    /// API title from the OpenAPI info object.
    pub title: String,
    /// API version from the OpenAPI info object.
    pub version: String,
    /// Number of paths in the document.
    pub path_count: usize,
    /// Sorted operations formatted as `METHOD /path`.
    pub operations: Vec<String>,
}

/// The parts of an OpenAPI document the summary reads; operations
/// stay undecoded text.
#[derive(Deserialize)]
struct Document<'a> {
    info: Info,
    #[serde(borrow)]
    paths: BTreeMap<String, BTreeMap<String, &'a RawValue>>,
}

#[derive(Deserialize)]
struct Info {
    title: String,
    version: String,
}

/// The HTTP methods an OpenAPI path item can hold an operation under.
const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

impl OpenApiSummary {
    /// Summarizes `document`.
    ///
    /// # Errors
    ///
    /// Returns the decoder error when `document` has no `info.title`,
    /// `info.version` or `paths` object.
    pub(crate) fn from_document(document: &RawValue) -> serde_json::Result<Self> {
        let Document { info, paths } = serde_json::from_str(document.get())?;
        let mut operations: Vec<String> = paths
            .iter()
            .flat_map(|(path, item)| {
                METHODS
                    .into_iter()
                    .filter(|method| item.contains_key(*method))
                    .map(move |method| format!("{} {path}", method.to_ascii_uppercase()))
            })
            .collect();
        operations.sort();
        Ok(Self {
            title: info.title,
            version: info.version,
            path_count: paths.len(),
            operations,
        })
    }
}
