#!/usr/bin/env bash
set -euo pipefail
# Clean performance environment: per-frame/per-glyph traces invalidate CPU comparison.
unset NEXUS_SEMANTIC_TRACE NEXUS_SEMANTIC_PAINT_TRACE NEXUS_TERMINAL_GLYPH_TRACE
export RUST_LOG="${RUST_LOG:-info,nexus_ui::pane=debug,nexus_session::session=debug}"
echo 'Iteration 119 target-macOS regression/performance protocol:'
echo '  1) cargo build --release --workspace --all-features'
echo '  2) run target/release/nexus-terminal and Warp at identical window/font/line-height geometry'
echo '  3) run the exact uv/Rich workload from curr-118-1.png and confirm no blank-row doubling'
echo '  4) run: python3 tests/fixtures/terminal-palette-wrap-119.py; compare ANSI palette/spacing/glyphs'
echo '  5) run: python3 scripts/rich-frame-coherence-fixture.py --frames 240'
echo '  6) run: python3 scripts/rich-frame-coherence-fixture.py --frames 240 --dec2026'
echo '  7) 60s exact Rich workload; 30s idle; 30s cold + 30s warm 100k scroll; 10s selection'
echo '  8) capture Activity Monitor + Instruments Time Profiler; target Rich CPU <=1.3x Warp'
echo 'Trace diagnostics must stay disabled for the matched performance measurements.'
