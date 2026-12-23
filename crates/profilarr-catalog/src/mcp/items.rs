//! The structured result of a list tool.

use schemars::JsonSchema;
use serde::Serialize;

/// A list tool's result: MCP structured content must be an object, so the
/// items are wrapped with their count. Profilarr's lists are unpaged, so the
/// paging fields are always absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "{T}List")]
pub struct Items<T> {
    /// Returned items.
    pub items: Vec<T>,
    /// Number of returned items.
    pub count: usize,
    /// The returned page, counting from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The most items one page holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Number of items across every page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_records: Option<u64>,
}

impl<T> From<Vec<T>> for Items<T> {
    fn from(items: Vec<T>) -> Self {
        Self {
            count: items.len(),
            items,
            page: None,
            page_size: None,
            total_records: None,
        }
    }
}
