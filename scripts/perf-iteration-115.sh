#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cat <<'EOF'
Iteration 115 performance acceptance fixtures
=============================================

Build/profile mode (do NOT enable NEXUS_SEMANTIC_PAINT_TRACE):
  ./scripts/cargo-nexus.sh build --release --workspace --all-features

Rich redraw, unsynchronized:
  python3 tests/fixtures/rich-render-performance.py --frames 1200 --fps 60

Rich redraw, DEC 2026 synchronized:
  python3 tests/fixtures/rich-render-performance.py --frames 1200 --fps 60 --sync

Long history (>4,000 24-row chunks):
  python3 tests/fixtures/long-history-100k.py --lines 100000

For a Nexus-vs-Warp comparison use the same window size, PTY rows/cols, font, line height and
refresh-rate. Capture macOS Instruments Time Profiler + Core Animation/Metal frame pacing. Record:
  * projection performance sample: pty_read_chunks vs projection_advance_calls,
    sync_frames_started/flushed, timeout/capacity flushes, snapshot_publications;
  * pane performance sample: direct_paint_samples/layers/rows/glyphs, source/paint cache counts,
    cache evictions, terminal_frame_requests/coalesced;
  * workspace background sample: mascot_polls/mascot_notifies and topology changes.

Acceptance targets from the iteration-115 research plan:
  * synchronized model advances close to completed DEC 2026 frames, not raw PTY chunks;
  * one direct terminal viewport paint layer per pane frame;
  * idle/static mascot causes no periodic full-workspace repaint;
  * 100k-line cold/warm traversal has no 256-index cache cliff or ping-pong eviction;
  * no artificial 30 FPS cap/output debounce; P95 UI-frame work remains inside the display budget;
  * on identical target-Mac fixtures Nexus sustained CPU aims at <= 1.3x Warp.
EOF
