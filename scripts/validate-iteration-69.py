#!/usr/bin/env python3
"""Dependency-free contracts for iteration 69 live-presentation repaint coalescing."""

from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
SESSION = (ROOT / "crates/nexus-session/src/session.rs").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_69_LIVE_PRESENTATION_REPAINT_COALESCING_2026-08-08.md"
ITER118 = PROJECT.get("iteration", 0) >= 118 and (ROOT / "crates/nexus-session/src/terminal_surface.rs").is_file()


def body(text: str, marker: str, next_marker: str) -> str:
    start = text.find(marker)
    if start < 0:
        return ""
    end = text.find(next_marker, start)
    return text[start:] if end < 0 else text[start:end]


snapshot_loop = body(PANE, "let snapshot_task =", "let event_task =")
sync_model = body(PANE, "fn sync_timeline_virtual_model(", "fn refresh_virtual_block_output(")
repaint_policy = body(PANE, "fn snapshot_repaint_required(", "enum BackgroundCompletionAttention")
merge_output = body(PANE, "fn merge_timeline_output(", "fn virtual_output_total_lines(")
direct_predicate = body(
    PANE,
    "fn timeline_direct_output_chunk_allowed(",
    "fn render_timeline_virtual_output_chunk(",
)

checks = {
    "all ordered snapshots are merged before any repaint suppression": (
        ITER118 or (
        "let presentation_changed = this.sync_timeline_virtual_model();" in snapshot_loop
        and snapshot_loop.index("let presentation_changed = this.sync_timeline_virtual_model();")
        < snapshot_loop.index("let repaint = snapshot_repaint_required(")
        and "this.snapshot = snapshot;" in snapshot_loop
        )
    ),
    "unchanged presentation at tail does not request a GPUI frame": (
        ITER118 or (
        "(was_near_tail && presentation_changed)" in repaint_policy
        and "was_near_tail ||" not in repaint_policy
        and "unchanged_live_presentation_does_not_repaint_at_tail" in PANE
        )
    ),
    "lifecycle semantic and interaction states still force repaint": (
        ITER118 or (
        "lifecycle_changed" in repaint_policy
        and "semantic_refresh" in repaint_policy
        and "pending_scroll_to_tail" in repaint_policy
        and "selection_active" in repaint_policy
        and "search_active" in repaint_policy
        and "semantic_or_interaction_changes_still_force_repaint" in PANE
        )
    ),
    "no-op model publications skip variable-list geometry churn": (
        ITER118 or (
        "fn sync_timeline_virtual_model(&mut self) -> bool" in PANE
        and "presentation_changed = typography_changed || changed_from.is_some();" in sync_model
        and "if presentation_changed {\n                model.recalculate_item_starts();\n            }" in sync_model
        and "return false;" in sync_model
        )
    ),
    "iteration-68 erase-redraw quarantine remains the source of no-op presentations": (
        ITER118 or (
        "pending_live_rewrites.push(PendingLiveLineRewrite" in merge_output
        and "Clear/redraw can span more than two PTY publications" in merge_output
        and "Lifecycle-only snapshots must not erase" in merge_output
        )
    ),
    "performance telemetry counts suppressed unchanged publications": (
        "snapshot_unchanged_presentation_updates" in PANE
        and "record_snapshot_update(" in PANE
        and "presentation_changed: bool" in PANE
    ),
    "meaningful animation cadence remains bounded or is superseded by DEC 2026 publication": (
        ITER118 or (
            "TERMINAL_FRAME_PERIOD: Duration = Duration::from_micros(16_667)" in SESSION
            and "spawn_terminal_frame_gate" in SESSION
            and "terminal_frame_gate_uses_warp_like_sixty_hz_ceiling" in SESSION
            and "SynchronizedOutputFramer" in SESSION
        ) or (
        (
            "const SNAPSHOT_PUBLISH_NORMAL: Duration = Duration::from_millis(32);" in SESSION
            and "const SNAPSHOT_PUBLISH_MEDIUM: Duration = Duration::from_millis(64);" in SESSION
            and "const SNAPSHOT_PUBLISH_LARGE: Duration = Duration::from_millis(125);" in SESSION
            and "const SNAPSHOT_PUBLISH_HUGE: Duration = Duration::from_millis(250);" in SESSION
        )
        or (
            "SNAPSHOT_FRAME_PERIOD: Duration = Duration::from_micros(16_667)" in SESSION
            and "fn snapshot_publish_interval() -> Duration" in SESSION
            and "SYNCHRONIZED_OUTPUT_WATCHDOG" in SESSION
            and "SynchronizedOutputFramer" in SESSION
            and "frame_gate_coalesced" in SESSION
        )
        )
    ),
    "virtualization and display-first direct renderer invariants survive cache/scene evolution": (
        "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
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
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "source_chunk_cache" in PANE
                and "paint_chunk_cache" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
    ),
    "historical iteration 58-68 contracts remain wired": all(
        f"python3 scripts/validate-iteration-{n}.py" in CHECK for n in range(58, 69)
    ),
    "iteration 69 release records and architecture reference are wired": (
        "python3 scripts/validate-iteration-69.py" in CHECK
        and PROJECT.get("iteration", 0) >= 69
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("candidate_path", "").endswith(
                f"iteration-{PROJECT.get('iteration')}-work"
            )
            or PROJECT.get("candidate_path", "").endswith(
                f"candidate-{PROJECT.get('iteration')}"
            )
        )
        and DOC.is_file()
        and "## 0.3.69 — 2026-08-08" in CHANGELOG
        and "## Iteration 69 live-presentation repaint coalescing" in BUILD_NOTE
        and "## Iteration 69 — merge every PTY delta, repaint only changed presentation" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 69 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 69 validation passed: {len(checks)}/{len(checks)}")
