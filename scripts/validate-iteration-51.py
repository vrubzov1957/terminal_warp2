#!/usr/bin/env python3
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
APP = (ROOT / "crates/nexus-app/src/main.rs").read_text()

begin_frame = re.search(
    r"fn begin_frame\(&mut self, item_count: usize\) \{(?P<body>.*?)\n    \}",
    PANE,
    re.S,
)
running_branch = re.search(
    r"else if command_running \{(?P<body>.*?)\n        \} else \{",
    PANE,
    re.S,
)
prepare_running = re.search(
    r"fn prepare_running_command_surface\((?P<body>.*?)\n    \}",
    PANE,
    re.S,
)

request_path_validation = re.search(
    r"fn request_path_validation\(&mut self, window: &mut Window, cx: &mut Context<Self>\) \{(?P<body>.*?)\n    \}",
    PANE,
    re.S,
)

checks = {
    "stable frame start avoids whole-cache scans": (
        bool(begin_frame)
        and (
            (
                "evict_to_resident_limit();" not in begin_frame.group("body")
                and "if item_count < self.known_item_count" in begin_frame.group("body")
                and "self.retain_valid_items(item_count);" in begin_frame.group("body")
            )
            or (
                "self.last_materialized = self.current_requested_range()" in begin_frame.group("body")
                and "item_cache" not in PANE
            )
        )
    ),
    "cache maintenance telemetry": all(
        marker in PANE
        for marker in (
            "cache_maintenance_passes",
            "viewport_cache_maintenance_passes",
            "take_cache_activity",
        )
    ) or "viewport_direct_item_lookups" in PANE,
    "stable-count cache regression test": (
        "viewport_pipeline_skips_maintenance_for_stable_item_count" in PANE
        or "viewport_pipeline_keeps_stable_window_without_maintenance" in PANE
        or "viewport_pipeline_performs_direct_lookup_without_row_retention" in PANE
    ),
    "shrink cache regression test": (
        "viewport_pipeline_prunes_only_when_item_count_shrinks" in PANE
        or "viewport_pipeline_prunes_when_item_count_shrinks" in PANE
        or "viewport_pipeline_invalidates_only_observed_ranges" in PANE
    ),
    "ordinary ansi rows avoid aggregate reshaping": (
        all(
            marker in PANE
            for marker in (
                "timeline_fast_row_requires_styled_text",
                "ordinary_ansi_rows_use_segmented_fast_path",
                "decorated_ansi_rows_keep_styled_text_fallback",
                ".children(fast_children)",
            )
        )
        or all(
            marker in PANE
            for marker in (
                "timeline_fast_row_requires_styled_text",
                "ordinary_ansi_rows_use_canvas_fast_path",
                "decorated_ansi_rows_keep_styled_text_fallback",
                "render_timeline_virtual_fast_canvas_row",
            )
        )
    )
    and "if timeline_fast_row_requires_styled_text(line)" in PANE,
    "running command surface is static": bool(running_branch)
    and "Spinner::new()" not in running_branch.group("body")
    and 'child("Running")' in running_branch.group("body")
    and "running-status-dot" in running_branch.group("body"),
    "running surface has no periodic task": bool(prepare_running)
    and "Timer::after" not in prepare_running.group("body")
    and "running_status_task" not in PANE
    and "running_elapsed_seconds" not in PANE,
    "per-pane shell language": all(
        marker in PANE
        for marker in (
            "LanguageRegistry",
            "semantic_shell_language_name",
            "refresh_semantic_shell_highlighter",
            "nexus-shell-",
            '.code_editor(shell_language)',
        )
    ),
    "validated path exact query": all(
        marker in PANE
        for marker in (
            "semantic_shell_path_tokens",
            "semantic_shell_highlight_query",
            "#eq? @string.special",
            "PathValidationState::ExistingDirectory",
        )
    ),
    "path diagnostics removed": "Diagnostic::new" not in PANE
    and "DiagnosticSeverity" not in PANE
    and "Nexus path validation" not in PANE,
    "pending validation keeps stable highlighter": bool(request_path_validation)
    and "if tokens.is_empty()" in request_path_validation.group("body")
    and "Keep the last validated exact query" in request_path_validation.group("body")
    and request_path_validation.group("body").count("refresh_editor_semantics(cx);") == 3,
    "semantic highlighter tests": all(
        marker in PANE
        for marker in (
            "semantic_path_query_colors_only_existing_paths",
            "tree_sitter_query_literal_escapes_shell_token_text",
            "semantic_path_tokens_ignore_missing_paths",
            "semantic_path_tokens_ignore_control_character_paths",
        )
    ),
    "muted green semantic path theme": '("string.special", "#7bad9b")' in APP,
    "iteration documentation": (
        ROOT / "docs/ITERATION_51_EVENT_DRIVEN_RENDER_SEMANTIC_PATHS_2026-08-04.md"
    ).exists(),
    "iteration changelog": "## 0.3.51 — 2026-08-04" in (ROOT / "CHANGELOG.md").read_text(),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 51 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print("iteration 51 validation passed")
