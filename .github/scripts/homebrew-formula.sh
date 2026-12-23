#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 6 ]; then
  echo "Usage: $0 <profilarr|profilarr-mcp> <version> <darwin-arm64-sha256> <darwin-x64-sha256> <linux-arm64-sha256> <linux-x64-sha256>" >&2
  exit 1
fi

bin="$1"
version="${2#v}"
sha_darwin_arm64="$3"
sha_darwin_x64="$4"
sha_linux_arm64="$5"
sha_linux_x64="$6"

case "$bin" in
  profilarr)
    class_name="Profilarr"
    desc="Profilarr from the terminal"
    ;;
  profilarr-mcp)
    class_name="ProfilarrMcp"
    desc="MCP server exposing the Profilarr API"
    ;;
  *)
    echo "Unsupported binary: ${bin}" >&2
    exit 1
    ;;
esac

for sha in "$sha_darwin_arm64" "$sha_darwin_x64" "$sha_linux_arm64" "$sha_linux_x64"; do
  if ! [[ "$sha" =~ ^[0-9a-f]{64}$ ]]; then
    echo "Invalid SHA-256 digest: ${sha}" >&2
    exit 1
  fi
done

base_url="https://github.com/seferino-fernandez/profilarr-rs/releases/download/v${version}"

cat <<EOF
class ${class_name} < Formula
  desc "${desc}"
  homepage "https://github.com/seferino-fernandez/profilarr-rs"
  version "${version}"
  license "MIT"

  on_macos do
    on_arm do
      url "${base_url}/${bin}-aarch64-apple-darwin.tar.gz"
      sha256 "${sha_darwin_arm64}"
    end
    on_intel do
      url "${base_url}/${bin}-x86_64-apple-darwin.tar.gz"
      sha256 "${sha_darwin_x64}"
    end
  end

  on_linux do
    on_arm do
      url "${base_url}/${bin}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "${sha_linux_arm64}"
    end
    on_intel do
      url "${base_url}/${bin}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "${sha_linux_x64}"
    end
  end

  def install
    bin.install "${bin}"
    generate_completions_from_executable(bin/"${bin}", "completions")
    system bin/"${bin}", "man", man1
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/${bin} --version")
  end
end
EOF
