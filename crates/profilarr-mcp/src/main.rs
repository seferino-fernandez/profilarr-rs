//! The `profilarr-mcp` binary.

#[tokio::main]
async fn main() -> std::process::ExitCode {
    profilarr_mcp::run().await
}
