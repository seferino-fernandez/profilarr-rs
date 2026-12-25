//! The structured result of a list tool.

use schemars::JsonSchema;
use serde::Serialize;

/// A list tool's result: MCP structured content must be an object, so the
/// items are wrapped with their count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "{T}List")]
pub struct Items<T> {
    /// Returned items.
    pub items: Vec<T>,
    /// Number of returned items.
    pub count: usize,
}

impl<T> From<Vec<T>> for Items<T> {
    fn from(items: Vec<T>) -> Self {
        Self {
            count: items.len(),
            items,
        }
    }
}
