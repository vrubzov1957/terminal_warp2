#!/usr/bin/env bash
# Build a runnable portable Nexus Terminal folder for Windows and zip it.
#
# Mirrors scripts/package-macos.sh: it only *consumes* prepared inputs, never generates
# repository state, and every preflight failure names the recipe that produces the missing
# input. The staged layout matches what the app resolves at runtime — the exe lives in
# `dist/Nexus Terminal/` and its payloads in `dist/Nexus Terminal/Resources/`, which is the
# `../Resources/...` root that crates/nexus-skills and crates/nexus-cactus-runtime probe from
# `env::current_exe()`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/toolchain.sh"
. "$ROOT/scripts/lib/package.sh"

APP_NAME="Nexus Terminal"
STAGE="$ROOT/dist/$APP_NAME"
RESOURCES="$STAGE/Resources"
EXE="$ROOT/target/release/nexus-terminal.exe"
ARCHIVE="$ROOT/dist/Nexus-Terminal-windows-portable.zip"

# Optional app features requested by the packager. Empty by default: the shipped product build has
# no mascot and no skills runtime, so their payloads must not appear in the folder either.
BUNDLE_FEATURE_ARGS=()
if [[ -n "${NEXUS_BUNDLE_EXTRA_FEATURES:-}" ]]; then
  BUNDLE_FEATURE_ARGS=(--features "$NEXUS_BUNDLE_EXTRA_FEATURES")
fi

case "$(uname -s 2>/dev/null || echo unknown)" in
  MINGW* | MSYS* | CYGWIN*) ;;
  *)
    echo "[package-windows] FAIL: Windows packaging must run on Windows (found $(uname -s))" >&2
    echo "[package-windows] Fix: run this on the Windows machine; use 'just package-macos' for .app." >&2
    exit 1
    ;;
esac

fail() {
  echo "[package-windows] FAIL: $1" >&2
  echo "[package-windows] Fix: $2" >&2
  exit 1
}

require_file() {
  [[ -s "$ROOT/$1" ]] || fail "required input '$1' is missing or empty" "$2"
}

require_dir() {
  [[ -d "$ROOT/$1" ]] || fail "required input directory '$1' is missing" "$2"
}

# Fail-fast preflight. Every failure names the recipe that produces the missing input.
if [[ -n "${CARGO_TARGET_DIR:-}" && "${CARGO_TARGET_DIR}" != "$ROOT/target" ]]; then
  fail "CARGO_TARGET_DIR='$CARGO_TARGET_DIR' redirects build artifacts away from \\$ROOT/target" \
    "unset CARGO_TARGET_DIR (e.g. remove its export from your shell profile) so the script can pick up target/release/nexus-terminal.exe"
fi
for size in 16 32 64 128 256; do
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

# Windows installs often expose `python` but not `python3`; both are the same interpreter for the
# stdlib-only icon and zip helpers. An explicit NEXUS_PYTHON always wins.
PYTHON="${NEXUS_PYTHON:-}"
if [[ -z "$PYTHON" ]]; then
  if command -v python3 >/dev/null 2>&1; then
    PYTHON=python3
  elif command -v python >/dev/null 2>&1; then
    PYTHON=python
  else
    fail "Python 3 is required to build the .ico and the zip" \
      "install Python 3 (or set NEXUS_PYTHON to its executable) and make sure it resolves"
  fi
fi
"$PYTHON" -c 'import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)' ||
  fail "the selected Python is older than 3.8: $PYTHON" "set NEXUS_PYTHON to a Python 3.8+ executable"

cd "$ROOT"
if ! "$ROOT/scripts/prepare-cactus-needle.sh"; then
  echo "[nexus-cactus] packaging without local command tips" >&2
fi

