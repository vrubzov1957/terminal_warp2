#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 126."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


pane = read("crates/nexus-ui/src/pane.rs")
surface = read("crates/nexus-session/src/terminal_surface.rs")
domain_glyph = (
    read("crates/nexus-domain/src/terminal_glyph.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph_ranges.rs")
)
ui_fallback = read("crates/nexus-ui/src/font_fallback_map.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
run_dev = read("scripts/run-dev.sh")
fixture = read("tests/fixtures/terminal-layout-hover-126.py")

predicate_start = pane.index("fn timeline_direct_output_chunk_allowed(")
predicate_end = pane.index("fn render_timeline_virtual_output_chunk(", predicate_start)
direct_predicate = pane[predicate_start:predicate_end]
hover_start = pane.index(".on_mouse_move(cx.listener(|this, event: &MouseMoveEvent")
hover_end = pane.index(".on_hover(cx.listener", hover_start)
hover_path = pane[hover_start:hover_end]

checks = {
    "fallback/width policy is shared from nexus-domain instead of duplicated in UI": (
        "pub mod terminal_glyph;" in read("crates/nexus-domain/src/lib.rs")
        and "pub use terminal_glyph::*;" in read("crates/nexus-domain/src/lib.rs")
        and "pub use nexus_domain" in ui_fallback
        and "terminal_presentation_cell_width" in domain_glyph
    ),
    "plain single-scalar emoji may compact to one block-presentation cell": (
        'terminal_presentation_cell_width("✅", 2), 1' in domain_glyph
        and 'terminal_presentation_cell_width("🔄", 2), 1' in domain_glyph
        and 'terminal_presentation_cell_width("⏩", 2), 1' in domain_glyph
        and 'terminal_presentation_cell_width("⏳", 2), 1' in domain_glyph
    ),
    "complex emoji and CJK retain model width": (
        'terminal_presentation_cell_width("👩‍💻", 2), 2' in domain_glyph
        and 'terminal_presentation_cell_width("✅\\u{fe0f}", 2), 2' in domain_glyph
        and 'terminal_presentation_cell_width("界", 2), 2' in domain_glyph
    ),
    "block snapshots use compact presentation while classic viewport preserves model cells": (
        ("compact_plain_emoji: bool" in surface or "compact_reference_fallback: bool" in surface)
        and "terminal_presentation_cell_width(&text, model_width)" in surface
        and "styled_line_from_grid(" in surface
        and "false," in surface[surface.index("fn snapshot_viewport_rows"):surface.index("fn styled_line_from_grid")]
        and ("block_snapshot_compacts_plain_emoji_but_viewport_keeps_model_cells" in surface
             or "block_snapshot_compacts_reference_fallback_glyphs_but_viewport_keeps_model_cells" in surface)
        and "[1, 2, 1, 2, 1, 2, 1]" in surface
    ),
    "plain emoji scalar and artwork are never rewritten or scaled": (
        'replace("✅"' not in pane
        and 'replace("🔄"' not in pane
        and "window.paint_emoji(origin, glyph.font_id, glyph.glyph_id, font_size)" in pane
        and "font_size * paint_scale" not in pane
    ),
    "direct terminal output eligibility is independent of hover/Cmd interaction": (
        "hovered_output_target" not in direct_predicate
        and "rich_output_block" not in direct_predicate
        and "search_query.is_none()" in direct_predicate
        and "syntax_mode == BlockSyntaxMode::Text" in direct_predicate
    ),
    "Cmd-hover hit-tests materialized terminal rows without transcript rebuild or rich reflow": (
        "timeline_output_target_at_virtual_position" in pane
        and "styled_line_visual_ranges(styled, wrap_columns, physical_rows)" in pane
        and "styled_line_slice(styled, range.clone())" in pane
        and "this.timeline_output_target_at_virtual_position(event.position)" in hover_path
        and "build_timeline_transcript" not in pane[
            pane.index("fn timeline_output_target_at_virtual_position("):
            pane.index("fn timeline_block_needs_scroll_to_bottom", pane.index("fn timeline_output_target_at_virtual_position("))
        ]
        and "timeline_text_offset_at_position(position)?" not in pane[
            pane.index("fn timeline_output_target_at_virtual_position("):
            pane.index("fn timeline_block_needs_scroll_to_bottom", pane.index("fn timeline_output_target_at_virtual_position("))
        ]
        and "rich_output_block" not in hover_path
        and "direct terminal scene" in hover_path
    ),
    "Cmd-click activates the direct hit-tested target before block-selection handlers": (
        "capture_any_mouse_down" in pane
        and "this.timeline_output_target_at_virtual_position(event.position)" in pane
        and "this.activate_output_target(target, context, cx);" in pane
        and "cx.stop_propagation();" in pane
    ),
    "stale hovered-target state can no longer swallow a later Cmd click": (
        "&& this.hovered_output_target.is_some()" not in pane
    ),
    "layout diagnostics are opt-in and presentation-width logs are sampled": (
        'NEXUS_TERMINAL_LAYOUT_TRACE' in pane
        and 'NEXUS_TERMINAL_LAYOUT_TRACE' in surface
        and "TERMINAL_PRESENTATION_WIDTH_LOG_INTERVAL: u64 = 512" in surface
        and "TERMINAL_PRESENTATION_WIDTH_TRACE_INTERVAL: u64 = 128" in surface
        and "count % TERMINAL_PRESENTATION_WIDTH_LOG_INTERVAL == 0" in surface
        and "OnceLock<bool>" in pane
        and "OnceLock" in surface
    ),
    "diagnostic logs expose model vs presentation width and direct-scene preservation": (
        "model_cell_width = model_width" in surface
        and "presentation_cell_width = visual_width" in surface
        and "direct_scene_preserved = true" in pane
    ),
    "run-dev wires opt-in layout/glyph targets without changing normal log level": (
        'NEXUS_TERMINAL_LAYOUT_TRACE:-0' in run_dev
        and 'nexus::terminal_layout=debug' in run_dev
        and 'NEXUS_TERMINAL_GLYPH_TRACE:-0' in run_dev
        and 'nexus::terminal_glyph=debug' in run_dev
    ),
    "manual fixture covers plain/complex emoji and Cmd-hover targets": (
        "PLAIN_EMOJI" in fixture
        and "COMPLEX_EMOJI" in fixture
        and "CMD-HOVER TARGET" in fixture
        and "https://example.com/nexus" in fixture
    ),
    "project metadata identifies iteration 126": (
        project.get("project_id") == "nexus-terminal" and int(project.get("iteration", 0)) >= 126
    ),
    "iteration-126 validator is wired into standard check": (
        "python3 scripts/validate-iteration-126.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 126 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 126 validation passed: {len(checks)}/{len(checks)}")
