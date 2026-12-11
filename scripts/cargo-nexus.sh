#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
# Release builds of GPUI compile HLSL shaders with the Windows SDK's fxc.exe. GPUI only probes
# one hardcoded SDK version, so locate it ourselves (no-op off Windows / when already set).
nexus_export_shader_compiler
REAL_CARGO="${NEXUS_REAL_CARGO:-$(command -v cargo || true)}"
if [[ -z "$REAL_CARGO" ]]; then
  echo "[nexus-semantic-input] cargo: command not found" >&2
  exit 127
fi

CONFIG_DIR="$ROOT/target/nexus-third-party"
CONFIG_FILE="$CONFIG_DIR/cargo-nexus-effective-patch.toml"
PATCH_LOCKFILE="$CONFIG_DIR/Cargo.lock"
FINGERPRINT_FILE="$CONFIG_DIR/.nexus-effective-fingerprint"
mkdir -p "$CONFIG_DIR"

HOST_OS="$(uname -s 2>/dev/null || echo unknown)"
case "$HOST_OS" in
  MINGW* | MSYS* | CYGWIN*) IS_WINDOWS=1 ;;
  *) IS_WINDOWS=0 ;;
esac

# 1. Materialize the exact patched gpui-base 0.7.3 source (semantic composer input).
# This patch is host-neutral and must be present on every platform.
GPUI_SOURCE="$("$ROOT/scripts/prepare-gpui-base-semantic-patch.sh")"
EXPECTED_GPUI="$CONFIG_DIR/gpui-base-0.7.3"
if [[ "$GPUI_SOURCE" != "$EXPECTED_GPUI" ]]; then
  echo "[nexus-semantic-input] unexpected prepared gpui-component path: $GPUI_SOURCE" >&2
  exit 2
fi

# 2. Materialize the exact patched alacritty_terminal 0.25.1 source. The patch adds the only
# authoritative signal the durable output store needs: the exact rows that leave the primary
# screen. It is host-neutral and must be present on every platform.
ALACRITTY_SOURCE="$("$ROOT/scripts/prepare-alacritty-line-scroll-patch.sh")"
EXPECTED_ALACRITTY="$CONFIG_DIR/alacritty_terminal-0.25.1"
if [[ "$ALACRITTY_SOURCE" != "$EXPECTED_ALACRITTY" ]]; then
  echo "[nexus-line-scroll] unexpected prepared alacritty_terminal path: $ALACRITTY_SOURCE" >&2
  exit 2
fi

# 3. Materialize the exact patched portable-pty 0.9.0 source (Windows ConPTY + Job Object).
# This one is deliberately Windows-only: its code is `cfg(windows)`, and on macOS/Linux the
# upstream crate must stay untouched so a Windows fix can never break the macOS build. The
# `[patch.crates-io]` entry is emitted below only when this host actually needs it.
PTY_SOURCE=""
if [[ "$IS_WINDOWS" -eq 1 ]]; then
  PTY_SOURCE="$("$ROOT/scripts/prepare-portable-pty-windows-patch.sh")"
  EXPECTED_PTY="$CONFIG_DIR/portable-pty-0.9.0"
  if [[ "$PTY_SOURCE" != "$EXPECTED_PTY" ]]; then
    echo "[nexus-semantic-input] unexpected prepared portable-pty path: $PTY_SOURCE" >&2
    exit 2
  fi
fi

# 4. Optional libghostty-vt spike (ADR 0039). Nothing in the normal workspace enables it; when
# `NEXUS_LIBGHOSTTY_VT=1` is set, stage the verified prebuilt archive and hand its library path to
# the `nexus-vt-ghostty` build script.
if [[ "${NEXUS_LIBGHOSTTY_VT:-0}" == "1" ]]; then
  if [[ -n "${GHOSTTY_VT_LIB_DIR:-}" ]]; then
    # A CI or developer-provided build (any platform) takes precedence.
    :
  else
    GHOSTTY_VT_DIR="$("$ROOT/scripts/prepare-libghostty-vt.sh")"
    export GHOSTTY_VT_LIB_DIR="$GHOSTTY_VT_DIR/lib"
  fi
fi
# Windows links the DLL: its bin directory has to be on PATH for test binaries to start.
if [[ "$IS_WINDOWS" -eq 1 && -n "${GHOSTTY_VT_LIB_DIR:-}" ]]; then
  GHOSTTY_RUNTIME_DIR="$(cd "$GHOSTTY_VT_LIB_DIR/.." 2>/dev/null && pwd)/bin"
  if [[ -d "$GHOSTTY_RUNTIME_DIR" ]]; then
    export PATH="$GHOSTTY_RUNTIME_DIR:$PATH"
  fi
fi

if [[ ! -f "$PATCH_LOCKFILE" ]]; then
  echo "[nexus-semantic-input] prepared Cargo lockfile is missing: $PATCH_LOCKFILE" >&2
  exit 2
fi

# Absolute native paths: this keeps the wrapper independent of Cargo config relative-path rules and
# reproduces the dependency wiring proven on macOS. Paths written *inside* a generated file are not
# subject to MSYS argument rewriting, so convert them for a native Windows cargo first.
NATIVE_GPUI_SOURCE="$(nexus_native_path "$GPUI_SOURCE")"
NATIVE_ALACRITTY_SOURCE="$(nexus_native_path "$ALACRITTY_SOURCE")"
NATIVE_PATCH_LOCKFILE="$(nexus_native_path "$PATCH_LOCKFILE")"
NATIVE_CONFIG_FILE="$(nexus_native_path "$CONFIG_FILE")"
PTY_PATCH_ENTRY=""
if [[ -n "$PTY_SOURCE" ]]; then
  NATIVE_PTY_SOURCE="$(nexus_native_path "$PTY_SOURCE")"
  PTY_PATCH_ENTRY="portable-pty = { path = \"${NATIVE_PTY_SOURCE}\" }"
