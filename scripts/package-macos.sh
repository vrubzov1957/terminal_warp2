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
python3 scripts/generate-icons.py
cargo build -p nexus-app --release

rm -rf "$BUNDLE"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp target/release/nexus-terminal "$CONTENTS/MacOS/nexus-terminal"
cp packaging/macos/Info.plist "$CONTENTS/Info.plist"
cp assets/icons/NexusTerminal.icns "$CONTENTS/Resources/NexusTerminal.icns"
cp -R assets/themes "$CONTENTS/Resources/themes"
cp -R assets/shell-integration "$CONTENTS/Resources/shell-integration"
cp -R assets/skills "$CONTENTS/Resources/skills"

codesign --force --deep --sign - "$BUNDLE"
mkdir -p dist

ditto -c -k --sequesterRsrc --keepParent "$BUNDLE" "dist/Nexus-Terminal-macos-unsigned.zip"
echo "Created dist/Nexus-Terminal-macos-unsigned.zip"

