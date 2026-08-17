#!/usr/bin/env python3
"""Dependency-free contracts for iteration 60 terminal UX and session continuity."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
PROJECTION = (ROOT / "crates/nexus-terminal/src/projection.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()


def body_between(text: str, start: str, end: str) -> str:
    start_index = text.find(start)
    end_index = text.find(end, start_index + len(start)) if start_index >= 0 else -1
    if start_index < 0 or end_index < 0:
        return ""
    return text[start_index:end_index]


TAB_BACKGROUND = body_between(
    WORKSPACE, "fn background(self, selected: bool)", "#[derive(Clone, Copy, Debug, PartialEq)]"
)
SSH_REPLACE = body_between(WORKSPACE, "    fn replace_ssh_tab(", "    fn connect_ssh_host(")
SEARCH_OPEN = body_between(PANE, "    fn open_workspace_search_mode(", "    fn refresh_workspace_search(")
EDITOR = body_between(PANE, "        let editor_surface: Option<AnyElement>", "        root.child(")
VIRTUAL_RESTORED = body_between(
    PANE, ".when_some(restored_context, |this, restored|", ".when(!startup_lines.is_empty()"
)
ITEM_RESTORED = body_between(
    PANE, "TimelineVirtualItem::Restored(restored) =>", "TimelineVirtualItem::StartupHeader(title)"
)
CSI_J = body_between(PROJECTION, "            'J' => {", "            'K' =>")
VIRTUAL_HIT_TEST = body_between(
    PANE, "    fn timeline_virtual_item_at_position(", "    fn timeline_text_offset_at_position("
)
TEXT_HIT_TEST = body_between(
    PANE, "    fn timeline_text_offset_at_position(", "    fn legacy_timeline_text_offset_at_position("
)
BLOCK_HIT_TEST = body_between(
    PANE, "    fn timeline_block_at_virtual_position(", "    fn timeline_block_needs_scroll_to_bottom("
)
SNAPSHOT_RECEIVE = body_between(
    PANE, "if snapshot.visual_epoch != this.snapshot.visual_epoch", "if !this.restored_blocks.is_empty()"
)

checks = {
    "standard and custom tabs use dark inactive and lighter selected states": (
        "(Self::Standard, true) => Palette::surface()" in TAB_BACKGROUND
        and "(Self::Standard, false) => Palette::background()" in TAB_BACKGROUND
        and "(custom, true) => custom.swatch()" in TAB_BACKGROUND
        and "(custom, false) => rgba_opacity(custom.swatch(), 0.72)" in TAB_BACKGROUND
    ),
    "restored-session notices are centered and cardless in both timeline paths": (
        VIRTUAL_RESTORED.count(".items_center()") >= 1
        and ITEM_RESTORED.count(".items_center()") >= 1
        and all(token not in VIRTUAL_RESTORED for token in (".border_1()", ".rounded_lg()", ".bg(Palette::surface_muted())"))
        and all(token not in ITEM_RESTORED for token in (".border_1()", ".rounded_lg()", ".bg(Palette::surface_muted())"))
    ),
    "composer editor no longer owns a rounded bordered background card": (
        bool(EDITOR)
        and ".rounded_lg()" not in EDITOR
        and ".border_1()" not in EDITOR
        and ".bg(Palette::surface_muted())" not in EDITOR
    ),
    "timeline exposes an always-visible ListState-backed position scrollbar": (
        (
            "Scrollbar::vertical(&self.timeline_list)" in PANE
            or (
                "struct TimelineScrollbarHandle" in PANE
                and "list: ListState" in PANE
                and "TimelineScrollbarHandle::new(&self.timeline_list)" in PANE
                and "Scrollbar::vertical(&timeline_scrollbar_handle)" in PANE
            )
        )
        and '.id("timeline-position-scrollbar")' in PANE
        and ".scrollbar_show(ScrollbarShow::Always)" in PANE
    ),
    "timeline selection hit testing has a logical-tail fallback": (
        "timeline_fallback_item_range(item_count, logical_item)" in VIRTUAL_HIT_TEST
        and "self.timeline_virtual_item_at_position(position)?" in TEXT_HIT_TEST
        and "self.timeline_virtual_item_at_position(position)?" in BLOCK_HIT_TEST
        and "fn timeline_tail_hit_test_fallback_covers_the_visible_tail_window()" in PANE
    ),
    "SSH reconnect keeps bounded tab history lineage and draft while opening a new session": (
        "persisted_snapshot(" in SSH_REPLACE
        and "MAX_PERSISTED_BLOCKS_PER_TAB" in SSH_REPLACE
        and "MAX_PERSISTED_OUTPUT_PER_TAB" in SSH_REPLACE
        and "tab_lineage_id()" in SSH_REPLACE
        and "PaneView::new_restored_ssh(" in SSH_REPLACE
        and "seed_restored_snapshot(restored_snapshot, restored_draft" in SSH_REPLACE
    ),
    "rich semantic output preserves terminal underline decoration and Command-open targets": (
        PANE.count(".when(style.underline") >= 2
        and PANE.count(".when(run.style.underline") >= 2
        and "event.modifiers.platform && this.timeline_selection.is_none()" in PANE
        and "this.activate_output_target(" in PANE
    ),
    "PTY full-display erase clears semantic history outside alternate screen": (
        (
            (
                "matches!(mode, 2 | 3)" in CSI_J
                and "!self.snapshot.modes.alternate_screen" in CSI_J
                and "self.clear_visual_history();" in CSI_J
            )
            or (
                "if action == 'J'" in PROJECTION
                and "matches!(mode, 2 | 3) && !self.snapshot.modes.alternate_screen" in PROJECTION
                and "self.clear_visual_history();" in PROJECTION
            )
        )
        and "self.snapshot.visual_epoch = self.snapshot.visual_epoch.wrapping_add(1);" in PROJECTION
        and "fn full_display_erase_clears_semantic_block_history_from_pty_signal()" in PROJECTION
        and "fn alternate_screen_erase_does_not_clear_semantic_history()" in PROJECTION
    ),
    "visual epoch clear also retires restored and mini-app synthetic blocks": (
        "block.flags.removed_from_timeline = true;" in SNAPSHOT_RECEIVE
        and "this.restored_blocks" in SNAPSHOT_RECEIVE
        and "this.mini_app_blocks" in SNAPSHOT_RECEIVE
    ),
    "workspace file search refuses SSH panes instead of searching local cwd": (
        "matches!(self.snapshot.pane_kind, PaneKind::Ssh { .. })" in SEARCH_OPEN
        and "self.snapshot.cwd_is_remote" in SEARCH_OPEN
        and "Workspace file search is disabled in SSH sessions until remote search is available." in SEARCH_OPEN
        and SEARCH_OPEN.find("Workspace file search is disabled") < SEARCH_OPEN.find("let input = self.composer.read(cx)")
    ),
    "iteration 60 validation is wired into the standard check workflow": (
        "python3 scripts/validate-iteration-58.py" in CHECK
        and "python3 scripts/validate-iteration-59.py" in CHECK
        and "python3 scripts/validate-iteration-60.py" in CHECK
    ),
    "iteration 60 metadata and architecture records are registered": (
        PROJECT.get("iteration", 0) >= 60
        and PROJECT.get("project_id") == "nexus-terminal"
                and (ROOT / "docs/ITERATION_60_TERMINAL_UX_AND_SESSION_CONTINUITY_2026-08-07.md").is_file()
        and "## 0.3.60 — 2026-08-07" in CHANGELOG
        and "## Iteration 60 terminal UX and session continuity" in BUILD_NOTE
        and "## Iteration 60 — terminal UX and session continuity" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 60 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 60 validation passed: {len(checks)}/{len(checks)}")
