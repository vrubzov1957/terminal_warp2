#!/usr/bin/env python3
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DESIGN = ROOT / "docs/superpowers/specs/2026-08-05-cold-scroll-shaped-row-cache-design.md"
PLAN = ROOT / "docs/superpowers/plans/2026-08-05-iteration-54-cold-scroll-shaped-row-cache.md"
ITERATION_DOC = ROOT / "docs/ITERATION_54_COLD_SCROLL_SHAPED_ROW_CACHE_2026-08-05.md"

checks = {
    "one-pass terminal row geometry is materialized once per item": (
        "struct TerminalRowGeometry" in PANE
        and "let geometry = terminal_row_geometry(prepared_text.as_ref(), self.wrap_columns);" in PANE
        and "prepared_wrap_ranges: geometry.wrap_ranges" in PANE
        and "fits_terminal_row: geometry.fits_terminal_row" in PANE
        and "terminal_row_geometry_computes_wraps_and_fit_together" in PANE
    ),
    "ordinary rows are shaped once and painted through canvas": all(
        marker in PANE
        for marker in (
            "shaped_row_cache: HashMap<usize, Arc<ShapedLine>>",
            "window.text_system().shape_line(",
            "render_timeline_virtual_fast_shaped_row",
            "canvas(",
            ".paint_background(",
            ".paint(bounds.origin, line_height, window, cx)",
        )
    ),
    "obsolete segmented/styled fast-row branch is gone": (
        "timeline_fast_row_requires_styled_text" not in PANE
        and "render_timeline_virtual_fast_styled_row" not in PANE
        and "StyledText" not in PANE
    ),
    "shaped cache follows all logical invalidation paths": all(
        marker in PANE
        for marker in (
            "next_window.contains(index)",
            "*index < item_count",
            "self.shaped_row_cache.retain(|index, _| *index < start);",
            "self.shaped_row_cache.clear();",
            "viewport_shaped_rows_follow_invalidate_from",
            "viewport_shaped_rows_are_pruned_with_resident_window",
            "resident_window_reapplies_hard_limit_for_programmatic_outliers",
        )
    ),
    "both viewport caches retain the 256-item hard bound": (
        "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
        and "self.item_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT" in PANE
        and "self.shaped_row_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT" in PANE
    ),
    "periodic workspace work has a low refresh budget": all(
        marker in WORKSPACE
        for marker in (
            "const WORKSPACE_TOPOLOGY_POLL_INTERVAL: Duration = Duration::from_millis(500);",
            "const MASCOT_EFFECTIVE_MAX_FPS: u8 = 2;",
            "fn mascot_frame_delay(configured_max_fps: u8) -> Duration",
            "workspace_periodic_work_uses_a_bounded_refresh_budget",
        )
    ) and "Duration::from_millis(200)" not in WORKSPACE[WORKSPACE.find("fn ensure_topology_clock"):WORKSPACE.find("fn topology_signature")],
    "shape telemetry closes the post-render observability gap": all(
        marker in PANE
        for marker in (
            "struct TimelineShapingActivity",
            "shaped_cache_items",
            "shaped_cache_hits",
            "shaped_cache_misses",
            "shaped_cache_evictions",
            "shape_samples",
            "shape_average_ms",
            "shape_max_ms",
        )
    ),
    "rich-path eligibility remains explicit": bool(re.search(
        r"state\.transcript\.is_none\(\)\s*&& search_query\.is_none\(\)\s*&& !semantic_enrichment\s*&& syntax_mode == BlockSyntaxMode::Text\s*&& state\.hovered_output_target\.is_none\(\)\s*&& fits_terminal_row",
        PANE,
        re.S,
    )),
    "optimization stays on the pinned GPUI stack without new crates": (
        'gpui = "0.2.2"' in (ROOT / "Cargo.toml").read_text()
        and 'gpui-component = { version = "0.5.1"' in (ROOT / "Cargo.toml").read_text()
        and "No dependencies are added" in DESIGN.read_text()
    ),
    "iteration design plan and implementation note exist": (
        DESIGN.exists() and PLAN.exists() and ITERATION_DOC.exists()
    ),
    "iteration changelog and build note are current": (
        CHANGELOG.startswith("## 0.3.54 — 2026-08-05")
        and BUILD_NOTE.startswith("# Build and validation note\n\n## Iteration 54")
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 54 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 54 validation passed")
