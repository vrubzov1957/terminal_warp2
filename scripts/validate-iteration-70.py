#!/usr/bin/env python3
"""Dependency-free contracts for iteration 70 exact-submit tail and grapheme cell width."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
TRANSCRIPT = (ROOT / "crates/nexus-terminal/src/transcript.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_70_SUBMIT_TAIL_AND_GRAPHEME_WIDTH_2026-08-08.md"


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.index(marker)
    end = text.index(next_marker, start)
    return text[start:end]


submit = body(PANE, "    fn submit(\n", "    fn update_editor_snapshot(")
render_timeline = body(PANE, "    fn render_timeline(", "    fn render_legacy_timeline(")
geometry = body(PANE, "fn terminal_row_geometry(", "#[cfg(test)]\nfn for_each_terminal_ascii_cell")
scene = body(PANE, "fn terminal_scene_source(", "fn render_timeline_virtual_terminal_scene_chunk")
transcript_print = body(TRANSCRIPT, "    pub fn print(&mut self, ch: char)", "    fn append_to_previous_grapheme")
transcript_append = body(TRANSCRIPT, "    fn append_to_previous_grapheme", "    pub fn line_feed")

checks = {
    "typed Enter schedules an explicit exact-tail jump": (
        "pending_submission_scroll_to_tail: bool" in PANE
        and submit.count("self.pending_submission_scroll_to_tail = true;") >= 2
        and "self.pending_submission_scroll_to_tail = false;" in render_timeline
    ),
    "submission tail uses GPUI native item-count sentinel in O(1)": (
        "fn exact_timeline_tail_offset(item_count: usize) -> Option<ListOffset>" in PANE
        and "item_ix: item_count" in PANE
        and "self.timeline_list.scroll_to(offset);" in render_timeline
        and "measure_all" not in render_timeline
        and "exact_tail_offset_uses_gpui_bottom_sentinel" in PANE
    ),
    "normal live-tail policy remains separate": (
        "if self.pending_submission_scroll_to_tail" in render_timeline
        and "if self.pending_scroll_to_tail" in render_timeline
        and "self.timeline_list.scroll_to_reveal_item(item_count - 1);" in render_timeline
    ),
    "terminal grapheme width is independent of scalar count and capped at two cells": (
        "fn terminal_grapheme_cell_width(grapheme: &str) -> usize" in PANE
        and "UnicodeWidthStr::width(grapheme).clamp(1, 2)" in PANE
        and (
            "fn terminal_grapheme_cell_width(grapheme: &str) -> usize" in TRANSCRIPT
            or "pub enum TerminalWidthPolicy" in TRANSCRIPT
        )
        and "UnicodeWidthStr::width(grapheme).clamp(1, 2)" in TRANSCRIPT
    ),
    "projection grid uses one terminal-domain width policy for initial and appended scalars": (
        (
            "terminal_grapheme_cell_width(grapheme_text(&text))" in transcript_print
            and "terminal_grapheme_cell_width(candidate_text)" in transcript_append
        )
        or (
            "self.width_policy.grapheme_width(grapheme)" in transcript_print
            and "appended_width(old_width, candidate_text, ch)" in transcript_append
        )
    ),
    "direct renderer wrap and hit mapping use grapheme cell width": (
        "terminal_grapheme_cell_width(grapheme)" in geometry
        and "terminal_grapheme_cell_width(grapheme)" in scene
        and "fn byte_offset_for_terminal_column" in PANE
        and PANE.count("terminal_grapheme_cell_width(grapheme)") >= 4
    ),
    "complex emoji regression coverage exists in projection and direct scene": (
        "complex_emoji_sequences_never_expand_beyond_two_cells_per_grapheme" in TRANSCRIPT
        and "complex_emoji_sequences_use_terminal_cell_width_not_scalar_count" in PANE
        and "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️" in PANE
        and "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️" in TRANSCRIPT
    ),
    "display-first performance baseline remains while cache/scene mechanism may evolve": (
        "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and "timeline_selection" in PANE
        and 'to = "direct-selection-overlay"' in PANE
        and (
            "state.rich_output_block != Some(record.id)" in PANE
            or (
                "timeline_output_target_at_virtual_position" in PANE
                and "terminal Cmd-hover target changed without changing output layout" in PANE
            )
        )
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
    ),
    "historical validations stay wired": all(
        f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 70)
    ),
    "iteration 70 release records are wired": (
        "python3 scripts/validate-iteration-70.py" in CHECK
        and PROJECT.get("iteration", 0) >= 70
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-70-work")
            or PROJECT.get("iteration", 0) > 70
        )
        and DOC.is_file()
        and "## 0.3.70 — 2026-08-08" in CHANGELOG
        and "## Iteration 70 exact-submit tail and grapheme-cell width" in BUILD_NOTE
        and "## Iteration 70 — exact submit-tail and terminal grapheme width" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 70 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 70 validation passed: {len(checks)}/{len(checks)}")
