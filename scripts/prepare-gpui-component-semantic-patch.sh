#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
find_source() {
  local candidate
  for candidate in "$CARGO_HOME_DIR"/registry/src/*/gpui-component-0.5.1; do
    [[ -d "$candidate" ]] || continue
    if grep -q '^name = "gpui-component"$' "$candidate/Cargo.toml" \
      && grep -q '^version = "0.5.1"$' "$candidate/Cargo.toml"; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

SOURCE="$(find_source || true)"
if [[ -z "$SOURCE" ]]; then
  echo "[nexus-semantic-input] fetching locked dependencies to obtain gpui-component 0.5.1" >&2
  (
    cd "$ROOT"
    "$REAL_CARGO" fetch --locked
  )
  SOURCE="$(find_source || true)"
fi

if [[ -z "$SOURCE" ]]; then
  echo "[nexus-semantic-input] exact gpui-component 0.5.1 source was not found after cargo fetch --locked" >&2
  exit 2
fi

DEST_ROOT="$ROOT/target/nexus-third-party"
DEST="$DEST_ROOT/gpui-component-0.5.1"
STAMP="$DEST/.nexus-semantic-input-source"
if [[ -f "$SOURCE/src/input/state.rs" && -f "$SOURCE/src/input/element.rs" ]]; then
  INPUT_SOURCE_ROOT="$SOURCE/src/input"
elif [[ -f "$SOURCE/crates/ui/src/input/state.rs" && -f "$SOURCE/crates/ui/src/input/element.rs" ]]; then
  INPUT_SOURCE_ROOT="$SOURCE/crates/ui/src/input"
else
  echo "[nexus-semantic-input] gpui-component 0.5.1 input source layout is unsupported" >&2
  exit 2
fi
SOURCE_FINGERPRINT="$(cksum "$INPUT_SOURCE_ROOT/state.rs" "$INPUT_SOURCE_ROOT/element.rs" | cksum | awk '{print $1":"$2}')"

if [[ ! -f "$STAMP" ]] || [[ "$(cat "$STAMP" 2>/dev/null || true)" != "$SOURCE_FINGERPRINT" ]]; then
  rm -rf "$DEST"
  mkdir -p "$DEST_ROOT"
  cp -R "$SOURCE" "$DEST"
  chmod -R u+w "$DEST"
  printf '%s\n' "$SOURCE_FINGERPRINT" > "$STAMP"
fi

# Keep stdout machine-readable for scripts/cargo-nexus.sh: it must contain only the path.
"$ROOT/scripts/patch-gpui-component-semantic-input.py" "$DEST" >&2
printf '%s\n' "$DEST"
