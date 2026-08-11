#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LOCK="$ROOT/third_party/cactus/LOCK.toml"
CACHE="${NEXUS_CACTUS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nexus-terminal/cactus}"
CACTUS_VERSION="2.0.1"
CACTUS_REV="7e7eada40c387736dec138db003ab38f028f3a15"
CACTUS_REPO="https://github.com/cactus-compute/cactus.git"
NEEDLE_URL="https://huggingface.co/Cactus-Compute/needle/resolve/5f89b43/needle-cq4.zip?download=true"
NEEDLE_SHA="a3423af7d7bd2a35e08ba1f262c4796f4e97963da0a3fbe124d3a8eaae9e4098"

[[ -f "$LOCK" ]] || { echo "Missing $LOCK" >&2; exit 1; }
[[ "${NEXUS_ACCEPT_CACTUS_LICENSE:-0}" == "1" ]] || {
  cat >&2 <<MSG
Cactus Engine v$CACTUS_VERSION is governed by third_party/cactus/LICENSE-CACTUS.
It is not an unconditional MIT license. Review it first, then rerun with:
  NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
MSG
  exit 2
}

for tool in git curl unzip cmake python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "Required tool missing: $tool" >&2; exit 1; }
done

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
  *) echo "Cactus native desktop backend is not certified by this setup script on $(uname -s). Windows remains feature-gated until native CI proof." >&2; exit 3 ;;
esac
arch="$(uname -m)"
mkdir -p \
  "$CACHE" \
  "$CACHE/models" \
  "$CACHE/runtime/$platform/$arch" \
  "$ROOT/assets/models" \
  "$ROOT/assets/cactus/$platform/$arch"

echo "[nexus-cactus] downloading/verifying Needle CQ4..."
zip="$CACHE/needle-cq4.zip"
if [[ ! -f "$zip" ]] || [[ "$(sha256_file "$zip")" != "$NEEDLE_SHA" ]]; then
  rm -f "$zip"
  curl --fail --location --retry 3 --output "$zip.tmp" "$NEEDLE_URL"
  got="$(sha256_file "$zip.tmp")"
  [[ "$got" == "$NEEDLE_SHA" ]] || { echo "Needle SHA-256 mismatch: $got" >&2; rm -f "$zip.tmp"; exit 1; }
  mv "$zip.tmp" "$zip"
fi

tmp_model="$CACHE/needle-unpack.tmp"
rm -rf "$tmp_model" && mkdir -p "$tmp_model"
unzip -q -o "$zip" -d "$tmp_model"
cache_model="$CACHE/models/needle-cq4"
rm -rf "$cache_model.tmp" && mkdir -p "$cache_model.tmp"
# The official bundle may contain either files directly or one top-level directory.
shopt -s dotglob nullglob
entries=("$tmp_model"/*)
if [[ ${#entries[@]} -eq 1 && -d "${entries[0]}" ]]; then
  cp -R "${entries[0]}/." "$cache_model.tmp/"
else
  cp -R "$tmp_model/." "$cache_model.tmp/"
fi
printf '%s  needle-cq4.zip\n' "$NEEDLE_SHA" > "$cache_model.tmp/NEXUS_SOURCE_SHA256"
rm -rf "$cache_model"
mv "$cache_model.tmp" "$cache_model"

# Keep the durable copy outside the repository, then stage a gitignored copy for packaging.
model_dst="$ROOT/assets/models/needle-cq4"
rm -rf "$model_dst.tmp" && mkdir -p "$model_dst.tmp"
cp -R "$cache_model/." "$model_dst.tmp/"
rm -rf "$model_dst"
mv "$model_dst.tmp" "$model_dst"

echo "[nexus-cactus] checking out Cactus $CACTUS_VERSION ($CACTUS_REV)..."
src="$CACHE/cactus-src"
if [[ ! -d "$src/.git" ]]; then
  git clone --filter=blob:none "$CACTUS_REPO" "$src"
fi
git -C "$src" fetch --tags --force origin
git -C "$src" checkout --detach "$CACTUS_REV"
got_rev="$(git -C "$src" rev-parse HEAD)"
[[ "$got_rev" == "$CACTUS_REV" ]] || { echo "Cactus revision mismatch: $got_rev" >&2; exit 1; }

# Upstream setup defines the `cactus` CLI/build environment.
echo "[nexus-cactus] building native Cactus Engine..."
(
  cd "$src"
  # shellcheck disable=SC1091
  source ./setup
  cactus build --python
)

lib="$(python3 - "$src" "$lib_pattern" <<'PY'
import os
import sys

root, filename = sys.argv[1:]
for base, _dirs, files in os.walk(root):
    if filename in files:
        print(os.path.join(base, filename))
        break
PY
)"
[[ -n "$lib" && -f "$lib" ]] || { echo "Could not find built $lib_pattern under $src" >&2; exit 1; }
cache_runtime="$CACHE/runtime/$platform/$arch/$lib_pattern"
cp "$lib" "$cache_runtime.tmp"
mv "$cache_runtime.tmp" "$cache_runtime"
repo_runtime="$ROOT/assets/cactus/$platform/$arch/$lib_pattern"
cp "$cache_runtime" "$repo_runtime.tmp"
mv "$repo_runtime.tmp" "$repo_runtime"

cat <<MSG
[nexus-cactus] ready
  model:          $model_dst
  runtime:        $repo_runtime
  cached model:   $cache_model
  cached runtime: $cache_runtime
Run with detailed local inference logs:
  RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' "$ROOT/scripts/cargo-nexus.sh" run -p nexus-app
MSG
