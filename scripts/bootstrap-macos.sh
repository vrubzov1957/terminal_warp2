#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "bootstrap-macos.sh must run on macOS" >&2
  exit 1
fi

command -v xcode-select >/dev/null || {
  echo "Xcode command-line tools are required" >&2
  exit 1
}

if ! xcode-select -p >/dev/null 2>&1; then
  echo "Install Xcode command-line tools with: xcode-select --install" >&2
  exit 1
fi

if ! command -v rustup >/dev/null 2>&1; then
  echo "rustup is required. Install it from rustup.rs or with Homebrew." >&2
  exit 1
fi

rustup toolchain install 1.97.1 --profile minimal --component rustfmt,clippy
rustup override set 1.97.1

if command -v brew >/dev/null 2>&1; then
  brew list cmake >/dev/null 2>&1 || brew install cmake
  brew list pkg-config >/dev/null 2>&1 || brew install pkg-config
else
  echo "Homebrew is not installed; ensure cmake and pkg-config are available." >&2
fi

python3 scripts/generate-icons.py
./scripts/prepare-gpui-component-semantic-patch.sh >/dev/null
./scripts/verify-gpui-component-resolution.sh

echo "Nexus Terminal development environment is ready (exact gpui-component patch prepared and resolution verified)."

