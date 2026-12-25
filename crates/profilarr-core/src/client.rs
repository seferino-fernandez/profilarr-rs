//! Provides workflow-oriented access to the Profilarr API.
//!
//! [`ProfilarrClient`] is the only way to reach an authenticated Profilarr
//! operation. It owns the HTTP transport and creates borrowed workflow
//! handles for each API domain:
//!
//! - [`System`] reads health, status, and the served OpenAPI document.
//! - [`Arr`] lists connected Radarr and Sonarr instances.
//! - [`Databases`] manages linked configuration databases.
//! - [`Jobs`] reads and waits for asynchronous jobs.
//! - [`Backups`] manages backup archives and automatic-backup settings.
//! - [`Announcements`] reads bulletin announcements.
//!
//! A client built without an API key can still check health; every other typed
//! operation then returns [`Error::MissingApiKey`] without sending a request.
//! [`ProfilarrClient::request`] reaches routes that have no typed method, and
//! sends its request without a key too.
//!
//! No request this crate sends follows redirects, because reqwest would
//! forward the `X-Api-Key` header to the redirect target. A redirect
//! to Profilarr's first-run setup page is reported as
//! [`Error::SetupIncomplete`], and any other redirect as [`Error::Redirected`].
//!
//! [`Error::MissingApiKey`]: crate::Error::MissingApiKey
//! [`Error::SetupIncomplete`]: crate::Error::SetupIncomplete
//! [`Error::Redirected`]: crate::Error::Redirected
//!
//! Every operation can fail with the [shared request
//! errors](crate::Error#shared-request-errors); each method documents only the
//! errors particular to it.
//!
//! # Example
//!
//! ```no_run
//! use profilarr_core::{ProfilarrClient, SecretString};
//!
//! # #[tokio::main]
//! # async fn main() -> Result<(), profilarr_core::Error> {
//! let client = ProfilarrClient::builder()
//!     .api_key(SecretString::from("profilarr-api-key"))
//!     .build()?;
//! let status = client.system().status().await?;
//!
//! println!("{status:?}");
//! # Ok(())
//! # }
//! ```

mod announcements;
mod arr;
mod assertions;
mod backups;
mod builder;
mod databases;
mod jobs;
mod profilarr_client;
mod request;
mod system;

pub use announcements::Announcements;
pub use arr::Arr;
pub use backups::Backups;
pub use builder::ProfilarrClientBuilder;
#[cfg(feature = "config")]
pub(crate) use builder::{DEFAULT_BASE_URL, DEFAULT_TIMEOUT, DEFAULT_TRANSFER_TIMEOUT};
pub use databases::Databases;
pub use jobs::{JobWaitOptions, Jobs};
pub use profilarr_client::ProfilarrClient;
pub use request::Request;
pub use system::System;
