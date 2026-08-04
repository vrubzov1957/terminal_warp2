#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()

checks = {
    "viewport pipeline is range-only": all(
        marker in PANE
        for marker in (
            "struct TimelineViewportPipeline",
            "direct_item_lookups",
            "viewport_pipeline_performs_direct_lookup_without_row_retention",
        )
    )
    and "item_cache: HashMap" not in PANE
    and "resident_window" not in PANE
    and "TIMELINE_VIEWPORT_CACHE_LIMIT" not in PANE,
    "virtual model has no stale wrap field": (
        "wrap_columns: usize" not in PANE[
            PANE.index("struct TimelineVirtualModel"):
            PANE.index("impl TimelineVirtualModel")
        ]
    ),
    "output rows use stable storage references": all(
        marker in PANE
        for marker in (
            "enum TimelineStyledLineRef",
            "struct TimelineLineMetadata",
            "styled_line_terminal_columns",
            "timeline_line_metadata_handles_tabs_emoji_and_newlines",
        )
    ),
    "scroll path does not eagerly allocate text or wraps": (
        "prepared_text: Arc<str>" not in PANE
        and "prepared_wrap_ranges: Arc<[std::ops::Range<usize>]>" not in PANE
        and "let prepared_text: Arc<str>" not in PANE
    ),
    "rich output prepares text lazily": all(
        marker in PANE
        for marker in (
            "let prepared_text = line.plain_text();",
            "terminal_hard_wrap_ranges(&prepared_text, state.wrap_columns)",
        )
    ),
    "ordinary rows use direct canvas paint": all(
        marker in PANE
        for marker in (
            "render_timeline_virtual_fast_canvas_row",
            "canvas(",
            ".text_system()",
            ".shape_line(text, font_size, &[run], None)",
            "shaped.paint(origin, line_height, window, cx)",
        )
    ),
    "telemetry reports direct row lookups": (
        "viewport_direct_item_lookups" in PANE
        and "viewport_cache_preparations" not in PANE
        and "viewport_cache_evictions" not in PANE
    ),
    "iteration documentation": (
        ROOT / "docs/ITERATION_53_DIRECT_VIEWPORT_ROWS_AND_CANVAS_PAINT_2026-08-05.md"
    ).exists(),
    "implementation plan": (
        ROOT / "docs/superpowers/plans/2026-08-05-iteration-53-direct-viewport-rows.md"
    ).exists(),
    "iteration changelog": CHANGELOG.startswith("## 0.3.53 — 2026-08-05"),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 53 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 53 validation passed")
