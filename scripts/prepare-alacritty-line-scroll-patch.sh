#!/usr/bin/env bash
set -euo pipefail

# Stage the exact alacritty_terminal 0.25.1 source that reports the rows leaving the primary
# screen. This is the authoritative scroll observation the durable output store needs; without it
# the session has to guess scrolls from `history_size()` and line feeds, which duplicates rows for
# cursor-addressed renderers such as `brew upgrade` and `rich.Live`.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[patch-alacritty-line-scroll] cargo: command not found" >&2
  exit 127
fi

ALACRITTY_VERSION="0.25.1"
CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
find_source() {
  local candidate
  for candidate in "$CARGO_HOME_DIR"/registry/src/*/"alacritty_terminal-${ALACRITTY_VERSION}"; do
    [[ -d "$candidate" ]] || continue
    if grep -q '^name = "alacritty_terminal"$' "$candidate/Cargo.toml" \
      && grep -q "^version = \"${ALACRITTY_VERSION}\"$" "$candidate/Cargo.toml"; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

SOURCE="$(find_source || true)"
if [[ -z "$SOURCE" ]]; then
  echo "[patch-alacritty-line-scroll] fetching locked dependencies to obtain alacritty_terminal ${ALACRITTY_VERSION}" >&2
  FETCH_CWD="${TMPDIR:-/tmp}"
  (
    cd "$FETCH_CWD"
    "$REAL_CARGO" fetch --locked --manifest-path "$ROOT/Cargo.toml"
  )
  SOURCE="$(find_source || true)"
fi

if [[ -z "$SOURCE" ]]; then
  echo "[patch-alacritty-line-scroll] exact alacritty_terminal ${ALACRITTY_VERSION} source was not found after cargo fetch --locked" >&2
  exit 2
fi

DEST_ROOT="$ROOT/target/nexus-third-party"
DEST="$DEST_ROOT/alacritty_terminal-${ALACRITTY_VERSION}"
STAMP="$DEST/.nexus-line-scroll-source"
if [[ ! -f "$SOURCE/src/term/mod.rs" ]]; then
  echo "[patch-alacritty-line-scroll] alacritty_terminal ${ALACRITTY_VERSION} layout is unsupported" >&2
  exit 2
fi

SOURCE_FINGERPRINT="$(cksum "$SOURCE/src/term/mod.rs" | cksum | awk '{print $1":"$2}')"
PATCH_FINGERPRINT="$(cksum "$ROOT/scripts/patch-alacritty-line-scroll.py" | awk '{print $1":"$2}')"
EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"

if [[ ! -f "$STAMP" ]] || [[ "$(cat "$STAMP" 2>/dev/null || true)" != "$EXPECTED_STAMP" ]]; then
  rm -rf "$DEST"
  mkdir -p "$DEST_ROOT"
  cp -R "$SOURCE" "$DEST"
  chmod -R u+w "$DEST"
  printf '%s\n' "$EXPECTED_STAMP" > "$STAMP"
  "$ROOT/scripts/patch-alacritty-line-scroll.py" "$DEST" >&2
fi

# Keep the generated lockfile next to the patched dependency, like the gpui-base patch does.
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

"$ROOT/scripts/patch-alacritty-line-scroll.py" "$DEST" >&2
printf '%s\n' "$DEST"
