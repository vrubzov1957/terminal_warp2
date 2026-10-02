#!/usr/bin/env bash
set -euo pipefail

. "$(cd "$(dirname "$0")/.." && pwd)/scripts/lib/toolchain.sh"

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
python3 scripts/validate-iteration-73.py
python3 scripts/validate-iteration-74.py
python3 scripts/validate-iteration-75.py
python3 scripts/validate-iteration-76.py
python3 scripts/validate-iteration-77.py
python3 tools/intent-training/evaluate_router.py
python3 tools/intent-training/evaluate_action_router.py
python3 tools/intent-training/evaluate_tip_gate.py
python3 tools/intent-training/evaluate_tip_policy.py
python3 scripts/validate-iteration-78.py
python3 scripts/validate-iteration-79.py
python3 tools/intent-training/validate_model_bundle.py
python3 scripts/validate-iteration-80.py
python3 scripts/validate-iteration-81.py
python3 scripts/validate-iteration-82.py
python3 scripts/validate-iteration-83.py
python3 scripts/validate-iteration-84.py
python3 scripts/validate-iteration-85.py
python3 scripts/validate-iteration-86.py
python3 scripts/validate-iteration-87.py
python3 scripts/validate-iteration-88.py
python3 scripts/validate-iteration-89.py
python3 scripts/validate-iteration-90.py
python3 scripts/validate-iteration-91.py
python3 scripts/validate-iteration-92.py
python3 scripts/validate-iteration-93.py
python3 scripts/validate-iteration-94.py
python3 scripts/validate-iteration-95.py
python3 scripts/validate-iteration-96.py
python3 scripts/validate-iteration-97.py
python3 scripts/validate-iteration-98.py
python3 scripts/validate-iteration-99.py
python3 scripts/validate-iteration-100.py
python3 scripts/validate-iteration-101.py
python3 scripts/validate-iteration-102.py
python3 scripts/validate-iteration-103.py
python3 scripts/validate-iteration-104.py
python3 scripts/validate-iteration-105.py
python3 scripts/validate-iteration-106.py
python3 scripts/validate-iteration-108.py
python3 scripts/validate-iteration-109.py
python3 scripts/validate-iteration-110.py
python3 scripts/validate-iteration-111.py
python3 scripts/validate-iteration-112.py
python3 scripts/validate-iteration-113.py
python3 scripts/validate-iteration-114.py
python3 scripts/validate-iteration-115.py
python3 scripts/validate-iteration-116.py
python3 scripts/validate-iteration-117.py
python3 scripts/validate-iteration-118.py
python3 scripts/validate-iteration-119.py
python3 scripts/validate-iteration-120.py
python3 scripts/validate-iteration-121.py
python3 scripts/validate-iteration-122.py
python3 scripts/validate-iteration-123.py
python3 scripts/validate-iteration-124.py
python3 scripts/validate-iteration-125.py
python3 scripts/validate-iteration-126.py
python3 scripts/validate-iteration-127.py
./scripts/prepare-gpui-component-semantic-patch.sh >/dev/null
cargo fmt --all -- --check
# cargo check --workspace --all-targets --all-features (canonical; wrapper supplies patched gpui-component)
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
# cargo clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
# cargo test --workspace --all-features
./scripts/cargo-nexus.sh test --workspace --all-features
bash -n scripts/setup-cactus-needle.sh
bash -n scripts/prepare-cactus-needle.sh
bash -n scripts/run-dev.sh
bash -n scripts/prepare-gpui-component-semantic-patch.sh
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
