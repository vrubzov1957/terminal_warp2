#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

# Materialize the exact patched 0.5.1 source and target-local lockfile. Checked-in
# .cargo/config.toml owns resolution, so wrapper and ordinary Cargo commands share one graph.
PATCHED_SOURCE="$($ROOT/scripts/prepare-gpui-component-semantic-patch.sh)"
EXPECTED_SOURCE="$ROOT/target/nexus-third-party/gpui-component-0.5.1"
if [[ "$PATCHED_SOURCE" != "$EXPECTED_SOURCE" ]]; then
  echo "[nexus-semantic-input] unexpected prepared gpui-component path: $PATCHED_SOURCE" >&2
  exit 2
fi

cd "$ROOT"
exec "$REAL_CARGO" "$@"
