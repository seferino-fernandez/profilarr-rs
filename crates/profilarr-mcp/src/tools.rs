//! MCP tools for the Profilarr API, routed from the operation catalogue.

mod arguments;
mod budget;
mod catalogue;
mod confirm;
mod error;
mod handler;
mod json;
mod pipeline;
mod schema;
mod server;

pub use handler::AppTools;
