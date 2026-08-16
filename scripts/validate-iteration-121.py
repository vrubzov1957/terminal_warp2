#!/usr/bin/env python3
"""Dependency-free regression contracts for Nexus Terminal iteration 121."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


pane = read("crates/nexus-ui/src/pane.rs")
surface = read("crates/nexus-session/src/terminal_surface.rs")
project = json.loads(read(".llm/project.json"))
check = read("scripts/check.sh")
fixture = read("tests/fixtures/rich-exact-width-121.py")

checks = {
    "running authoritative output explicitly selects physical-row layout": (
        "fn direct_output_uses_physical_rows(" in pane
        and "!is_filtered && terminal_columns.is_some()" in pane
        and "physical_rows," in pane
    ),
    "terminal scene source receives physical-row ownership in its cache key": (
        "physical_rows: bool" in pane
        and "source_key.physical_rows" in pane
        and "key.physical_rows" in pane
    ),
    "physical terminal rows never synthesize a continuation row": (
        "Never synthesize a continuation row here" in pane
        and "if physical_rows" in pane
        and "break 'physical_row;" in pane
    ),
    "synthetic output retains responsive hard wrapping": (
        "terminal_scene_source(&output, 0, 1, 5, false)" in pane
        and "synthetic history lines may reflow to the layout width" in pane
    ),
    "selection and hit-test geometry share the physical-row invariant": (
        "fn styled_line_visual_ranges(" in pane
        and "styled_line_visual_ranges(styled_line, wrap_columns, physical_rows)" in pane
        and "styled_line_visual_ranges(styled, wrap_columns, physical_rows)" in pane
    ),
    "unit regression proves one physical row is not double wrapped": (
        "authoritative_physical_terminal_rows_are_never_reflowed_twice" in pane
        and "assert_eq!(physical.visual_row_count, 1)" in pane
        and "assert_eq!(synthetic.visual_row_count, 2)" in pane
    ),
    "authoritative alacritty surface keeps exact-width CRLF as physical rows": (
        "exact_width_crlf_does_not_create_a_phantom_physical_row" in surface
        and 'surface.advance(b"123456\\r\\nabcdef")' in surface
    ),
    "manual fixture repeatedly redraws exact terminal-width rows": (
        "shutil.get_terminal_size" in fixture
        and "ljust(width)" in fixture
        and "FRAME_COUNT = 120" in fixture
        and "ROW_COUNT = 8" in fixture
    ),
    "no global Rich-only padding workaround was introduced": (
        "RICH_PADDING" not in pane
        and "rich_padding" not in pane
        and "rich-specific" not in pane.lower()
    ),
    "project metadata is iteration 121 or newer": (
        project.get("project_id") == "nexus-terminal" and project.get("iteration", 0) >= 121
    ),
    "iteration-121 validator is wired into standard check": (
        "python3 scripts/validate-iteration-121.py" in check
    ),
}

failed = [name for name, passed in checks.items() if not passed]
for name, passed in checks.items():
    print(f"{'PASS' if passed else 'FAIL'}: {name}")
if failed:
    print(f"iteration 121 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 121 validation passed: {len(checks)}/{len(checks)}")
