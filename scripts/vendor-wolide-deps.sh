#!/usr/bin/env bash
set -euo pipefail

# Vendor all Rust dependencies (crates.io + git forks) locally for full
# build-time independence from GitHub and upstream zed-industries repos.
#
# Output:
#   vendor/                      - Complete vendored dependency source tree
#   .cargo/vendor-config.toml    - Drop-in Cargo [source] replacement config
#
# To build completely offline after vendoring:
#   cargo build --release --package zed --offline --config .cargo/vendor-config.toml

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

cd "${REPO_ROOT}"

echo "Vendoring all dependencies for offline/sovereign builds..."
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo vendor vendor --respect-source-config --locked > .cargo/vendor-config.toml

echo "Done."
echo "  Vendor directory: ${REPO_ROOT}/vendor"
echo "  Cargo config:     ${REPO_ROOT}/.cargo/vendor-config.toml"
echo ""
echo "Verify offline check with:"
echo "  cargo check -p language_models --offline --config .cargo/vendor-config.toml"
