#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -n "${NEXUS_SEMANTIC_PAINT_TRACE:-}" || -n "${NEXUS_TERMINAL_GLYPH_TRACE:-}" ]]; then
  echo "Performance comparison requires semantic/glyph TRACE disabled." >&2
  exit 2
fi

cat <<'TXT'
Iteration 117 Rich frame-atomicity / CPU protocol
=================================================

Build native release:
  ./scripts/cargo-nexus.sh build --release --workspace --all-features

Tiny-write ordinary redraw fixture:
  python3 tests/fixtures/terminal-burst-atomicity-117.py --frames 600

Same fixture with DEC 2026:
  python3 tests/fixtures/terminal-burst-atomicity-117.py --frames 600 --dec2026

Exact user Rich workload:
  run the same command/data used for the supplied 1.png-6.png and Warp comparison

Glyph diagnostic only (not CPU benchmark):
  NEXUS_TERMINAL_GLYPH_TRACE=1 python3 tests/fixtures/terminal-glyphs-116.py

Capture >=30 s in release build with the same Mac, power state, window size, rows/cols,
Hack size and line height as Warp. Keep TRACE off for CPU numbers. Record:
  pty_read_chunks
  projection_read_batches
  projection_coalesced_chunks
  projection_batch_max_chunks / projection_batch_max_bytes
  projection_advance_calls
  frame_gate_requests / frame_gate_emitted / frame_gate_coalesced
  output_damage_rows / prepared rows / painted rows / direct glyph submissions
  direct paint time, CPU average/p95 and PTY-to-frame p95

Acceptance:
  * no persistent top-new/bottom-old frame in ordinary tiny-write/Rich redraws;
  * Braille spinner does not disappear because erase/rewrite crossed a PTY read boundary;
  * DEC2026 remains coherent and watchdog-bounded;
  * sustained Rich CPU moves toward <=1.3x Warp without lowering visible cadence;
  * normal PTY-to-frame p95 remains <=33 ms;
  * selection remains direct-rendered with unchanged terminal geometry.
TXT
