#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/package.sh"
APP_NAME="Nexus Terminal"
BUNDLE="$ROOT/dist/$APP_NAME.app"
CONTENTS="$BUNDLE/Contents"

# Optional app features; see scripts/lib/package.sh. Off by default so their payloads are not
# staged unless the binary actually compiles them in.
BUNDLE_FEATURE_ARGS=()
if [[ -n "${NEXUS_BUNDLE_EXTRA_FEATURES:-}" ]]; then
  BUNDLE_FEATURE_ARGS=(--features "$NEXUS_BUNDLE_EXTRA_FEATURES")
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "[package-macos] FAIL: macOS packaging must run on macOS (found $(uname -s))" >&2
  echo "[package-macos] Fix: run on a Mac with Xcode command-line tools installed." >&2
  exit 1
fi

fail() {
  echo "[package-macos] FAIL: $1" >&2
  echo "[package-macos] Fix: $2" >&2
  exit 1
}

require_file() {
  [[ -s "$ROOT/$1" ]] || fail "required input '$1' is missing or empty" "$2"
}

require_dir() {
  [[ -d "$ROOT/$1" ]] || fail "required input directory '$1' is missing" "$2"
}

# Fail-fast preflight. Packaging only consumes prepared inputs; it never
# generates repository state. Every failure names the recipe that produces it.
if [[ -n "${CARGO_TARGET_DIR:-}" && "${CARGO_TARGET_DIR}" != "$ROOT/target" ]]; then
  fail "CARGO_TARGET_DIR='$CARGO_TARGET_DIR' redirects build artifacts away from \$ROOT/target" \
    "unset CARGO_TARGET_DIR (e.g. remove its export from ~/.zshrc) so the bundle can pick up target/release/nexus-terminal"
fi
require_file "assets/icons/NexusTerminal.icns" \
  "app icon is a generated artifact; regenerate with \`just icons\` (or \`make icons\`)"
for asset in assets/themes assets/shell-integration assets/completions; do
  require_dir "$asset" "tracked bundle asset is missing; restore with \`git restore $asset\`"
done
for feature in skills mascot; do
  if bundle_feature_enabled "$feature"; then
    require_dir "assets/$feature" \
      "the $feature feature is enabled but its payload is missing; restore with \`git restore assets/$feature\`"
  fi
done
require_file "packaging/macos/Info.plist" \
  "tracked bundle metadata is missing; restore with \`git restore packaging/macos/Info.plist\`"
require_file "third_party/cactus/LICENSE-CACTUS" \
  "tracked license file is missing; restore with \`git restore third_party/cactus/LICENSE-CACTUS\`"
require_file "third_party/needle/LICENSE-NEEDLE" \
  "tracked license file is missing; restore with \`git restore third_party/needle/LICENSE-NEEDLE\`"
command -v python3 >/dev/null 2>&1 ||
  fail "python3 is required for the post-package verifier" "install Python 3 and make sure 'python3' resolves"

cd "$ROOT"
# The Cactus/Needle runtime is only relevant when the `cactus` feature is compiled in. The
# default package has it off, so do not probe, prompt for a license, or acquire anything.
# When it is enabled, packaging stays non-interactive: the helper prints the explicit setup
# command and the build continues without local command tips.
if bundle_feature_enabled cactus; then
  if ! NEXUS_CACTUS_NONINTERACTIVE=1 "$ROOT/scripts/prepare-cactus-needle.sh" < /dev/null; then
    echo "[nexus-cactus] packaging without local command tips" >&2
  fi
fi
# Ship the Ghostty engine: stage the signed universal xcframework and compile the feature so
# `default_vt_engine()` selects Ghostty. The alacritty path stays compiled as the fallback.
export NEXUS_LIBGHOSTTY_VT=1
# Stamp the About screen with the moment this package was assembled. The build script also
# derives the commit from the checkout; the timestamp and the package form cannot come from
# the sources because a reused target directory would keep an older compilation time.
export NEXUS_BUILD_TIMESTAMP="${NEXUS_BUILD_TIMESTAMP:-$(date -u '+%Y-%m-%d %H:%M UTC')}"
export NEXUS_BUILD_FORM="${NEXUS_BUILD_FORM:-macOS app bundle}"
"$ROOT/scripts/cargo-nexus.sh" build -p nexus-app --release --features vt-ghostty ${BUNDLE_FEATURE_ARGS[@]+"${BUNDLE_FEATURE_ARGS[@]}"}
"$ROOT/scripts/cargo-nexus.sh" build -p nexus-daemon --release --features vt-ghostty
# The CLI is a thin client of the daemon; it ships in both bundle locations: next to the GUI (for
# the stable ~/.local/bin symlink) and next to the daemon (NEXUS_BIN_DIR/PATH inside panes).
"$ROOT/scripts/cargo-nexus.sh" build -p nexus-cli --release

