#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
SPEC = ROOT / "docs/superpowers/specs/2026-08-05-display-first-terminal-timeline-design.md"
PLAN = ROOT / "docs/superpowers/plans/2026-08-05-iteration-57-display-first-terminal-timeline.md"
ITERATION_DOC = ROOT / "docs/ITERATION_57_DISPLAY_FIRST_TERMINAL_TIMELINE_2026-08-05.md"

model_struct = PANE[PANE.find("struct TimelineVirtualBlock"):PANE.find("impl TimelineVirtualBlock")]
render_struct = PANE[PANE.find("struct TimelineVirtualRenderState"):PANE.find("struct PanePerformanceMetrics")]
pane_struct = PANE[PANE.find("pub struct PaneView"):PANE.find("impl PaneView")]
predicate_start = PANE.find("fn timeline_direct_output_chunk_allowed(")
predicate_end = PANE.find("fn render_timeline_virtual_output_chunk(", predicate_start)
predicate = PANE[predicate_start:predicate_end] if predicate_start >= 0 and predicate_end >= 0 else ""
source_fn_start = PANE.find("fn for_each_terminal_ascii_cell(")
source_fn_end = PANE.find("fn terminal_ascii_chunk_source(", source_fn_start)
source_fn = PANE[source_fn_start:source_fn_end] if source_fn_start >= 0 and source_fn_end >= 0 else ""
merge_struct_start = PANE.find("struct TimelineOutputMerge")
merge_struct_end = PANE.find("fn merge_timeline_output", merge_struct_start)
merge_struct = PANE[merge_struct_start:merge_struct_end]

presentation_start = PANE.find("enum TimelineOutputChunkPresentation")
presentation_end = PANE.find("struct TimelineGlyphActivity", presentation_start)
presentation = PANE[presentation_start:presentation_end] if presentation_start >= 0 and presentation_end >= 0 else ""
display_start = PANE.find("fn render_timeline_virtual_display_chunk(")
display_end = PANE.find("fn render_timeline_virtual_output_line(", display_start)
display_path = PANE[display_start:display_end] if display_start >= 0 and display_end >= 0 else ""
prepare_start = PANE.find("fn prepare_chunk(")
prepare_end = PANE.find("fn take_activity", prepare_start)
prepare_path = PANE[prepare_start:prepare_end] if prepare_start >= 0 and prepare_end >= 0 else ""
fast_start = PANE.find("fn render_timeline_virtual_fast_ascii_chunk(")
fast_end = PANE.find("fn render_timeline_virtual_block_footer(", fast_start)
fast_path = PANE[fast_start:fast_end] if fast_start >= 0 and fast_end >= 0 else ""

checks = {
    "normal output uses display-first direct renderer": (
        predicate_start >= 0
        and "semantic_enrichment" not in predicate
        and "state.rich_output_block != Some(record.id)" in predicate
        and "target.block_id == record.id" in predicate
        and "state.transcript.is_none()" in predicate
        and "search_query.is_none()" in predicate
    ),
    "rich semantic rendering is activated only on explicit interaction": (
        "rich_output_block: Option<BlockId>" in render_struct
        and "rich_output_block: Option<BlockId>" in pane_struct
        and "event.modifiers.platform" in PANE
        and "this.rich_output_block" in PANE
    ),
    "terminal chunk sources are viewport-lazy": (
        "ascii_chunks:" not in model_struct
        and "source_chunk_cache:" in PANE
        and "terminal_ascii_chunk_source(" in PANE[PANE.find("fn terminal_output_chunk_presentation("):PANE.find("fn materialized_inside_guard")]
        and "build_terminal_ascii_chunk_sources(&output" not in PANE
    ),
    "viewport source and paint caches are bounded together": (
        "source_chunk_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT" in PANE
        and "source_chunk_cache.retain" in PANE
        and "source_chunk_cache.clear" in PANE
    ),
    "hyperlinks no longer disable the visual fast path": (
        "run.hyperlink.is_some()" not in source_fn
        and "style.background.is_some()" in source_fn
    ),
    "fallback telemetry identifies why direct rendering was skipped": all(
        marker in PANE
        for marker in (
            "terminal_chunk_interaction_fallbacks",
            "terminal_chunk_source_fallbacks",
            "terminal_chunk_display_fallbacks",
            "terminal_chunk_direct_frames",
        )
    ),
    "unsupported visual content avoids semantic fallback": (
        "DisplayFallback" in presentation
        and "render_timeline_virtual_display_chunk" in PANE
        and "TimelineOutputChunkPresentation::DisplayFallback" in PANE
        and "output_targets_for_line" not in display_path
        and "syntax_highlight_ranges" not in display_path
    ),
    "direct paint colors are cached outside the frame callback": (
        "colors: Arc<[Hsla]>" in PANE
        and ".map(terminal_fast_foreground)" in prepare_path
        and "chunk.colors.get" in fast_path
        and "let paint_colors" not in fast_path
    ),
    "iteration 56 dead-code warning is removed": (
        "old_len:" not in merge_struct and "new_len:" not in merge_struct
    ),
    "iteration documentation exists": SPEC.exists() and PLAN.exists() and ITERATION_DOC.exists(),
    "iteration metadata is current": (
        CHANGELOG.startswith("## 0.3.57 — 2026-08-05")
        and BUILD_NOTE.startswith("# Build and validation note\n\n## Iteration 57")
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 57 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 57 validation passed")
