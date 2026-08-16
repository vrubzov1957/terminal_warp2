#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 127."""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


domain = read("crates/nexus-domain/src/terminal_glyph.rs")
ranges = read("crates/nexus-domain/src/terminal_glyph_ranges.rs")
surface = read("crates/nexus-session/src/terminal_surface.rs")
font_support = read("crates/nexus-ui/src/font_support.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/terminal-fallback-width-127.py")
importer = read("tools/import-warp-terminal-fallback.py")


def range_count(const_name: str) -> int:
    start = ranges.index(f"pub(super) const {const_name}")
    end = ranges.index("];", start)
    return len(re.findall(r"\(0x[0-9A-F]+, 0x[0-9A-F]+\)", ranges[start:end]))


checks = {
    "generated fallback data is pinned to the supplied Warp snapshot": (
        "f68325c17ebc474c11129d3555d91dfb6b422b5ccc7578112cbb69b3524a6b4d" in ranges
        and range_count("WARP_SYMBOLS2_RANGES") == 135
        and range_count("WARP_NERD_RANGES") == 120
        and range_count("WARP_EMOJI_RANGES") == 143
    ),
    "runtime lookup uses generated exact ranges instead of broad handwritten buckets": (
        "WARP_EMOJI_RANGES" in domain
        and "WARP_SYMBOLS2_RANGES" in domain
        and "WARP_NERD_RANGES" in domain
        and "0x2300..=0x27FF" not in domain
        and "const SYMBOLS2_RANGES" not in domain
        and "const NERD_RANGES" not in domain
    ),
    "large generated fallback tables are binary searched": (
        "binary_search_by" in domain
        and "Ordering::Less" in domain
        and "Ordering::Greater" in domain
        and "Ordering::Equal" in domain
    ),
    "lightning follows Warp Hack Nerd routing instead of Symbols2/emoji": (
        'fallback_role_for_grapheme("⚡")' in domain
        and "Some(TerminalFallbackRole::Nerd)" in domain
        and 'terminal_glyph_presentation("⚡", 1)' in font_support
        and "TerminalGlyphPresentation::NerdSymbol" in font_support
    ),
    "known reference glyphs retain deterministic family roles": (
        'fallback_role_for_grapheme("✅")' in domain
        and 'fallback_role_for_grapheme("🔄")' in domain
        and 'fallback_role_for_grapheme("⏩")' in domain
        and 'fallback_role_for_grapheme("⏳")' in domain
        and 'fallback_role_for_grapheme("⠋")' in domain
        and 'fallback_role_for_grapheme("⌘")' in domain
    ),
    "unbundled Warp families are not silently coerced to the wrong font": (
        "other warp fallback families" in ranges.lower()
        and "coercing them into Symbols2/Nerd" in domain
        and "fallback_role_for_scalar('⎰'), None" in domain
    ),
    "plain mapped fallback glyphs can compact to one block cell regardless of family": (
        "fallback_role_for_scalar(first).is_some()" in domain
        and 'terminal_presentation_cell_width("⚡", 2), 1' in domain
        and 'terminal_presentation_cell_width("✅", 2), 1' in domain
        and 'terminal_presentation_cell_width("⌘", 2), 1' in domain
    ),
    "complex emoji, explicit VS16 and ordinary CJK keep model width": (
        'terminal_presentation_cell_width("👩‍💻", 2), 2' in domain
        and 'terminal_presentation_cell_width("✅\\u{fe0f}", 2), 2' in domain
        and 'terminal_presentation_cell_width("界", 2), 2' in domain
        and "grapheme.contains('\\u{200d}')" in domain
        and "grapheme.contains('\\u{20e3}')" in domain
    ),
    "active and completed semantic blocks share the same fallback-width snapshot path": (
        "compact_reference_fallback: bool" in surface
        and "terminal_presentation_cell_width(&text, model_width)" in surface
        and "self.frame_for_block(max_live_lines, false)" in surface
        and "self.frame_for_block(max_live_lines, true)" in surface
    ),
    "authoritative-surface regression covers lightning block width versus literal viewport width": (
        "block_snapshot_compacts_warp_nerd_lightning_without_changing_viewport_model_width" in surface
        and 'surface.advance("A⚡B".as_bytes())' in surface
        and "block_widths.starts_with(&[1, 1, 1])" in surface
        and "viewport_widths.starts_with(&[1, 2, 1])" in surface
    ),
    "classic/alternate viewport remains literal authoritative model geometry": (
        "fn snapshot_viewport_rows" in surface
        and "false," in surface[surface.index("fn snapshot_viewport_rows"):surface.index("fn styled_line_from_grid")]
    ),
    "sampled layout diagnostics report the selected fallback family role": (
        "fallback_role = ?fallback_role_for_grapheme(grapheme)" in surface
        and "model_cell_width = model_width" in surface
        and "presentation_cell_width = visual_width" in surface
    ),
    "fallback importer is reproducible and limited to bundled families": (
        "NOTO_SANS_SYMBOLS_2" in importer
        and "HACK_NERD_FONT" in importer
        and "NOTO_COLOR_EMOJI" in importer
        and "only the three fallback families" in importer
        and "silently redirected to the wrong font" in importer
    ),
    "iteration-127 fixture covers lightning, existing mapped glyphs and wide controls": (
        "nerd-lightning" in fixture
        and "emoji-check" in fixture
        and "emoji-refresh" in fixture
        and "symbols2-braille" in fixture
        and "wide-cjk" in fixture
        and "complex-emoji" in fixture
        and "explicit-vs16" in fixture
    ),
    "project metadata identifies iteration 127": (
        project.get("project_id") == "nexus-terminal" and int(project.get("iteration", 0)) >= 127
    ),
    "iteration-127 validator is wired into the standard check": (
        "python3 scripts/validate-iteration-127.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 127 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 127 validation passed: {len(checks)}/{len(checks)}")
