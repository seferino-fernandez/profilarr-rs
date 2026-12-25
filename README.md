# profilarr-rs

[![crates.io](https://img.shields.io/crates/v/profilarr-cli.svg)](https://crates.io/crates/profilarr-cli)
[![docs.rs](https://img.shields.io/docsrs/profilarr-core)](https://docs.rs/profilarr-core)
[![CI](https://github.com/seferino-fernandez/profilarr-rs/actions/workflows/pr-check.yml/badge.svg?branch=main)](https://github.com/seferino-fernandez/profilarr-rs/actions/workflows/pr-check.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A command-line tool and MCP server for people who run
[Profilarr](https://github.com/Dictionarry-Hub/profilarr) to keep the quality
profiles and custom formats of their Radarr and Sonarr instances in sync. Link
and sync configuration databases, create, download and upload backups, and
check on jobs from a terminal or a script, with table, JSON or CSV output. Or
let an LLM client such as Claude do it through an MCP server that can be
locked to read-only and asks for confirmation before destructive tools when the
client supports it. Both ship as prebuilt binaries for macOS, Linux and
Windows. Underneath is `profilarr-core`, a typed async Rust client you can use
on its own.

![profilarr showing server status, listing linked databases, taking a backup and piping JSON into jq](assets/demo.gif)

**Scope.** Covers all 20 operations of Profilarr's public `/api/v1`, tested
against Profilarr 2.3.1. That API links and syncs databases, but it does not
edit quality profiles or custom formats, or add Radarr and Sonarr instances;
those stay in Profilarr's web interface. The MCP server speaks stdio only.

profilarr-rs is an unofficial project, not affiliated with or endorsed by the
Profilarr team.

## Installation

Install prebuilt binaries with [Homebrew](https://brew.sh) (macOS and Linux):

```shell
brew install seferino-fernandez/tools/profilarr
brew install seferino-fernandez/tools/profilarr-mcp
```

Or with [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall):

```shell
cargo binstall profilarr-cli
cargo binstall profilarr-mcp
```

Or build from [crates.io](https://crates.io):

```shell
cargo install profilarr-cli
cargo install profilarr-mcp
```

The `profilarr-cli` crate installs the `profilarr` binary. Archives for x86_64
and aarch64, with SHA-256 checksums, are attached to every
[GitHub Release](https://github.com/seferino-fernandez/profilarr-rs/releases).
To use the library, add `profilarr-core = "0.1"` to `[dependencies]`. From a
checkout, `just install` builds and installs both binaries.

In a minimal container without CA certificates, every request to an `https`
server fails with `the request could not be built`. Install the certificates, or
set `SSL_CERT_FILE` to the path of a CA bundle. An `http` server needs none.

## Quick start

Point the CLI at your Profilarr and check that it answers:

```shell
export PROFILARR_BASE_URL=http://localhost:6868
export PROFILARR_API_KEY=your-api-key   # Profilarr: Settings > Security
profilarr status
profilarr databases list
```

To give Claude Code access to the same server, save the API key to a file and
register `profilarr-mcp` with both variables set, read-only to start with:

```shell
claude mcp add profilarr \
  -e PROFILARR_BASE_URL=http://localhost:6868 \
  -e PROFILARR_API_KEY_FILE=/path/to/profilarr-api-key \
  -e PROFILARR_MCP_READ_ONLY=true \
  -- profilarr-mcp
```

Without an API key the server still starts, but only its health check works.
Drop `PROFILARR_MCP_READ_ONLY` to allow writes. [MCP server](#mcp-server)
covers other clients.

From a checkout, build with `just build`, test with `just test`, and run the
CLI with `cargo run -p profilarr-cli -- status`.

## Crates

| Crate | Description |
| --- | --- |
| [`profilarr-core`](crates/profilarr-core) | Async API client library with owned request and response models |
| [`profilarr-catalog`](crates/profilarr-catalog) | Internal operation catalog crate shared by `profilarr-cli` and `profilarr-mcp` |
| [`profilarr-cli`](crates/profilarr-cli) | Guarded terminal CLI (`profilarr`) |
| [`profilarr-mcp`](crates/profilarr-mcp) | MCP server (`profilarr-mcp`) over stdio |

The CLI and the MCP server both depend on the core library, so requests,
authentication, configuration and errors live in one place, and on
the catalog, so each operation is declared once and exposed by both:

```text
              profilarr-core
   (ProfilarrClient, models, config, errors)
                    |
            profilarr-catalog
   (one Operation per CLI command and MCP tool)
               /          \
     profilarr-cli      profilarr-mcp
      (clap CLI)     (rmcp server, stdio)
```

`profilarr-catalog` declares every operation once: its name, help, safety
policy, CLI command and MCP tool, and the call that runs it. Its tests pin the
exact request each operation sends.

The core library covers all 20 operations in the Profilarr public API: system
health, aggregate status and the served OpenAPI document; connected Radarr and
Sonarr inventory; linked database reads, writes, deletion and synchronization;
asynchronous job status; backup inventory, creation, upload, download, deletion
and settings; and announcements. The CLI exposes all 20. The MCP server exposes
the 18 that suit the protocol; backup file transfer and job waiting stay
CLI-only.

## API client

[`profilarr-core`](crates/profilarr-core/README.md) is an async client built on
`reqwest` and Tokio. Load a [`Config`](#configuration) and build a
`ProfilarrClient` from it with `ProfilarrClient::from_config`:

```rust
use profilarr_core::{Config, ConfigOverrides, JobWaitOptions, ProfilarrClient};

async fn run() -> profilarr_core::Result<()> {
    let config = Config::load(ConfigOverrides::default())?;
    let client = ProfilarrClient::from_config(&config)?;

    let status = client.system().status().await?;
    println!("Profilarr {}", status.version);
    for database in client.databases().list().await? {
        println!("{} ({})", database.name, database.repository_url);
    }

    let created = client.backups().create().await?;
    if let Some(job_id) = created.job_id {
        let job = client.jobs().wait(job_id, JobWaitOptions::default()).await?;
        println!("backup job {job_id} is {}", job.status);
    }
    Ok(())
}
```

`Config::load` applies the precedence described under
[Configuration](#configuration). Code that does not want the file and
environment loader can build the client without the default-on `config`
feature:

```rust
use std::time::Duration;
use profilarr_core::prelude::*;

fn build() -> Result<ProfilarrClient> {
    ProfilarrClient::builder()
        .base_url(BaseUrl::parse("http://localhost:6868")?)
        .api_key(SecretString::from("profilarr-api-key"))
        .timeout(Duration::from_secs(10))
        .build()
}
```

Without `.api_key(..)` the client is keyless: `client.system().health()` works
and every other typed call returns `Error::MissingApiKey` without sending a
request.
`.http_client(..)` takes your own `reqwest::ClientBuilder`, for a proxy or a
certificate of your own; redirects are never followed. For a route without a typed method,
`client.request(Method::GET, ["api", "v1", "arr"]).send::<serde_json::Value>()`
sends a raw request with the same encoding, redirect and error handling.

Operations are grouped behind borrowed resource handles: `client.system()`,
`client.arr()`, `client.databases()`, `client.jobs()`, `client.backups()` and
`client.announcements()`. Backup uploads and downloads stream through
`AsyncRead` / `AsyncWrite`, so archives up to Profilarr's 1 GiB limit are never
buffered in memory. `Jobs::wait` polls an asynchronous job until it finishes,
within the bounds `JobWaitOptions` sets, without retrying the request that
queued it.

Every call returns `profilarr_core::Result<T>`. `Error` is `#[non_exhaustive]`
and separates transport failures (`Http`, `Timeout`), authentication
(`Authentication`, `ApiKeyExpired`, `Forbidden`), other API responses (`Api`,
`RateLimited`, `Redirected`, `SetupIncomplete`), input rejected before sending
(`InvalidInput`), job outcomes (`JobFailed`, `JobCancelled`, `JobTimedOut`),
`Config`, `Io` and `Deserialization`. `Error::is_not_found`,
`Error::is_timeout` and `Error::outcome_unknown` (Profilarr may have handled the
request, as after a timeout or a gateway's 502 or 504) answer the common
questions without matching on variants. Text taken
from a response is passed on as Profilarr sent it.

## CLI

The `profilarr` binary is organised as noun-verb commands:

| Command | Verbs |
| --- | --- |
| `profilarr system` | `health` (public server health), `status` (aggregate status, including active and queued jobs), `openapi` (the served OpenAPI document; complete with `--output json`) |
| `profilarr arr-instances` | `list` |
| `profilarr databases` | `list`, `get`, `create`, `update`, `delete`, `sync` |
| `profilarr jobs` | `get`, `wait` |
| `profilarr backups` | `list`, `create`, `download`, `upload`, `delete` |
| `profilarr settings` | `get`, `update` (Profilarr's automatic-backup settings) |
| `profilarr announcements` | `list`, `get` |

`profilarr health` and `profilarr status` are shortcuts for `system health`
and `system status`. A group without a verb prints its help and exits 2.
`profilarr completions <SHELL>` and `profilarr man <DIR>` need no server.

The global options are `-o`/`--output table|json|csv` (default `table`, also
when piped), `--config`, `--base-url`, `--api-key`, `-v`/`-q` and `-y`/`--yes`;
they go before or after the command. `--config`, `--base-url` and
`--api-key` override `PROFILARR_CONFIG`, `PROFILARR_BASE_URL` and
`PROFILARR_API_KEY`. Every command honours every format.
Lists print as tables, single resources (`databases get`, `jobs get`,
`status`, `settings get`, ...) as key/value cards with nested values as
sub-cards and sub-tables, and CSV as one row per item with booleans as
`true`/`false`. Tables show booleans as `Yes`/`No`, fit the terminal width
(cutting a long cell to one line ending in `…`) and print long cells whole when
stdout is not a terminal, though always cut at a line break and without the
escape sequences and invisible control characters the data holds; JSON and CSV
carry the data exactly. Help, logs, tables and `error:` messages are coloured on
a terminal unless `NO_COLOR`, `CLICOLOR=0` or `TERM=dumb` is set;
`CLICOLOR_FORCE=1` colours them everywhere. `profilarr:` messages are never
coloured. `system openapi --output json` prints the served document;
`table` and `csv` list its operations (method, path, summary). Data goes to
stdout and logs and errors to stderr, so JSON and CSV output is safe to pipe.

Every write prints a receipt instead of the changed resource:

```json
{"operation": "delete", "databaseIds": [3], "count": 1, "queued": false}
```

`operation` is the verb that ran; the IDs key names what it touched
(`databaseIds`, `backupIds` with archive names, or `jobIds` for writes that
queue a job: `databases sync` and `backups create`); `queued` is `true` when
Profilarr has only queued the work. `settings update` changes a
singleton, so its receipt has no IDs key. Table and CSV print the receipt as
one row.

Destructive commands need confirmation: `databases delete`, `backups delete`
and `settings update` (lowering retention deletes older archives) ask
`Proceed? [y/N]` on stderr when stdin is a terminal, and anything but `y` or
`yes` aborts with exit code 1 before any request. Without a terminal they are
refused with exit code 2 unless `-y`/`--yes` is given.
`backups download` saves to the `--dest` file, or under the backup's own name in
the `--dest` directory or the current one, and requires `--force` to replace an
existing file. Downloads are written beside the destination and persisted only
after the transfer succeeds; Ctrl-C removes the partial file. On Unix only its
owner can read a saved archive (mode 0600). See the
[CLI crate README](crates/profilarr-cli/README.md) for every command.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success, including when stdout is closed early (broken pipe) |
| `1` | Runtime failure: configuration, transport, authentication or API error, or a failed or cancelled job |
| `2` | Usage error: unknown command, a group without a verb, missing or invalid argument, input rejected before any request, or a destructive command without a terminal or `--yes` |
| `3` | A check reported failure: `health` found Profilarr `unhealthy` (the report is still printed) |
| `4` | Queued: `databases sync` or `backups create` without `--wait`, a job wait that timed out while the job is still queued or running, or a `--wait` that could not read the job's status |
| `130` | Ctrl-C stopped a `backups download`, whose destination is unchanged, or a `--wait`, which does not stop the job |

Errors print as `profilarr: <message>` on stderr, with everything Profilarr said
about the failure as it sent it, then each further cause on its own indented
line, never repeating one. Line breaks in Profilarr's text print as spaces, and
an error response over 8 KiB is cut there.

A `--wait` that ends before its job does still prints the receipt, with
`queued` set to `true`, and names the job on stderr. When stdout cannot be
written, for example on a full disk, that is reported first and codes `3`, `4`
and `130` are kept.

### Shell completions

Static completion scripts are generated for bash, elvish, fish, nushell,
PowerShell and zsh. Write one to your shell's completion directory:

```shell
profilarr completions zsh > ~/.zsh/completions/_profilarr
profilarr completions bash > ~/.local/share/bash-completion/completions/profilarr
profilarr completions fish > ~/.config/fish/completions/profilarr.fish
```

Dynamic completions ask the installed binary at completion time, so they never
go stale after an upgrade. Add one line to your shell's startup file:

```shell
source <(COMPLETE=bash profilarr)     # ~/.bashrc
source <(COMPLETE=zsh profilarr)      # ~/.zshrc
COMPLETE=fish profilarr | source      # ~/.config/fish/config.fish
```

`profilarr-mcp` supports the same `completions <shell>` subcommand and
`COMPLETE=<shell> profilarr-mcp`. From a checkout, `just completions <shell>`
prints the CLI script.

### Man pages

`profilarr man <dir>` writes a man page for the CLI and every subcommand into
`<dir>`, creating it if missing:

```shell
profilarr man ~/.local/share/man/man1
profilarr-mcp man ~/.local/share/man/man1
```

From a checkout, `just man <dir>` and `just man-mcp <dir>` do the same.

## MCP server

`profilarr-mcp` implements MCP **2026-07-28** with
[`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) 3.x and negotiates
down to every earlier protocol version rmcp supports. It runs over stdio,
launched by the MCP client as a subprocess. For Claude Desktop
(`claude_desktop_config.json`) or a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "profilarr": {
      "command": "profilarr-mcp",
      "env": {
        "PROFILARR_BASE_URL": "http://localhost:6868",
        "PROFILARR_API_KEY_FILE": "/path/to/profilarr-api-key"
      }
    }
  }
}
```

For Claude Code, pass the same variables with `-e`, as in
[Quick start](#quick-start).

Tool names are prefixed `profilarr_`, every tool has a closed input schema and
rejects unknown arguments, and results are capped at `max_response_bytes`.
`--read-only` (or `PROFILARR_MCP_READ_ONLY=true`) hides and refuses every write
tool. Without an API key the server starts and `profilarr_get_health` works;
every other tool returns a tool error saying no key is configured.

Destructive tools ask for confirmation when the client supports it, through
form elicitation. With the default `[mcp] confirm_destructive = "auto"`,
clients without that capability run them directly; `"require"` refuses them
instead and `"off"` never asks.

The [MCP crate README](crates/profilarr-mcp/README.md) lists the tools and the
`[mcp]` settings.

## Configuration

The CLI, the MCP server and `Config::load` resolve each setting in this order,
highest first:

1. Command-line flag (`--base-url`, `--api-key`; `--read-only` for the MCP
   server), or `ConfigOverrides` in library code
2. `PROFILARR_*` environment variable
3. `PROFILARR_*_FILE` environment variable naming a file that holds the value
   (the API key only; the file is read at load time and trimmed)
4. `config.toml`
5. Built-in default

The config file is `--config <path>`, else `PROFILARR_CONFIG`, else
`config.toml` in the platform configuration directory, else
`~/.config/profilarr/config.toml`. A file named by `--config` or
`PROFILARR_CONFIG` must exist; a missing default file is skipped. See
[`config.toml.example`](config.toml.example) for a commented example.

| Key | Environment variable | Default |
| --- | --- | --- |
| `base_url` | `PROFILARR_BASE_URL` | `http://localhost:6868` |
| `api_key` | `PROFILARR_API_KEY` | none |
| `api_key_file` | `PROFILARR_API_KEY_FILE` | none |
| `[log] level` | `PROFILARR_LOG_LEVEL` | `error` for the CLI, `info` for the MCP server |
| `[http] timeout_secs` | `PROFILARR_HTTP_TIMEOUT_SECS` | `30` |
| `[http] transfer_timeout_secs` | `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS` | `300` |
| `[mcp] max_response_bytes` | `PROFILARR_MCP_MAX_RESPONSE_BYTES` | `65536` (64 KiB) |
| `[mcp] confirm_destructive` | `PROFILARR_MCP_CONFIRM_DESTRUCTIVE` | `auto` (`auto`, `require` or `off`) |
| `[mcp] read_only` | `PROFILARR_MCP_READ_ONLY` | `false` |

`api_key` and `api_key_file` are mutually exclusive in the file. Only the
winning API key source is read, so a lower layer's secret file is never opened.
A winning source that is set but empty or whitespace-only, such as
`PROFILARR_API_KEY=""` or an empty secret file, is an error naming that source;
it never falls through to a lower layer. An unknown key inside `[log]` or
`[http]` is an error, as is one inside `[mcp]` for the MCP server, the only one
to read that table; an unknown top-level name is ignored. Configuration errors name the file,
line and column or the variable, but never quote a configured value.
`base_url` must be an `http` or `https` URL without user information; its
query and fragment are dropped and any path prefix is kept. A `localhost` or
loopback base URL bypasses `HTTP_PROXY` and `HTTPS_PROXY`. System root
certificates are loaded only for an `https` base URL, so an `http` one cannot
be reached through a proxy whose own URL is `https`. Connecting is
limited to a fixed 10 s. The request timeout bounds each whole request,
including its body; the
transfer timeout replaces it for backup download, backup upload and database
creation. Both are whole seconds above zero. A timeout error names the setting
to raise. A timed-out write may still have succeeded, so look before retrying;
for `databases create`, `databases sync`, `backups create` and `backups upload`
the CLI names the command that tells. A `PROFILARR_*` variable that is not UTF-8 is an error.

## Logging

Both binaries log to stderr, never stdout.

- **CLI.** The level is `-v`/`-q` when given (`-v` warn, `-vv` info, `-vvv`
  debug, `-vvvv` trace, `-q` silent), else `[log] level` /
  `PROFILARR_LOG_LEVEL`, else `error`; a configured value that is not a level
  prints one warning and is ignored, as does an invalid `RUST_LOG`. Events from
  `profilarr_core` and `profilarr_cli` are logged, coloured under the same
  rules as the CLI's other output.
- **MCP server.** The level is `-v`/`-q` when given (`-v` debug, `-vv` trace,
  `-q` warn, `-qq` error, `-qqq` silent), else `[log] level` /
  `PROFILARR_LOG_LEVEL`, else `info`; a configured value that is not a level
  logs one warning and falls back to `info`, and an invalid `RUST_LOG` logs one
  too. Events are coloured on a terminal unless `NO_COLOR` or `CLICOLOR=0` is
  set. With `TERM=dumb`, or on Unix no `TERM`, they are coloured only when
  `CLICOLOR=1` or `CI` is set. `CLICOLOR_FORCE=1` colours them everywhere. Debug and trace events of the
  `rmcp` library can quote whole MCP messages, which can carry a token, so they
  are never logged, whatever the level or `RUST_LOG`. A configuration error
  prints one `profilarr-mcp: <message>` line and exits with status 1.

`RUST_LOG` overrides both, with the
[`tracing-subscriber` filter syntax](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html),
for example `RUST_LOG=profilarr_core=debug`.

## License

[MIT](LICENSE)
