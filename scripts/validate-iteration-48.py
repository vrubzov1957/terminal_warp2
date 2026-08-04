#!/usr/bin/env python3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


session = read("crates/nexus-session/src/session.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
theme = read("crates/nexus-ui/src/theme.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
changelog = read("CHANGELOG.md")

# Small animated output is no longer allowed to force a 60 Hz semantic tree rebuild.
for token in [
    "const SNAPSHOT_PUBLISH_NORMAL: Duration = Duration::from_millis(32);",
    "const SNAPSHOT_PUBLISH_MEDIUM: Duration = Duration::from_millis(64);",
    "if engine.take_critical_dirty()",
    "publish_engine_snapshot(",
]:
    require(token in session, f"snapshot frame-budget contract missing: {token}")
require("SNAPSHOT_PUBLISH_NORMAL: Duration = Duration::from_millis(16)" not in session,
        "small live output still publishes on the old 16 ms budget")

# Ordered deltas are merged even when an off-screen live tail does not need to repaint.
for token in [
    "snapshot_updates: u64",
    "snapshot_repaints: u64",
    "fn record_snapshot_update(&mut self, repaint: bool)",
    "let lifecycle_changed =",
    "let repaint = was_near_tail",
    "this.performance_metrics.record_snapshot_update(repaint);",
    "if repaint {",
    "merged into the lossless virtual model but do not repaint an occluded",
]:
    require(token in pane, f"occluded-tail repaint contract missing: {token}")

# Large ordinary rows bypass rich transcript reconstruction only when no feature needs it.
output_start = pane.index("fn render_timeline_virtual_output_line(")
footer_start = pane.index("fn render_timeline_virtual_block_footer(", output_start)
output = pane[output_start:footer_start]
for token in [
    "let fast_plain_row = state.transcript.is_none()",
    "search_query.is_none()",
    "!semantic_enrichment",
    "syntax_mode == BlockSyntaxMode::Text",
    "state.hovered_output_target.is_none()",
    "render_timeline_virtual_transcript_line",
]:
    require(token in output, f"large-log fast path missing: {token}")
require(
    "styled_line_fits_terminal_row(line, state.wrap_columns)" in output
    or "metadata.fits_terminal_row(state.wrap_columns)" in output,
    "large-log one-row capability gate is missing",
)
require(
    "render_timeline_virtual_fast_styled_row" in output
    or "render_timeline_virtual_fast_canvas_row" in output,
    "large-log direct row renderer is missing",
)
for token in [
    "Palette::terminal_foreground()",
    ".flex_shrink_0()",
    "run_font = run_font.bold()",
    "rgba_opacity_local(foreground, 0.68)",
    "fast_virtual_row_accepts_only_one_terminal_row",
]:
    require(token in pane, f"direct ANSI row renderer missing: {token}")
require(
    "fn render_timeline_virtual_fast_styled_row(" in pane
    or "fn render_timeline_virtual_fast_canvas_row(" in pane,
    "direct ANSI row renderer function is missing",
)
require(
    "StyledText::new(text).with_runs(runs)" in pane
    or ("canvas(" in pane and ".shape_line(" in pane and ".paint(" in pane),
    "direct ANSI renderer has neither the established StyledText path nor the superseding canvas path",
)

# The previous command result dot is not shown as the state of an active command.
for token in [
    "let command_running = running_command.is_some();",
    ".when(!command_running && !connection_busy",
]:
    require(token in workspace, f"running-tab status-dot gate missing: {token}")

# The stale production helper is gone rather than warning-suppressed.
require("fn block_status_needs_attention" not in pane,
        "stale block_status_needs_attention helper remains")
require("#[allow(dead_code)]" not in pane[output_start:footer_start],
        "new render path hides dead code with a warning suppression")

# Supplied Warp pixels use #17e1dc for Loguru normal blue/cyan fields.
for token in [
    ".blue(0x17, 0xe1, 0xdc)",
    ".cyan(0x7b, 0xad, 0x9b)",
]:
    require(token in theme, f"Warp Loguru live palette marker missing: {token}")
normal_palette = transcript[transcript.index("const NORMAL:"):transcript.index("const BRIGHT:")]
require("0x17e1dc" in normal_palette and "0x7bad9b" in normal_palette,
        "semantic transcript normal blue/cyan do not match the tuned palette")
require("standard_ansi_colors_match_the_warp_like_terminal_palette" in transcript,
        "palette synchronization test is missing")

require("## 0.3.48" in changelog, "iteration-48 changelog entry is missing")
require((ROOT / "docs/ITERATION_48_SNAPSHOT_REPAINT_BUDGET_FAST_LOG_ROWS_2026-08-04.md").is_file(),
        "iteration-48 architecture document is missing")

print("Iteration 48 static validation passed")
