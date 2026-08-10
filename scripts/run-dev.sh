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
if [[ "${NEXUS_AI_TRACE:-0}" == "1" && -z "${RUST_LOG:-}" ]]; then
  # Diagnostic mode for Cactus online fallback. This includes the user request, platform, shell,
  # cwd, generated instruction and bounded raw structured model response, but never
  # Authorization/API keys. The Rust logger also adds source file/line and thread names.
  export RUST_LOG="nexus=info,nexus::intent_tip=debug,nexus::ai_provider=debug,nexus::ai_payload=debug"
  echo "[nexus-ai] verbose Cactus/LLM pipeline trace enabled; API credentials remain redacted" >&2
else
  export RUST_LOG="${RUST_LOG:-nexus=info}"
fi
exec cargo run -p nexus-app
