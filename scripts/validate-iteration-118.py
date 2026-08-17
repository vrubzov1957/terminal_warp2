#!/usr/bin/env python3
"""Dependency-free architecture contracts for iteration 118."""
from pathlib import Path
import json, sys
ROOT=Path(__file__).resolve().parents[1]
read=lambda p:(ROOT/p).read_text()
session=read('crates/nexus-session/src/session.rs')
surface=read('crates/nexus-session/src/terminal_surface.rs')
projection=read('crates/nexus-terminal/src/projection.rs')
pane=read('crates/nexus-ui/src/pane.rs')
fonts=read('crates/nexus-ui/src/font_support.rs')
fmap=(read('crates/nexus-ui/src/font_fallback_map.rs') + '\n' + read('crates/nexus-domain/src/terminal_glyph.rs') + '\n' + read('crates/nexus-domain/src/terminal_glyph_ranges.rs'))
main=read('crates/nexus-app/src/main.rs')
block=read('crates/nexus-domain/src/block.rs')
project=json.loads(read('.llm/project.json'))
check=read('scripts/check.sh')
fb=ROOT/'assets/fonts/fallback'
needed=['HackNerdFont-Regular.ttf','HackNerdFont-Bold.ttf','HackNerdFont-Italic.ttf','HackNerdFont-BoldItalic.ttf','NotoColorEmoji-Regular.ttf','NotoSansSymbols2-Regular.ttf']
forbidden=['HackNerdFontMono-Regular.ttf','HackNerdFontPropo-Regular.ttf']
checks={
 'one authoritative alacritty terminal surface': 'Term<SurfaceEvents>' in surface and 'TerminalSurfaceHandle' in session and 'TerminalView' not in session,
 'PTY bytes enter one terminal model before semantic observer': 'terminal.advance(&bytes);' in session and session.index('terminal.advance(&bytes);') < session.index('semantic_tx.send(bytes)'),
 'running semantic transcript is not visual output': 'active_transcript' not in projection and 'Running cells belong exclusively to the authoritative alacritty terminal surface' in projection,
 'ProjectionSnapshot does not carry ordinary running cells': 'running_snapshot_keeps_live_cells_out_of_semantic_payload' in projection and 'live_output_lines(&self)' in projection,
 'active UI reads authoritative surface': 'frame_for_active_block' in pane and 'terminal_surface_frame' in pane and 'live_surface_output' in pane,
 'latest-wins wakeup queue is capacity one': 'TERMINAL_WAKEUP_QUEUE_CAPACITY: usize = 1' in session and 'send_latest_wakeup' in session and 'TERMINAL_FRAME_PERIOD' in session,
 '2ms settle heuristic removed': 'PROJECTION_PRESENTATION_SETTLE' not in session and 'presentation_settled' not in session,
 'shrink quarantine removed from live path': 'PendingLiveLineRewrite' not in pane and 'merge_timeline_output' not in pane,
 'trusted C reanchors exact first output row': 'reanchor_block_at_cursor' in surface and 'terminal.reanchor_block_at_cursor(block_id);' in session,
 'completion freezes authoritative output': 'freeze_surface_output' in session and 'freeze_completed_output' in projection and 'set_materialized_output' in block,
 'terminal-generated replies use authoritative writer': 'Event::PtyWrite(text)' in surface and 'terminal_generated_dsr_reply_uses_the_authoritative_model_writer' in surface,
 'DEC2026 is bounded and instrumented': 'SynchronizedOutputFramer' in session and 'sync_frames_started' in session and 'sync_frames_released' in session,
 'frame revision telemetry exists': 'terminal_paint_revision' in pane and 'terminal_revision_changed_during_snapshot' in pane,
 'glyph batch boundary exists': 'TerminalPaintBatchCounter' in read('crates/nexus-ui/src/terminal_batch.rs') and 'direct_paint_glyph_groups' in pane,
 'Warp-compatible key fallback ranges exist': '0x23E9, 0x23F3' in fmap and '0x2800, 0x28FF' in fmap and '0xE0B0, 0xE0C8' in fmap,
 'base-font-first shaping is explicit': 'base_stayed_in_family' in pane and 'has_base_glyph' in pane and 'explicit_emoji' in pane,
 'exact minimal fallback families are registered': all(name in main for name in needed) and 'register_terminal_fallback_pack' in main,
 'minimal fallback payload set is complete when present and Mono/Propo variants are absent': (all((fb/name).exists() for name in needed) or all(not (fb/name).exists() for name in needed)) and all(not (fb/name).exists() for name in forbidden),
 'fallback placeholders are permitted but never falsely registered': 'font_payload_looks_valid' in main and 'visual parity is degraded' in main,
 'Rich coherence and glyph fixtures exist': (ROOT/'scripts/rich-frame-coherence-fixture.py').is_file() and (ROOT/'tests/fixtures/terminal-glyph-fallback.txt').is_file(),
 'clean matched perf helper disables trace': 'unset NEXUS_SEMANTIC_TRACE NEXUS_SEMANTIC_PAINT_TRACE NEXUS_TERMINAL_GLYPH_TRACE' in read('scripts/iteration-118-performance.sh'),
 'project metadata moved to iteration 118': project.get('project_id')=='nexus-terminal' and project.get('iteration', 0)>=118,
 'validator wired into standard check': 'python3 scripts/validate-iteration-118.py' in check,
}
failed=[k for k,v in checks.items() if not v]
for k,v in checks.items(): print(f"{'PASS' if v else 'FAIL'}: {k}")
if failed:
 print(f'iteration 118 validation failed: {len(failed)} check(s)',file=sys.stderr); raise SystemExit(1)
print(f'iteration 118 validation passed: {len(checks)}/{len(checks)}')
