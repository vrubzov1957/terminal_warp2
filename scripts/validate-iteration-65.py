#!/usr/bin/env python3
"""Dependency-free contracts for iteration 65 compile repair and exact-tail architecture."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
THEME = (ROOT / "crates/nexus-ui/src/theme.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_65_COMPILE_AND_EXACT_TAIL_PREPAINT_2026-08-07.md"

checks = {
    "ScrollbarHandle matches gpui-component typed geometry API": (
        "fn offset(&self) -> Point<Pixels>" in PANE
        and "fn set_offset(&self, offset: Point<Pixels>)" in PANE
        and "clamp_pixels(offset.x, -max_offset.width, px(0.0))" in PANE
        and "clamp_pixels(offset.y, -max_offset.height, px(0.0))" in PANE
        and "fn offset(&self) -> Point {" not in PANE
        and "fn set_offset(&self, offset: Point)" not in PANE
        and "-max_offset.x" not in PANE
        and "-max_offset.y" not in PANE
    ),
    "exact-tail sentinel is preserved rather than rewritten during render": (
        "if item_count > 0 && !self.timeline_at_tail()" in PANE
        and "already bottom-pinned, preserve GPUI's native Bottom sentinel" in PANE
        and "Normalize back to the real tail item" not in PANE
        and "if item_count > 0 && self.timeline_list.logical_scroll_top().item_ix >= item_count" not in PANE
    ),
    "exact-tail hit testing records actual GPUI prepaint geometry": (
        "painted_item_bounds: Vec<(usize, gpui::Bounds<Pixels>)>" in PANE
        and "fn record_painted_item_bounds" in PANE
        and "painted_item_bounds.clear();" in PANE
        and ".record_painted_item_bounds(index, bounds);" in PANE
        and "canvas(" in PANE
        and "bounds recorded from their actual prepaint pass" in PANE
        and "last_visible_bounds" not in PANE
    ),
    "prepaint hit-test geometry is frame local and covered by a Rust regression test": (
        "prepaint interaction geometry must never leak across frames" in PANE
        and "exact_tail_uses_prepainted_item_bounds_when_liststate_bounds_are_unavailable" in PANE
        and "pipeline.begin_frame(300);" in PANE
    ),
    "scrollbar remains a presentation adapter over the authoritative ListState": (
        "struct TimelineScrollbarHandle" in PANE
        and "list: ListState" in PANE
        and "self.list.scroll_px_offset_for_scrollbar()" in PANE
        and "self.list.max_offset_for_scrollbar()" in PANE
        and "self.list.set_offset_from_scrollbar(offset);" in PANE
        and "Scrollbar::vertical(&timeline_scrollbar_handle)" in PANE
        and ".scrollbar_show(ScrollbarShow::Always)" in PANE
    ),
    "iteration-64 text/block selection and simplified copy contracts remain intact": (
        "selected_blocks: HashSet<BlockId>" in PANE
        and "block_selection_anchor: Option<BlockId>" in PANE
        and "fn select_block_with_modifiers(" in PANE
        and '"Copy",' in PANE
        and '"Copy commands",' in PANE
        and '"Copy full output"' not in PANE
        and '"Copy visible output"' not in PANE
    ),
    "block filter polish remains RAM only with accent applied state and no retained footer": (
        "block_search_queries: HashMap<BlockId, String>" in PANE
        and "block_filter_regex: HashSet<BlockId>" in PANE
        and PANE.count("let filter_applied = filter_requested && filter_valid;") >= 2
        and PANE.count(".when(filter_applied, |this| this.bg(Palette::accent()))") >= 2
        and "retained output lines match the block filter" not in PANE
    ),
    "Private surface members are live instead of warning-suppressed dead code": (
        "pub const PRIVATE_SURFACE_HEX" in THEME
        and "pub fn private_surface()" in THEME
        and PANE.count("Palette::private_surface()") >= 2
        and "allow(dead_code)" not in THEME
    ),
    "historical exact-tail validators assert corrected behavior rather than superseded mechanism": (
        "prepaint-backed exact-tail interaction" in DECISIONS
        and "painted_item_bounds" in (ROOT / "scripts/validate-iteration-62.py").read_text()
        and "preserve GPUI's native Bottom sentinel" in (ROOT / "scripts/validate-iteration-64.py").read_text()
    ),
    "iteration 65 validation and project records are wired": (
        "python3 scripts/validate-iteration-65.py" in CHECK
        and PROJECT.get("iteration", 0) >= 65
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-65-work")
            or PROJECT.get("iteration", 0) > 65
        )
        and DOC.is_file()
        and "## 0.3.65 — 2026-08-07" in CHANGELOG
        and "## Iteration 65 compile repair and exact-tail prepaint geometry" in BUILD_NOTE
        and "## Iteration 65 — compile repair and native exact-tail sentinel" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 65 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 65 validation passed: {len(checks)}/{len(checks)}")
