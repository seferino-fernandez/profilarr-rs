# profilarr-catalog

Internal operation catalog crate shared by `profilarr-cli` and `profilarr-mcp`.
It is published to crates.io as an internal dependency of those binaries and is
not intended as a standalone public API; downstream consumers should depend on
`profilarr-core` instead.

Each Profilarr operation the adapters expose is declared once, as a
zero-sized type implementing `Operation`, whose `Spec` carries:

- its snake-case name, sentence-case title, and help (`about`,
  `long_about`);
- its safety `Policy`, one of the presets below;
- its `Adapters`: the CLI face (`cli` feature: command group, leaf name,
  optional top-level shortcut) and, unless the operation is CLI-only with a
  stated reason, the MCP face (`mcp` feature: tool name, title,
  description);
- its default table and CSV `View` of the output.

Each operation also has typed `Params`, an `Output`, and an async `call` that
runs it against a `ProfilarrClient`. An optional `check` rejects parameters
that cannot work before either adapter asks for a confirmation or sends a
request; the CLI runs it before it loads configuration.

`visit` walks every operation in one ordered list, so both adapters and the
tests see the same set.

## Policy presets

The presets are the only source of the MCP tool hints (`readOnlyHint`,
`destructiveHint`, `idempotentHint`, `openWorldHint`) and of the CLI's
destructive gate, which applies to any operation whose `destructive` is
`Some(true)`.

| Preset | read only | destructive | idempotent | open world |
|---|---|---|---|---|
| `READ` | yes | no | yes | |
| `CLOSED_CREATE` | | no | | |
| `CLOSED_UPDATE` | | no | yes | |
| `EXTERNAL_CREATE` | | no | | yes |
| `EXTERNAL_ACTION` | | no | | yes |
| `DESTRUCTIVE_UPDATE` | | yes | yes | |
| `DELETE` | | yes | yes | |

Every preset states `destructive` explicitly (`Some(false)` for reads and
non-destructive writes, `Some(true)` for destructive writes). `databases create`
clones a remote Git repository and `databases sync` pulls from it, so they are
the open-world operations.

## Features

- `cli`: each operation's `CliFace`, `clap::Args` on every parameter
  type, and the `cli` module: `CliOperation`, the command an operation is
  (its arguments, usage examples and the `Report` of a successful run: the
  output itself, a failed check, a receipt of what a write touched, or a queued
  job to wait for), the command `GROUPS`, `WaitFlags` and `QueuedArgs` for
  writes that queue a job, and `ctrl_c` to stop early.
  It also adds the CLI-only backup transfer operations, `backups::Download`
  (written atomically to a local file) and `backups::Upload`, so a build
  without `cli` compiles no local file handling. `visit` calls
  `Visitor::cli` for every operation.
- `mcp`: each operation's `McpFace`, `schemars::JsonSchema` on the
  parameter types of every MCP tool, and the `mcp` module: `McpOperation`,
  which splits a tool's arguments into the operation's parameters and the
  shape of its result, and in `handle_tool` shapes the output into the tool
  result (`Items<T>` for a list, `Shaped<C, F>` for a model's `Compact` view
  or, with `verbose`, the full model, `OpenApiSummary` for the OpenAPI
  document). `visit` calls `Visitor::mcp` for every operation that is an
  MCP tool.

## Adding an operation

1. Declare its type and `Operation` impl, with its `Spec` built by `spec!`,
   in the module under `src/ops/` for its API area, and add it to `visit`
   (`both` for an MCP tool, listed in its module's `mcp_tools!`, where a
   write says how to check whether it took effect, or `cli_only`). Give it a `CliOperation` impl, or list it in its module's
   `cli_shows!` when the CLI shows its output as it is.
2. Add its row to the request table in `src/tests/table.rs` and its
   inventory row to `src/tests/inventory.rs`.
