#![doc = include_str!("../README.md")]

mod app;
mod commands;
mod config;
mod shared;
mod stdio;
mod tools;

pub use app::{command, run};
pub use config::{ConfirmDestructive, McpConfig};
pub use tools::AppTools;
