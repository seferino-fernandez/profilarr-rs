# profilarr-cli

Guarded terminal operator interface for Profilarr, built on
[`profilarr-core`](https://github.com/seferino-fernandez/profilarr-rs/tree/main/crates/profilarr-core).

## Install

`cargo install profilarr-cli` or `cargo binstall profilarr-cli` installs the
`profilarr` binary. Set `PROFILARR_BASE_URL` and `PROFILARR_API_KEY`, then run
`profilarr status`. The
[project README](https://github.com/seferino-fernandez/profilarr-rs#readme)
covers Homebrew and a quick start.

## Commands

The command tree is generated from the `profilarr-catalog` operation
catalogue, as noun-verb groups:

| Command | Description |
| --- | --- |
| `system health` (shortcut `health`) | Show public server health |
| `system status` (shortcut `status`) | Show aggregate status, including active and queued jobs |
| `system openapi` | List the operations of the served OpenAPI document; `--output json` prints the document |
| `arr-instances list` | List connected Radarr and Sonarr instances |
| `databases list`, `databases get` | Inspect linked configuration databases |
| `databases create`, `databases update` | Link or partially update a configuration database |
| `databases delete` | Permanently unlink a database; asks first |
| `databases sync [--wait]` | Queue database synchronization and optionally wait; exits 4 when not waiting |
| `jobs get`, `jobs wait` | Inspect a job or wait for its terminal result |
| `backups list` | Inspect backup inventory |
| `backups create [--wait]` | Queue a sanitized backup and optionally wait for completion; exits 4 when not waiting |
| `backups download` | Atomically stream an archive to disk |
| `backups upload` | Stream a local `.tar.gz` archive up to 1 GiB |
| `backups delete` | Permanently delete an archive; asks first |
| `settings get`, `settings update` | Inspect or partially update automatic-backup settings; `update` asks first |
| `announcements list` | List visible bulletin announcements without marking them read |
| `announcements get` | Fetch one announcement and mark it read server-side |

A group without a verb prints its help and exits 2. `config` is not a
command: the name is kept for the client's own local configuration.

```shell
profilarr status
profilarr -o json system openapi
profilarr databases list
profilarr databases sync 7 --wait
profilarr jobs get 42
profilarr -o json settings get
profilarr backups create --wait
profilarr backups download backup-2026-07-21.tar.gz --dest ./profilarr-backup.tar.gz
profilarr backups upload ./profilarr-backup.tar.gz
profilarr settings update --retention-days 30 --yes
profilarr --output csv arr-instances list
```

Downloads are written to a temporary file beside the destination and persisted
only after the transfer succeeds; Ctrl-C removes the temporary file and exits
130. `--dest` names a file, or a directory to save into under the backup's own
name. Replacing an existing file requires `--force`, which replaces a symbolic
link rather than the file it points to. On Unix a saved archive has mode 0600.

Profilarr refuses an upload with a 403 when its `ORIGIN` setting names another
address than the base URL you use, so behind a reverse proxy set the base URL to
that `ORIGIN`.

`databases delete`, `backups delete` and `settings update` are destructive:
lowering `--retention-days` deletes older archives, including manual and
uploaded ones, at Profilarr's next daily cleanup. When stdin is a terminal
they ask `Proceed? [y/N]` on stderr and abort with exit code 1 unless the
answer is `y` or `yes`; without a terminal they are refused with exit code 2
unless the global `-y`/`--yes` is given.

The global options, accepted before or after the command and listed under
"Global options" in every help page, are `-o`/`--output`, `--config`
(`PROFILARR_CONFIG`), `--base-url` (`PROFILARR_BASE_URL`), `--api-key`
(`PROFILARR_API_KEY`), `-v`/`-q` and `-y`/`--yes`. The log level is
`-v`/`-q` when given, else `PROFILARR_LOG_LEVEL` or `[log] level`, else
`error`; `RUST_LOG` overrides all of them.

Every command supports `--output table|json|csv`; `completions` and `man`
ignore it. Single resources print as key/value cards in table format, writes
print a receipt such as
`{"operation": "sync", "jobIds": [44], "count": 1, "queued": true}`, and
`system openapi` lists its operations in table and CSV. Tables and cards leave
out escape sequences and invisible control characters the data holds; JSON and
CSV carry it exactly. Logs go to
stderr so JSON and CSV stdout remain safe to pipe. The exit codes are 0 success,
1 runtime failure, 2 usage error, 3 `health` reporting `unhealthy`, 4 work
still queued, including a `--wait` that timed out or could not read the job, and
130 a `backups download` or a `--wait` stopped by Ctrl-C. The latter does not stop
the job, and the receipt and stderr still name it.

Help, logs, tables and `error:` messages are coloured on a terminal unless
`NO_COLOR`, `CLICOLOR=0` or `TERM=dumb` is set; `CLICOLOR_FORCE=1` colours them
everywhere. `profilarr:` messages are never coloured.

Configuration defaults to `~/.config/profilarr/config.toml`; override it with
`--config` or `PROFILARR_CONFIG`. Credentials resolve from CLI flags,
`PROFILARR_*` environment variables, `PROFILARR_*_FILE` secret files, config,
then defaults. Prefer environment or config credentials over `--api-key` to
avoid process-list exposure; `databases create --pat` and
`databases update --pat` show their token there too.

HTTP timeouts come from the environment or config; there are no CLI flags for
them (`--timeout` bounds job waiting):

- `PROFILARR_HTTP_TIMEOUT_SECS`, or `timeout_secs` under `[http]`, limits each
  whole request, response body included; 30 s by default.
- `PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS`, or `transfer_timeout_secs`, limits
  backup download, backup upload and database creation instead; 300 s by default.

Each takes a whole number of seconds, at least 1; connecting always gets at most
10 s. A timeout error names the setting to raise. When `databases create`,
`databases sync`, `backups create` or `backups upload` times out, or a proxy
answers 502 or 504 for it, Profilarr may still have done the work; the error
names the command that tells.

The binary supports bash, elvish, fish, nushell, PowerShell, and zsh completion
scripts plus generated man pages:

```shell
profilarr completions zsh > ~/.zsh/completions/_profilarr
profilarr man ~/.local/share/man/man1
```

## Library

The crate is also a library: `profilarr` is a thin binary over
`profilarr_cli::run`, which takes the arguments and the three standard streams
and returns the exit code. `run_with_env` reads configuration variables, the colour variables and
`RUST_LOG` from a `profilarr_core::env::Env` instead of the process, and
`run_with_client` takes a `Prebuilt`: a prebuilt `ProfilarrClient` (for
example one over the in-memory transport of `profilarr-core`'s `test-util`
feature) and the `Env` its colour variables and `RUST_LOG` come from. It loads
no configuration, so the log level comes from `-v`/`-q` or `RUST_LOG`. Streams are
anything implementing `Output` (a `Write`) or `Input` (a `Read`), which also
report whether they are a terminal; an `Output` can also report its terminal
width, which tables then fit. A destructive command asks on `err` only when
`stdin` reports a terminal, and log events go to `err` as they happen.

```rust
use std::process::ExitCode;

let mut out = Vec::new();
let mut err = Vec::new();
let code = profilarr_cli::run(
    ["profilarr", "completions", "bash"],
    &mut out,
    &mut err,
    &mut &b""[..],
);
assert_eq!(code, ExitCode::SUCCESS);
assert!(String::from_utf8(out)?.contains("profilarr"));
# Ok::<(), std::string::FromUtf8Error>(())
```

Commands that call the API run on a current-thread Tokio runtime built for
that call, so these functions must not be called from inside a Tokio runtime.
`completions`, `man` and `--help` never build one.
