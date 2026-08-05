#!/usr/bin/env bash
set -euo pipefail

python3 scripts/static-validate.py
python3 scripts/validate-iteration-57.py
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
