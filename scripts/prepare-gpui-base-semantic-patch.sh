#!/usr/bin/env bash
set -euo pipefail

# Stage the exact gpui-base 0.7.3 source that carries Nexus' semantic composer seam.
#
# The seam used to live in gpui-component (0.5.1); from 0.6 on the editing engine — and therefore
# `InputState`, its `LayoutMode` and the element that paints it — is the `gpui-base` crate that
# gpui-component depends on. gpui-component itself is no longer patched, so this script stages one
# crate, not two.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

GPUI_BASE_VERSION="0.7.3"
CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
find_source() {
  local candidate
  for candidate in "$CARGO_HOME_DIR"/registry/src/*/"gpui-base-${GPUI_BASE_VERSION}"; do
    [[ -d "$candidate" ]] || continue
    if grep -q '^name = "gpui-base"$' "$candidate/Cargo.toml" \
      && grep -q "^version = \"${GPUI_BASE_VERSION}\"$" "$candidate/Cargo.toml"; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

SOURCE="$(find_source || true)"
if [[ -z "$SOURCE" ]]; then
  echo "[nexus-semantic-input] fetching locked dependencies to obtain gpui-base ${GPUI_BASE_VERSION}" >&2
  # Cargo discovers config from the current working directory. Fetch from outside the workspace
  # so the repo-local generated-path patch is not consulted before that path exists.
  FETCH_CWD="${TMPDIR:-/tmp}"
  (
    cd "$FETCH_CWD"
    "$REAL_CARGO" fetch --locked --manifest-path "$ROOT/Cargo.toml"
  )
  SOURCE="$(find_source || true)"
fi

if [[ -z "$SOURCE" ]]; then
  echo "[nexus-semantic-input] exact gpui-base ${GPUI_BASE_VERSION} source was not found after cargo fetch --locked" >&2
  exit 2
fi

DEST_ROOT="$ROOT/target/nexus-third-party"
DEST="$DEST_ROOT/gpui-base-${GPUI_BASE_VERSION}"
STAMP="$DEST/.nexus-semantic-input-source"
INPUT_SOURCE_ROOT="$SOURCE/src/input/base"
if [[ ! -f "$INPUT_SOURCE_ROOT/state.rs" || ! -f "$INPUT_SOURCE_ROOT/element.rs" ]]; then
  echo "[nexus-semantic-input] gpui-base ${GPUI_BASE_VERSION} input source layout is unsupported" >&2
  exit 2
fi
SOURCE_FINGERPRINT="$(cksum "$INPUT_SOURCE_ROOT/state.rs" "$INPUT_SOURCE_ROOT/element.rs" | cksum | awk '{print $1":"$2}')"
# The prepared copy is generated code. Its validity depends on both the upstream source and the
# Nexus patch implementation; otherwise an old target/ copy can silently keep obsolete runtime
# behavior after the patcher itself changes.
PATCH_FINGERPRINT="$(cksum "$ROOT/scripts/patch-gpui-base-semantic-input.py" | awk '{print $1":"$2}')"
EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"

if [[ ! -f "$STAMP" ]] || [[ "$(cat "$STAMP" 2>/dev/null || true)" != "$EXPECTED_STAMP" ]]; then
  rm -rf "$DEST"
  mkdir -p "$DEST_ROOT"
  cp -R "$SOURCE" "$DEST"
  chmod -R u+w "$DEST"
  printf '%s\n' "$EXPECTED_STAMP" > "$STAMP"
fi

# Keep the generated lockfile next to the patched dependency. Reuse it while the repository
# baseline lock is unchanged; refresh only when Cargo.lock itself changes.
PATCH_LOCKFILE="$DEST_ROOT/Cargo.lock"
LOCK_STAMP="$DEST_ROOT/.nexus-base-lock-sha256"
if command -v shasum >/dev/null 2>&1; then
  BASE_LOCK_SHA="$(shasum -a 256 "$ROOT/Cargo.lock" | awk '{print $1}')"
elif command -v sha256sum >/dev/null 2>&1; then
  BASE_LOCK_SHA="$(sha256sum "$ROOT/Cargo.lock" | awk '{print $1}')"
else
  BASE_LOCK_SHA="$(cksum "$ROOT/Cargo.lock" | awk '{print $1":"$2}')"
fi
if [[ ! -f "$PATCH_LOCKFILE" ]] || [[ "$(cat "$LOCK_STAMP" 2>/dev/null || true)" != "$BASE_LOCK_SHA" ]]; then
  cp "$ROOT/Cargo.lock" "$PATCH_LOCKFILE"
  printf '%s\n' "$BASE_LOCK_SHA" > "$LOCK_STAMP"
fi

# Keep stdout machine-readable for scripts/cargo-nexus.sh: it must contain only the path.
"$ROOT/scripts/patch-gpui-base-semantic-input.py" "$DEST" >&2
printf '%s\n' "$DEST"
