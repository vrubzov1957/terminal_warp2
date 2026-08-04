#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
GIT = (ROOT / "crates/nexus-intelligence/src/git.rs").read_text()
TRANSCRIPT = (ROOT / "crates/nexus-terminal/src/transcript.rs").read_text()
THEME = (ROOT / "crates/nexus-ui/src/theme.rs").read_text()
APP = (ROOT / "crates/nexus-app/src/main.rs").read_text()
APP_CARGO = (ROOT / "crates/nexus-app/Cargo.toml").read_text()

checks = {
    "bounded recency cache": (
        all(marker in PANE for marker in (
            "TIMELINE_VIEWPORT_RESIDENT_LIMIT",
            "cache_recency",
            "cache_evictions",
            "evict_to_resident_limit",
        ))
        or all(marker in PANE for marker in (
            "TimelineStyledLineRef",
            "direct_item_lookups",
            "viewport_pipeline_performs_direct_lookup_without_row_retention",
        ))
    ),
    "cache revisit regression": (
        "viewport_pipeline_keeps_revisited_rows_resident" in PANE
        or "viewport_pipeline_bounds_cache_while_scrolling" in PANE
        or "viewport_pipeline_performs_direct_lookup_without_row_retention" in PANE
    ),
    "cache hit queue remains cold": (
        "viewport_cache_hits_do_not_enqueue_below_resident_limit" in PANE
        or "viewport_pipeline_keeps_stable_window_without_maintenance" in PANE
        or "viewport_pipeline_performs_direct_lookup_without_row_retention" in PANE
    ),
    "single styled text row": "StyledText::new" in PANE and "timeline_fast_text_runs" in PANE,
    "viewport eviction telemetry": (
        "viewport_cache_evictions" in PANE and "viewport_cache_preparations" in PANE
    ) or "viewport_direct_item_lookups" in PANE,
    "git changed file and line stats": all(marker in GIT for marker in (
        "changed_files",
        "added_lines",
        "deleted_lines",
        "parse_numstat",
    )),
    "git stats tests": "parses_numstat_line_totals" in GIT and "context.changed_files" in GIT,
    "branch gated git chrome": all(marker in PANE for marker in (
        "git.branch.clone()",
        "git.branch.as_deref()?;",
        "git_badges_require_branch_and_expose_line_statistics",
        "detached_head: Some",
    )) and "git.display_branch().map(ToOwned::to_owned), |this, branch|" not in PANE,
    "segmented git badge": all(marker in PANE for marker in (
        "GitChangesBadge",
        '"±0"',
        "Palette::success()",
        "Palette::danger()",
    )),
    "path badge removed": "path_decoration_summary(&self.path_decorations)" not in PANE and ".child(path_chip(path_summary))" not in PANE,
    "ansi color correction": "0x5ee561" in TRANSCRIPT and "0x7bad9b" in TRANSCRIPT,
    "terminal palette correction": ".green(0x5e, 0xe5, 0x61)" in THEME and ".cyan(0x7b, 0xad, 0x9b)" in THEME,
    "explicit shell highlight theme": "nexus_shell_highlight_theme" in APP and "Nexus Shell" in APP,
    "existing serde json workspace dependency": "serde_json.workspace = true" in APP_CARGO,
    "composer base color allows syntax": "let input_color = Palette::terminal_foreground();" in PANE,
    "iteration documentation": (ROOT / "docs/ITERATION_50_SCROLL_HOT_PATH_GIT_COMPOSER_COLORS_2026-08-04.md").exists(),
    "iteration changelog": "## 0.3.50 — 2026-08-04" in (ROOT / "CHANGELOG.md").read_text(),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 50 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 50 validation passed")
