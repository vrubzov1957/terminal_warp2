#!/usr/bin/env python3
"""Dependency-free architecture/regression contracts for Nexus Terminal iteration 122."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


pane = read("crates/nexus-ui/src/pane.rs")
surface = read("crates/nexus-session/src/terminal_surface.rs")
session = read("crates/nexus-session/src/session.rs")
block = read("crates/nexus-domain/src/block.rs")
fallback = (read("crates/nexus-ui/src/font_fallback_map.rs") + "\n" + read("crates/nexus-domain/src/terminal_glyph.rs") + "\n" + read("crates/nexus-domain/src/terminal_glyph_ranges.rs"))
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/rich-frame-coherence-122.py")

checks = {
    "wakeup delivery no longer freezes terminal contents": (
        "terminal frame gate delivered coalesced redraw hint" in pane
        and "pending_terminal_wakeup = Some(wakeup)" in pane
        and "surface.frame_for_active_block(max_live_lines)" not in pane[pane.index("let terminal_task"):pane.index("self._tasks.push(terminal_task)")]
    ),
    "GPUI render samples the authoritative model at presentation time": (
        "fn refresh_terminal_surface_frame_for_render" in pane
        and "self.refresh_terminal_surface_frame_for_render();" in pane
        and "record_terminal_paint_revision" in pane
    ),
    "active block owns a monotonic maximum terminal-row extent": (
        "max_absolute_line: i64" in surface
        and "anchor.max_absolute_line = anchor.max_absolute_line.max(reached_absolute)" in surface
        and "frame_for_block(max_live_lines, false)" in surface
    ),
    "completion is the only trailing-blank trim boundary": (
        "pub fn frame_for_completed_block" in surface
        and "frame_for_block(max_live_lines, true)" in surface
        and "frame_for_completed_block(max_live_lines.max(1))" in session
    ),
    "frozen terminal output persists its original column geometry": (
        "pub output_terminal_columns: Option<u16>" in block
        and "Some(frame.columns)" in session
        and ".or(block.output_terminal_columns)" in pane
    ),
    "completed authoritative rows stay physical instead of being rewrapped": (
        "!is_filtered && terminal_columns.is_some()" in pane
        and "if !is_filtered" in pane
        and "direct_output_wrap_columns(false, false, Some(134), 132), 134" in pane
    ),
    "Rich erase-redraw unit regression keeps live height stable then trims on finish": (
        "active_rich_extent_does_not_collapse_during_erase_redraw_phase" in surface
        and "assert_eq!(active.lines.len(), 3)" in surface
        and "assert_eq!(completed.lines.len(), 1)" in surface
    ),
    "Warp media-control fallback mapping is source-compatible": (
        "(0x23E9, 0x23F3)" in fallback
        and "fallback_role_for_grapheme(\"⏩\")" in fallback
        and "Some(TerminalFallbackRole::Emoji)" in fallback
    ),
    "Braille remains a compact Symbols 2 fallback": (
        "(0x2800, 0x28FF)" in fallback
        and "fallback_role_for_grapheme(\"⠋\")" in fallback
        and "Some(TerminalFallbackRole::Symbols2)" in fallback
    ),
    "manual tiny-write fixture stresses fixed-height redraws": (
        "ROW_COUNT = 10" in fixture
        and "FRAME_COUNT = 240" in fixture
        and "SPLIT_DELAY = 0.001" in fixture
        and 'emit("\\x1b[2K")' in fixture
    ),
    "project metadata identifies iteration 122 or later": (
        project.get("project_id") == "nexus-terminal"
        and isinstance(project.get("iteration"), int)
        and project.get("iteration", 0) >= 122
    ),
    "iteration-122 validator is wired into standard check": (
        "python3 scripts/validate-iteration-122.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 122 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 122 validation passed: {len(checks)}/{len(checks)}")