# Ship the Ghostty engine. Windows links the published DLL through its import library; the
# windows-gnu static archive cannot be linked by MSVC (LNK1143).
GHOSTTY_VT_DIR="$("$ROOT/scripts/prepare-libghostty-vt.sh")"
GHOSTTY_VT_DLL="$GHOSTTY_VT_DIR/bin/ghostty-vt.dll"
[[ -s "$GHOSTTY_VT_DLL" ]] ||
  fail "staged libghostty-vt is missing $GHOSTTY_VT_DLL" "run scripts/prepare-libghostty-vt.sh manually and inspect its output"
export NEXUS_LIBGHOSTTY_VT=1
export GHOSTTY_VT_LIB_DIR="$GHOSTTY_VT_DIR/lib"

# A previously packaged daemon or GUI can keep its own folder open, which makes the stage
# replacement fail on Windows. Stop only processes whose executable lives inside the stage; a
# daemon staged under %LOCALAPPDATA% is deliberately left alone.
stop_stage_processes() {
  [[ -d "$STAGE" ]] || return 0
  command -v powershell.exe >/dev/null 2>&1 || return 0
  command -v cygpath >/dev/null 2>&1 || return 0
  local stage_win
  stage_win="$(cygpath -w "$STAGE")"
  # Require the separator after the root: `Nexus Terminal` is a prefix of `Nexus Terminal-3`,
  # and a sibling stage must not be stopped.
  powershell.exe -NoProfile -NonInteractive -Command "
    \$root = '$stage_win';
    \$prefix = \$root.TrimEnd('\') + '\';
    Get-CimInstance Win32_Process |
      Where-Object { \$_.ExecutablePath -and \$_.ExecutablePath.StartsWith(\$prefix, [System.StringComparison]::OrdinalIgnoreCase) } |
      ForEach-Object {
        Write-Host ('[package] stopping ' + \$_.ExecutablePath + ' (' + \$_.ProcessId + ')');
        Stop-Process -Id \$_.ProcessId -Force -ErrorAction SilentlyContinue
      }
  " >&2 || true
  sleep 1
}

# The release build is where GPUI compiles its HLSL shaders, which needs the Windows SDK's
# fxc.exe. toolchain.sh discovers it (GPUI only probes one hardcoded SDK version).
# Stamp the About screen with the moment this package was assembled (see package-macos.sh).
export NEXUS_BUILD_TIMESTAMP="${NEXUS_BUILD_TIMESTAMP:-$(date -u '+%Y-%m-%d %H:%M UTC')}"
export NEXUS_BUILD_FORM="${NEXUS_BUILD_FORM:-Windows portable folder}"
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-app --release --features vt-ghostty ${BUNDLE_FEATURE_ARGS[@]+"${BUNDLE_FEATURE_ARGS[@]}"}
[[ -s "$EXE" ]] || fail "release build did not produce $EXE" "inspect the cargo output above"
# The GUI is only a view over daemon-owned panes: the portable folder must carry the daemon and
# the thin CLI as well as the app. The daemon uses the same Ghostty DLL as the app.
DAEMON="$ROOT/target/release/nexus-daemon.exe"
CLI="$ROOT/target/release/nexus.exe"
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-daemon --release --features vt-ghostty
"$ROOT/scripts/cargo-nexus.sh" build --locked -p nexus-cli --release
[[ -s "$DAEMON" ]] || fail "release build did not produce $DAEMON" "inspect the cargo output above"
[[ -s "$CLI" ]] || fail "release build did not produce $CLI" "inspect the cargo output above"

stop_stage_processes
reset_stage "$STAGE"
mkdir -p "$RESOURCES" "$STAGE/licenses"
cp "$EXE" "$STAGE/nexus-terminal.exe"
cp "$DAEMON" "$STAGE/nexus-daemon.exe"
cp "$CLI" "$STAGE/nexus.exe"
cp "$GHOSTTY_VT_DLL" "$STAGE/ghostty-vt.dll"

# Bundle payloads. Themes and shell-integration are always part of the product. Skills and mascot
# are opt-in features; their payloads are staged only when the same feature is compiled in, so the
# folder never advertises a catalog the binary cannot load.
cp -R assets/themes "$RESOURCES/themes"
cp -R assets/shell-integration "$RESOURCES/shell-integration"
cp -R assets/completions "$RESOURCES/completions"
for feature in skills mascot; do
  if bundle_feature_enabled "$feature"; then
    cp -R "assets/$feature" "$RESOURCES/$feature"
  fi
done
# Remote installs from Windows use the same static x86_64 helper as the macOS app.
stage_linux_helper "$RESOURCES/linux"

# Local command tips are progressive enhancement: if the pinned Cactus/Needle artifacts were
# prepared, bundle them; otherwise the app stays fully usable and logs that the optional
# backend is unavailable.
if bundle_feature_enabled cactus; then
  if [[ -d assets/models/needle-cq4 ]]; then
    mkdir -p "$RESOURCES/models"
    cp -R assets/models/needle-cq4 "$RESOURCES/models/needle-cq4"
  else
    echo "Warning: Needle CQ4 model not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
  if [[ -d assets/cactus/windows ]]; then
    mkdir -p "$RESOURCES/cactus"
    cp -R assets/cactus/windows/. "$RESOURCES/cactus/"
  else
    echo "Warning: Cactus Windows runtime not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
fi

cp third_party/cactus/LICENSE-CACTUS "$STAGE/licenses/Cactus-Engine-LICENSE.txt"
cp third_party/needle/LICENSE-NEEDLE "$STAGE/licenses/Needle-LICENSE.txt"
# The GPL requires the licence text to travel with every binary distribution, and
# Apache-2.0 dependencies require their licence text as well. Keep the project notice
# beside them so a recipient of the staged folder has the complete position.
cp "$ROOT/LICENSE" "$STAGE/licenses/GPL-3.0.txt"
cp "$ROOT/THIRD_PARTY_NOTICES" "$STAGE/licenses/THIRD_PARTY_NOTICES.txt"
cp "$ROOT/LICENSES/Apache-2.0.txt" "$STAGE/licenses/Apache-2.0.txt"

# Windows takes a .ico, the repository only tracks PNG/ICNS. Build a multi-size icon from the
# same deterministic sources using only the Python standard library (PNG payloads inside an ICO
# container are understood by every Windows version this app targets). It is placed next to the
# exe for shortcuts/taskbar pinning; the icon is not compiled into the PE image.
"$PYTHON" - "$STAGE/nexus-terminal.ico" <<'PY'
import struct
import sys
from pathlib import Path

target = Path(sys.argv[1])
source_dir = target.parent.parent.parent / "assets" / "icons"
sizes = (16, 32, 64, 128, 256)
images = []
for size in sizes:
    data = (source_dir / f"nexus-terminal-{size}.png").read_bytes()
    images.append((size, data))

out = bytearray(struct.pack("<HHH", 0, 1, len(images)))
offset = 6 + 16 * len(images)
for size, data in images:
    out += struct.pack(
        "<BBBBHHII", 0 if size >= 256 else size, 0 if size >= 256 else size, 0, 0, 1, 32, len(data), offset
    )
    offset += len(data)
for _size, data in images:
    out += data
target.write_bytes(bytes(out))
PY

cat > "$STAGE/README.txt" <<'TXT'
Nexus Terminal — portable Windows build
========================================

Run
---
Double-click nexus-terminal.exe, or launch it from PowerShell:

    .\nexus-terminal.exe

This build runs daemon-backed sessions on Windows. nexus-terminal.exe starts nexus-daemon.exe
automatically; the daemon owns the PTYs, layout and scrollback, and the window is only a client.
Closing the window leaves running commands alive, and launching the application again reattaches
to them. The daemon stops itself 15 seconds after the last client leaves when no pane is still
running.

The local transport is an AF_UNIX socket in the per-user %TEMP% directory (ADR-0064), not a named
pipe. That keeps the same nonblocking accept, read/write timeout, handle cloning and shutdown
semantics as the Unix socket, so the daemon protocol has one implementation instead of two.

Requirements: Windows 11 x64. The documented product baseline is Windows 11 25H2
(build 26200) or newer; this build was validated on Windows 11 22H2, build 22621, and
local shells run there too. The terminal backend needs ConPTY, which exists since
Windows 10 1809, and the daemon transport needs AF_UNIX, which exists since Windows 10
1803, so both work there even though that release is not a supported target. No Visual
C++ runtime is required: the release build links the static MSVC runtime.

Local shells: Nexus launches an installed PowerShell 7 (pwsh.exe), then Windows
PowerShell 5.1, then cmd.exe, each in a Windows Job Object so closing a pane takes its
whole process tree with it. Closing the application window only detaches the client; the
daemon and its live panes keep running. PowerShell 7.6 LTS with PSReadLine 2.4.5 is only
needed for the enhanced composer, which this build does not ship yet. conpty.dll and
OpenConsole.exe are deliberately not bundled: the ConPTY API is resolved from the system
kernel32.dll only.

Where things live
-----------------
Settings, session history and logs are kept per user, outside this folder, under the
standard app-data locations (%APPDATA%\nexus\NexusTerminal and
%LOCALAPPDATA%\nexus\NexusTerminal), so you can delete or move this folder at any time.
Set NEXUS_DATA_DIR, NEXUS_CONFIG_DIR and NEXUS_CACHE_DIR to relocate them explicitly.

Layout
------
  nexus-terminal.exe        the application
  nexus-daemon.exe          the background PTY/layout owner (started automatically)
  nexus.exe                 the CLI client (the daemon adds this folder to each shell PATH)
  ghostty-vt.dll            libghostty-vt runtime (required next to the exes)
  Resources/skills          optional skill catalog (only with the `skills` feature)
  Resources/themes          themes
  Resources/shell-integration  shell integration scripts
  Resources/completions    command completion dictionaries
  Resources/mascot          optional mascot frames (only with the `mascot` feature)
  Resources/models          optional command-tip model (only with the `cactus` feature)
  Resources/cactus          optional Cactus runtime (only with the `cactus` feature)
  Resources/linux/x86_64/nexus-daemon  static helper uploaded by `nexus server install`
  licenses/                 third-party licenses
  nexus-terminal.ico        icon for shortcuts and taskbar pinning

CLI
---
`nexus.exe` is a thin client of the same daemon, so it can drive sessions while the GUI is
closed and starts the daemon on demand. From a normal cmd or PowerShell window, use the full
path or add this folder to PATH:

    .\nexus.exe status
    .\nexus.exe ls
    .\nexus.exe new work
    .\nexus.exe split
    .\nexus.exe capture <pane>
    .\nexus.exe send <pane> "make test"
    .\nexus.exe server stop

The daemon adds this folder to the PATH of every pane, so `nexus` works inside a terminal too.

This is an unsigned build, so Windows SmartScreen may warn on first launch.
TXT

# No `zip` binary is guaranteed on Windows and Compress-Archive cannot produce deterministic
# output; the standard library is available everywhere this repository already runs Python.
rm -f "$ARCHIVE"
"$PYTHON" - "$STAGE" "$ARCHIVE" "$APP_NAME" <<'PY'
import sys
import zipfile
from pathlib import Path

stage, archive, folder = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
    for path in sorted(stage.rglob("*")):
        if path.is_file():
            zf.write(path, f"{folder}/{path.relative_to(stage).as_posix()}")
PY

"$PYTHON" "$ROOT/scripts/verify-package.py" windows "$STAGE" --archive "$ARCHIVE" \
  --features "${NEXUS_BUNDLE_EXTRA_FEATURES:-}"
echo "Created dist/$APP_NAME/ (runnable folder)"
echo "Created dist/$(basename "$ARCHIVE")"
