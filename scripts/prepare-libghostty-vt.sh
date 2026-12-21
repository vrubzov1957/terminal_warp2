#!/usr/bin/env bash
set -euo pipefail

# Stage the libghostty-vt 1.0.2 library used by the iteration-146 spike (ADR 0039).
#
# Platform strategy:
#   macOS   — download the signed universal xcframework and copy the static archive + headers.
#   Windows — download the signed windows-gnu zip for the host architecture and stage the
#             `ghostty-vt.dll` import library + the DLL. The static archive in that zip is
#             windows-gnu and the MSVC linker rejects its compiler_rt object (LNK1143).
#   Linux   — the release publishes no prebuilt; build from the signed source + dependency
#             tarballs with Zig 0.17.x when it is installed.
# Any platform may instead point `GHOSTTY_VT_LIB_DIR` at a directory that already contains the
# static archive; the wrapper then skips this script entirely. `NEXUS_LIBGHOSTTY_VT_TARGET`
# (e.g. `aarch64-linux-gnu`) is forwarded to `zig build -Dtarget` for the Linux source build.
#
# CI note (iteration 153, ADR 0046): the manual workflow runs this script (or provides
# `GHOSTTY_VT_LIB_DIR`) in a per-OS `vt-ghostty` matrix job on macOS, Ubuntu and Windows, then runs
# `cargo test -p nexus-vt-ghostty --features libghostty-vt`. The shared conformance corpus in
# `nexus-vt-engine` is the gate that keeps the alacritty and Ghostty backends from drifting.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="1.0.2"
BASE_URL="https://release.files.ghostty.org/libghostty-vt/${VERSION}"
DEST_ROOT="$ROOT/target/nexus-third-party"
DEST="$DEST_ROOT/libghostty-vt-${VERSION}"

sha256_file() {
  local value
  if command -v shasum >/dev/null 2>&1; then
    value="$(shasum -a 256 "$1" | awk '{print $1}')"
  elif command -v sha256sum >/dev/null 2>&1; then
    value="$(sha256sum "$1" | awk '{print $1}')"
  else
    echo "[libghostty-vt] no sha256 tool found" >&2
    return 1
  fi
  # Git Bash can prefix a binary-mode backslash and keep a CR; normalize before comparing.
  value="${value#\\}"
  value="${value%$'\r'}"
  printf '%s\n' "$value"
}

verify_archive() {
  local archive="$1"
  local expected
  expected="$(awk -v name="$archive" '$2 == name { print $1 }' "$TMP/SHA256SUMS")"
  if [[ -z "$expected" ]]; then
    echo "[libghostty-vt] ${archive} is missing from SHA256SUMS" >&2
    exit 2
  fi
  local actual
  actual="$(sha256_file "$TMP/$archive")"
  if [[ "$actual" != "$expected" ]]; then
    echo "[libghostty-vt] checksum mismatch for ${archive}: expected ${expected}, got ${actual}" >&2
    exit 2
  fi
}

fetch() {
  local archive="$1"
  curl -fsSL --retry 3 --max-time 300 "$BASE_URL/$archive" -o "$TMP/$archive"
}

extract_zip() {
  local archive="$1"
  local destination="$2"
  mkdir -p "$destination"
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$archive" -d "$destination"
    return
  fi
  # Git Bash on windows-latest ships without unzip; Python's stdlib zipfile is always available.
  local python=""
  local candidate
  for candidate in python3 python; do
    if command -v "$candidate" >/dev/null 2>&1; then
      python="$candidate"
      break
    fi
  done
  if [[ -z "$python" ]]; then
    echo "[libghostty-vt] neither unzip nor Python is available to extract $archive" >&2
    exit 2
  fi
  "$python" -m zipfile -e "$archive" "$destination"
}

finish() {
  local library="$1"
  local include="$2"
  local runtime="${3:-}"
  rm -rf "$DEST"
  mkdir -p "$DEST/lib" "$DEST/include"
  cp "$library" "$DEST/lib/"
  if [[ -n "$runtime" ]]; then
    mkdir -p "$DEST/bin"
    cp "$runtime" "$DEST/bin/"
  fi
  cp -R "$include/." "$DEST/include/"
  printf '%s\n' "${VERSION}|$(basename "$library")${runtime:+|$(basename "$runtime")}" \
    > "$DEST/.nexus-libghostty-vt-source"
  printf '%s\n' "$DEST"
}

HOST_OS="$(uname -s 2>/dev/null || echo unknown)"
HOST_ARCH="$(uname -m 2>/dev/null || echo unknown)"

case "$HOST_OS" in
  Darwin) PLATFORM="macos" ;;
  MINGW* | MSYS* | CYGWIN*) PLATFORM="windows" ;;
  Linux) PLATFORM="linux" ;;
  *) PLATFORM="unsupported" ;;
esac

case "$PLATFORM" in
  macos) ARCHIVE="ghostty-vt-${VERSION}.xcframework.zip" ;;
  windows)
    case "$HOST_ARCH" in
      x86_64 | amd64) WINDOWS_ARCH="x86_64" ;;
      arm64 | aarch64) WINDOWS_ARCH="aarch64" ;;
      *)
        echo "[libghostty-vt] unsupported Windows architecture: ${HOST_ARCH}" >&2
        exit 2
        ;;
    esac
    ARCHIVE="ghostty-vt-${VERSION}-${WINDOWS_ARCH}-windows-gnu.zip"
    ;;
  linux) ARCHIVE="" ;;
  *)
    echo "[libghostty-vt] unsupported host: ${HOST_OS} ${HOST_ARCH}" >&2
    exit 2
    ;;
