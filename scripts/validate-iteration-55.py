#!/usr/bin/env python3
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
SESSION = (ROOT / "crates/nexus-session/src/session.rs").read_text()
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD_NOTE = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DESIGN = ROOT / "docs/superpowers/specs/2026-08-05-terminal-glyph-atlas-design.md"
PLAN = ROOT / "docs/superpowers/plans/2026-08-05-iteration-55-terminal-glyph-atlas.md"
ITERATION_DOC = ROOT / "docs/ITERATION_55_TERMINAL_GLYPH_ATLAS_2026-08-05.md"

fast_row_body = PANE[PANE.find("fn terminal_ascii_paint_row("):PANE.find("fn materialized_inside_guard(")]

checks = {
    "ordinary terminal rows use a typography-scoped glyph atlas": all(
        marker in PANE
        for marker in (
            "const TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT: usize = 4;",
            "struct TerminalGlyphAtlas",
            "struct TerminalAsciiRow",
            "fn terminal_ascii_repertoire()",
            "fn shape_variant(",
            "fn terminal_glyph_typography_signature(&self) -> u64",
            "window.paint_layer(bounds, |window|",
            "window.paint_glyph(",
            "window.paint_emoji(",
        )
    ),
    "full-line shaping is removed from the scroll callback": (
        "shaped_fast_row" not in PANE
        and "shaped_row_cache" not in PANE
        and ".shape_line(" not in fast_row_body
        and "render_timeline_virtual_fast_shaped_row" not in PANE
    ),
    "ASCII repertoire is shaped in bounded font-variant batches": (
        "TERMINAL_ASCII_REPERTOIRE_START" in PANE
        and "TERMINAL_ASCII_REPERTOIRE_END" in PANE
        and "terminal_ascii_repertoire_is_printable_and_separator_delimited" in PANE
        and "glyph_atlas_is_independent_from_viewport_eviction" in PANE
        and "glyph_atlas_shapes_each_font_variant_once" in PANE
    ),
    "contextual or decorated rows retain the rich renderer": (
        "terminal_ascii_row_rejects_contextual_text_and_decorations" in PANE
        and "run.hyperlink.is_some()" in PANE
        and "style.background.is_some()" in PANE
        and "style.inverse" in PANE
        and "style.underline" in PANE
        and "style.strikethrough" in PANE
    ),
    "glyph telemetry replaces misleading row-cache telemetry": all(
        marker in PANE
        for marker in (
            "glyph_cache_items",
            "glyph_cache_hits",
            "glyph_cache_misses",
            "glyph_cache_evictions",
            "glyph_variant_shape_samples",
            "glyph_variant_shape_average_ms",
            "glyph_variant_shape_max_ms",
            "terminal_cell_rows",
            "terminal_cell_glyphs",
        )
    ) and "shaped_cache_items" not in PANE and "shape_samples = self.shape_samples" not in PANE,
    "unused terminal row helper is removed": (
        "fn terminal_text_fits_row" not in PANE
        and "styled_line_fits_terminal_row" in PANE
    ),
    "running output skips unrelated semantic services without reducing cadence": (
        "const SNAPSHOT_PUBLISH_NORMAL: Duration = Duration::from_millis(32);" in SESSION
        and "const SNAPSHOT_PUBLISH_MEDIUM: Duration = Duration::from_millis(64);" in SESSION
        and "snapshot_publication_preserves_interactive_latency_budget" in SESSION
        and "struct SnapshotSemanticRefresh" in PANE
        and "fn snapshot_semantic_refreshes(" in PANE
        and "pure_output_snapshot_skips_semantic_refreshes" in PANE
        and "if semantic_refresh.history" in PANE
        and "if semantic_refresh.git" in PANE
    ),
    "pinned GPUI stack and dependency set remain unchanged": (
        'gpui = "0.2.2"' in (ROOT / "Cargo.toml").read_text()
        and 'gpui-component = { version = "0.5.1"' in (ROOT / "Cargo.toml").read_text()
    ),
    "iteration design plan and implementation note exist": (
        DESIGN.exists() and PLAN.exists() and ITERATION_DOC.exists()
    ),
    "iteration changelog and build note are current": (
        CHANGELOG.startswith("## 0.3.55 — 2026-08-05")
        and BUILD_NOTE.startswith("# Build and validation note\n\n## Iteration 55")
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 55 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 55 validation passed")
