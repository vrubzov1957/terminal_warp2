#!/usr/bin/env python3
"""Dependency-free contracts for iteration 64 exact-tail interaction and Warp-like block selection/copy UX."""

from pathlib import Path
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()


def const_value(name: str) -> float | None:
    match = re.search(rf"const {re.escape(name)}: f32 = ([0-9.]+);", PANE)
    return float(match.group(1)) if match else None


width = const_value("BLOCK_FILTER_POPOVER_WIDTH")
height = const_value("BLOCK_FILTER_CONTROL_HEIGHT")
text_size = const_value("BLOCK_FILTER_TEXT_SIZE")

checks = {
    "exact-tail ListState sentinel remains native instead of being rewritten during render": (
        "self.timeline_list.logical_scroll_top().item_ix >= item_count" in PANE
        and "already bottom-pinned, preserve GPUI's native Bottom sentinel" in PANE
        and "if item_count > 0 && !self.timeline_at_tail()" in PANE
        and "Normalize back to the real tail item" not in PANE
    ),
    "tail hit testing uses current prepaint geometry instead of stale sentinel-frame bounds": (
        "painted_item_bounds: Vec<(usize, gpui::Bounds<Pixels>)>" in PANE
        and "fn record_painted_item_bounds" in PANE
        and "bounds recorded from their actual prepaint pass" in PANE
        and ".record_painted_item_bounds(index, bounds);" in PANE
        and "fn visible_reaches_tail(&self, item_count: usize) -> bool" in PANE
    ),
    "timeline scrollbar remains ListState-backed and clamps impossible sentinel offsets": (
        "struct TimelineScrollbarHandle" in PANE
        and "list: ListState" in PANE
        and "fn offset(&self) -> Point<Pixels>" in PANE
        and "fn set_offset(&self, offset: Point<Pixels>)" in PANE
        and "let offset = self.list.scroll_px_offset_for_scrollbar();" in PANE
        and "let max_offset = self.list.max_offset_for_scrollbar();" in PANE
        and "clamp_pixels(offset.y, -max_offset.height, px(0.0))" in PANE
        and "Scrollbar::vertical(&timeline_scrollbar_handle)" in PANE
        and ".scrollbar_show(ScrollbarShow::Always)" in PANE
    ),
    "text selection and whole-block selection are separate state machines": (
        "selected_blocks: HashSet<BlockId>" in PANE
        and "block_selection_anchor: Option<BlockId>" in PANE
        and "pending_block_click: Option<BlockId>" in PANE
        and "let selected_block_ids = self.selected_blocks.clone();" in PANE
        and "self.selected_blocks.clear();" in PANE
        and "self.timeline_selection = None;" in PANE
    ),
    "plain click selects one block while platform and shift modifiers support multi-select": (
        "fn select_single_block(&mut self, block_id: BlockId)" in PANE
        and "fn select_block_with_modifiers(" in PANE
        and "if shift {" in PANE
        and "if platform {" in PANE
        and ".extend(blocks[start..=end].iter().copied());" in PANE
    ),
    "context actions preserve an existing multi-block selection and three-dot mouse-down is isolated": (
        "fn prepare_block_context_selection(&mut self, block_id: BlockId)" in PANE
        and "if !self.selected_blocks.contains(&block_id)" in PANE
        and PANE.count("this.prepare_block_context_selection(id);") >= 4
        and PANE.count("cx.stop_propagation();") > 10
        and PANE.count("virtual-block-menu-") >= 1
    ),
    "block copy menu is reduced to Copy and Copy commands with text-selection precedence": (
        '"Copy",' in PANE
        and '"Copy commands",' in PANE
        and "fn copy_block_actions(" in PANE
        and "if !commands_only && self.timeline_selection_range().is_some()" in PANE
        and "return self.copy_timeline_selection(cx);" in PANE
        and all(label not in PANE for label in (
            '"Copy selected text"',
            '"Copy command/output"',
            '"Copy full output"',
            '"Copy visible output"',
        ))
    ),
    "filter popover is smaller than iteration 63 and no yellow retained-filter footer remains": (
        width is not None and width <= 296.0
        and height is not None and height <= 18.0
        and text_size is not None and text_size <= 9.0
        and "retained output lines match the block filter" not in PANE
    ),
    "applied filter funnel is driven by valid non-empty RAM filter state": (
        PANE.count("let filter_applied = filter_requested && filter_valid;") >= 2
        and PANE.count(".when(filter_applied, |this| this.bg(Palette::accent()))") >= 2
        and "block.filter_query.is_some() && filter_requested" not in PANE
    ),
    "iteration 64 validation and project records are wired": (
        "python3 scripts/validate-iteration-64.py" in CHECK
        and PROJECT.get("iteration", 0) >= 64
        and PROJECT.get("project_id") == "nexus-terminal"
        and "iteration-" in PROJECT.get("candidate_path", "")
        and (ROOT / "docs/ITERATION_64_TAIL_SELECTION_AND_BLOCK_ACTIONS_2026-08-07.md").is_file()
        and "## 0.3.64 — 2026-08-07" in CHANGELOG
        and "## Iteration 64 exact-tail selection and block actions" in BUILD_NOTE
        and "## Iteration 64 — exact-tail selection and block actions" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 64 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 64 validation passed: {len(checks)}/{len(checks)}")
