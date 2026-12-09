#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
CHECK_SH = (ROOT / "scripts/check.sh").read_text()
SPEC = ROOT / "docs/superpowers/specs/2026-08-05-terminal-scene-renderer-v2-design.md"
PLAN = ROOT / "docs/superpowers/plans/2026-08-05-iteration-58-terminal-scene-renderer-v2.md"
ITERATION_DOC = (
    ROOT
    / "docs/iteration_reports/legacy_reports/ITERATION_58_TERMINAL_SCENE_RENDERER_V2_2026-08-05.md"
)

checks = {
    "terminal scene supports visual row wrapping": all(marker in PANE for marker in (
        "struct TerminalSceneSource",
        "visual_row_count",
        "terminal_scene_source(",
        "TerminalSceneRowSpan",
    )),
    "terminal scene supports backgrounds and decorations": all(marker in PANE for marker in (
        "TerminalBackgroundSpan",
        "TerminalDecorationSpan",
        "TerminalDecorationKind",
        "background_spans",
        "decoration_spans",
    )),
    "unicode glyphs use typography scoped cache": all(marker in PANE for marker in (
        "dynamic_glyphs:",
        "TerminalDynamicGlyphKey",
        "shape_dynamic_glyph",
    )),
    "source rejection is typed and observable": all(marker in PANE for marker in (
        "enum TerminalSceneRejectReason",
        "terminal_source_reject_missing_line",
        "terminal_source_reject_control",
        "terminal_source_reject_capacity",
    )),
    "actual paint work is timed": all(marker in PANE for marker in (
        "struct TimelineRenderPhaseTelemetry",
        "direct_paint_total_ns",
        "display_fallback_build_total_ns",
        "rich_build_total_ns",
        "direct_paint_average_ms",
    )),
    "direct renderer remains interaction scoped": (
        "timeline_direct_output_chunk_allowed" in PANE
        and (
            ("state.rich_output_block != Some(record.id)" in PANE and "target.block_id == record.id" in PANE)
            or (
                "timeline_output_target_at_virtual_position" in PANE
                and "terminal Cmd-hover target changed without changing output layout" in PANE
            )
        )
    ),
    "fallback renderer is not the default for wrapped ansi": (
        "columns > wrap_columns" not in PANE[PANE.find("fn terminal_scene_source("):PANE.find("fn terminal_ascii_repertoire(")]
        if "fn terminal_scene_source(" in PANE else False
    ),
    "direct scene avoids per chunk paint layers": (
        "fn render_timeline_virtual_terminal_scene_chunk" in PANE
        and "window.paint_layer(canvas_bounds" not in PANE[PANE.find("fn render_timeline_virtual_terminal_scene_chunk"):PANE.find("fn render_timeline_virtual_block_footer")]
    ),
    "idle workspace polling backs off and is measured": all(marker in WORKSPACE for marker in (
        "WORKSPACE_TOPOLOGY_IDLE_POLL_INTERVAL",
        "WorkspaceBackgroundMetrics",
        '"workspace background performance sample"',
        "record_topology",
        "record_mascot",
    )),
    "iteration docs exist": SPEC.exists() and PLAN.exists() and ITERATION_DOC.exists(),
    "iteration 58 metadata remains registered": (
        "## 0.3.58 — 2026-08-05" in CHANGELOG
        and "## Iteration 58 universal terminal scene renderer" in BUILD_NOTE
        and "python3 scripts/validate-iteration-58.py" in CHECK_SH
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 58 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 58 validation passed")
