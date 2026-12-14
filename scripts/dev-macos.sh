#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! "$ROOT/scripts/prepare-cactus-needle.sh"; then
  echo "[nexus-cactus] continuing dev bundle without local command tips" >&2
fi

# Anchor new shells to the repository even when the .app binary is launched
# from Finder or another process with an unrelated working directory.
export NEXUS_INITIAL_CWD="${NEXUS_INITIAL_CWD:-$ROOT}"

if [[ "$(uname -s)" != "Darwin" ]]; then
  exec "$ROOT/scripts/cargo-nexus.sh" run -p nexus-app
fi

APP_NAME="Nexus Terminal"
BUNDLE="$ROOT/target/dev/$APP_NAME.app"
CONTENTS="$BUNDLE/Contents"

"$ROOT/scripts/cargo-nexus.sh" build -p nexus-app
# Icons are committed artifacts; regenerate only when absent (auxiliary tooling in tools/icons).
if [[ ! -s assets/icons/NexusTerminal.icns ]]; then
  echo "[nexus-dev] app icon missing; regenerating via tools/icons" >&2
  uv run --project tools/icons python tools/icons/generate_icons.py >/dev/null
fi

rm -rf "$BUNDLE"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp target/debug/nexus-terminal "$CONTENTS/MacOS/nexus-terminal"
cp packaging/macos/Info.plist "$CONTENTS/Info.plist"
python3 "$ROOT/scripts/stamp-bundle-version.py" "$CONTENTS/Info.plist"
cp assets/icons/NexusTerminal.icns "$CONTENTS/Resources/NexusTerminal.icns"
cp -R assets/themes "$CONTENTS/Resources/themes"
cp -R assets/shell-integration "$CONTENTS/Resources/shell-integration"
if [[ -d assets/models/needle-cq4 ]]; then
  mkdir -p "$CONTENTS/Resources/models"
  cp -R assets/models/needle-cq4 "$CONTENTS/Resources/models/needle-cq4"
fi
if [[ -d assets/cactus/macos ]]; then
  mkdir -p "$CONTENTS/Resources/cactus"
  cp -R assets/cactus/macos/. "$CONTENTS/Resources/cactus/"
fi
mkdir -p "$CONTENTS/Resources/licenses"
cp third_party/cactus/LICENSE-CACTUS "$CONTENTS/Resources/licenses/Cactus-Engine-LICENSE.txt"
cp third_party/needle/LICENSE-NEEDLE "$CONTENTS/Resources/licenses/Needle-LICENSE.txt"
cp "$ROOT/LICENSE" "$CONTENTS/Resources/licenses/GPL-3.0.txt"
cp "$ROOT/THIRD_PARTY_NOTICES" "$CONTENTS/Resources/licenses/THIRD_PARTY_NOTICES.txt"
cp "$ROOT/LICENSES/Apache-2.0.txt" "$CONTENTS/Resources/licenses/Apache-2.0.txt"

# Ad-hoc signing keeps the local development bundle internally coherent without
# introducing a developer certificate requirement.
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$BUNDLE" >/dev/null
fi

export RUST_LOG="${RUST_LOG:-nexus=info}"
exec "$CONTENTS/MacOS/nexus-terminal"
