# Security policy

## Supported versions

Only the latest release of each crate (`profilarr-core`, `profilarr-catalog`,
`profilarr-cli`, `profilarr-mcp`) gets security fixes. Upgrade before
reporting if you can.

## Reporting a vulnerability

Report it privately through GitHub:
[open a private security advisory](https://github.com/seferino-fernandez/profilarr-rs/security/advisories/new).
Please don't open a public issue, discussion or pull request for it.

Include:

- the affected crate and version, and the Profilarr version if it matters;
- what an attacker can do, and the steps or input that show it;
- any fix you have in mind.

The advisory thread is where the fix is discussed and the disclosure is
coordinated. Reporters are credited in the published advisory unless they ask
not to be.

## In scope

Anything that could expose a Profilarr API key, a Git access token or another
secret (in logs, error messages, process listings or MCP tool results), let an
MCP client run a destructive tool that read-only mode or confirmation should
have blocked, or send requests somewhere other than the configured Profilarr
server.

What Profilarr sends is passed on unmasked, in output and in errors, so a
secret that Profilarr itself returns is a vulnerability in Profilarr. Those
belong to the [Profilarr project](https://github.com/Dictionarry-Hub/profilarr).
Only tables and cards leave something out: escape sequences and control
characters that could disturb a terminal.
