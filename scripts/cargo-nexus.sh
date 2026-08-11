#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

# Materialize the exact patched 0.5.1 source and target-local lockfile. The wrapper also passes an
# explicit generated Cargo config so run/check/clippy/test cannot silently fall back to the
# crates.io InputState if a merge or formatter accidentally drops the checked-in patch section.
PATCHED_SOURCE="$($ROOT/scripts/prepare-gpui-component-semantic-patch.sh)"
CONFIG_DIR="$ROOT/target/nexus-third-party"
CONFIG_FILE="$CONFIG_DIR/cargo-semantic-input-patch.toml"
PATCH_LOCKFILE="$CONFIG_DIR/Cargo.lock"
EXPECTED_SOURCE="$CONFIG_DIR/gpui-component-0.5.1"
if [[ "$PATCHED_SOURCE" != "$EXPECTED_SOURCE" ]]; then
  echo "[nexus-semantic-input] unexpected prepared gpui-component path: $PATCHED_SOURCE" >&2
  exit 2
fi
if [[ ! -f "$PATCH_LOCKFILE" ]]; then
  echo "[nexus-semantic-input] prepared Cargo lockfile is missing: $PATCH_LOCKFILE" >&2
  exit 2
fi

# Use absolute paths here. This keeps the wrapper independent of Cargo config relative-path rules
# and reproduces the dependency wiring that was target-Mac proven in iterations 96-97.
cat > "$CONFIG_FILE" <<EOF_CONFIG
[patch.crates-io]
gpui-component = { path = "${PATCHED_SOURCE}" }

[resolver]
lockfile-path = "${PATCH_LOCKFILE}"
EOF_CONFIG

cd "$ROOT"
exec "$REAL_CARGO" --config "$CONFIG_FILE" "$@"
