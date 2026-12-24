# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.1.1...v0.2.0) - 2026-12-24

### Breaking changes

- `system status` and `profilarr_get_status` return `jobs.queued` instead of `jobs.scheduled`.
- `jobs get`, `jobs wait` and `profilarr_get_job` return `status` and `result` instead of `queueStatus` and `latestRun`. The table and CSV headings change to match.
- The compact `profilarr_get_status` result has `drift.drifted` instead of `drifted` for each Arr instance.
- Library: the `redact` module, `ProfilarrClient::redact_text`, `StatusReport`, `StatusJobsReport` and `JobReport` are removed. `System::status` returns `StatusResponse`; `Jobs::get` and `Jobs::wait` return `JobResponse`.
- Library: `Error::Authentication`, `Error::NotFound` and `Error::RateLimited` have a `message` field.

### Performance

- Decode only the summarized parts of the OpenAPI document.

### Fixed

- connect to http servers without system root certificates ([#5](https://github.com/seferino-fernandez/profilarr-rs/pull/5))
- [**breaking**] show what Profilarr sends without masking or hiding it ([#4](https://github.com/seferino-fernandez/profilarr-rs/pull/4))

## [0.1.1](https://github.com/seferino-fernandez/profilarr-rs/compare/v0.1.0...v0.1.1) - 2026-12-23

### Other

- fix broken links in the crate READMEs ([#2](https://github.com/seferino-fernandez/profilarr-rs/pull/2))
