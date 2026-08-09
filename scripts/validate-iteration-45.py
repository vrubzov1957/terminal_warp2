#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


block = read("crates/nexus-domain/src/block.rs")
session_domain = read("crates/nexus-domain/src/session.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
changelog = read("CHANGELOG.md")

# Shared completed output and absolute retained-line metadata.
for token in [
    "Arc<Vec<StyledLine>>",
    "output_start_line",
    "output_total_lines",
    "effective_output_total_lines",
]:
    require(token in block, f"shared/absolute block output marker missing: {token}")
require("let blocks = self.blocks.clone();" in session_domain,
        "projection clone still rebuilds or tails every block output")

# Running publications are incremental and preserve carriage-return rewrites.
for token in [
    "styled_lines_absolute_range",
    "dirty_absolute_range",
    "mark_snapshot_clean",
    "first_retained_line",
    "total_line_count",
]:
    require(token in transcript, f"absolute transcript cursor API missing: {token}")
for token in [
    "snapshot_output_cursor",
    "flush_snapshot_output_from",
    "dirty_absolute_range",
    "published_snapshot_materializes_only_incremental_running_output",
    "completed_snapshot_reuses_full_retained_output",
]:
    require(token in projection, f"incremental projection marker missing: {token}")
require("flume::unbounded()" in session and "fn publish_snapshot(" in session,
        "ordered incremental snapshots can still be dropped by latest-wins coalescing")
require("this.sync_timeline_virtual_model();" in pane,
        "received deltas are not merged before GPUI paint notifications can coalesce")
require("engine.bracketed_paste_enabled()" in session,
        "non-publication state reads still consume the output cursor")
for token in ["Duration::from_millis(32)", "Duration::from_millis(64)",
              "Duration::from_millis(125)", "Duration::from_millis(250)"]:
    require(token in session, f"adaptive snapshot cadence missing: {token}")

# The normal timeline is a viewport list, not a capped tail of ordinary children.
for token in [
    "struct TimelineVirtualModel",
    "timeline_list: ListState",
    "render_timeline_virtual_item",
    "let virtual_list = list(",
    "merge_timeline_output",
    "live_virtual_output_merges_rewrites_and_appends_without_rebuilding_history",
]:
    require(token in pane, f"timeline virtualization marker missing: {token}")
require('var_os("NEXUS_LEGACY_TIMELINE")' in pane,
        "legacy timeline is not isolated behind an explicit diagnostic flag")
require(".then(|| Arc::new(self.timeline_transcript()))" in pane,
        "full selectable transcript is still built on every normal render")

# Native/block PTY dimensions come from measured timeline geometry and do not compete
# with TerminalView for real terminal capture surfaces.
for token in [
    "self.timeline_list.viewport_bounds().size",
    "resizing PTY from measured timeline viewport",
    "pixel_width:",
    "pixel_height:",
    "TerminalView owns the geometry",
    "single_line_text_width(",
    "observe_window_bounds",
    "on_next_frame",
]:
    require(token in pane, f"measured PTY geometry marker missing: {token}")

# Five-second CPU-side telemetry is present and does not claim GPU frame timing.
require("PanePerformanceMetrics" in pane and '"pane performance sample"' in pane,
        "pane render/model telemetry is absent")
require(
    "ProjectionPerformanceMetrics" in session
    and '"projection performance sample"' in session,
    "projection parser/snapshot telemetry is absent",
)
require(
    "Duration::from_secs(5)" in pane and "Duration::from_secs(5)" in session,
    "performance telemetry does not use the requested five-second interval",
)

transcript_literal_view = transcript.replace("_", "")

# Semantic ANSI colors match the terminal-grid palette used by the UI.
# Later iterations may retune the palette, but the projection parser must still
# expose a complete 8+8 ANSI mapping and a synchronization test.
for color in [
    "0x1d2b3a", "0xd97d8b", "0x7bad9b", "0xc8c858",
    "0xb69ad8", "0x9fa3a7", "0x708393", "0xff899d",
    "0x5ee561", "0xe7d36f", "0x8fb8c9", "0xcba6f7",
    "0x17e1dc", "0xd7dde4",
]:
    require(color.removeprefix("0x") in transcript_literal_view, f"ANSI palette color missing: {color}")
require("standard_ansi_colors_match_the_warp_like_terminal_palette" in transcript,
        "ANSI palette synchronization test is missing")

require("## 0.3.45" in changelog, "iteration-45 changelog entry is missing")
require((ROOT / "docs/ITERATION_45_TRUE_TIMELINE_VIRTUALIZATION_PTY_GEOMETRY_PROFILING_2026-08-03.md").is_file(),
        "iteration-45 architecture document is missing")

print("Iteration 45 static validation passed")
