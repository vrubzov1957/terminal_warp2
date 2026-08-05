#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DESIGN = ROOT / "docs/superpowers/specs/2026-08-05-terminal-chunk-renderer-design.md"
PLAN = ROOT / "docs/superpowers/plans/2026-08-05-iteration-56-terminal-chunk-renderer.md"
ITERATION_DOC = ROOT / "docs/ITERATION_56_WARP_REFERENCED_CHUNK_RENDERER_2026-08-05.md"

model_struct = PANE[PANE.find("struct TimelineVirtualModel"):PANE.find("impl TimelineVirtualModel")]
render_struct = PANE[PANE.find("struct TimelineVirtualRenderState"):PANE.find("struct PanePerformanceMetrics")]
paint_cell_struct = PANE[PANE.find("struct TerminalAsciiPaintCell"):PANE.find("struct TerminalPaintColor")]
paint_chunk_fn = PANE[PANE.find("fn terminal_ascii_paint_chunk("):PANE.find("fn recenter_resident_window")]

checks = {
    "typography signatures have distinct consistent ownership": (
        "typography_signature: u64" in model_struct
        and "glyph_typography_signature" not in model_struct
        and "glyph_typography_signature: u64" in render_struct
        and "self.reset_for_typography(state.glyph_typography_signature);" in PANE
        and "model.typography_signature == typography_signature" in PANE
        and "glyph_typography_signature: self.terminal_glyph_typography_signature()" in PANE
    ),
    "output virtualization uses bounded fixed chunks": all(
        marker in PANE
        for marker in (
            "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;",
            "BlockOutputChunk",
            "fn visible_output_chunk_len(&self) -> usize",
            "fn output_chunk_range(&self, chunk_index: usize)",
            "output_line_offset_to_item_index",
            "timeline_output_chunk_maps_lines_and_footer",
        )
    ),
    "fast output chunks use one canvas layer": all(
        marker in PANE
        for marker in (
            "struct TerminalAsciiPaintChunk",
            "fn terminal_ascii_paint_chunk(",
            "fn render_timeline_virtual_fast_ascii_chunk(",
            "window.paint_layer(bounds, |window|",
            "terminal_chunk_preparations",
            "terminal_chunk_rows",
        )
    ),
    "glyph and paint caches use compact direct indexing": (
        "glyphs: [Option<Arc<TerminalGlyphTemplate>>; TERMINAL_ASCII_GLYPH_TABLE_LEN]" in PANE
        and "variants: [Option<Arc<TerminalGlyphVariant>>; TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT]" in PANE
        and "color_index: u16" in paint_cell_struct
        and "color: Hsla" not in paint_cell_struct
        and "terminal_chunk_cells_remain_compact" in PANE
        and "assert_eq!(indices, [0, 1, 2, 3]);" in PANE
    ),
    "cached chunks cannot bypass rich correctness gates": (
        paint_chunk_fn.find("if !timeline_fast_plain_row(block, true, state)")
        < paint_chunk_fn.find("self.paint_chunk_cache.get(&index)")
        and "terminal_chunk_fallbacks" in PANE
    ),
    "rich output correctness fallback remains available": all(
        marker in PANE
        for marker in (
            "render_timeline_virtual_output_line(",
            "terminal_hard_wrap_ranges(",
            "output_targets_for_line(",
            "timeline_selection.is_some()",
        )
    ),
    "viewport caches remain hard bounded": (
        "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
        and "paint_chunk_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT" in PANE
        and "viewport_chunk_cache_is_pruned_with_resident_window" in PANE
    ),
    "iteration documentation exists": DESIGN.exists() and PLAN.exists() and ITERATION_DOC.exists(),
    "iteration metadata is current": (
        CHANGELOG.startswith("## 0.3.56 — 2026-08-05")
        and BUILD_NOTE.startswith("# Build and validation note\n\n## Iteration 56")
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 56 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 56 validation passed")