esac

if [[ -n "${GHOSTTY_VT_LIB_DIR:-}" ]]; then
  printf '%s\n' "$GHOSTTY_VT_LIB_DIR"
  exit 0
fi

STAMP="$DEST/.nexus-libghostty-vt-source"
if [[ -f "$STAMP" ]]; then
  LIBRARY_READY=0
  if [[ "$PLATFORM" == "windows" ]]; then
    [[ -f "$DEST/lib/ghostty-vt.lib" && -f "$DEST/bin/ghostty-vt.dll" ]] || LIBRARY_READY=1
  else
    [[ -f "$DEST/lib/libghostty-vt.a" ]] || LIBRARY_READY=1
  fi
  if [[ "$LIBRARY_READY" -eq 0 && -d "$DEST/include/ghostty" ]]; then
    printf '%s\n' "$DEST"
    exit 0
  fi
fi

# Build inside the repository target tree, not `${TMPDIR:-/tmp}`: Zig 0.17 computes relative
# paths through `..`, which breaks when the build directory is under a symlinked path such as
# macOS `/tmp` -> `/private/tmp`.
mkdir -p "$DEST_ROOT"
TMP="$(mktemp -d "$DEST_ROOT/libghostty-vt-build.XXXXXX")"
cleanup() {
  rm -rf "$TMP"
}
trap cleanup EXIT

fetch "SHA256SUMS"

case "$PLATFORM" in
  macos)
    fetch "$ARCHIVE"
    verify_archive "$ARCHIVE"
    extract_zip "$TMP/$ARCHIVE" "$TMP/unpacked"
    SLICE="$TMP/unpacked/ghostty-vt.xcframework/macos-arm64_x86_64"
    if [[ ! -f "$SLICE/libghostty-vt.a" || ! -d "$SLICE/Headers/ghostty" ]]; then
      echo "[libghostty-vt] macOS slice layout is unsupported" >&2
      exit 2
    fi
    finish "$SLICE/libghostty-vt.a" "$SLICE/Headers"
    ;;
  windows)
    fetch "$ARCHIVE"
    verify_archive "$ARCHIVE"
    extract_zip "$TMP/$ARCHIVE" "$TMP/unpacked"
    LIBRARY="$(find "$TMP/unpacked" -name 'ghostty-vt.lib' -print -quit)"
    RUNTIME="$(find "$TMP/unpacked" -name 'ghostty-vt.dll' -print -quit)"
    INCLUDE="$(find "$TMP/unpacked" -type d -path '*/include/ghostty' -print -quit)"
    if [[ -z "$LIBRARY" || -z "$RUNTIME" || -z "$INCLUDE" ]]; then
      echo "[libghostty-vt] Windows archive layout is unsupported" >&2
      exit 2
    fi
    finish "$LIBRARY" "$(dirname "$INCLUDE")" "$RUNTIME"
    ;;
  linux)
    if ! command -v zig >/dev/null 2>&1; then
      echo "[libghostty-vt] Linux has no prebuilt release; install Zig 0.17.x or set GHOSTTY_VT_LIB_DIR" >&2
      exit 2
    fi
    ZIG_VERSION="$(zig version)"
    case "$ZIG_VERSION" in
      0.17.*) ;;
      *)
        echo "[libghostty-vt] Zig 0.17.x is required, found ${ZIG_VERSION}" >&2
        exit 2
        ;;
    esac
    SOURCE="libghostty-vt-${VERSION}.tar.gz"
    DEPS="libghostty-vt-${VERSION}-deps.tar.gz"
    fetch "$SOURCE"
    fetch "$DEPS"
    verify_archive "$SOURCE"
    verify_archive "$DEPS"
    tar -xzf "$TMP/$SOURCE" -C "$TMP"
    tar -xzf "$TMP/$DEPS" -C "$TMP"
    SOURCE_DIR="$(find "$TMP" -maxdepth 1 -type d -name "libghostty-vt-${VERSION}" -print -quit)"
    DEPS_DIR="$(find "$TMP" -maxdepth 1 -type d -name "libghostty-vt-${VERSION}-deps" -print -quit)"
    if [[ -z "$SOURCE_DIR" || -z "$DEPS_DIR" ]]; then
      echo "[libghostty-vt] source/dependency archive layout is unsupported" >&2
      exit 2
    fi
    TARGET_ARGS=()
    if [[ -n "${NEXUS_LIBGHOSTTY_VT_TARGET:-}" ]]; then
      TARGET_ARGS+=("-Dtarget=$NEXUS_LIBGHOSTTY_VT_TARGET")
    fi
    (
      cd "$SOURCE_DIR"
      DESTDIR="$TMP/prefix" ZIG_GLOBAL_CACHE_DIR="$TMP/zig-cache" \
        zig build --prefix /usr --system "$DEPS_DIR" \
        -Doptimize=ReleaseFast -Dcpu=baseline -Dstrip=true "${TARGET_ARGS[@]}"
    )
    finish "$TMP/prefix/usr/lib/libghostty-vt.a" "$TMP/prefix/usr/include"
    ;;
esac
