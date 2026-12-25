# profilarr-core

Owned async Rust client for Profilarr's complete public `/api/v1` contract.

[`ProfilarrClient`] centralizes URL validation, `X-Api-Key` authentication,
`profilarr-rs/<version>` user-agent handling, timeouts, bounded errors, rate
limits, and response decoding. Focused workflows group all 20 operations under
[`ProfilarrClient::system`], [`ProfilarrClient::arr`],
[`ProfilarrClient::databases`], [`ProfilarrClient::jobs`],
[`ProfilarrClient::backups`], and [`ProfilarrClient::announcements`].

Backup transfers accept asynchronous readers and writers so archives up to
Profilarr's 1 GiB limit do not need to be buffered in memory. [`Jobs::wait`]
provides bounded polling for asynchronous creation and sync operations without
retrying the mutation that queued the job.

```rust,no_run
use profilarr_core::{Config, ConfigOverrides, JobWaitOptions, ProfilarrClient};

# async fn run() -> profilarr_core::Result<()> {
let config = Config::load(ConfigOverrides::default())?;
let client = ProfilarrClient::from_config(&config)?;

let status = client.system().status().await?;
println!("Profilarr {} has {} linked databases", status.version, status.databases.len());

for instance in client.arr().list().await? {
    println!("{} ({})", instance.name, instance.arr_type);
}

let created = client.backups().create().await?;
if let Some(job_id) = created.job_id {
    let completed = client.jobs().wait(job_id, JobWaitOptions::default()).await?;
    println!("backup job {job_id} is {}", completed.status);
}
# Ok(())
# }
```

Without the configuration loader, build a client with [`ProfilarrClient::builder`].
A client built without an API key is keyless: `system().health()` works, and
every other typed operation returns `Error::MissingApiKey` without sending a
request.

```rust
use std::time::Duration;
use profilarr_core::prelude::*;

let keyless = ProfilarrClient::builder()
    .base_url(BaseUrl::parse("http://localhost:6868")?)
    .build()?;

let client = ProfilarrClient::builder()
    .base_url(BaseUrl::parse("http://localhost:6868")?)
    .api_key(SecretString::from("profilarr-api-key"))
    .timeout(Duration::from_secs(10))
    .transfer_timeout(Duration::from_secs(600))
    .build()?;
# Ok::<(), Error>(())
```

`.http_client(..)` builds the HTTP client from your own `reqwest::ClientBuilder`,
with its proxy, certificate and connect settings. The API key, user agent and
timeouts are set on top, and redirects are never followed, because reqwest would
forward the key.

For a route without a typed method, [`ProfilarrClient::request`] builds a raw
request. Each segment is percent-encoded, `.` and `..` are rejected before
sending, and redirects, error bodies and tracing behave as for typed calls:

```rust,no_run
use profilarr_core::prelude::*;

# async fn run(client: ProfilarrClient) -> Result<()> {
let arr = client
    .request(Method::GET, ["api", "v1", "arr"])
    .send::<serde_json::Value>()
    .await?;
# Ok(())
# }
```

Response models decode tolerantly. String enums such as `JobStatus`,
`CurrentConflictStrategy` and `CurrentBackupSchedule` keep a value this client
does not know in an `Other(String)` variant and send it back unchanged, and a
backup's file name is the text Profilarr sent. Requests are strict:
`ConflictStrategy`, `BackupSchedule`, `BackupName` and `BackupUploadName`
reject any other value when they are parsed. Timestamps are
`jiff::Timestamp`, decoded from RFC 3339 or Profilarr's
`YYYY-MM-DD HH:MM:SS` UTC form. Identifiers are validated newtypes
(`JobId`, `DatabaseId`, `ArrInstanceId`, `AnnouncementId`).
Every response model implements `Default`, an optional field that is missing or
`null` decodes as `None`, and `None` is never serialized.

The `schema` feature derives `schemars::JsonSchema` on the models, and the
`clap` feature implements `clap::ValueEnum` on the string enums with their wire
spellings.

The `test-util` feature adds `testing::InMemory`, a transport for tests of
code built on the client. Give it to `ProfilarrClientBuilder::transport`,
register responses by method and route template, such as
`"/api/v1/databases/{id}"`, and read back each request the client sent:

