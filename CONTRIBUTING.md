# Contributing

Bug reports, fixes and new operations are welcome. For anything larger than a
small fix, open an issue first so the approach can be agreed before you write
it.

## Setup

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on the
first build. The checks also need:

- [`just`](https://github.com/casey/just) to run the recipes in `justfile`;
- [`cargo-nextest`](https://nexte.st), [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny)
  and [`cargo-shear`](https://github.com/Boshen/cargo-shear);
- [`typos`](https://github.com/crate-ci/typos), [`tombi`](https://tombi-toml.github.io/tombi/)
  and [`ast-grep`](https://ast-grep.github.io);
- optionally [`prek`](https://github.com/j178/prek) (`prek install`) to run the
  fast checks from `.pre-commit-config.yaml` on every commit.

Run `just` to list the recipes.

## Before you open a pull request

Run `just verify` and make it pass. It covers typos, TOML format and lint,
ast-grep rules, `cargo fmt --check`, Clippy with warnings denied, every test
and doctest with default and all features, rustdoc with warnings denied,
`cargo deny` and `cargo shear`. `just fmt` fixes most formatting and Clippy
findings.

Tests run against a mock Profilarr, so no server is needed. Some output is
covered by `insta` snapshots: review changed snapshots with
`cargo insta review` and commit them with the change.

## Adding an operation

Each operation is declared once in `profilarr-catalog`, as a type implementing
`Operation` that calls a typed method in `profilarr-core`; the CLI builds its
command and the MCP server its tool from that one declaration. Add the model
and method in `profilarr-core` first, then follow
[Adding an operation](crates/profilarr-catalog/README.md#adding-an-operation)
in the catalog README.

## Commits and releases

Write commit messages and pull request titles as
[Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`,
`docs:`, `chore:`): releases are cut by release-plz, which builds the
changelog from them. Maintainers merge the standing release PR; you don't need
to bump versions.

## Security

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md),
not in an issue.
