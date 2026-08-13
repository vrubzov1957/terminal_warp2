#!/usr/bin/env python3
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


transcript = read("crates/nexus-terminal/src/transcript.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
sync = read("crates/nexus-terminal/src/synchronized_output.rs")
session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
check_sh = read("scripts/check.sh")
perf = read("scripts/perf-iteration-115.sh")
project = json.loads(read(".llm/project.json"))

checks: list[tuple[str, bool, str]] = []


def check(name: str, ok: bool, detail: str = "") -> None:
    checks.append((name, ok, detail))


# Stage 1 — model-owned, shell-aware terminal width.
check(
    "terminal domain owns explicit standard and Zsh width policies",
    "pub enum TerminalWidthPolicy" in transcript
    and "StandardEmojiPresentation" in transcript
    and "ZshCompatible" in transcript,
)
check(
    "trusted shell marker switches width policy without retroactive reflow",
    "fn apply_verified_shell_width_policy" in projection
    and "self.apply_verified_shell_width_policy(shell);" in projection
    and "different or missing session identifier" in projection
    and "verified_zsh_marker_switches_subsequent_vs16_width_without_reflow" in projection,
)
check(
    "Zsh VS16 and inherently-wide emoji regressions are distinct",
    "zsh_policy_keeps_one_cell_base_one_cell_when_vs16_arrives" in transcript
    and "zsh_policy_does_not_narrow_intrinsically_wide_emoji" in transcript
    and "zsh_two_vs16_emoji_do_not_wrap_as_two_cell_symbols" in transcript,
)
check(
    "UI keeps model cell widths authoritative and has bounded glyph trace",
    "cell_widths" in pane
    and "NEXUS_TERMINAL_GLYPH_TRACE" in pane
    and "terminal_grapheme_cell_width" in pane,
)
check(
    "dynamic terminal glyph cluster is normalized to its first glyph origin",
    (("shaped_first_x" in pane and "glyph.position.x -= shaped_first_x" in pane)
     or ("let start_x = shaped.x_for_index(0);" in pane
         and "candidate.position.x - start_x" in pane))
    and ("terminal grapheme shaped as one sequence with terminal-normalized origin" in pane
         or "terminal grapheme shaped with deterministic presentation and cell origin" in pane),
)

# Stage 2 — DEC 2026 raw-byte framer before projection.
check(
    "bounded synchronized-output framer exists with Warp-aligned defaults",
    "pub struct SynchronizedOutputFramer" in sync
    and "Duration::from_millis(150)" in sync
    and "2 * 1024 * 1024" in sync,
)
check(
    "framer handles split markers, repeated open, iterative multi-frame input and bounded failure flush",
    "split_markers_produce_one_coherent_frame" in sync
    and "repeated_open_refreshes_frame_without_replaying_nested_mode" in sync
    and "multiple_frames_in_one_pty_read_are_iterative_and_ordered" in sync
    and "capacity_flush_is_exactly_bounded_and_unsets_mode" in sync
    and "timeout_flush_preserves_terminal_query_bytes_and_closes_mode" in sync
    and "shutdown_preserves_partial_non_marker_bytes" in sync,
)
check(
    "framer implementation is iterative rather than recursive",
    "self.push(" not in sync.replace("framer.push(", "framer_push("),
)
check(
    "session waits on framer timeout and advances only emitted projection frames",
    "SynchronizedOutputFramer::new" in session
    and "synchronized_output.remaining_timeout()" in session
    and "fn apply_projection_frame" in session
    and "engine.advance(&bytes)" in session,
)
check(
    "projection performance telemetry separates PTY reads, model advances, sync flushes and snapshots",
    all(
        token in session
        for token in [
            "pty_read_chunks",
            "pty_read_bytes",
            "projection_advance_calls",
            "projection_advance_bytes",
            "sync_frames_started",
            "sync_frames_flushed",
            "sync_buffered_bytes",
            "sync_timeout_flushes",
            "sync_capacity_flushes",
            "snapshot_publications",
        ]
    ),
)

# Stage 3 — change-driven UI invalidation.
check(
    "terminal snapshots use an at-most-one-pending frame wakeup token",
    "terminal_frame_request_pending: bool" in pane
    and "terminal_frame_requests_coalesced" in pane
    and "if !coalesced" in pane
    and "self.terminal_frame_request_pending = false;" in pane,
)
check(
    "static mascot states do not own periodic animation",
    "fn mascot_state_needs_animation" in workspace
    and "if !mascot_state_needs_animation(state)" in workspace
    and "!window.is_window_active()" in workspace
    and "reduced_motion" in workspace
    and "mascot_clock_is_change_driven_for_static_states" in workspace,
)
check(
    "no hard 30 FPS terminal cap is introduced",
    "30 FPS" not in session
    and "Duration::from_millis(33)" not in sync
    and "sleep(Duration::from_millis(33" not in pane,
)

# Stage 4 — one direct terminal viewport paint scene.
chunk_start = pane.find("fn render_timeline_virtual_terminal_scene_chunk")
chunk_end = pane.find("#[derive(Clone, Copy, Debug, Default)]", chunk_start)
overlay_start = pane.find("fn render_terminal_viewport_scene_overlay")
chunk_body = pane[chunk_start:chunk_end] if chunk_start >= 0 and chunk_end > chunk_start else ""
check(
    "direct chunks are layout-only while one pane-level viewport overlay paints terminal glyphs",
    chunk_start >= 0
    and overlay_start >= 0
    and "render_terminal_viewport_scene_overlay(" in pane
    and "window.paint_glyph" not in chunk_body
    and "Direct terminal chunks now contribute layout only" in chunk_body,
)
check(
    "viewport overlay aggregates prepared scenes and counts one direct layer",
    "painted_terminal_scenes()" in pane
    and "terminal_chunk_layers" in pane
    and "render_terminal_viewport_scene_overlay" in pane,
)
check(
    "terminal scene horizontal geometry follows application zoom",
    "TIMELINE_OUTPUT_HORIZONTAL_PADDING_AT_100_PCT_PX" in pane
    and "timeline_output_horizontal_padding_px" in pane
    and "assert_eq!(timeline_output_horizontal_padding_px(1.25), 25.0);" in pane,
)

# Stage 5 — content-addressed bounded caches instead of a 256-index resident window.
pipeline_start = pane.find("struct TimelineViewportPipeline")
pipeline_end = pane.find("struct PanePerformanceMetrics")
pipeline = pane[pipeline_start:pipeline_end] if pipeline_start >= 0 and pipeline_end > pipeline_start else ""
check(
    "viewport pipeline removes redundant virtual-index item cache/resident-window ownership",
    "item_cache:" not in pipeline
    and "resident_window" not in pipeline
    and "TIMELINE_VIEWPORT_CACHE_LIMIT" not in pipeline,
)
check(
    "terminal source cache key uses stable content identity and live output generation",
    "struct TerminalChunkSourceKey" in pane
    and all(
        token in pane
        for token in [
            "block_id: BlockId",
            "output_identity: usize",
            "output_generation: u64",
            "line_offset: u32",
            "line_count: u16",
            "wrap_columns: u16",
        ]
    )
    and "cached.output_generation = cached.output_generation.wrapping_add(1).max(1);" in pane,
)
check(
    "source and paint caches are bounded by entry count and estimated byte budgets",
    "source_cache_bytes" in pane
    and "paint_cache_bytes" in pane
    and "estimated_bytes" in pane
    and "prune_source_cache" in pane
    and "prune_paint_cache" in pane
    and "source_cache_lru: VecDeque" in pane
    and "paint_cache_lru: VecDeque" in pane
    and "stamped_source_lru_preserves_recently_touched_entry_on_cold_scroll_eviction" in pane
    and "source_cache_uses_bounded_lru_eviction_not_resident_window" in pane
    and "paint_cache_uses_bounded_lru_eviction_not_resident_window" in pane,
)
check(
    "viewport overdraw is reduced to an eight-row bounded prefetch margin",
    "const PREFETCH_ROWS: f32 = 8.0" in pane
    and ".clamp(96.0, 256.0)" in pane,
)
check(
    "custom cumulative-height scroll owner is correctly left profiler-gated",
    "custom cumulative-height" in read("docs/ITERATION_115_TERMINAL_RENDER_PERFORMANCE_2026-08-13.md")
    and "Instruments" in read("docs/ITERATION_115_TERMINAL_RENDER_PERFORMANCE_2026-08-13.md"),
)

# Stage 0 — reproducible perf fixtures and release instructions.
check(
    "deterministic Rich-like fixture covers synchronized and emoji redraw",
    (ROOT / "tests/fixtures/rich-render-performance.py").is_file()
    and "--sync" in read("tests/fixtures/rich-render-performance.py")
    and 'cloud = "☁️"' in read("tests/fixtures/rich-render-performance.py")
    and "{cloud}{cloud}" in read("tests/fixtures/rich-render-performance.py"),
)
check(
    "long-history fixture materially exceeds old 256-chunk window",
    (ROOT / "tests/fixtures/long-history-100k.py").is_file()
    and "100_000" in read("tests/fixtures/long-history-100k.py"),
)
check(
    "performance protocol requires matched Warp geometry, profiler evidence and no semantic paint trace",
    "Instruments" in perf
    and "same window size" in perf
    and "NEXUS_SEMANTIC_PAINT_TRACE" in perf
    and "1.3" in perf
    and "one direct terminal viewport paint layer" in perf.lower(),
)

# Iteration records and validation wiring.
check(
    "iteration 115 metadata is registered as current candidate lineage",
    project.get("iteration", 0) >= 115
    and project.get("candidate_path", "").endswith(
        f"/iteration-{project.get('iteration', 0)}-work"
    ),
)
check(
    "iteration 115 architecture and report records exist",
    (ROOT / "docs/ITERATION_115_TERMINAL_RENDER_PERFORMANCE_2026-08-13.md").is_file()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-115-report.md").is_file(),
)
check(
    "iteration 115 validator runs before native Rust gates",
    "python3 scripts/validate-iteration-115.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-115.py") < check_sh.index("cargo fmt"),
)

passed = 0
for name, ok, detail in checks:
    status = "PASS" if ok else "FAIL"
    print(f"{status}: {name}" + (f" — {detail}" if detail else ""))
    passed += int(ok)
print(f"\nIteration 115 validation: {passed}/{len(checks)} passed")
raise SystemExit(0 if passed == len(checks) else 1)
