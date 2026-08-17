#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 124."""
from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def sha256(path: str) -> str:
    return hashlib.sha256((ROOT / path).read_bytes()).hexdigest()


pane = read("crates/nexus-ui/src/pane.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
fallback = (
    read("crates/nexus-ui/src/font_fallback_map.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph.rs")
    + "\n"
    + read("crates/nexus-domain/src/terminal_glyph_ranges.rs")
)
session = read("crates/nexus-session/src/session.rs")
terminal_surface = read("crates/nexus-session/src/terminal_surface.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/terminal-glyph-parity-124.py")

font_hashes = {
    "assets/fonts/fallback/NotoColorEmoji-Regular.ttf": "105802ccd26ef5ef5ddb3bfa7ea43052d55eaaf09f74381320d044184931725a",
    "assets/fonts/fallback/NotoSansSymbols2-Regular.ttf": "eef366001e4ac2bbccd9833dbbf388a80d7fbd87966f5026ec2d9883263f5ee9",
    "assets/fonts/fallback/HackNerdFont-Regular.ttf": "0b4da1253399c686cd1c060021d710dc4eebaa4a4e9d76cac9c62a287c9569ce",
    "assets/fonts/hack/Hack-Regular.ttf": "15f55cc0c85a2988d2b4b3a8cdb5d77fdfbaf319e1bb5309d725db9818fb7125",
}

checks = {
    "Warp emoji supplementary policy is represented by explicit ranges rather than a broad plane catch-all": (
        ("WARP_EMOJI_SUPPLEMENTARY_RANGES" in fallback or "WARP_EMOJI_RANGES" in fallback)
        and "(0x1F4FF, 0x1F53D)" in fallback
        and "(0x1FAF0, 0x1FAF8)" in fallback
        and "0x1F000..=0x1FAFF" not in fallback
    ),
    "reference problem scalars remain distinct and are never remapped to each other": (
        'fallback_role_for_grapheme("🔄")' in fallback
        and 'fallback_role_for_grapheme("⏳")' in fallback
        and "fallback_policy_never_substitutes_one_scalar_for_another" in fallback
        and 'replace("🔄"' not in pane
        and 'replace("⏳"' not in pane
    ),
    "iteration-123 hard-coded media-control renderer exception is removed": (
        "terminal_renderer_presentation" not in font_support
        and "terminal_renderer_presentation" not in pane
        and "0x23E9..=0x23F3" not in font_support
    ),
    "plain emoji fallback preserves the exact scalar and uses a deterministic reference role": (
        (
            'presentation_mode = "plain-symbol-probe"' in pane
            and 'let probe_core = format!("{glyph_text}\\u{fe0e}")' in pane
            and "probe_has_glyph && !probe_uses_emoji" in pane
            and "state.symbol_font_family.as_ref()" in pane
        )
        or (
            "Warp keeps the fallback role selected for the same scalar" in pane
            and "TerminalGlyphPresentation::Emoji => state.emoji_font_family.as_ref()" in pane
        )
    ),
    "explicit emoji sequences are never downgraded to a text fallback": (
        (
            "let plain_single_scalar = !explicit_emoji" in pane
            and "&& !explicit_text" in pane
            and "glyph_text.chars().count() == 1" in pane
        )
        or (
            'presentation_mode = "plain-symbol-probe"' not in pane
            and "let explicit_emoji = glyph_text.contains('\\u{fe0f}')" in pane
        )
    ),
    "plain color emoji artwork is renderer-owned while terminal occupancy remains model-owned": (
        (
            "compact_emoji_advance: Option<Pixels>" in pane
            and "fn terminal_plain_emoji_paint_scale" in pane
            and "font_size * paint_scale" in pane
        )
        or (
            "window.paint_emoji(origin, glyph.font_id, glyph.glyph_id, font_size)" in pane
            and "glyph_x = scene_bounds.origin.x + chunk.cell_width * f32::from(cell.column)" in pane
        )
    ),
    "emoji rendering never rewrites alacritty cell width or terminal columns": (
        "let cell_width = state.terminal_cell_width;" in pane
        and "compact_emoji_advance" not in terminal_surface
        and "WIDE_CHAR" in terminal_surface
    ),
    "glyph diagnostics expose raw codepoints and authoritative model width": (
        'format!("U+{:04X}"' in pane
        and "model_cell_width = glyph.cell_width" in pane
        and "presentation_mode" in pane
        and "shaped_fonts = ?shaped_fonts" in pane
    ),
    "manual fixture distinguishes hourglass from circular arrows without substitution": (
        '"plain hourglass", "⏳"' in fixture
        and '"plain circular arrows", "🔄"' in fixture
        and "no scalar substitution" in fixture.lower()
    ),
    "reference fallback policy keeps fast-forward and hourglass in the emoji role": (
        "(0x23E9, 0x23F3)" in fallback
        and 'terminal_glyph_presentation("⏩", 1)' in font_support
        and 'terminal_glyph_presentation("⏳", 1)' in font_support
    ),
    "verified terminal font payloads required by include_bytes are present": all(
        (ROOT / path).is_file() and sha256(path) == expected
        for path, expected in font_hashes.items()
    ),
    "PTY transport remains 256KiB and does not reintroduce presentation settle heuristics": (
        "const PTY_CHUNK_SIZE: usize = 256 * 1024;" in session
        and "PRESENTATION_SETTLE" not in session
    ),
    "one authoritative terminal surface remains the source of model cell widths": (
        "alacritty_terminal" in terminal_surface
        and "WIDE_CHAR" in terminal_surface
        and "cell_width" in terminal_surface
    ),
    "unit regression covers separation of model columns from emoji artwork": (
        (
            "plain_color_emoji_artwork_is_capped_to_one_terminal_cell_without_changing_occupancy" in pane
            and "terminal_plain_emoji_paint_scale(px(16.0), px(8.0))" in pane
        )
        or (
            "terminal_scene_keeps_model_width_independent_from_emoji_artwork" in pane
            and 'cell_widths: vec![1, 2, 1]' in pane
            and 'cell_widths: vec![1, 1, 1]' in pane
        )
    ),
    "project metadata identifies iteration 124": (
        project.get("project_id") == "nexus-terminal" and int(project.get("iteration", 0)) >= 124
    ),
    "iteration-124 validator is wired into standard check": (
        "python3 scripts/validate-iteration-124.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 124 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 124 validation passed: {len(checks)}/{len(checks)}")
