#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text(encoding="utf-8")
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text(encoding="utf-8")
TRANSCRIPT = (ROOT / "crates/nexus-terminal/src/transcript.rs").read_text(encoding="utf-8")

checks = {
    "viewport pipeline": "struct TimelineViewportPipeline" in PANE,
    "prepared output rows": (
        "prepared_wrap_ranges" in PANE
        or all(marker in PANE for marker in (
            "TimelineLineMetadata",
            "TimelineStyledLineRef",
            "let prepared_text = line.plain_text();",
        ))
    ),
    "bounded overdraw": "timeline_overdraw_pixels" in PANE and "px(480.0)" not in PANE,
    "viewport telemetry": "materialized_items" in PANE and (
        "viewport_cache_hits" in PANE or "viewport_direct_item_lookups" in PANE
    ),
    "block bottom action": "scroll_to_timeline_block_bottom" in PANE,
    "block bottom visibility": "timeline_block_needs_scroll_to_bottom" in PANE,
    "background state machine": "enum BackgroundCompletionAttention" in PANE,
    "background result API": "background_completion_failed" in PANE,
    "tab uses one-shot result": "background_completion_failed" in WORKSPACE,
    "grapheme cells": "Continuation" in TRANSCRIPT and "UnicodeSegmentation" in TRANSCRIPT,
    "grapheme wrapping": "UnicodeSegmentation" in PANE and "UnicodeWidthStr" in PANE,
    "iteration tests": "background_completion_is_acknowledged_once" in PANE
    and "terminal_wrap_keeps_emoji_clusters_intact" in PANE
    and "wide_emoji_occupies_two_terminal_cells_without_padding_text" in TRANSCRIPT,
}

missing = [name for name, passed in checks.items() if not passed]
if missing:
    raise SystemExit("Iteration 49 validation failed: " + ", ".join(missing))

print("Iteration 49 static validation passed")
