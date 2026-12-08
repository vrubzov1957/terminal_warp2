#!/usr/bin/env bash
# Build the static Linux helper that a macOS (or Linux) client copies to a remote server.
#
# The remote install path never needs a package repository: `nexus server install ssh://...`
# uploads exactly one self-contained ELF per architecture. musl keeps it independent of the
# remote glibc version, and zig supplies a cross linker that works from macOS.
#
# Usage:
#   scripts/build-linux-helper.sh                 # x86_64 only (the common server arch)
#   NEXUS_LINUX_TARGETS="x86_64-unknown-linux-musl aarch64-unknown-linux-musl" \
#       scripts/build-linux-helper.sh
#
# Artifacts land in dist/linux-helper/<arch>/nexus-daemon with a SHA256SUMS file.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGETS="${NEXUS_LINUX_TARGETS:-x86_64-unknown-linux-musl}"

if ! command -v cargo-zigbuild >/dev/null 2>&1; then
  echo "cargo-zigbuild is required: cargo install cargo-zigbuild --locked" >&2
  exit 1
fi
if ! command -v zig >/dev/null 2>&1; then
  echo "zig is required (brew install zig)" >&2
  exit 1
fi

CHANNEL="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
if [[ -n "$CHANNEL" ]] && command -v rustup >/dev/null 2>&1; then
  # Prepending the toolchain bin matters: a Homebrew rustc earlier on PATH does not know the
  # musl target even though rustup installed it on the pinned toolchain.
  TOOLCHAIN_BIN="$(rustup run "$CHANNEL" rustc --print sysroot)/bin"
  export PATH="$TOOLCHAIN_BIN:$PATH"
fi

mkdir -p dist/linux-helper
for target in $TARGETS; do
  arch="${target%%-*}"
  echo "[linux-helper] building $target ($arch)"
  cargo zigbuild --release -p nexus-daemon --target "$target"
  mkdir -p "dist/linux-helper/$arch"
  cp "target/$target/release/nexus-daemon" "dist/linux-helper/$arch/nexus-daemon"
  chmod 755 "dist/linux-helper/$arch/nexus-daemon"
done

# One checksum manifest for release notes and manual verification.
(
  cd dist/linux-helper
  : > SHA256SUMS
  for target in $TARGETS; do
    arch="${target%%-*}"
    if command -v shasum >/dev/null 2>&1; then
      shasum -a 256 "$arch/nexus-daemon" >> SHA256SUMS
    else
      sha256sum "$arch/nexus-daemon" >> SHA256SUMS
    fi
  done
)
echo "[linux-helper] wrote dist/linux-helper/SHA256SUMS"