```rust
# #[cfg(feature = "test-util")]
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<(), profilarr_core::Error> {
use profilarr_core::testing::{Canned, InMemory};
use profilarr_core::{Method, ProfilarrClient, SecretString};

let upstream = InMemory::new();
upstream.respond(
    Method::GET,
    "/api/v1/databases",
    Canned::json(&serde_json::json!([])),
);
let client = ProfilarrClient::builder()
    .api_key(SecretString::from("test-key"))
    .transport(upstream.clone())
    .build()?;

assert!(client.databases().list().await?.is_empty());
assert_eq!(upstream.requests()[0].route, "/api/v1/databases");
# Ok(())
# }
# #[cfg(not(feature = "test-util"))]
# fn main() {}
```

When the base URL names `localhost` or a loopback address, the client
connects directly and ignores `HTTP_PROXY` and `HTTPS_PROXY`. It loads the
system's root certificates only for an `https` base URL. Each request is
traced at debug level in a span with its method and route template, followed by
one event with the status and elapsed milliseconds; the filled path, query,
body and API key are never recorded.

Set credentials through `PROFILARR_API_KEY`, `PROFILARR_API_KEY_FILE`, or
`api_key` in `~/.config/profilarr/config.toml`.

Use [`Config::load`] to apply override, environment, and file precedence, then
pass the result to [`ProfilarrClient::from_config`]; a configuration without
an API key builds a keyless client. [`ConfigOverrides`] holds explicit
values, such as CLI flags, that beat every other layer, and the configuration
file path. Only the winning API key source is read, and a winning source that
is empty or whitespace-only is an error naming that source rather than a reason
to fall through. Configuration errors never quote a configured value. API keys
and personal access tokens are [`secrecy::SecretString`]s, re-exported with
[`ExposeSecret`] at the crate root. Use [`JobWaitOptions`] to bound polling for
an asynchronous job.

HTTP timeouts are configured under `[http]` or through the environment:

| Timeout | `[http]` key | Environment variable | Default |
| --- | --- | --- | --- |
| Request: each whole request, including the response body | `timeout_secs` | `PROFILARR_HTTP_TIMEOUT_SECS` | 30 s |
| Transfer: replaces the request timeout for backup download, backup upload, and database creation only | `transfer_timeout_secs` | `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS` | 300 s |

Both are whole seconds above zero. Establishing a connection is limited to a
fixed 10 s. Exceeding a total timeout returns `Error::Timeout`, which names the
setting to raise. A timed-out database creation may still have linked the
database.

## Cancellation

Every future this crate returns can be dropped. Dropping it stops local work,
but a request that already reached Profilarr may still take effect: a dropped
mutation may have applied, as may one that failed with an error for which
[`Error::outcome_unknown`] is true. [`Jobs::wait`] only polls, so dropping it
or letting it time out never cancels the job upstream.

## License

[MIT](https://github.com/seferino-fernandez/profilarr-rs/blob/main/LICENSE)

[`Config::load`]: https://docs.rs/profilarr-core/latest/profilarr_core/config/struct.Config.html#method.load
[`ConfigOverrides`]: https://docs.rs/profilarr-core/latest/profilarr_core/config/struct.ConfigOverrides.html
[`ExposeSecret`]: https://docs.rs/secrecy/latest/secrecy/trait.ExposeSecret.html
[`secrecy::SecretString`]: https://docs.rs/secrecy/latest/secrecy/type.SecretString.html
[`JobWaitOptions`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.JobWaitOptions.html
[`Jobs::wait`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.Jobs.html#method.wait
[`ProfilarrClient`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html
[`ProfilarrClient::announcements`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.announcements
[`ProfilarrClient::arr`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.arr
[`ProfilarrClient::backups`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.backups
[`ProfilarrClient::databases`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.databases
[`ProfilarrClient::jobs`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.jobs
[`ProfilarrClient::builder`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.builder
[`ProfilarrClient::from_config`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.from_config
[`ProfilarrClient::request`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.request
[`Error::outcome_unknown`]: https://docs.rs/profilarr-core/latest/profilarr_core/error/enum.Error.html#method.outcome_unknown
[`ProfilarrClient::system`]: https://docs.rs/profilarr-core/latest/profilarr_core/client/struct.ProfilarrClient.html#method.system
