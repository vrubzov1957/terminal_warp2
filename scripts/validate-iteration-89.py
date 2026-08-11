#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 89."""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


workspace = read("crates/nexus-ui/src/workspace.rs")
mcp = read("crates/nexus-mcp/src/lib.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
report87 = read("docs/iteration_reports/nexus-terminal-iteration-87-report.md")
report88 = read("docs/iteration_reports/nexus-terminal-iteration-88-report.md")
report89 = read("docs/iteration_reports/nexus-terminal-iteration-89-report.md")

# Browser/Warp-style GPUI drag contract.
check(
    "tab drag payload carries exact source width",
    "width: Pixels" in workspace and "width: tab_width" in workspace,
)
check(
    "drag preview matches 42px source-tab geometry instead of old detached card",
    "struct TabDragPreview" in workspace
    and ".h(px(42.0))" in workspace[workspace.find("impl Render for TabDragPreview"):workspace.find("impl Render for TabDragPreview") + 2200]
    and ".w(self.width)" in workspace
    and ".w(px(188.0))" not in workspace[workspace.find("impl Render for TabDragPreview"):workspace.find("impl Render for TabDragPreview") + 2200]
    and ".h(px(34.0))" not in workspace[workspace.find("impl Render for TabDragPreview"):workspace.find("impl Render for TabDragPreview") + 2200],
)
check(
    "tab drag state is presentation-only and driven by typed GPUI drag events",
    "struct TabDragState" in workspace
    and "tab_drag: Option<TabDragState>" in workspace
    and ".on_drag_move::<TabDragPayload>" in workspace
    and "event: &DragMoveEvent<TabDragPayload>" in workspace
    and "event.drag(cx)" in workspace,
)
check(
    "dragged source becomes an in-flow transparent placeholder",
    "dragging_source" in workspace
    and ".when(dragging_source, |this| this.opacity(0.0))" in workspace
    and "tab placeholder moved; neighboring tabs reflowed around it" in workspace,
)
check(
    "old drag-over target paint is removed in favor of insertion-slot UX",
    ".drag_over::<TabDragPayload>" not in workspace,
)
check(
    "tab drag clamps to strip ends and clears on pointer release/drop",
    "this.tabs.len().saturating_sub(1)" in workspace
    and "this.tab_drag.take()" in workspace
    and ".on_mouse_up_out(" in workspace
    and ".on_drop::<TabDragPayload>" in workspace,
)
check(
    "window titlebar drag zones are disabled while tab drag is active",
    workspace.count(".when(!tab_drag_active, |this|") >= 2
    and workspace.count(".window_control_area(WindowControlArea::Drag)") >= 2,
)
render_top_bar = workspace[workspace.find("fn render_top_bar"):workspace.find("fn render_top_bar") + 24000]
check(
    "no raw pressed-button tab drag workaround returned",
    "pressed_button" not in render_top_bar and "suppress_tab_click" not in workspace,
)

# All seven MCP Clippy diagnostics from it88test.md.
check("MCP docs format SQLite as code", "No `SQLite` connection" in mcp)
check(
    "MCP request and helper values are borrowed instead of needlessly consumed",
    "pub fn handle(&self, request: &Value) -> Value" in mcp
    and "fn tool(name: &str, description: &str, input_schema: &Value) -> Value" in mcp
    and "fn context_rpc_error(error: &ContextError)" in mcp
    and "fn rpc_error(id: &Value, code: i64, message: &str)" in mcp,
)
check(
    "MCP stream clone uses let-else",
    "let Ok(mut writer) = stream.try_clone() else" in mcp
    and "let mut writer = match stream.try_clone()" not in mcp,
)
check(
    "MCP token load uses if-let rather than single-pattern match",
    "if let Ok(token) = load_token(profile_id)" in mcp
    and "match load_token(profile_id)" not in mcp,
)

# Local-intent target regression: recognizable incomplete intents fail closed instead of leaking
# into unrelated anchor-free recipes.
check(
    "explicit top action missing required entity fails closed",
    "let Some((score, recipe)) = top_recipe" in retrieve
    and "abstaining before neighborhood fallback" in retrieve,
)
check(
    "distinct non-other secondary action is abstention-only evidence",
    "leading_non_other_is_distinct" in retrieve
    and "second_non_other_probability" in retrieve
    and "score.probability >= 0.03" in retrieve
    and "score.probability >= second_non_other_probability * 2.0" in retrieve,
)
check(
    "incomplete SSH and trace regressions remain explicitly tested",
    'for text in ["подключись по ssh", "трассировка до"]' in retrieve
    and 'request_for("подключись по ssh"' in retrieve,
)

# Requested documentation/metadata contracts.
check(
    "iteration 87 and 88 reports are rewritten in Russian",
    "Что было исправлено" in report87
    and "Проверки на упаковочной машине" in report87
    and "Что было исправлено" in report88
    and "Проверки на упаковочной машине" in report88
    and "Iteration 87 repairs" not in report87
    and "Iteration 88 repairs" not in report88,
)
check(
    "iteration 89 report and design note are present in Russian",
    "Вкладки: browser/Warp-style drag-and-drop" in report89
    and (ROOT / "docs/ITERATION_89_TAB_DND_MCP_INTENT_2026-08-10.md").exists(),
)
check(
    "iteration 89 validator is wired before Cargo gates",
    "python3 scripts/validate-iteration-89.py" in check_sh
    and check_sh.find("python3 scripts/validate-iteration-89.py") < check_sh.find("cargo fmt"),
)
iteration = project.get("iteration", 0)
source = project.get("source", "")
check(
    "metadata points to iteration 89 candidate and target evidence",
    iteration >= 89
    and "iteration-" in project.get("candidate_path", "")
    and (
        iteration > 89
        or "it88test.md" in source
        or "archive_v89.zip" in source
    ),
)

if FAILURES:
    print(f"\nIteration 89 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 89 validation passed: {PASSED}/{PASSED}")
