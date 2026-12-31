# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.2](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.2.1...v0.2.2) - 2026-12-31

### Other

- update Cargo.lock dependencies
- point sync retry advice at the system status

## [0.2.1](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.2.0...v0.2.1) - 2026-12-25

### Fixed

- reject control characters in database names
- *(mcp)* name the tool to check with before retrying a write

## [0.2.0](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.1.1...v0.2.0) - 2026-12-25

### Breaking changes

- `system status` and `profilarr_get_status` return `jobs.queued` instead of `jobs.scheduled`.
- `jobs get`, `jobs wait` and `profilarr_get_job` return `status` and `result` instead of `queueStatus` and `latestRun`. The table and CSV headings change to match.
- The compact `profilarr_get_status` result has `drift.drifted` instead of `drifted` for each Arr instance.
- Library: the `redact` module, `ProfilarrClient::redact_text`, `StatusReport`, `StatusJobsReport` and `JobReport` are removed. `System::status` returns `StatusResponse`; `Jobs::get` and `Jobs::wait` return `JobResponse`.
- Library: `Error::Authentication`, `Error::NotFound` and `Error::RateLimited` have a `message` field.
- An unknown key inside `[log]` or `[http]`, or for `profilarr-mcp` inside `[mcp]`, is a configuration error. So are a timeout of 0 and a `PROFILARR_*` variable that is not UTF-8.
- `--wait` exits 4 instead of 1 when the job's status cannot be read. It then prints a receipt with `queued: true` on stdout, as it does when the wait times out or Ctrl-C ends it.
- When stdout cannot be written, commands that would have exited 3 or 4 keep that exit code instead of exiting 1.
- Backup names, announcement IDs and raw path segments that hold a control character are rejected before any request, and so is a blank personal access token.
- `profilarr-mcp -q` shows warnings and errors, `-qq` errors and `-qqq` nothing; `-v` is debug and `-vv` trace.
- Library: `BackupFile::filename` and `BackupUploadResponse::filename` are `Option<String>`, `DatabaseInstance::conflict_strategy` is `CurrentConflictStrategy` and `BackupSettings::schedule` is `CurrentBackupSchedule`.
- Library: `ProfilarrClientBuilder::http_client` takes a `reqwest::ClientBuilder`, and `Error::public_message` returns `String`. `Error::outcome_unknown` returns true for HTTP 502 and 504.
- Library: `ConfigError::FileNotFound` has `var` instead of `named_by`, `ConfigError::Parse` has `position` instead of `line` and `column`, and `ConfigError::EmptyApiKey` has `layer` instead of `source`.
- Library: `TimeoutKind`, `ConfigPathSource` and the response enums are `#[non_exhaustive]`. The unused `CustomFormatRef`, `ScoreBreakdownItem` and `CustomFormatId` are removed.

### Added

- `backups download --dest` accepts a directory and saves the backup there under its own name.

### Performance

- Decode only the summarized parts of the OpenAPI document.

### Fixed

- A destructive MCP call cancelled while its confirmation prompt is open never runs, even if the prompt is accepted later.
- The MCP confirmation prompt says what the tool does and shows the arguments it would run with.
- One backup with an unusual file name, or a conflict strategy or backup schedule this version does not know, no longer makes the whole response fail.
- Ctrl-C during `backups download` removes the partial file and exits 130.
- A dropped connection, a failed TLS handshake and an invalid base URL name their cause.
- Tables and cards leave out escape sequences and invisible control characters. JSON and CSV stay exact.
- Help, `error:` messages, logs and tables follow the same colour variables, including `NO_COLOR` and `CLICOLOR_FORCE`.
- [**breaking**] correct what a full audit found in the core, CLI and MCP server ([#7](https://github.com/seferino-fernandez/profilarr-rs/pull/7))
- connect to http servers without system root certificates ([#5](https://github.com/seferino-fernandez/profilarr-rs/pull/5))
- [**breaking**] show what Profilarr sends without masking or hiding it ([#4](https://github.com/seferino-fernandez/profilarr-rs/pull/4))

## [0.1.1](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.1.0...v0.1.1) - 2026-12-23

### Other

- fix broken links in the crate READMEs ([#2](https://github.com/seferino-fernandez/profilarr-rs/pull/2))
