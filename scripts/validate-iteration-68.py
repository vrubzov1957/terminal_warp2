#!/usr/bin/env python3
"""Dependency-free contracts for iteration 68 live-row and floating-scroll stability."""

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
DOC = ROOT / "docs/ITERATION_68_LIVE_ROW_AND_SCROLL_CONTROL_STABILITY_2026-08-07.md"
ITER118 = PROJECT.get("iteration", 0) >= 118 and (ROOT / "crates/nexus-session/src/terminal_surface.rs").is_file()


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.find(marker)
    if start < 0:
        return ""
    end = text.find(next_marker, start)
    return text[start:] if end < 0 else text[start:end]


merge_output = body(PANE, "fn merge_timeline_output(", "fn virtual_output_total_lines(")
scroll_need = body(
    PANE,
    "fn timeline_block_needs_scroll_to_bottom(",
    "fn scroll_to_timeline_block_bottom(",
)
scroll_action = body(
    PANE,
    "fn scroll_to_timeline_block_bottom(",
    "fn timeline_at_tail(",
)
render_timeline = body(PANE, "fn render_timeline(", "fn render_overlay(")
direct_predicate = body(
    PANE,
    "fn timeline_direct_output_chunk_allowed(",
    "fn render_timeline_virtual_output_chunk(",
)

checks = {
    "live row shrink rewrites are coalesced rather than immediately painted": (
        ITER118 or (
        "struct PendingLiveLineRewrite" in PANE
        and "fn live_line_rewrite_is_destructive" in PANE
        and "pending_live_rewrites.push(PendingLiveLineRewrite" in merge_output
        and "Repeating the same shorter row makes it stable" in merge_output
        and "Clear/redraw can span more than two PTY publications" in merge_output
        and "Lifecycle-only snapshots must not erase" in merge_output
        )
    ),
    "live rewrite regression covers erase redraw and stable shorter content": (
        ITER118 or (
        "let erased = merge_timeline_output" in PANE
        and "assert_eq!(erased.changed_from, None);" in PANE
        and "assert_eq!(cached.pending_live_rewrites.len(), 1);" in PANE
        and "let redraw = merge_timeline_output" in PANE
        and "assert!(cached.pending_live_rewrites.is_empty());" in PANE
        and "let stable_short = merge_timeline_output" in PANE
        and "Some(\"3%\")" in PANE
        )
    ),
    "scroll-control visibility uses visible range not materialized overdraw": (
        "last_visible_range" in scroll_need
        and "requested_or_materialized_range" not in scroll_need
        and "Materialization includes GPUI overdraw and is not a visibility signal" in scroll_need
    ),
    "floating control owns hover and pointer motion without click-through": (
        "hovered_scroll_to_bottom_block" in render_timeline
        and ".on_hover(cx.listener(move |this, hovered: &bool" in render_timeline
        and ".on_mouse_move(cx.listener(|_, _, _, cx|" in render_timeline
        and "this.pending_block_click = None;" in render_timeline
        and "this.pending_timeline_pointer_origin = None;" in render_timeline
        and "cx.stop_propagation();" in render_timeline
    ),
    "parent hover exit does not destroy child-owned scroll lock": (
        "Do not clear `hovered_scroll_to_bottom_block` here" in render_timeline
        and "hovered_scroll_to_bottom_block.take()" not in body(
            render_timeline,
            ".on_hover(cx.listener(|this, hovered: &bool",
            ".child(virtual_list)",
        )
    ),
    "distant footer reveal is staged and bounded without full-list measurement": (
        "ListOffset {" in scroll_action
        and "pending_block_footer_reveal_passes" in scroll_action
        and "self.pending_block_footer_reveal_passes >= 2" in scroll_action
        and "scroll_to_reveal_item(footer_index)" in scroll_action
        and "self.timeline_list.measure_all" not in scroll_action
    ),
    "virtualized renderer correctness remains while cache/scene mechanism may evolve": (
        (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "source_chunk_cache" in PANE
                and "paint_chunk_cache" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
        and "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and "timeline_selection" not in direct_predicate
        and (
            "state.rich_output_block != Some(record.id)" in direct_predicate
            or (
                "rich_output_block" not in direct_predicate
                and "hovered_output_target" not in direct_predicate
                and "timeline_output_target_at_virtual_position" in PANE
            )
        )
        and 'to = "direct-selection-overlay"' in PANE
    ),
    "historical iteration 58-67 contracts remain wired": all(
        f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 68)
    ),
    "iteration 68 validation is wired into standard checks": (
        "python3 scripts/validate-iteration-68.py" in CHECK
    ),
    "iteration 68 project and release records are wired": (
        PROJECT.get("iteration", 0) >= 68
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-68-work")
            or PROJECT.get("iteration", 0) > 68
        )
        and DOC.is_file()
        and "## 0.3.68 — 2026-08-07" in CHANGELOG
        and "## Iteration 68 live-row and floating scroll-control stability" in BUILD_NOTE
        and "## Iteration 68 — coalesce transient live-row shrink" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 68 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 68 validation passed: {len(checks)}/{len(checks)}")
