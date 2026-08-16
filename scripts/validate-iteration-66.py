#!/usr/bin/env python3
"""Dependency-free contracts for iteration 66 block interaction/copy/SSH-tab performance fixes."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_66_BLOCK_INTERACTION_COPY_SSH_PERFORMANCE_2026-08-07.md"


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.index(marker)
    end = text.index(next_marker, start)
    return text[start:end]

pointer_begin = body(
    PANE,
    "fn begin_timeline_pointer_interaction(",
    "fn extend_timeline_selection_from_pointer(",
)
pointer_extend = body(
    PANE,
    "fn extend_timeline_selection_from_pointer(",
    "fn finish_timeline_selection(",
)
copy_preferred = body(PANE, "fn copy_preferred_content(", "fn select_all_terminal_text(")
direct_predicate = body(
    PANE,
    "fn timeline_direct_output_chunk_allowed(",
    "fn render_timeline_virtual_output_chunk(",
)
close_others = body(WORKSPACE, "fn close_other_tabs(", "fn close_tabs_to_right(")
header_renderer = body(
    PANE,
    "fn render_timeline_virtual_block_header(",
    "fn timeline_direct_output_chunk_allowed(",
)
busy_copy = body(PANE, "fn handle_busy_composer_key_down(", "fn paste_foreground_input(")

checks = {
    "plain block mouse-down stays display-first until a real drag": (
        "pending_timeline_pointer_origin: Option<Point<Pixels>>" in PANE
        and "self.pending_timeline_pointer_origin = Some(position);" in pointer_begin
        and "self.timeline_selection = Some(" not in pointer_begin
        and "timeline_text_offset_at_position" not in pointer_begin
        and "timeline_text_drag_exceeded(origin, position)" in pointer_extend
        and "pointer drag exceeded selection threshold" in pointer_extend
        and "block_click_does_not_enter_text_selection_until_pointer_is_actually_dragged" in PANE
    ),
    "plain clicks work across header metadata and command text without stealing chrome controls": (
        ".on_mouse_down(\n            MouseButton::Left," in header_renderer
        and ".capture_any_mouse_down" not in header_renderer.split(".child(", 1)[0]
        and "this.begin_timeline_pointer_interaction(id, event.position);" in header_renderer
        and header_renderer.count("cx.stop_propagation();") >= 5
        and "virtual-block-menu-{id}" in header_renderer
        and "virtual-block-filter-{id}" in header_renderer
    ),
    "scroll-to-block-bottom overlay owns its pointer instead of clicking through": (
        "scroll-block-to-bottom-{block_id}" in PANE
        and ".occlude()" in body(PANE, '"scroll-block-to-bottom-{block_id}"', ".when_some(footer")
        and "cx.stop_propagation();" in body(PANE, '"scroll-block-to-bottom-{block_id}"', ".when_some(footer")
    ),
    "keyboard copy has one explicit input-text then transcript-text then block priority": (
        "fn composer_selected_text(" in PANE
        and "fn copy_selected_blocks(" in PANE
        and copy_preferred.find("composer_selected_text") < copy_preferred.find("timeline_selection")
        < copy_preferred.find("copy_selected_blocks")
        and "self.copy_preferred_content(window, cx)" in PANE
        and "fn capture_input_copy(" in PANE
    ),
    "PC Ctrl+C copies an explicit selection and still interrupts a foreground command": (
        "Warp-compatible PC behavior" in busy_copy
        and busy_copy.find("self.copy_preferred_content(window, cx);")
        < busy_copy.find("self.interrupt_running_command")
        and "if modifiers.control && is_c_key" in busy_copy
    ),
    "bulk close now closes SSH session tabs while retaining local activity safety": (
        "self.tabs[index].ssh_host_id.is_none()" in close_others
        and "requires_close_confirmation()" in close_others
        and "self.close_tab_at(index, cx);" in close_others
        and "terminate_session" in WORKSPACE
    ),
    "display-first renderer remains authoritative during ordinary clicks": (
        (
            "state.rich_output_block != Some(record.id)" in direct_predicate
            or (
                "rich_output_block" not in direct_predicate
                and "hovered_output_target" not in direct_predicate
                and "timeline_output_target_at_virtual_position" in PANE
            )
        )
        and "selected_block_ids" not in direct_predicate
        and "pending_block_click" not in direct_predicate
        and "timeline_selection" not in direct_predicate
        and "timeline_selection_transcript: Option<Arc<TimelineTranscript>>" in PANE
        and 'to = "direct-selection-overlay"' in PANE
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "source_chunk_cache" in PANE
                and "paint_chunk_cache" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
        and "TIMELINE_OUTPUT_CHUNK_LINES" in PANE
    ),
    "semantic enrichment transitions are logged but still platform-modifier scoped": (
        (
            "event.modifiers.platform.then_some(hovered).flatten()" in PANE
            and PANE.count('"timeline semantic enrichment changed"') >= 2
            and 'reason = "platform modifier semantic hover"' in PANE
            and 'from = "display-first"' in PANE
            and 'to = "direct-selection-overlay"' in PANE
            and 'to = "rich-selection"' not in PANE
        )
        or (
            "event.modifiers.platform && !event.dragging()" in PANE
            and '"terminal Cmd-hover target changed without changing output layout"' in PANE
            and "direct_scene_preserved = true" in PANE
        )
    ),
    "historical iteration 58-65 architecture contracts remain wired": all(
        f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 66)
    ),
    "iteration 66 validation and project records are wired": (
        "python3 scripts/validate-iteration-66.py" in CHECK
        and PROJECT.get("iteration", 0) >= 66
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-66-work")
            or PROJECT.get("iteration", 0) > 66
        )
        and DOC.is_file()
        and "## 0.3.66 — 2026-08-07" in CHANGELOG
        and "## Iteration 66 block interaction, copy priority, SSH bulk-close and render-path audit" in BUILD_NOTE
        and "## Iteration 66 — block interaction and display-first click invariant" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 66 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 66 validation passed: {len(checks)}/{len(checks)}")
