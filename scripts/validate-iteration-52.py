#!/usr/bin/env python3
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
SESSION = (ROOT / "crates/nexus-session/src/session.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()

checks = {
    "projection worker has no permanent 8ms ticker": (
        "SNAPSHOT_INTERVAL" not in SESSION
        and "spawn_snapshot_tick" not in SESSION
        and "SnapshotTick" not in SESSION
    ),
    "projection worker sleeps until real deadline": all(
        marker in SESSION
        for marker in (
            "next_projection_wake_after",
            ".wait_timeout(wait)",
            "snapshot_publish_interval",
            "projection_worker_blocks_without_deadline",
            "projection_worker_uses_earliest_deadline",
        )
    ),
    "viewport prepared cache is strictly bounded": (
        all(
            marker in PANE
            for marker in (
                "TIMELINE_VIEWPORT_CACHE_LIMIT",
                "TIMELINE_VIEWPORT_CACHE_MARGIN",
                "TIMELINE_VIEWPORT_CACHE_GUARD",
                "resident_window",
                "recenter_resident_window",
                "viewport_pipeline_bounds_cache_while_scrolling",
            )
        )
        or all(
            marker in PANE
            for marker in (
                "TimelineStyledLineRef",
                "direct_item_lookups",
                "viewport_pipeline_performs_direct_lookup_without_row_retention",
            )
        )
    )
    and "TIMELINE_VIEWPORT_RESIDENT_LIMIT" not in PANE
    and "cache_queue" not in PANE
    and "cache_recency" not in PANE,
    "stable viewport avoids repeated cache maintenance": (
        all(
            marker in PANE
            for marker in (
                "viewport_pipeline_keeps_stable_window_without_maintenance",
                "viewport_pipeline_recenters_after_crossing_guard",
            )
        )
        or "viewport_pipeline_performs_direct_lookup_without_row_retention" in PANE
    ),
    "semantic path query preserves bash captures": all(
        marker in PANE
        for marker in (
            "((word) @string.special",
            "((raw_string) @string.special",
            "((string) @string.special",
            "semantic_shell_highlighter_name",
            'SharedString::from("bash")',
            "semantic_path_query_never_uses_wildcard_capture",
        )
    )
    and 'query.push_str("\n((_) @string.special' not in PANE,
    "composer reborrow compile fix": (
        "let enhanced = {\n            let window = &mut *window;" in PANE
        and "InputState::new(window, cx)" in PANE
    ),
    "running placeholder uses one borrowed string type": bool(re.search(
        r"\.child\(if dormant \{\s*\"Restored history\"\s*\} else if session_starting \{\s*\"Connecting to terminal…\"\s*\} else if classic_fallback_ready \{\s*\"Warming up terminal…\"\s*\} else if terminal_failed \{\s*\"Terminal is unavailable\"",
        PANE,
        re.S,
    )),
    "test-only helpers are gated": (
        (
            re.search(r"#\[cfg\(test\)\]\s+fn cache_maintenance_passes", PANE)
            or (
                "fn cache_maintenance_passes" not in PANE
                and "viewport_pipeline_performs_direct_lookup_without_row_retention" in PANE
            )
        )
        and all(
            re.search(rf"#\[cfg\(test\)\]\s+fn {name}", PANE)
            for name in (
                "command_decoration_is_direct",
                "byte_range_to_input_positions",
            )
        )
    ),
    "iteration documentation": (
        ROOT / "docs/ITERATION_52_EVENT_DRIVEN_PROJECTION_BOUNDED_VIEWPORT_INPUT_COLORS_2026-08-04.md"
    ).exists(),
    "iteration changelog": "## 0.3.52 — 2026-08-04" in CHANGELOG,
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 52 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 52 validation passed")
