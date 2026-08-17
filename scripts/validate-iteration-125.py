#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 125."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


pane = read("crates/nexus-ui/src/pane.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
fallback = (
    read("crates/nexus-ui/src/font_fallback_map.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph_ranges.rs")
)
terminal_surface = read("crates/nexus-session/src/terminal_surface.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")

checks = {
    "emoji-mapped scalars keep Warp's emoji fallback role instead of probing Symbols2": (
        "Warp keeps the fallback role selected for the same scalar" in pane
        and 'presentation_mode = "plain-symbol-probe"' not in pane
        and 'let probe_core = format!("{glyph_text}\\u{fe0e}")' not in pane
        and "TerminalGlyphPresentation::Emoji => state.emoji_font_family.as_ref()" in pane
    ),
    "reference emoji ranges still route the reported glyphs to Noto Color Emoji": (
        "(0x23E9, 0x23F3)" in fallback
        and "(0x2705, 0x2705)" in fallback
        and "(0x1F4FF, 0x1F53D)" in fallback
        and 'fallback_role_for_grapheme("✅")' in fallback
        and 'fallback_role_for_grapheme("🔄")' in fallback
    ),
    "terminal paint submits emoji at the configured terminal font size like Warp": (
        "window.paint_emoji(origin, glyph.font_id, glyph.glyph_id, font_size)" in pane
        and "font_size * paint_scale" not in pane
        and "fn terminal_plain_emoji_paint_scale" not in pane
        and "compact_emoji_advance" not in pane
    ),
    "glyph raster metrics never advance later terminal cells": (
        "glyph_x = scene_bounds.origin.x + chunk.cell_width * f32::from(cell.column)" in pane
        and "Terminal cells own horizontal geometry" in pane
        and "column = end_column" in pane
    ),
    "authoritative 1/2-cell occupancy still comes from alacritty WIDE_CHAR state": (
        "Flags::WIDE_CHAR" in terminal_surface
        and "Flags::WIDE_CHAR_SPACER" in terminal_surface
        and "cell_widths.push(width)" in terminal_surface
    ),
    "one-cell model glyphs may visually overhang without shifting the next model column": (
        "terminal_scene_keeps_model_width_independent_from_emoji_artwork" in pane
        and 'text: "A⚠B".to_owned()' in pane
        and 'cell_widths: vec![1, 1, 1]' in pane
        and "assert_eq!(narrow_columns, vec![0, 1, 2])" in pane
    ),
    "two-cell model glyphs preserve their two-column terminal span": (
        'text: "A✅B".to_owned()' in pane
        and 'cell_widths: vec![1, 2, 1]' in pane
        and "assert_eq!(wide_columns, vec![0, 1, 3])" in pane
    ),
    "explicit text and emoji presentation selectors remain distinct": (
        "terminal_text_presentation_candidate" in font_support
        and 'terminal_glyph_presentation("⏩\\u{fe0e}", 1)' in font_support
        and 'terminal_glyph_presentation("⏩\\u{fe0f}", 2)' in font_support
    ),
    "glyph trace reports raw codepoints, selected role and model width without fake scale metadata": (
        'format!("U+{:04X}"' in pane
        and "model_cell_width = glyph.cell_width" in pane
        and "presentation_mode" in pane
        and "shaped_fonts = ?shaped_fonts" in pane
        and "compact_emoji_paint_scale" not in pane
    ),
    "project metadata identifies iteration 125": (
        project.get("project_id") == "nexus-terminal" and int(project.get("iteration", 0)) >= 125
    ),
    "iteration-125 validator is wired into standard check": (
        "python3 scripts/validate-iteration-125.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 125 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 125 validation passed: {len(checks)}/{len(checks)}")
