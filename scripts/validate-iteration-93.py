#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 93.

Iteration 93 is intentionally PARTIAL: it proves the gpui-component 0.5.1
renderer lifecycle blocker and records the preferred range-decoration backport.
Later iterations may supersede the iteration-93 no-mutation restriction only
with an explicit guarded compatibility fix and their own source contract.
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

cargo = (ROOT / "Cargo.toml").read_text()
pane = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
check_sh = (ROOT / "scripts/check.sh").read_text()
audit = (ROOT / "scripts/audit-gpui-component-highlighter-lifecycle.py").read_text()
doc = (ROOT / "docs/ITERATION_93_SEMANTIC_HIGHLIGHT_RENDERER_LIFECYCLE_AUDIT_2026-08-11.md").read_text()
report = (ROOT / "docs/iteration_reports/nexus-terminal-iteration-93-report.md").read_text()
report_lower = report.lower()
project = json.loads((ROOT / ".llm/project.json").read_text())
refresh = function_body(pane, "refresh_semantic_shell_highlighter")
range_renderer = function_body(pane, "refresh_editor_semantics")
range_patch = (ROOT / "scripts/patch-gpui-component-semantic-input.py").read_text() if (ROOT / "scripts/patch-gpui-component-semantic-input.py").exists() else ""

check(
    "pinned renderer dependency is still gpui-component 0.5.1",
    'gpui-component = { version = "0.5.1"' in cargo,
)
check(
    "known failing bridge is explicitly detectable or superseded by direct ranges",
    ("register_semantic_shell_language" in refresh and ".set_highlighter(" in refresh)
    or ("set_custom_highlights" in range_renderer and "NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1" in range_patch),
)
if project.get("iteration", 0) == 93:
    check(
        "iteration-93 candidate does not mutate draft to force repaint",
        "set_value(" not in refresh
        and ".insert(" not in refresh
        and ".replace(" not in refresh
        and "replace_text" not in refresh,
    )
elif project.get("iteration", 0) == 94:
    check(
        "later candidate explicitly guards the iteration-93 lifecycle workaround",
        "semantic_highlighter_rebuild_expected_text" in pane
        and "consume_semantic_highlighter_rebuild_change" in pane
        and "semantic_highlighter_apply_is_deferred" in refresh
        and "semantic_highlighter_rebuild_expected_text" in refresh,
    )
else:
    check(
        "later range renderer removes the iteration-93 text-mutation workaround",
        "set_custom_highlights" in range_renderer
        and ".set_highlighter(" not in range_renderer
        and ".set_value(" not in range_renderer
        and "consume_semantic_highlighter_rebuild_change" not in pane,
    )
check(
    "single InputState owner remains intact",
    "Input::new(&self.composer)" in pane
    and "mirrored" not in refresh.lower()
    and "overlay editor" not in refresh.lower(),
)
check(
    "lifecycle audit checks clear-without-pending behavior",
    '"*highlighter.borrow_mut() = None;" in set_body' in audit
    and '"_pending_update" not in set_body' in audit
    and '"if self._pending_update" in render_body' in audit,
)
check(
    "architecture note selects range decorations rather than another literal-query workaround",
    "TextDecoration" in doc
    and "UTF-8 byte ranges" in doc
    and "не расширять dynamic Tree-sitter literal query" in doc
    and "не мутировать draft" in doc,
)
check(
    "report is explicit that runtime semantic highlighting is not fixed yet",
    "## Статус: PARTIAL" in report
    and "runtime-исправление не внесено" in report_lower
    and "не продвигался" in report_lower,
)
check(
    "iteration-93 metadata lineage remains valid in later candidates",
    project.get("iteration", 0) >= 93
    and (
        "nexus-terminal-iteration-92-result(1).zip" in project.get("source", "")
        or "nexus-terminal-iteration-93-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-94-result.zip" in project.get("source", "")
        or "archive_v95.zip" in project.get("source", "")
        or "archive_v98.zip" in project.get("source", "")
        or "archive_v99.zip" in project.get("source", "")
        or "nexus-terminal-iteration-101-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-102-result.zip" in project.get("source", "")
        or "nexus-terminal-iteration-104-result.zip" in project.get("source", "")
    ),
)
check(
    "iteration 93 validator runs before native Cargo gates",
    "python3 scripts/validate-iteration-93.py" in check_sh
    and check_sh.index("python3 scripts/validate-iteration-93.py") < check_sh.index("cargo fmt"),
)
check(
    "previous iteration validator remains functional rather than being removed",
    "python3 scripts/validate-iteration-92.py" in check_sh,
)

if FAILURES:
    print(f"\nIteration 93 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 93 validation passed: {PASSED}/{PASSED}")
