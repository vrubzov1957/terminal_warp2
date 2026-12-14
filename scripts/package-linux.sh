#!/usr/bin/env bash
# Build a runnable portable Nexus Terminal folder for Linux and archive it.
#
# Mirrors scripts/package-windows.sh: it only *consumes* prepared inputs, never generates
# repository state. The staged layout matches what the app resolves at runtime: the executable
# lives in `dist/Nexus Terminal-linux-<arch>/` and its payloads in `Resources/`, which the
# skills/model probes and the remote-helper resolver look for next to the executable.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
. "$ROOT/scripts/lib/package.sh"

ARCH="$(uname -m 2>/dev/null || echo unknown)"
case "$ARCH" in
  x86_64 | amd64) ARCH="x86_64" ;;
  aarch64 | arm64) ARCH="aarch64" ;;
  *)
    echo "[package-linux] FAIL: unsupported Linux architecture: $ARCH" >&2
    exit 1
    ;;
esac
APP_NAME="Nexus Terminal-linux-$ARCH"
STAGE="$ROOT/dist/$APP_NAME"
RESOURCES="$STAGE/Resources"
ARCHIVE="$ROOT/dist/Nexus-Terminal-linux-$ARCH.tar.gz"

# Optional app features; see scripts/lib/package.sh. Off by default so their payloads are not
# staged unless the binary actually compiles them in.
BUNDLE_FEATURE_ARGS=()
if [[ -n "${NEXUS_BUNDLE_EXTRA_FEATURES:-}" ]]; then
  BUNDLE_FEATURE_ARGS=(--features "$NEXUS_BUNDLE_EXTRA_FEATURES")
fi

if [[ "$(uname -s 2>/dev/null || echo unknown)" != "Linux" ]]; then
  echo "[package-linux] FAIL: Linux packaging must run on Linux (found $(uname -s))" >&2
  echo "[package-linux] Fix: run this on the Linux machine; use 'just package-macos' or 'just package-windows'." >&2
  exit 1
fi

fail() {
  echo "[package-linux] FAIL: $1" >&2
  echo "[package-linux] Fix: $2" >&2
  exit 1
}

require_file() {
  [[ -s "$ROOT/$1" ]] || fail "required input '$1' is missing or empty" "$2"
}

require_dir() {
  [[ -d "$ROOT/$1" ]] || fail "required input directory '$1' is missing" "$2"
}

if [[ -n "${CARGO_TARGET_DIR:-}" && "${CARGO_TARGET_DIR}" != "$ROOT/target" ]]; then
  fail "CARGO_TARGET_DIR='$CARGO_TARGET_DIR' redirects build artifacts away from \$ROOT/target" \
    "unset CARGO_TARGET_DIR so the script can pick up target/release"
fi
for size in 16 32 64 128 256 512; do
  require_file "assets/icons/nexus-terminal-$size.png" \
    "app icon sources are generated artifacts; regenerate with \`just icons\`"
done
for asset in assets/themes assets/shell-integration assets/completions; do
  require_dir "$asset" "tracked bundle asset is missing; restore with \`git restore $asset\`"
done
for feature in skills mascot; do
  if bundle_feature_enabled "$feature"; then
    require_dir "assets/$feature" \
      "the $feature feature is enabled but its payload is missing; restore with \`git restore assets/$feature\`"
  fi
done
require_file "third_party/cactus/LICENSE-CACTUS" \
  "tracked license file is missing; restore with \`git restore third_party/cactus/LICENSE-CACTUS\`"
require_file "third_party/needle/LICENSE-NEEDLE" \
  "tracked license file is missing; restore with \`git restore third_party/needle/LICENSE-NEEDLE\`"
command -v python3 >/dev/null 2>&1 ||
  fail "python3 is required for the archive and the post-package verifier" "install Python 3"

cd "$ROOT"
if ! "$ROOT/scripts/prepare-cactus-needle.sh"; then
  echo "[nexus-cactus] packaging without local command tips" >&2
fi

# Linux has no prebuilt libghostty-vt release; the prepare script builds a static archive with
# Zig. The app and the daemon both link it, so no runtime .so is shipped.
GHOSTTY_VT_DIR="$("$ROOT/scripts/prepare-libghostty-vt.sh")"
[[ -s "$GHOSTTY_VT_DIR/lib/libghostty-vt.a" ]] ||
  fail "staged libghostty-vt is missing $GHOSTTY_VT_DIR/lib/libghostty-vt.a" \
    "run scripts/prepare-libghostty-vt.sh manually and inspect its output"
export NEXUS_LIBGHOSTTY_VT=1
export GHOSTTY_VT_LIB_DIR="$GHOSTTY_VT_DIR/lib"

# Stamp the About screen with the moment this package was assembled (see package-macos.sh).
export NEXUS_BUILD_TIMESTAMP="${NEXUS_BUILD_TIMESTAMP:-$(date -u '+%Y-%m-%d %H:%M UTC')}"
export NEXUS_BUILD_FORM="${NEXUS_BUILD_FORM:-Linux portable folder}"
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-app --release --features vt-ghostty ${BUNDLE_FEATURE_ARGS[@]+"${BUNDLE_FEATURE_ARGS[@]}"}
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-daemon --release --features vt-ghostty
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-cli --release

