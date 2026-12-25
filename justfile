[private]
default:
    @just --list

# Run the complete non-mutating repository gate
verify:
    just hygiene
    cargo fmt --all --check
    just lint
    just test
    just doc
    cargo deny check
    cargo shear

# Run fast hygiene checks without modifying files
hygiene:
    typos
    tombi format --check
    tombi lint --error-on-warnings
    ast-grep scan . .github
    ast-grep test

# Lint with strict Clippy: every feature, default features, profilarr-core without default features, then profilarr-catalog with each feature alone
lint:
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo clippy --locked -p profilarr-core --no-default-features -- -D warnings
    cargo clippy --locked -p profilarr-catalog --no-default-features --features cli --all-targets -- -D warnings
    cargo clippy --locked -p profilarr-catalog --no-default-features --features mcp --all-targets -- -D warnings

# Run tests and doctests with default features, then with every feature
test:
    cargo nextest run --workspace --all-targets
    cargo nextest run --workspace --all-targets --all-features
    cargo test --doc --workspace
    cargo test --doc --workspace --all-features

# Build API docs, failing on rustdoc warnings: profilarr-core without default features, default features, then every feature
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p profilarr-core --no-default-features
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --all-features

# Build API docs with every feature and open them in a browser
docs-open:
    cargo doc --no-deps --workspace --all-features --open

# Format code with rustfmt and apply Clippy's auto-fixable suggestions
fmt:
    cargo fmt --all
    cargo clippy --all-targets --all-features --fix --allow-dirty --allow-staged

# Generate an HTML coverage report from nextest runs and open it in a browser
coverage:
    cargo llvm-cov nextest --open --html

# Check profilarr-core for SemVer violations against the latest published release
semver-check:
    cargo semver-checks check-release -p profilarr-core

# Print a static CLI completion script (bash|elvish|fish|nushell|powershell|zsh); redirect to install
completions shell="zsh":
    cargo run --quiet -p profilarr-cli -- completions {{shell}}

# Print a static MCP-server completion script (bash|elvish|fish|nushell|powershell|zsh); redirect to install
completions-mcp shell="zsh":
    cargo run --quiet -p profilarr-mcp -- completions {{shell}}

# Generate man pages for the CLI into <dir> (created if missing; default ./man)
man dir="man":
    cargo run --quiet -p profilarr-cli -- man {{dir}}

# Generate man pages for the MCP server into <dir> (created if missing; default ./man)
man-mcp dir="man":
    cargo run --quiet -p profilarr-mcp -- man {{dir}}

# Build all workspace binaries in release mode
build:
    cargo build --release --workspace

# Install both the CLI and MCP server binaries locally
[parallel]
install: install-cli install-mcp

# Install the profilarr CLI binary locally
install-cli:
    cargo install --path crates/profilarr-cli --locked

# Install the profilarr-mcp server binary locally
install-mcp:
    cargo install --path crates/profilarr-mcp --locked

# Launch the MCP Inspector against the local profilarr-mcp binary
inspect:
    cargo build -p profilarr-mcp
    npx --yes @modelcontextprotocol/inspector target/debug/profilarr-mcp

# Print instructions for cutting a release via release-plz
release:
    @printf '%s\n' \
        'Releases are automated by release-plz (.github/workflows/release-plz.yml):' \
        '  1. Merge changes to main using Conventional Commits.' \
        '  2. Review and merge the release PR opened by release-plz.' \
        '  3. Merging the release PR publishes crates to crates.io via Trusted Publishing, tags v<version>, and creates the GitHub Release.' \
        '  4. Publishing the GitHub Release uploads prebuilt binaries and updates the Homebrew tap.'

# Build auditable release binaries and scan them for known vulnerabilities
audit:
    cargo auditable build --release --workspace
    cargo audit bin target/release/profilarr
    cargo audit bin target/release/profilarr-mcp

# Remove build artifacts
clean:
    cargo clean
