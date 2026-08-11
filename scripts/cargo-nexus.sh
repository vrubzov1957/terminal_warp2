#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

PATCHED_SOURCE="$($ROOT/scripts/prepare-gpui-component-semantic-patch.sh)"
CONFIG_DIR="$ROOT/target/nexus-third-party"
CONFIG_FILE="$CONFIG_DIR/cargo-semantic-input-patch.toml"
PATCH_LOCKFILE="$CONFIG_DIR/Cargo.lock"
mkdir -p "$CONFIG_DIR"

# Keep the repository lockfile immutable. Cargo 1.97+ supports resolver.lockfile-path;
# Nexus pins Cargo/Rust 1.97.1 in rust-toolchain.toml and CI. The path patch may need
# source-specific lock metadata, so it resolves into this target-local lock instead.
cp "$ROOT/Cargo.lock" "$PATCH_LOCKFILE"
cat > "$CONFIG_FILE" <<EOF_CONFIG
[patch.crates-io]
gpui-component = { path = "${PATCHED_SOURCE}" }

[resolver]
lockfile-path = "${PATCH_LOCKFILE}"
EOF_CONFIG

exec "$REAL_CARGO" --config "$CONFIG_FILE" "$@"