fi
# Write the effective config atomically: a concurrent Cargo process must never read a half-written
# file, and the fingerprint below hashes exactly the bytes Cargo will use.
CONFIG_TMP="$CONFIG_FILE.tmp.$$"
trap 'rm -f "$CONFIG_TMP"' EXIT
cat > "$CONFIG_TMP" <<EOF_CONFIG
[patch.crates-io]
gpui-base = { path = "${NATIVE_GPUI_SOURCE}" }
alacritty_terminal = { path = "${NATIVE_ALACRITTY_SOURCE}" }
${PTY_PATCH_ENTRY}

[resolver]
lockfile-path = "${NATIVE_PATCH_LOCKFILE}"
EOF_CONFIG
mv -f "$CONFIG_TMP" "$CONFIG_FILE"
trap - EXIT

# One lockfile owner: normalize the effective lockfile exactly once per dependency-graph change,
# then run every request with `--locked` semantics. The fingerprint combines the base lock, the
# gpui patch source+patch stamps and the portable-pty source+patch stamps.
hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    cksum "$1" | awk '{print $1":"$2}'
  fi
}
BASE_LOCK_SHA="$(hash_file "$ROOT/Cargo.lock")"
# A workspace manifest can add or remove a dependency without touching Cargo.lock (the lock is
# regenerated lazily). Include every manifest so `--locked` consumers such as the packagers see a
# refreshed effective lockfile after a dependency edit, instead of failing on a stale one.
MANIFEST_SNAPSHOT="$CONFIG_DIR/.workspace-manifests"
{
  cat "$ROOT/Cargo.toml"
  find "$ROOT/crates" "$ROOT/tools" -maxdepth 2 -name Cargo.toml -print | sort | while IFS= read -r manifest; do
    printf '\n--- %s\n' "$manifest"
    cat "$manifest"
  done
} > "$MANIFEST_SNAPSHOT"
MANIFEST_SHA="$(hash_file "$MANIFEST_SNAPSHOT")"
GPUI_STAMP="$(cat "$GPUI_SOURCE/.nexus-semantic-input-source" 2>/dev/null || true)"
ALACRITTY_STAMP="$(cat "$ALACRITTY_SOURCE/.nexus-line-scroll-source" 2>/dev/null || true)"
PTY_STAMP="none"
if [[ -n "$PTY_SOURCE" ]]; then
  PTY_STAMP="$(cat "$PTY_SOURCE/.nexus-pty-patch-source" 2>/dev/null || true)"
fi
# The host is part of the fingerprint: a target directory reachable from more than one OS (shared
# checkout, synced workspace) must regenerate the effective config/lockfile instead of reusing the
# other platform's patch set. The effective config is part of it too: a patch entry can change
# without changing the base lock or a source stamp, and an old lockfile then fails under --locked.
CONFIG_SHA="$(hash_file "$CONFIG_FILE")"
FINGERPRINT="$HOST_OS|$BASE_LOCK_SHA|$MANIFEST_SHA|$GPUI_STAMP|$ALACRITTY_STAMP|$PTY_STAMP|$CONFIG_SHA"

# Does the caller ask Cargo to refuse any lockfile update? The packagers use --locked. The
# effective lockfile is target-local, not tracked, so it can be stale even when the source
# fingerprint matches (for example after a patch entry is added, after a direct cargo run, or after
# target cleanup). Resolve it once before Cargo enforces --locked instead of failing the build.
LOCKED_REQUESTED=0
for argument in "$@"; do
  if [[ "$argument" == "--locked" ]]; then
    LOCKED_REQUESTED=1
    break
  fi
done

cd "$ROOT"
NEEDS_RESOLVE=0
if [[ "$(cat "$FINGERPRINT_FILE" 2>/dev/null || true)" != "$FINGERPRINT" ]]; then
  NEEDS_RESOLVE=1
fi
if [[ "$LOCKED_REQUESTED" -eq 1 || ! -s "$PATCH_LOCKFILE" ]]; then
  NEEDS_RESOLVE=1
fi
if [[ "$NEEDS_RESOLVE" -eq 1 ]]; then
  # A deliberate, unlocked resolution pass normalizes the target-local lockfile for the local path
  # patches. The fingerprint is written only after a successful resolution.
  "$REAL_CARGO" --config "$NATIVE_CONFIG_FILE" metadata --format-version 1 >/dev/null
  FINGERPRINT_TMP="$FINGERPRINT_FILE.tmp.$$"
  printf '%s\n' "$FINGERPRINT" > "$FINGERPRINT_TMP"
  mv -f "$FINGERPRINT_TMP" "$FINGERPRINT_FILE"
fi

# `cargo clippy` is an external subcommand: it re-invokes cargo for the actual check without the
# global `--config` that was passed to the outer cargo. On Windows that silently drops the
# portable-pty patch and compiles against crates.io. Cargo-clippy does forward a `--config` placed
# after the subcommand, so pass it there for that one command.
if [[ "${1:-}" == "clippy" ]]; then
  shift
  exec "$REAL_CARGO" clippy --config "$NATIVE_CONFIG_FILE" "$@"
fi
exec "$REAL_CARGO" --config "$NATIVE_CONFIG_FILE" "$@"
