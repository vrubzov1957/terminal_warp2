#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 88."""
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
pane = read("crates/nexus-ui/src/pane.rs")
context = read("crates/nexus-context/src/lib.rs")
root_manifest = read("Cargo.toml")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Exact target-Mac E0282 from it87compile.md. GPUI 0.2.2 on_drop<T>
# dispatches &T; Context::listener cannot infer its independent event generic
# from the nested generic call unless the event parameter is typed explicitly.
check(
    "GPUI tab drop listener pins the payload reference type",
    bool(re.search(
        r"\.on_drop::<TabDragPayload>\(cx\.listener\(\s*\|this,\s*dragged:\s*&TabDragPayload,\s*_,\s*cx\|",
        workspace,
    )),
)
check(
    "old untyped GPUI tab drop closure is absent",
    not re.search(
        r"\.on_drop::<TabDragPayload>\(cx\.listener\(\s*\|this,\s*dragged,\s*_,\s*cx\|",
        workspace,
    ),
)
check(
    "tab drag-move listener also keeps its concrete GPUI event type",
    "event: &DragMoveEvent<TabDragPayload>" in workspace,
)

# Repository-wide audit of the same nested-generic listener inference hazard.
# We only flag typed generic GPUI listeners whose event parameter is a bare name.
untyped_generic_listener = re.compile(
    r"\.(?:on_drop|on_drag_move)::<[^>]+>\(cx\.listener\(\s*(?:move\s+)?\|this,\s*[A-Za-z_][A-Za-z0-9_]*\s*,"
)
untyped_hits: list[str] = []
for path in (ROOT / "crates").rglob("*.rs"):
    text = path.read_text(encoding="utf-8")
    if untyped_generic_listener.search(text):
        untyped_hits.append(str(path.relative_to(ROOT)))
check(
    "repository has no untyped nested generic GPUI drop/drag-move listeners",
    not untyped_hits,
    ", ".join(untyped_hits[:8]),
)

# Exact nexus-context Clippy inventory from it87compile.md.
check(
    "context redaction reuses String allocations with clone_into",
    '"redacted".clone_into(host_id);' in context
    and '"redacted".clone_into(connection_id);' in context
    and '*host_id = "redacted".to_owned();' not in context
    and '*connection_id = "redacted".to_owned();' not in context,
)
check(
    "history workspace selector uses clone_from rather than assignment clone",
    ".project_workspace_id\n                    .clone_from(&active.workspace_id);" in context
    and "history_request.project_workspace_id = active.workspace_id.clone();" not in context,
)
check(
    "ContextLimits is Copy so by-value policy snapshots remain cheap and Clippy-clean",
    "#[derive(Clone, Copy, Debug)]\npub struct ContextLimits" in context,
)
check(
    "workspace path redaction borrows display_root instead of cloning PathBuf",
    "display_root\n                            .as_deref()\n                            .map_or_else" in context
    and "display_root\n                            .clone()\n                            .map_or_else" not in context,
)

# Guard the exact assigning-clones spellings that target Clippy reported.
reported_bad_context_patterns = (
    '*host_id = "redacted".to_owned();',
    '*connection_id = "redacted".to_owned();',
    'history_request.project_workspace_id = active.workspace_id.clone();',
)
check(
    "all target-reported context assigning-clones spellings are absent",
    all(pattern not in context for pattern in reported_bad_context_patterns),
)

# Proactive pass over nexus-ui because target Clippy aborted in nexus-context before
# reaching this dependent crate. Keep these deterministic style hazards out rather
# than waiting for another native round to reveal them one at a time.
ui_text = workspace + "\n" + pane
ui_assignment_clone = re.compile(
    r"(?m)^\s*(?:self|this|state|request|config)\.[^=\n]+\s*=\s*[^;\n]+\.(?:clone|to_owned)\(\);"
)
check(
    "nexus-ui has no direct assignment-clone spellings likely to trip assigning_clones",
    not ui_assignment_clone.search(ui_text),
)
check(
    "nexus-ui option fallbacks use map_or/map_or_else for non-default fallbacks",
    not re.search(
        r"\.map\([^\n]+\)\n\s*\.unwrap_or(?:_else)?\(",
        ui_text,
    ),
)

# Make sure the repair did not silence Clippy globally.
check(
    "workspace Clippy all+pedantic policy remains enabled",
    'all = { level = "warn", priority = -1 }' in root_manifest
    and 'pedantic = { level = "warn", priority = -1 }' in root_manifest
    and 'assigning_clones = "allow"' not in root_manifest
    and 'needless_pass_by_value = "allow"' not in root_manifest,
)
check(
    "iteration 88 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-88.py" in check_sh
    and check_sh.find("validate-iteration-88.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration metadata remains at or beyond the iteration-88 candidate",
    project.get("iteration", 0) >= 88
    and (
        project.get("candidate_path", "").endswith("iteration-88-work")
        or project.get("iteration", 0) > 88
    ),
)
check(
    "iteration-88 repair documentation is present",
    (ROOT / "docs/ITERATION_88_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md").exists()
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-88-report.md").exists(),
)

print(f"\nIteration 88 validation: {PASSED}/{PASSED + len(FAILURES)} passed")
if FAILURES:
    print("Failures:")
    for failure in FAILURES:
        print(f"- {failure}")
    sys.exit(1)
