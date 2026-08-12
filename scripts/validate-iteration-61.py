#!/usr/bin/env python3
"""Dependency-free contracts for iteration 61 compile repair and modal wheel isolation."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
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


SCROLL_IMPORT = body_between(PANE, "use gpui_component::scroll::{", "};\nuse gpui_component::spinner")
GIT_REVIEW = body_between(PANE, "    fn render_git_review(", "}\n\nimpl Render for PaneView")
MINI_APP = body_between(PANE, "    fn render_mini_app_panel(", "    fn render_overlay(")
OVERLAY = body_between(PANE, "    fn render_overlay(", "    fn render_workspace_search_review(")
SEARCH_REVIEW = body_between(PANE, "    fn render_workspace_search_review(", "    fn render_git_review(")
BLOCK_MENU = body_between(PANE, "    fn render_block_menu_overlay(", "    fn render_composer(")
WHEEL_HELPER = body_between(PANE, "fn move_picker_selection_by_wheel", "fn clamp_pixels")

checks = {
    "gpui-component ScrollbarHandle trait is in scope for UniformListScrollHandle methods": (
        "ScrollbarHandle" in SCROLL_IMPORT
        and "this.git_review_diff_scroll.offset()" in GIT_REVIEW
        and ".set_offset(point(px(0.0), next_y))" in GIT_REVIEW
    ),
    "native picker wheel is consumed by the popup and routed to picker selection": (
        '.id("native-picker-overlay")' in OVERLAY
        and ".on_scroll_wheel" in OVERLAY
        and "move_picker_selection_by_wheel(&mut overlay.picker" in OVERLAY
        and "cx.stop_propagation();" in OVERLAY
    ),
    "picker wheel navigation clamps at edges and respects reversed history paint order": (
        "picker_is_composer_inverted(picker.kind)" in WHEEL_HELPER
        and "matches!(kind, OverlayKind::History | OverlayKind::WorkspaceSearch)" in PANE
        and "current.saturating_add(1).min(picker.ranked.len() - 1)" in WHEEL_HELPER
        and "current.saturating_sub(1)" in WHEEL_HELPER
        and "if next == current" in WHEEL_HELPER
    ),
    "mini-app panel consumes bubbled wheel events after its own scrollable children": (
        '.id("mini-app-panel")' in MINI_APP
        and ".on_scroll_wheel" in MINI_APP
        and "cx.stop_propagation();" in MINI_APP
    ),
    "block context menu isolates wheel scrolling from terminal history": (
        '.id("block-context-menu")' in BLOCK_MENU
        and ".on_scroll_wheel" in BLOCK_MENU
        and "cx.stop_propagation();" in BLOCK_MENU
    ),
    "workspace search review keeps wheel events inside the review surface": (
        '.id("workspace-search-review-overlay")' in SEARCH_REVIEW
        and ".on_scroll_wheel" in SEARCH_REVIEW
        and "cx.stop_propagation();" in SEARCH_REVIEW
    ),
    "git review keeps wheel events inside the review surface": (
        '.id("git-review-overlay")' in GIT_REVIEW
        and GIT_REVIEW.count(".on_scroll_wheel") >= 2
        and "cx.stop_propagation();" in GIT_REVIEW
    ),
    "wheel ordering has a Rust regression test": (
        "fn picker_wheel_navigation_is_modal_ordered_and_clamped()" in PANE
        and "move_picker_selection_by_wheel(" in PANE[PANE.find("fn picker_wheel_navigation_is_modal_ordered_and_clamped") :]
    ),
    "iteration 61 validation is wired into the standard check workflow": (
        "python3 scripts/validate-iteration-60.py" in CHECK
        and "python3 scripts/validate-iteration-61.py" in CHECK
    ),
    "iteration 61 metadata and architecture records are registered": (
        PROJECT.get("iteration", 0) >= 61
        and PROJECT.get("project_id") == "nexus-terminal"
        and (ROOT / "docs/ITERATION_61_COMPILE_AND_MODAL_SCROLL_2026-08-07.md").is_file()
        and "## 0.3.61 — 2026-08-07" in CHANGELOG
        and "## Iteration 61 compile repair and modal wheel isolation" in BUILD_NOTE
        and "## Iteration 61 — compile repair and modal wheel isolation" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 61 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 61 validation passed: {len(checks)}/{len(checks)}")
