#!/usr/bin/env python3
"""Dependency-free contracts for iteration 67 compile repair and live-output stability."""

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
DOC = ROOT / "docs/ITERATION_67_COMPILE_AND_LIVE_OUTPUT_STABILITY_2026-08-07.md"
ITER118 = PROJECT.get("iteration", 0) >= 118 and (ROOT / "crates/nexus-session/src/terminal_surface.rs").is_file()


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.find(marker)
    if start < 0:
        return ""
    end = text.find(next_marker, start)
    return text[start:] if end < 0 else text[start:end]


composer_copy = body(PANE, "fn composer_selected_text(", "fn copy_selected_blocks(")
merge_output = body(PANE, "fn merge_timeline_output(", "fn virtual_output_total_lines(")
refresh_output = body(PANE, "fn refresh_virtual_block_output(", "fn virtual_block_from_snapshot(")
direct_predicate = body(
    PANE,
    "fn timeline_direct_output_chunk_allowed(",
    "fn render_timeline_virtual_output_chunk(",
)

checks = {
    "ByteRange compiler repair uses a standard usize range": (
        "text.get(range.start..range.end).map(ToOwned::to_owned)" in composer_copy
        and "text.get(range)" not in composer_copy
        and "utf16_range_to_byte_range" in composer_copy
    ),
    "running-output merge no longer truncates cached rows on transient advertised shrink": (
        ITER118 or (
        "Keep the materialized row extent monotonic while a block is live" in merge_output
        and "lines.truncate(keep)" not in merge_output
        and "if !snapshot.is_running()" in merge_output
        )
    ),
    "completed block snapshots remain authoritative and exact": (
        ITER118 or (
        "cached.output = TimelineOutputStorage::Shared(Arc::clone(&snapshot.output));" in merge_output
        and "cached.output_start_line = snapshot.output_start_line;" in merge_output
        and "return TimelineOutputMerge" in merge_output
        )
    ),
    "live output total keeps a materialized high-water mark": (
        ITER118 or (
        "let snapshot_total = virtual_output_total_lines(block);" in refresh_output
        and "cached.output_total_lines = if block.is_running()" in refresh_output
        and ".max(cached.output_start_line.saturating_add(cached.output.len()))" in refresh_output
        )
    ),
    "erase/redraw regression test preserves live geometry then compacts on completion": (
        ITER118 or (
        "let transient_erase = merge_timeline_output" in PANE
        and "assert_eq!(cached.output.len(), 3);" in PANE
        and "let redraw = merge_timeline_output" in PANE
        and "Completion is the synchronization barrier" in PANE
        and "record.complete(Some(0), None);" in PANE
        )
    ),
    "semantic transcript documentation matches live high-water presentation policy": (
        ITER118 or (
        "a live\n    /// block may retain its already-materialized high-water extent" in TRANSCRIPT
        and "animated output visibly collapse between PTY reads" in TRANSCRIPT
        )
    ),
    "virtualized direct-render correctness remains while cache/scene mechanism may evolve": (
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
    "historical iteration 58-66 contracts remain wired": all(
        f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 67)
    ),
    "iteration 67 validation is wired into standard checks": (
        "python3 scripts/validate-iteration-67.py" in CHECK
    ),
    "iteration 67 project and release records are wired": (
        PROJECT.get("iteration", 0) >= 67
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith("iteration-67-work")
            or PROJECT.get("iteration", 0) > 67
        )
        and DOC.is_file()
        and "## 0.3.67 — 2026-08-07" in CHANGELOG
        and "## Iteration 67 compile repair and live-output stability" in BUILD_NOTE
        and "## Iteration 67 — live output keeps stable geometry across erase/redraw" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 67 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 67 validation passed: {len(checks)}/{len(checks)}")