EXE="$ROOT/target/release/nexus-terminal"
DAEMON="$ROOT/target/release/nexus-daemon"
CLI="$ROOT/target/release/nexus"
for binary in "$EXE" "$DAEMON" "$CLI"; do
  [[ -s "$binary" ]] || fail "release build did not produce $binary" "inspect the cargo output above"
done

reset_stage "$STAGE"
mkdir -p "$RESOURCES" "$STAGE/licenses" \
  "$STAGE/share/applications" "$STAGE/share/icons/hicolor/256x256/apps"
cp "$EXE" "$STAGE/nexus-terminal"
cp "$DAEMON" "$STAGE/nexus-daemon"
cp "$CLI" "$STAGE/nexus"
chmod 755 "$STAGE/nexus-terminal" "$STAGE/nexus-daemon" "$STAGE/nexus"

cp -R assets/themes "$RESOURCES/themes"
cp -R assets/shell-integration "$RESOURCES/shell-integration"
cp -R assets/completions "$RESOURCES/completions"
for feature in skills mascot; do
  if bundle_feature_enabled "$feature"; then
    cp -R "assets/$feature" "$RESOURCES/$feature"
  fi
done

if bundle_feature_enabled cactus; then
  if [[ -d assets/models/needle-cq4 ]]; then
    mkdir -p "$RESOURCES/models"
    cp -R assets/models/needle-cq4 "$RESOURCES/models/needle-cq4"
  else
    echo "Warning: Needle CQ4 model not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
  if [[ -d assets/cactus/linux ]]; then
    mkdir -p "$RESOURCES/cactus"
    cp -R assets/cactus/linux/. "$RESOURCES/cactus/"
  else
    echo "Warning: Cactus Linux runtime not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
fi

stage_linux_helper "$RESOURCES/linux"
cp third_party/cactus/LICENSE-CACTUS "$STAGE/licenses/Cactus-Engine-LICENSE.txt"
cp third_party/needle/LICENSE-NEEDLE "$STAGE/licenses/Needle-LICENSE.txt"
# The GPL requires the licence text to travel with every binary distribution, and
# Apache-2.0 dependencies require their licence text as well. Keep the project notice
# beside them so a recipient of the staged folder has the complete position.
cp "$ROOT/LICENSE" "$STAGE/licenses/GPL-3.0.txt"
cp "$ROOT/THIRD_PARTY_NOTICES" "$STAGE/licenses/THIRD_PARTY_NOTICES.txt"
cp "$ROOT/LICENSES/Apache-2.0.txt" "$STAGE/licenses/Apache-2.0.txt"
cp assets/icons/nexus-terminal-256.png \
  "$STAGE/share/icons/hicolor/256x256/apps/nexus-terminal.png"

cat > "$STAGE/share/applications/nexus-terminal.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Nexus Terminal
Comment=Daemon-backed terminal
Exec=nexus-terminal %F
Icon=nexus-terminal
Terminal=false
Categories=System;TerminalEmulator;
StartupNotify=true
DESKTOP

cat > "$STAGE/README.txt" <<'TXT'
Nexus Terminal — portable Linux build
=====================================

Run
---
    ./nexus-terminal

The daemon (`nexus-daemon`) and CLI (`nexus`) are in the same directory. The application starts
the daemon automatically; the daemon prepends this folder to PATH inside every pane, so `nexus`
works in a shell immediately.

    ./nexus version
    ./nexus new work
    ./nexus split

Requirements
------------
A 64-bit Linux desktop with X11 or Wayland. The binary links the system fontconfig, freetype,
Wayland/XKB and XCB libraries used by GPUI; packages such as `libfontconfig1`, `libfreetype6`,
`libwayland-client0`, `libxkbcommon0` and `libxcb1` cover the usual distributions. The Ghostty VT
engine is linked statically, so there is no extra runtime library to install.

Remote hosts
------------
`Resources/linux/x86_64/nexus-daemon` is the static helper uploaded by:

    ./nexus server install ssh://user@host

Layout
------
  nexus-terminal            the application
  nexus-daemon              background PTY/layout owner (started automatically)
  nexus                     CLI client
  Resources/themes          themes
  Resources/shell-integration  shell integration scripts
  Resources/completions    command completion dictionaries
  Resources/skills          optional skill catalog (only with the `skills` feature)
  Resources/mascot          optional mascot frames (only with the `mascot` feature)
  Resources/models          optional command-tip model (only with the `cactus` feature)
  Resources/cactus          optional Cactus runtime (only with the `cactus` feature)
  Resources/linux/x86_64/nexus-daemon  static helper for remote installs
  share/                    desktop entry and icon
  licenses/                 third-party licenses

Settings, session history and logs are kept per user under the standard XDG locations, outside
this folder. This is an unsigned build.
TXT

rm -f "$ARCHIVE"
tar -czf "$ARCHIVE" -C "$ROOT/dist" "$APP_NAME"
python3 "$ROOT/scripts/verify-package.py" linux "$STAGE" --archive "$ARCHIVE" \
  --features "${NEXUS_BUNDLE_EXTRA_FEATURES:-}"
echo "Created dist/$APP_NAME/ (runnable folder)"
echo "Created dist/$(basename "$ARCHIVE")"
