#![doc = include_str!("../README.md")]

mod app;
mod catalogue;
mod cli;
mod commands;
mod connection;
mod error;
mod handles;
mod logging;
mod outcome;
mod output;
#[cfg(test)]
mod tests;

pub use app::{Prebuilt, command, run, run_with_client, run_with_env};
pub use handles::{Input, Output};
