#!/usr/bin/env bash
set -euo pipefail

python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
python3 scripts/validate-iteration-60.py
python3 scripts/validate-iteration-61.py
python3 scripts/validate-iteration-62.py
python3 scripts/validate-iteration-63.py
python3 scripts/validate-iteration-64.py
python3 scripts/validate-iteration-65.py
python3 scripts/validate-iteration-66.py
python3 scripts/validate-iteration-67.py
python3 scripts/validate-iteration-68.py
python3 scripts/validate-iteration-69.py
python3 scripts/validate-iteration-70.py
python3 scripts/validate-iteration-71.py
python3 scripts/validate-iteration-72.py
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
