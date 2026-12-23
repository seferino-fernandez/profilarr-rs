#![cfg_attr(feature = "config", doc = "[`Config::load`]: crate::Config::load")]
#![cfg_attr(
    feature = "config",
    doc = "[`ConfigOverrides`]: crate::ConfigOverrides"
)]
#![cfg_attr(
    feature = "config",
    doc = "[`ProfilarrClient::from_config`]: crate::ProfilarrClient::from_config"
)]
//! [`JobWaitOptions`]: crate::JobWaitOptions
//! [`Jobs::wait`]: crate::Jobs::wait
//! [`ProfilarrClient`]: crate::ProfilarrClient
//! [`ProfilarrClient::announcements`]: crate::ProfilarrClient::announcements
//! [`ProfilarrClient::arr`]: crate::ProfilarrClient::arr
//! [`ProfilarrClient::backups`]: crate::ProfilarrClient::backups
//! [`ProfilarrClient::databases`]: crate::ProfilarrClient::databases
//! [`ProfilarrClient::jobs`]: crate::ProfilarrClient::jobs
//! [`ProfilarrClient::builder`]: crate::ProfilarrClient::builder
//! [`ProfilarrClient::request`]: crate::ProfilarrClient::request
//! [`Error::outcome_unknown`]: crate::Error::outcome_unknown
//! [`ProfilarrClient::system`]: crate::ProfilarrClient::system
#![doc = include_str!("../README.md")]

mod base_url;
pub mod client;
#[cfg(feature = "config")]
pub mod config;
#[cfg(feature = "config")]
pub mod env;
pub mod error;
pub mod models;
pub mod prelude;
pub mod redact;
mod requests;
#[cfg(feature = "test-util")]
pub mod testing;
mod transport;
mod wire;

pub use base_url::BaseUrl;
pub use bytes::Bytes;
pub use client::{
    Announcements, Arr, Backups, Databases, JobWaitOptions, Jobs, ProfilarrClient,
    ProfilarrClientBuilder, Request, System,
};
#[cfg(feature = "config")]
pub use config::{Config, ConfigOverrides, ConfigPathSource};
pub use error::{ApiError, ConfigError, Error, HttpError, Result, TimeoutKind};
pub use reqwest::Method;
pub use secrecy::{ExposeSecret, SecretString};
