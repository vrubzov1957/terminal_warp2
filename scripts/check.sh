#!/usr/bin/env bash
set -euo pipefail

. "$(cd "$(dirname "$0")/.." && pwd)/scripts/lib/toolchain.sh"

# Current architecture contracts. Point-in-time iteration validators were retired in
# 156K (ADR-0066); they remain in scripts/ for history but are not a gate.
python3 scripts/static-validate.py
python3 scripts/i18n_catalog.py --check
python3 scripts/validate-current.py
python3 tools/completion/check-dictionaries.py
python3 tools/intent-training/evaluate_router.py
python3 tools/intent-training/evaluate_action_router.py
python3 tools/intent-training/evaluate_tip_gate.py
python3 tools/intent-training/evaluate_tip_policy.py
python3 tools/intent-training/validate_model_bundle.py
./scripts/prepare-gpui-base-semantic-patch.sh >/dev/null
# `--all-features` enables the optional `nexus-vt-ghostty/libghostty-vt` FFI spike, whose build
# script needs the staged C library. The wrapper fetches it once into target/nexus-third-party and
# reuses the cache afterwards; CI runs the same spike in its dedicated `vt-ghostty` job.
export NEXUS_LIBGHOSTTY_VT=1
cargo fmt --all -- --check
# cargo check --workspace --all-targets --all-features (canonical; wrapper supplies patched gpui-base)
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
# cargo clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
# cargo test --workspace --all-features
./scripts/cargo-nexus.sh test --workspace --all-features
bash -n scripts/setup-cactus-needle.sh
bash -n scripts/prepare-cactus-needle.sh
bash -n scripts/run-dev.sh
bash -n scripts/prepare-gpui-base-semantic-patch.sh
bash -n scripts/cargo-nexus.sh
bash -n scripts/dev-macos.sh
bash -n scripts/package-macos.sh
bash -n assets/shell-integration/nexus-bash-integration.bash
# zsh is not installed on every host (notably Windows); the script still validates when it is.
if command -v zsh >/dev/null 2>&1; then
    zsh -n assets/shell-integration/nexus-zsh-integration.zsh
else
    echo "zsh not found; skipping zsh shell-integration syntax check" >&2
fi
