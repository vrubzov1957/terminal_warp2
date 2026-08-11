#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Nexus Terminal"
BUNDLE="$ROOT/dist/$APP_NAME.app"
CONTENTS="$BUNDLE/Contents"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "macOS packaging must run on macOS" >&2
  exit 1
fi

cd "$ROOT"
if ! "$ROOT/scripts/prepare-cactus-needle.sh"; then
  echo "[nexus-cactus] packaging without local command tips" >&2
fi
python3 scripts/generate-icons.py
"$ROOT/scripts/cargo-nexus.sh" build -p nexus-app --release

rm -rf "$BUNDLE"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp target/release/nexus-terminal "$CONTENTS/MacOS/nexus-terminal"
cp packaging/macos/Info.plist "$CONTENTS/Info.plist"
cp assets/icons/NexusTerminal.icns "$CONTENTS/Resources/NexusTerminal.icns"
cp -R assets/themes "$CONTENTS/Resources/themes"
cp -R assets/shell-integration "$CONTENTS/Resources/shell-integration"
cp -R assets/skills "$CONTENTS/Resources/skills"

# Local command tips are progressive enhancement. If the pinned Cactus/Needle
# artifacts were prepared, bundle them; otherwise the app remains fully usable
# and logs that the optional backend is unavailable.
if [[ -d assets/models/needle-cq4 ]]; then
  mkdir -p "$CONTENTS/Resources/models"
  cp -R assets/models/needle-cq4 "$CONTENTS/Resources/models/needle-cq4"
else
  echo "Warning: Needle CQ4 model not staged; run scripts/setup-cactus-needle.sh for local command tips" >&2
fi
if [[ -d assets/cactus/macos ]]; then
  mkdir -p "$CONTENTS/Resources/cactus"
  cp -R assets/cactus/macos/. "$CONTENTS/Resources/cactus/"
else
  echo "Warning: Cactus macOS runtime not staged; local command tips will gracefully remain unavailable" >&2
fi
mkdir -p "$CONTENTS/Resources/licenses"
cp third_party/cactus/LICENSE-CACTUS "$CONTENTS/Resources/licenses/Cactus-Engine-LICENSE.txt"
cp third_party/needle/LICENSE-NEEDLE "$CONTENTS/Resources/licenses/Needle-LICENSE.txt"

codesign --force --deep --sign - "$BUNDLE"
mkdir -p dist

ditto -c -k --sequesterRsrc --keepParent "$BUNDLE" "dist/Nexus-Terminal-macos-unsigned.zip"
echo "Created dist/Nexus-Terminal-macos-unsigned.zip"

