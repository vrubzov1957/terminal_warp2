#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# Anchor new shells to the repository even when the .app binary is launched
# from Finder or another process with an unrelated working directory.
export NEXUS_INITIAL_CWD="${NEXUS_INITIAL_CWD:-$ROOT}"

if [[ "$(uname -s)" != "Darwin" ]]; then
  exec cargo run -p nexus-app
fi

APP_NAME="Nexus Terminal"
BUNDLE="$ROOT/target/dev/$APP_NAME.app"
CONTENTS="$BUNDLE/Contents"

cargo build -p nexus-app
python3 scripts/generate-icons.py >/dev/null

rm -rf "$BUNDLE"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp target/debug/nexus-terminal "$CONTENTS/MacOS/nexus-terminal"
cp packaging/macos/Info.plist "$CONTENTS/Info.plist"
cp assets/icons/NexusTerminal.icns "$CONTENTS/Resources/NexusTerminal.icns"
cp -R assets/themes "$CONTENTS/Resources/themes"
cp -R assets/shell-integration "$CONTENTS/Resources/shell-integration"

# Ad-hoc signing keeps the local development bundle internally coherent without
# introducing a developer certificate requirement.
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$BUNDLE" >/dev/null
fi

export RUST_LOG="${RUST_LOG:-nexus=info}"
exec "$CONTENTS/MacOS/nexus-terminal"
