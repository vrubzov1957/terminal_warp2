#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -n "${NEXUS_SEMANTIC_PAINT_TRACE:-}" || -n "${NEXUS_TERMINAL_GLYPH_TRACE:-}" ]]; then
  echo "Performance comparison requires semantic/glyph TRACE disabled." >&2
  exit 2
fi

cat <<'EOF'
Iteration 116 matched performance protocol
==========================================

Build:
  ./scripts/cargo-nexus.sh build --release --workspace --all-features

Correctness-only glyph diagnostic (NOT a CPU benchmark):
  NEXUS_TERMINAL_GLYPH_TRACE=1 python3 tests/fixtures/terminal-glyphs-116.py

Rich redraw, ordinary output:
  python3 tests/fixtures/rich-render-performance.py --frames 1800 --fps 60

Rich redraw, DEC 2026:
  python3 tests/fixtures/rich-render-performance.py --frames 1800 --fps 60 --sync

100k history:
  python3 tests/fixtures/long-history-100k.py --lines 100000

For Nexus-vs-Warp use the same Mac, power state, window size, PTY rows/cols, shell, Hack
font/size and 1.20 line height. Capture >=30 s with Instruments Time Profiler plus frame pacing.
Selection must stay on the direct terminal renderer: terminal_chunk_interaction_fallbacks=0 and
rich_build_samples=0 for ordinary terminal selection. Record frame_gate_requests/emitted/coalesced,
output_damage_rows, prepared/painted rows, glyph submissions, source builds and PTY-to-frame latency.

Targets:
  * visible Rich presentation is stable at <=60 Hz, not transcript-size-tiered 30-40 FPS;
  * sustained Rich CPU <= ~1.3x Warp without worse FPS/input latency;
  * text selection CPU <= ~1.3x Warp and text geometry is pixel-identical before/during selection;
  * cold/warm 100k scroll moves toward <= ~1.3x Warp with no blank gaps;
  * p95 input-to-paint <=16.7 ms and normal PTY-to-frame <=33 ms.
EOF
