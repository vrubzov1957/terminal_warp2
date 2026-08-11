#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 94.

Iteration 94 must ship a real Rust compatibility fix for the pinned
`gpui-component 0.5.1` highlighter lifecycle and DEBUG observability across
input -> classification -> semantic capture -> renderer rebuild.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def check(name: str, condition: bool) -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}")
    else:
        FAILURES.append(name)
        print(f"FAIL: {name}")


def function_body(source: str, name: str) -> str:
    marker = re.search(rf"\bfn\s+{re.escape(name)}\b", source)
    if not marker:
        return ""
    start = source.find("{", marker.end())
    if start < 0:
        return ""
    depth = 0
    for i in range(start, len(source)):
        if source[i] == "{":
            depth += 1
        elif source[i] == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    return ""

pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
app = (ROOT / "crates/nexus-app/src/main.rs").read_text()
check_sh = (ROOT / "scripts/check.sh").read_text()
project = json.loads((ROOT / ".llm/project.json").read_text())
refresh = function_body(pane, "refresh_semantic_shell_highlighter")
change_guard = function_body(pane, "consume_semantic_highlighter_rebuild_change")
trace_classification = function_body(pane, "trace_semantic_classification")
trace_tokens = function_body(pane, "trace_semantic_tokens")
defer_helper = function_body(pane, "semantic_highlighter_apply_is_deferred")
rebuild_match_helper = function_body(pane, "semantic_highlighter_rebuild_change_matches")
range_refresh = function_body(pane, "refresh_editor_semantics")
range_helper = function_body(pane, "semantic_input_spans")
patcher = (ROOT / "scripts/patch-gpui-component-semantic-input.py").read_text() if (ROOT / "scripts/patch-gpui-component-semantic-input.py").exists() else ""
direct_ranges = project.get("iteration", 0) >= 95 and "set_custom_highlights" in range_refresh

check(
    "iteration metadata advances to 94",
    project.get("iteration", 0) >= 94
    and ("nexus-terminal-iteration-93-result.zip" in project.get("source", "")
         or "nexus-terminal-iteration-94-result.zip" in project.get("source", "")
         or "archive_v95.zip" in project.get("source", "")
         or "archive_v98.zip" in project.get("source", "")
        or "archive_v99.zip" in project.get("source", "")
        or "nexus-terminal-iteration-101-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-102-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-104-result.zip" in project.get("source", "")),
)
check(
    "runtime tracks an authoritative applied semantic presentation",
    ("semantic_shell_applied_tokens" in pane and "semantic_highlighter_rebuild_expected_text" in pane)
    or (direct_ranges and "semantic_input_spans" in range_refresh),
)
check(
    "pinned renderer lifecycle workaround is active or superseded by direct byte ranges",
    (".set_highlighter(" in refresh and ".set_value(" in refresh and ".set_cursor_position(" in refresh)
    or (direct_ranges and "NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1" in patcher),
)
check(
    "semantic repaint preserves focus selection and IME ownership",
    ("semantic_highlighter_apply_is_deferred" in refresh and "!composer_focused || selection_active || ime_active" in defer_helper)
    or (direct_ranges and "set_custom_highlights" in patcher and "selected_range" not in function_body(patcher, "set_custom_highlights")),
)
check(
    "semantic repaint cannot advance editor generation through synthetic text changes",
    ("semantic_highlighter_rebuild_expected_text.take()" in change_guard
     and "semantic_highlighter_rebuild_change_matches" in change_guard
     and "expected_text == new_text" in rebuild_match_helper)
    or (direct_ranges and ".set_value(" not in range_refresh and "consume_semantic_highlighter_rebuild_change" not in pane),
)
check(
    "unsafe empty-insert repaint workaround remains absent",
    'insert("")' not in refresh and "replace_text" not in refresh,
)
check(
    "DEBUG logs cover classified command state and semantic foreground ranges",
    'target: "nexus::composer_semantics"' in trace_classification
    and '"command classification"' in trace_classification
    and '"semantic foreground classification"' in trace_classification
    and ("capture = semantic_shell_capture" in trace_classification or "color_role = semantic_color_role" in trace_classification),
)
check(
    "DEBUG logs cover renderer semantic mapping",
    ('target: "nexus::composer_semantics"' in trace_tokens
     and '"semantic renderer token"' in trace_tokens)
    or (direct_ranges and '"composer semantic render range"' in range_refresh
        and '"gpui input semantic paint range"' in patcher),
)
check(
    "DEBUG logs cover input snapshot and highlighter apply/rebuild",
    '"composer input snapshot captured for semantic classification"' in pane
    and (( '"semantic highlighter applied and synchronously armed for rebuild"' in pane
           and '"registered semantic-only Tree-sitter highlight query"' in pane)
         or (direct_ranges and '"publishing composer semantic ranges to InputState renderer"' in range_refresh
             and '"gpui input semantic paint pass"' in patcher)),
)
check(
    "sensitive drafts are redacted in semantic debug previews",
    "fn semantic_debug_preview" in pane
    and 'return format!("<redacted:{} bytes>", value.len());' in pane
    and "likely_sensitive_draft" in pane,
)
check(
    "app DEBUG logs expose the actual semantic palette wired to capture names",
    'target: "nexus::composer_semantics"' in app
    and 'command_exact_and_prefix = "#5ee561"' in app
    and 'command_missing = "#f05f68"' in app
    and 'subcommand = "#17e1dc"' in app
    and 'existing_path = "#7bad9b"' in app,
)
check(
    "iteration 94 validator runs before native Cargo gates",
    "python3 scripts/validate-iteration-94.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-94.py") < check_sh.index("cargo fmt"),
)

if FAILURES:
    print(f"\nIteration 94 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 94 validation passed: {PASSED}/{PASSED}")