reset_stage "$BUNDLE"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp target/release/nexus-terminal "$CONTENTS/MacOS/nexus-terminal"
# The GUI looks for `nexus-daemon` next to its own executable, so the daemon ships inside
# Contents/MacOS. It is a separate process and must be signed with the bundle.
cp target/release/nexus-daemon "$CONTENTS/MacOS/nexus-daemon"
cp target/release/nexus "$CONTENTS/MacOS/nexus"
# The daemon is bootstrapped by a separate app bundle. macOS background-task permission is
# keyed by the submitting app: a job submitted by the GUI is torn down when the GUI quits, while
# `Nexus Server.app` has its own identity and survives exactly like Rex's server app.
SERVER_APP="$CONTENTS/Resources/Nexus Server.app"
mkdir -p "$SERVER_APP/Contents/MacOS"
cp target/release/nexus-daemon "$SERVER_APP/Contents/MacOS/nexus-daemon"
cp target/release/nexus "$SERVER_APP/Contents/MacOS/nexus"
cp packaging/macos/NexusServer-Info.plist "$SERVER_APP/Contents/Info.plist"
cp packaging/macos/Info.plist "$CONTENTS/Info.plist"
python3 "$ROOT/scripts/stamp-bundle-version.py" \
  "$SERVER_APP/Contents/Info.plist" "$CONTENTS/Info.plist"
cp assets/icons/NexusTerminal.icns "$CONTENTS/Resources/NexusTerminal.icns"
cp -R assets/themes "$CONTENTS/Resources/themes"
cp -R assets/shell-integration "$CONTENTS/Resources/shell-integration"
cp -R assets/completions "$CONTENTS/Resources/completions"
for feature in skills mascot; do
  if bundle_feature_enabled "$feature"; then
    cp -R "assets/$feature" "$CONTENTS/Resources/$feature"
  fi
done

# The Linux helper is what `nexus server install ssh://...` uploads. The shared helper uses a
# prebuilt dist/linux-helper (release jobs download it) or builds the x86_64 musl artifact.
stage_linux_helper "$CONTENTS/Resources/linux"

# Local command tips are progressive enhancement. If the pinned Cactus/Needle
# artifacts were prepared, bundle them; otherwise the app remains fully usable
# and logs that the optional backend is unavailable.
if bundle_feature_enabled cactus; then
  if [[ -d assets/models/needle-cq4 ]]; then
    mkdir -p "$CONTENTS/Resources/models"
    cp -R assets/models/needle-cq4 "$CONTENTS/Resources/models/needle-cq4"
  else
    echo "Warning: Needle CQ4 model not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
  if [[ -d assets/cactus/macos ]]; then
    mkdir -p "$CONTENTS/Resources/cactus"
    cp -R assets/cactus/macos/. "$CONTENTS/Resources/cactus/"
  else
    echo "Warning: Cactus macOS runtime not staged; local command tips will gracefully remain unavailable" >&2
    echo "         optional fix: make setup-cactus" >&2
  fi
fi
mkdir -p "$CONTENTS/Resources/licenses"
cp third_party/cactus/LICENSE-CACTUS "$CONTENTS/Resources/licenses/Cactus-Engine-LICENSE.txt"
cp third_party/needle/LICENSE-NEEDLE "$CONTENTS/Resources/licenses/Needle-LICENSE.txt"
# The GPL requires the licence text to travel with every binary distribution, and
# Apache-2.0 dependencies require their licence text as well. Keep the project notice
# beside them so a recipient of the signed bundle has the complete position.
cp "$ROOT/LICENSE" "$CONTENTS/Resources/licenses/GPL-3.0.txt"
cp "$ROOT/THIRD_PARTY_NOTICES" "$CONTENTS/Resources/licenses/THIRD_PARTY_NOTICES.txt"
cp "$ROOT/LICENSES/Apache-2.0.txt" "$CONTENTS/Resources/licenses/Apache-2.0.txt"

codesign --force --sign - "$CONTENTS/MacOS/nexus-daemon"
codesign --force --sign - "$CONTENTS/MacOS/nexus"
codesign --force --sign - "$SERVER_APP/Contents/MacOS/nexus-daemon"
codesign --force --sign - "$SERVER_APP/Contents/MacOS/nexus"
codesign --force --sign - "$SERVER_APP"
codesign --force --deep --sign - "$BUNDLE"
mkdir -p dist

codesign --verify --deep --strict "$BUNDLE"
ditto -c -k --sequesterRsrc --keepParent "$BUNDLE" "dist/Nexus-Terminal-macos-unsigned.zip"
python3 "$ROOT/scripts/verify-package.py" macos "$BUNDLE" \
  --archive "dist/Nexus-Terminal-macos-unsigned.zip" \
  --features "${NEXUS_BUNDLE_EXTRA_FEATURES:-}"
echo "Created dist/Nexus-Terminal-macos-unsigned.zip"
