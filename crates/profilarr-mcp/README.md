# profilarr-mcp

Model Context Protocol operator server for Profilarr, built on
[`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) 3.x and
[`profilarr-core`](https://github.com/seferino-fernandez/profilarr-rs/tree/main/crates/profilarr-core).

Implements the MCP [2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28)
specification, and negotiates down to every earlier version `rmcp` supports.

## Install

`cargo install profilarr-mcp` or `cargo binstall profilarr-mcp` installs the
server. The
[project README](https://github.com/seferino-fernandez/profilarr-rs#quick-start)
covers Homebrew and how to register it with an MCP client.

## Tools

| Tool | Description |
| --- | --- |
| `profilarr_get_health` | Current health state and timestamp |
| `profilarr_get_status` | Aggregate system status with active and queued job counts |
| `profilarr_list_arr_instances` | Connected Radarr and Sonarr instances |
| `profilarr_list_databases` | Linked configuration databases |
| `profilarr_get_database` | One linked database by positive ID |
| `profilarr_create_database` | Link and clone a configuration database |
| `profilarr_update_database` | Partially update a linked database |
| `profilarr_delete_database` | Permanently unlink a database |
| `profilarr_sync_database` | Queue database synchronization |
| `profilarr_get_job` | One queue entry and its latest completed run |
| `profilarr_list_backups` | Backup archive metadata |
| `profilarr_get_backup_settings` | Automatic backup settings |
| `profilarr_create_backup` | Queue a sanitized backup and return its job ID |
| `profilarr_delete_backup` | Permanently delete a server-side backup |
| `profilarr_update_backup_settings` | Partially update backup automation settings; lowering retention deletes older archives at the next daily cleanup |
| `profilarr_list_announcements` | Visible summaries without marking them read |
| `profilarr_get_announcement` | Detail that marks the announcement read server-side |
| `profilarr_get_openapi_summary` | API metadata and sorted operation inventory |

All tools are service-prefixed, carry a sentence-case title in both `title`
and `annotations.title`, and carry complete MCP annotations, taken from
each operation's safety policy in the operation catalogue: every tool
states `destructiveHint` explicitly (including `false` on read-only tools),
and `profilarr_create_database` and `profilarr_sync_database` are open-world
because they reach a remote Git repository. Destructive tools
(`profilarr_delete_database`, `profilarr_delete_backup`, and
`profilarr_update_backup_settings`) ask for confirmation as
`confirm_destructive` says (see below).
Backup upload/download remain CLI-only because MCP has no local-filesystem
contract, and job waiting remains CLI-only because tools must not hold calls
open while polling. Use `profilarr backups upload|download` and
`profilarr jobs wait`.

## Results

List and get tools (`profilarr_list_*`, `profilarr_get_database`,
`profilarr_get_job`, `profilarr_get_announcement` and `profilarr_get_status`)
return a compact view of each model by default and the full model with
`verbose: true`. A list result is `{ items, count }`. Every tool
advertises an output schema; a list or get tool's schema accepts the compact
view or the full model. Input schemas stay within 4 KiB and output schemas
within 8 KiB, and every object in them is closed.

Identifiers and names are validated before any request: database and job IDs
must be positive integers, an announcement ID one path segment, and a backup
filename a single `backup-*.tar.gz` segment. Neither of those two, nor a
database name, may contain control characters. A personal access token must
not be blank, `sync_strategy` must not be negative and `retention_days` must
be 1 to 365.

## Calls

Every call of a known tool passes the same checks, in order, before anything
reaches Profilarr: in read-only mode a write tool is refused; an argument the
tool does not declare is rejected; the arguments are decoded and validated;
then a destructive tool is confirmed. Only then does the tool run. Its result
is capped by `max_response_bytes`.

Every failure of a known tool is a tool result with `isError: true`. Only an
unknown tool name, or a request that is not a valid `tools/call`, such as one
whose `arguments` are not an object, is a protocol error. The text says what
failed, with everything Profilarr said about it as it sent it; an error response
over 8 KiB is cut there. When a write may have taken effect without a usable
answer (a timeout, a gateway's 502 or 504, or a response that could not be
decoded), the text names the tool to check with before retrying. Only
`profilarr_get_announcement`, which marks the announcement read, has nothing to
check.

## Transport

The server speaks MCP over stdio: the MCP client launches `profilarr-mcp` as a
subprocess and exchanges JSON-RPC messages on its stdin and stdout. Logs go to
stderr, at `info` unless `-v` (`debug`), `-vv` (`trace`), `-q` (`warn`), `-qq`
(`error`) or `-qqq` (off) says otherwise.

```shell
profilarr-mcp
```

### Protocol versions

| Negotiated version | Behavior |
| --- | --- |
| `2026-07-28` | Results carry `resultType`, and `tools/list` carries SEP-2549 `ttlMs` / `cacheScope` hints. |
| `2025-11-25` and older | Legacy wire shape preserved - no `resultType`. |

### Destructive-tool confirmation

A client that advertises form elicitation is asked to confirm a destructive
tool, with what the tool does and the arguments it would run with, such as
"Permanently unlink one configuration database. id: 7. Proceed?". The mechanism
depends on the negotiated protocol version:

- **Protocol `2026-07-28` and newer:** stateless sealed MRTR round-trip. The
  server answers with an input request and a sealed `requestState`, valid for
  300 s and bound to the tool name and the exact arguments. An accepted
  confirmation runs the tool once; replaying it is refused. A declined or
  cancelled confirmation runs nothing and can be answered again.
- **Protocol `2025-06-18` through `2025-11-25`:** server-initiated form
  elicitation (`elicitation/create`) with a 300 s timeout. Only an `accept`
  answer with `confirm: true` runs the tool; decline, cancel, timeout, or
  elicitation error returns a `confirmation_declined` tool error. Cancelling
  the tool call ends the wait for an answer, and a later one runs nothing.

`[mcp] confirm_destructive` (or `PROFILARR_MCP_CONFIRM_DESTRUCTIVE`) chooses
the mode:

| Mode | Client that can elicit | Client that cannot |
| --- | --- | --- |
| `auto` (default) | asked to confirm | runs directly |
| `require` | asked to confirm | refused |
| `off` | runs directly | runs directly |

## Library

The crate is also a library. `command()` returns the server's clap command
line. `AppTools::new(client, &McpConfig)` builds the
tool handler around a `profilarr_core::ProfilarrClient`; it implements rmcp's
`ServerHandler`, so it can be served on any rmcp transport, such as an
in-memory pipe in tests. `McpConfig` and `ConfirmDestructive` carry the
settings described under Configuration.

## Configuration

Configure the upstream client with `PROFILARR_BASE_URL` and
`PROFILARR_API_KEY`; MCP-specific settings use the `[mcp]` table and the
`PROFILARR_MCP_*` namespace. An unknown key inside `[mcp]` stops the server
from starting. Without an API key the server still starts:
`profilarr_get_health` works, and every other tool returns a tool error
saying no API key is configured, without sending a request.

| Setting | Environment variable | Default | CLI |
| --- | --- | --- | --- |
| `max_response_bytes` | `PROFILARR_MCP_MAX_RESPONSE_BYTES` | `65536` (64 KiB) | none |
| `confirm_destructive` | `PROFILARR_MCP_CONFIRM_DESTRUCTIVE` | `auto` | none |
| `read_only` | `PROFILARR_MCP_READ_ONLY` | `false` | `--read-only` |

`max_response_bytes` bounds the whole serialized tool result, its
`structuredContent` and text together. A larger result becomes a
`response_too_large` tool error that says how to narrow the call.

Read-only mode advertises only read-only tools and refuses write-tool calls
before argument validation or confirmation. `--read-only` enables the mode above environment
and TOML settings; without the flag, environment overrides TOML, then defaults.

Upstream HTTP timeouts are request (`[http] timeout_secs`,
`PROFILARR_HTTP_TIMEOUT_SECS`, 30 s) and transfer
(`transfer_timeout_secs`, `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS`, 300 s);
connecting is limited to a fixed 10 s. The
transfer timeout applies only to backup download and upload and to database
creation, so here only `profilarr_create_database` uses it; when that tool
times out, call `profilarr_list_databases` before retrying.
See the repository's
[`config.toml.example`](https://github.com/seferino-fernandez/profilarr-rs/blob/main/config.toml.example).

Shell completion scripts and man pages are generated with:

```shell
profilarr-mcp completions zsh > ~/.zsh/completions/_profilarr-mcp
profilarr-mcp man ~/.local/share/man/man1
```
