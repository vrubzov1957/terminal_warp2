#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 123."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


pane = read("crates/nexus-ui/src/pane.rs")
session = read("crates/nexus-session/src/session.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
fallback = (
    read("crates/nexus-ui/src/font_fallback_map.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph_ranges.rs")
)
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/rich-geometry-stability-123.py")

checks = {
    "terminal cell width is pixel-snapped once like the Warp grid": (
        "fn snapped_terminal_cell_width_px" in pane
        and "width.round().max(1.0)" in pane
        and 'single_line_text_width(\n            "m"' in pane
    ),
    "PTY columns have a narrow geometry hysteresis instead of frame-to-frame toggling": (
        "fn stabilized_terminal_columns" in pane
        and "TERMINAL_COLUMN_HYSTERESIS_PX" in pane
        and "stabilized_terminal_columns(" in pane[pane.index("fn sync_pty_dimensions"):pane.index("fn attach_session_io")]
    ),
    "sub-cell pixel-only changes do not spam SIGWINCH": (
        "fn pty_resize_is_material" in pane
        and "suppressed sub-cell PTY geometry jitter" in pane
    ),
    "PTY sizing uses the same horizontal padding as terminal block paint": (
        "timeline_output_horizontal_padding_px(self.config.appearance.zoom) * 2.0" in pane
        and "let horizontal_inset = px(40.0);" not in pane
    ),
    "prepared terminal scenes consume PaneView's authoritative snapped cell width": (
        "terminal_cell_width: Pixels" in pane
        and "let cell_width = state.terminal_cell_width;" in pane
        and "normal_variant.cell_width" not in pane
    ),
    "terminal paint cache generation includes snapped cell width": (
        "self.terminal_cell_width_px.to_bits().hash(&mut hasher);" in pane
        and "Prepared terminal chunks embed the snapped grid cell width" in pane
    ),
    "ASCII shaping no longer creates a competing cell-width metric": (
        "struct TerminalGlyphVariant" in pane
        and "normal_cell_width" not in pane
        and "TerminalGlyphVariant { glyphs, cell_width" not in pane
    ),
    "plain media controls keep reference fallback semantics without changing terminal geometry": (
        (
            "pub fn terminal_renderer_presentation" in font_support
            and "0x23E9..=0x23F3" in font_support
        )
        or (
            'presentation_mode = "plain-symbol-probe"' in pane
            and "plain_single_scalar" in pane
            and "explicit_emoji" in pane
        )
        or (
            "Warp keeps the fallback role selected for the same scalar" in pane
            and "window.paint_emoji(origin, glyph.font_id, glyph.glyph_id, font_size)" in pane
        )
    ),
    "source fallback map remains Warp-compatible and cell occupancy stays model-owned": (
        "(0x23E9, 0x23F3)" in fallback
        and "TerminalFallbackRole::Emoji" in fallback
        and ("preferred_presentation = terminal_renderer_presentation" in pane
             or "preferred_presentation = terminal_glyph_presentation" in pane)
    ),
    "PTY reader buffer matches the reference 256KiB burst size without a settle timer": (
        "const PTY_CHUNK_SIZE: usize = 256 * 1024;" in session
        and "const TERMINAL_BURST_MAX_BYTES: usize = 256 * 1024;" in session
        and "PRESENTATION_SETTLE" not in session
    ),
    "unit regressions cover snapping hysteresis and resize suppression": (
        "terminal_cell_width_is_pixel_snapped_like_the_reference_grid" in pane
        and "terminal_columns_ignore_one_pixel_threshold_noise" in pane
        and "pty_resize_suppresses_sub_cell_pixel_only_jitter" in pane
    ),
    "manual fixture covers full-width rows and media-control glyphs": (
        "ROW_COUNT = 8" in fixture
        and "FRAME_COUNT = 180" in fixture
        and 'MEDIA = "⏩"' in fixture
        and "shutil.get_terminal_size" in fixture
    ),
    "project metadata identifies iteration 123": (
        project.get("project_id") == "nexus-terminal" and project.get("iteration", 0) >= 123
    ),
    "iteration-123 validator is wired into standard check": (
        "python3 scripts/validate-iteration-123.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 123 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 123 validation passed: {len(checks)}/{len(checks)}")
