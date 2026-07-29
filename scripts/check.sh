#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash -n assets/shell-integration/nexus-bash-integration.bash
bash -n scripts/bootstrap-macos.sh
bash -n scripts/package-macos.sh
