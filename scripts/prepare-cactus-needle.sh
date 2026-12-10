#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="${NEXUS_CACTUS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nexus-terminal/cactus}"
NEEDLE_SHA="a3423af7d7bd2a35e08ba1f262c4796f4e97963da0a3fbe124d3a8eaae9e4098"
CACTUS_REV="7e7eada40c387736dec138db003ab38f028f3a15"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

case "$(uname -s)" in
  Darwin) platform="macos"; lib_pattern='libcactus_engine.dylib' ;;
  Linux) platform="linux"; lib_pattern='libcactus_engine.so' ;;
  *)
    # Windows remains feature-gated in the current native setup contract.
    exit 0
    ;;
esac
arch="$(uname -m)"
cache_model="$CACHE/models/needle-cq4"
cache_runtime="$CACHE/runtime/$platform/$arch/$lib_pattern"
repo_model="$ROOT/assets/models/needle-cq4"
repo_runtime="$ROOT/assets/cactus/$platform/$arch/$lib_pattern"

mkdir -p "$CACHE/models" "$CACHE/runtime/$platform/$arch" "$ROOT/assets/models" "$ROOT/assets/cactus/$platform/$arch"

# Iteration 72 stored the verified Needle zip in the persistent cache but extracted the model only
# into gitignored repository assets. Rehydrate a stable cached model once so replacing a source
# archive no longer makes command tips disappear.
if [[ ! -d "$cache_model" ]]; then
  zip="$CACHE/needle-cq4.zip"
  if [[ -f "$zip" ]] && [[ "$(sha256_file "$zip")" == "$NEEDLE_SHA" ]] && command -v unzip >/dev/null 2>&1; then
    tmp_unpack="$CACHE/needle-rehydrate.tmp"
    tmp_model="$CACHE/models/needle-cq4.tmp"
    rm -rf "$tmp_unpack" "$tmp_model"
    mkdir -p "$tmp_unpack" "$tmp_model"
    unzip -q -o "$zip" -d "$tmp_unpack"
    shopt -s dotglob nullglob
    entries=("$tmp_unpack"/*)
    if [[ ${#entries[@]} -eq 1 && -d "${entries[0]}" ]]; then
      cp -R "${entries[0]}/." "$tmp_model/"
    else
      cp -R "$tmp_unpack/." "$tmp_model/"
    fi
    printf '%s  needle-cq4.zip\n' "$NEEDLE_SHA" > "$tmp_model/NEXUS_SOURCE_SHA256"
    mv "$tmp_model" "$cache_model"
    rm -rf "$tmp_unpack"
    echo "[nexus-cactus] recovered Needle CQ4 from the verified persistent cache"
  fi
fi

# Likewise migrate the exact pinned runtime from the legacy iteration-72 source checkout if the
# user had already built it. This path never downloads, builds, or accepts a license on behalf of
# the user; it only reuses artifacts already present in their own cache.
if [[ ! -f "$cache_runtime" ]]; then
  legacy_src="$CACHE/cactus-src"
  if [[ -d "$legacy_src/.git" ]] && command -v git >/dev/null 2>&1 && command -v python3 >/dev/null 2>&1; then
    legacy_rev="$(git -C "$legacy_src" rev-parse HEAD 2>/dev/null || true)"
    if [[ "$legacy_rev" == "$CACTUS_REV" ]]; then
      legacy_runtime="$(python3 - "$legacy_src" "$lib_pattern" <<'PY' 2>/dev/null || true
import os, sys
root, filename = sys.argv[1:]
for base, _dirs, files in os.walk(root):
    if filename in files:
        print(os.path.join(base, filename))
        break
PY
)"
      if [[ -n "$legacy_runtime" && -f "$legacy_runtime" ]]; then
        cp "$legacy_runtime" "$cache_runtime.tmp"
        mv "$cache_runtime.tmp" "$cache_runtime"
        echo "[nexus-cactus] recovered pinned Cactus runtime from the persistent build cache"
      fi
    fi
  fi
fi

stage_cached_artifacts() {
  local ready=0
  if [[ -d "$cache_model" ]]; then
    cache_marker="$cache_model/NEXUS_SOURCE_SHA256"
    repo_marker="$repo_model/NEXUS_SOURCE_SHA256"
    if [[ ! -f "$repo_marker" ]] || ! cmp -s "$cache_marker" "$repo_marker"; then
      rm -rf "$repo_model.tmp"
      mkdir -p "$repo_model.tmp"
      cp -R "$cache_model/." "$repo_model.tmp/"
      rm -rf "$repo_model"
      mv "$repo_model.tmp" "$repo_model"
    fi
  else
    ready=1
  fi
  if [[ -f "$cache_runtime" ]]; then
    if [[ ! -f "$repo_runtime" ]] || ! cmp -s "$cache_runtime" "$repo_runtime"; then
      cp "$cache_runtime" "$repo_runtime.tmp"
      mv "$repo_runtime.tmp" "$repo_runtime"
    fi
  else
    ready=1
  fi
  return "$ready"
}

if stage_cached_artifacts; then
  echo "[nexus-cactus] command-tip runtime/model restored from persistent cache"
  exit 0
fi

# Fresh acquisition remains explicitly gated by the Cactus license. If the caller already set
# NEXUS_ACCEPT_CACTUS_LICENSE=1, that is the explicit consent. Otherwise ask only on an interactive
# terminal; CI and noninteractive runs never accept legal terms implicitly.
if [[ "${NEXUS_ACCEPT_CACTUS_LICENSE:-0}" != "1" ]]; then
  if [[ "${NEXUS_CACTUS_NONINTERACTIVE:-0}" == "1" || ! -t 0 ]]; then
    cat >&2 <<MSG
[nexus-cactus] optional runtime/model are not cached.
Review third_party/cactus/LICENSE-CACTUS, then run:
  NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
Nexus itself can still run; only local Cactus command tips are unavailable.
MSG
    exit 2
  fi
  cat <<MSG
Local command tips require the pinned Cactus Engine runtime and Needle CQ4 model.
Cactus Engine is governed by third_party/cactus/LICENSE-CACTUS (not unconditional MIT).
No cloud fallback is enabled by Nexus.
MSG
  read -r -p "After reviewing that license, acquire/build the pinned local runtime now? [y/N] " answer
  case "$answer" in
    y|Y|yes|YES) export NEXUS_ACCEPT_CACTUS_LICENSE=1 ;;
    *) exit 2 ;;
  esac
fi

"$ROOT/scripts/setup-cactus-needle.sh"
stage_cached_artifacts
