#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# Keep Cactus/Needle progressive enhancement, but make the normal developer path restore the
# persistent pinned artifacts that survive source-archive replacement. A declined/missing fresh
# setup never prevents the terminal itself from starting.
if ! "$ROOT/scripts/prepare-cactus-needle.sh"; then
  echo "[nexus-cactus] continuing without local command tips; see the message above" >&2
fi

export NEXUS_INITIAL_CWD="${NEXUS_INITIAL_CWD:-$ROOT}"
export RUST_LOG="${RUST_LOG:-nexus=info}"
exec cargo run -p nexus-app
