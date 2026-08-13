#!/usr/bin/env python3
"""Dependency-free contracts for iteration 59's compile repair and render audit."""

from pathlib import Path
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())


def body_between(start: str, end: str) -> str:
    start_index = PANE.find(start)
    end_index = PANE.find(end, start_index + len(start))
    if start_index < 0 or end_index < 0:
        return ""
    return PANE[start_index:end_index]


COLOR_BODY = body_between("fn terminal_fast_color", "fn terminal_fast_foreground")
FOREGROUND_BODY = body_between("fn terminal_fast_foreground", "fn terminal_fast_background")
BACKGROUND_BODY = body_between(
    "fn terminal_fast_background", "fn render_timeline_virtual_terminal_scene_chunk"
)
OVERDRAW_BODY = body_between("fn timeline_overdraw_pixels", "struct TimelineOutputMerge")
PREPARE_BODY = body_between("    fn prepare_chunk(", "    fn take_activity(")
DIRECT_RENDER_BODY = body_between(
    "fn render_timeline_virtual_terminal_scene_chunk",
    "fn render_timeline_virtual_block_footer",
)
TIMELINE_LIST_BODY = body_between(
    "        let virtual_list = list(", "        let scroll_block_to_bottom ="
)

checks = {
    "terminal color tokens resolve to RGBA": bool(
        re.search(
            r"fn terminal_fast_color\(token: TerminalColorToken\) -> gpui::Rgba\s*\{",
            PANE,
        )
    ),
    "palette arms remain RGBA without premature conversion": (
        "Palette::terminal_foreground()," in COLOR_BODY
        and "Palette::background()," in COLOR_BODY
        and ".into()" not in COLOR_BODY
    ),
    "faint opacity is applied before the HSLA boundary": (
        "let foreground = terminal_fast_color(color.color);" in FOREGROUND_BODY
        and "rgba_opacity_local(foreground, 0.68).into()" in FOREGROUND_BODY
        and "foreground.into()" in FOREGROUND_BODY
    ),
    "background converts once at the paint boundary": (
        "terminal_fast_color(color).into()" in BACKGROUND_BODY
    ),
    "overdraw remains bounded and premeasures terminal rows": (
        (
            "row_height * TIMELINE_OUTPUT_CHUNK_LINES as f32" in OVERDRAW_BODY
            and ".clamp(192.0, 640.0)" in OVERDRAW_BODY
        )
        or (
            "const PREFETCH_ROWS: f32 = 8.0" in OVERDRAW_BODY
            and ".clamp(96.0, 256.0)" in OVERDRAW_BODY
        )
    ),
    "overdraw behavior has a Rust regression test or iteration-115 reduced-margin contract": (
        "fn timeline_overdraw_covers_one_output_chunk()" in PANE
        or (
            "const PREFETCH_ROWS: f32 = 8.0" in PANE
            and "fn timeline_overdraw_is_small_and_bounded_after_content_addressed_caching()" in PANE
        )
    ),
    "font variants are shaped lazily per requested chunk": (
        "fn warm_variants(" not in PANE
        and "prepared_variants" in PREPARE_BODY
        and "shape_variant(TerminalFontVariant::NORMAL" in PREPARE_BODY
        and "TerminalFontVariant::ALL.get(variant_index)" in PREPARE_BODY
    ),
    "direct renderer clips rows through the GPUI content mask": (
        "window.content_mask().bounds" in DIRECT_RENDER_BODY
        and "first_row" in DIRECT_RENDER_BODY
        and "last_row" in DIRECT_RENDER_BODY
    ),
    "direct chunks paint cached glyphs without a private layer": (
        "window.paint_glyph(" in DIRECT_RENDER_BODY
        and "window.paint_layer(" not in DIRECT_RENDER_BODY
    ),
    "heterogeneous timeline retains variable-height GPUI list": (
        bool(TIMELINE_LIST_BODY)
        and "let virtual_list = list(" in TIMELINE_LIST_BODY
        and "uniform_list(" not in TIMELINE_LIST_BODY
    ),
    "current check workflow runs iteration 58 and 59 contracts": (
        "python3 scripts/validate-iteration-58.py" in CHECK
        and "python3 scripts/validate-iteration-59.py" in CHECK
    ),
    "iteration 59 metadata and architecture note remain registered": (
        PROJECT.get("iteration", 0) >= 59
        and PROJECT.get("project_id") == "nexus-terminal"
        and (ROOT / "docs/ITERATION_59_COMPILE_FIX_RENDER_AUDIT_2026-08-05.md").is_file()
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 59 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 59 validation passed: {len(checks)}/{len(checks)}")
