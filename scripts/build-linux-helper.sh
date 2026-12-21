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

# Packaging must not stop on a missing one-time tool: stage cargo-zigbuild and Zig automatically.
# Zig is installed into a repo-local Python venv (target/zig-tool), so the host Python is untouched.
ensure_cargo_zigbuild() {
  if command -v cargo-zigbuild >/dev/null 2>&1; then
    return
  fi
  echo "[linux-helper] cargo-zigbuild is missing; installing it with cargo (one-time)" >&2
  if ! command -v cargo >/dev/null 2>&1; then
    echo "[linux-helper] FAIL: cargo is not on PATH" >&2
    exit 1
  fi
  if ! cargo install cargo-zigbuild --locked; then
    echo "[linux-helper] FAIL: could not install cargo-zigbuild" >&2
    exit 1
  fi
  export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
  hash -r
  if ! command -v cargo-zigbuild >/dev/null 2>&1; then
    echo "[linux-helper] FAIL: cargo-zigbuild was installed but is not on PATH" >&2
    echo "[linux-helper] Fix: add ${CARGO_HOME:-$HOME/.cargo}/bin to PATH" >&2
    exit 1
  fi
}

ensure_zig() {
  if command -v zig >/dev/null 2>&1; then
    return
  fi
  echo "[linux-helper] zig is missing; staging it in target/zig-tool (one-time)" >&2
  local python=""
  local candidate
  for candidate in python python3; do
    if command -v "$candidate" >/dev/null 2>&1 \
      && "$candidate" -c 'import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)' >/dev/null 2>&1; then
      python="$candidate"
      break
    fi
  done
  if [[ -z "$python" ]]; then
    echo "[linux-helper] FAIL: Python 3 is required to stage Zig" >&2
    exit 1
  fi
  local venv="$ROOT/target/zig-tool"
  if "$python" -m venv "$venv" >/dev/null 2>&1; then
    local venv_python=""
    if [[ -x "$venv/bin/python" ]]; then
      venv_python="$venv/bin/python"
    elif [[ -x "$venv/Scripts/python.exe" ]]; then
      venv_python="$venv/Scripts/python.exe"
    fi
    if [[ -n "$venv_python" ]]; then
      "$venv_python" -m pip install --quiet --disable-pip-version-check ziglang || true
      # The wheel ships the compiler as `site-packages/ziglang/zig[.exe]`, not as a script
      # in `Scripts/`, so put that directory on PATH instead of guessing the entry point.
      local zig_dir
      zig_dir="$("$venv_python" -c 'import os, ziglang; print(os.path.dirname(ziglang.__file__))' 2>/dev/null || true)"
      if [[ -n "$zig_dir" ]]; then
        export PATH="$zig_dir:$PATH"
      fi
    fi
  fi
  hash -r
  if ! command -v zig >/dev/null 2>&1; then
    echo "[linux-helper] FAIL: could not stage Zig" >&2
    echo "[linux-helper] Fix: install zig (brew install zig) or run 'pip install ziglang'" >&2
    exit 1
  fi
}

ensure_cargo_zigbuild
ensure_zig

CHANNEL="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
if [[ -n "$CHANNEL" ]] && command -v rustup >/dev/null 2>&1; then
  # Prepending the toolchain bin matters: a Homebrew rustc earlier on PATH does not know the
  # musl target even though rustup installed it on the pinned toolchain.
  TOOLCHAIN_BIN="$(rustup run "$CHANNEL" rustc --print sysroot)/bin"
  export PATH="$TOOLCHAIN_BIN:$PATH"
fi

# Materialize the patched gpui-base / alacritty_terminal sources and the effective lockfile
# through the canonical wrapper. `cargo zigbuild` does not accept a global `--config` before
# the subcommand, so pass the generated config at the subcommand level below instead.
"$ROOT/scripts/cargo-nexus.sh" metadata --format-version 1 >/dev/null
EFFECTIVE_CONFIG="$ROOT/target/nexus-third-party/cargo-nexus-effective-patch.toml"

mkdir -p dist/linux-helper
for target in $TARGETS; do
  arch="${target%%-*}"
  if command -v rustup >/dev/null 2>&1; then
    if [[ -n "$CHANNEL" ]]; then
      rustup target add --toolchain "$CHANNEL" "$target" >/dev/null 2>&1 || true
    else
      rustup target add "$target" >/dev/null 2>&1 || true
    fi
  fi
  echo "[linux-helper] building $target ($arch)"
  cargo zigbuild --config "$EFFECTIVE_CONFIG" --release -p nexus-daemon --target "$target"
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
