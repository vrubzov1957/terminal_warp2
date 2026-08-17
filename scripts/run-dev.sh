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
if [[ -z "${RUST_LOG:-}" ]]; then
  TRACE_FILTER="nexus=info"
  SEMANTIC_TRACE="${NEXUS_SEMANTIC_TRACE:-0}"
  SEMANTIC_PAINT_TRACE="${NEXUS_SEMANTIC_PAINT_TRACE:-0}"
  if [[ "${NEXUS_AI_TRACE:-0}" == "1" ]]; then
    TRACE_FILTER+=",nexus::intent_tip=debug,nexus::ai_provider=debug,nexus::ai_payload=debug"
    # Keep the established AI-trace command useful for composer triage as well. Iteration 94
    # logs were missing semantic evidence because this target was not enabled.
    SEMANTIC_TRACE=1
    echo "[nexus-ai] verbose Cactus/LLM pipeline trace enabled; API credentials remain redacted" >&2
  fi
  if [[ "$SEMANTIC_TRACE" == "1" ]]; then
    TRACE_FILTER+=",nexus::composer_semantics=debug"
    echo "[nexus-semantic-input] change-driven input/classification/range trace enabled" >&2
  fi
  if [[ "$SEMANTIC_PAINT_TRACE" == "1" ]]; then
    TRACE_FILTER+=",nexus::composer_semantic_paint=trace"
    echo "[nexus-semantic-input] per-frame semantic paint TRACE enabled; do not use this mode for latency measurements" >&2
  fi
  if [[ "${NEXUS_TERMINAL_GLYPH_TRACE:-0}" == "1" ]]; then
    TRACE_FILTER+=",nexus::terminal_glyph=debug"
    echo "[nexus-terminal] bounded glyph diagnostics enabled; disable for performance measurements" >&2
  fi
  if [[ "${NEXUS_TERMINAL_LAYOUT_TRACE:-0}" == "1" ]]; then
    TRACE_FILTER+=",nexus::terminal_layout=debug"
    echo "[nexus-terminal] sampled layout/Cmd-hover diagnostics enabled; disable for performance measurements" >&2
  fi
  export RUST_LOG="$TRACE_FILTER"
fi
exec "$ROOT/scripts/cargo-nexus.sh" run -p nexus-app
