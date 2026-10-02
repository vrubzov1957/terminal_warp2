#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi
EXPECTED="$ROOT/target/nexus-third-party/gpui-component-0.5.1"

# Materialize first so the checked-in relative path exists even on a pristine checkout.
"$ROOT/scripts/prepare-gpui-component-semantic-patch.sh" >/dev/null

# Verify both supported entry paths. Raw Cargo proves .cargo/config.toml is intact; the wrapper
# proves its explicit generated --config fallback is intact. Either mismatch is a release blocker.
(
  cd "$ROOT"
  "$REAL_CARGO" metadata --format-version 1
) | python3 "$ROOT/scripts/verify-gpui-component-resolution.py" "$EXPECTED"

"$ROOT/scripts/cargo-nexus.sh" metadata --format-version 1 \
  | python3 "$ROOT/scripts/verify-gpui-component-resolution.py" "$EXPECTED"
