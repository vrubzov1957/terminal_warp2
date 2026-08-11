#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 90."""
from __future__ import annotations

import json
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


root_cargo = read("Cargo.toml")
ui_cargo = read("crates/nexus-ui/Cargo.toml")
ui_lib = read("crates/nexus-ui/src/lib.rs")
native_window = read("crates/nexus-ui/src/native_window.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
main = read("crates/nexus-app/src/main.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
report = read("docs/iteration_reports/nexus-terminal-iteration-90-report.md")

check(
    "macOS window bridge uses existing safe objc2 bindings",
    'objc2 = "0.6.4"' in root_cargo
    and 'objc2-app-kit = { version = "0.3.2"' in root_cargo
    and '[target.\'cfg(target_os = "macos")\'.dependencies]' in ui_cargo
    and "objc2.workspace = true" in ui_cargo
    and "objc2-app-kit.workspace = true" in ui_cargo,
)
check(
    "platform bridge is isolated and does not weaken unsafe policy",
    "mod native_window;" in ui_lib
    and "unsafe" not in native_window
    and "MainThreadMarker::new()" in native_window
    and "NSApplication::sharedApplication" in native_window,
)
check(
    "native window is resolved from the current AppKit mouse event",
    ".currentEvent()" in native_window
    and ".and_then(|event| event.window(main_thread))" in native_window
    and ".or_else(|| application.keyWindow())" in native_window,
)
check(
    "session-tab hover pre-arms UI ownership before mouse-down",
    ".on_hover(cx.listener(|_, hovered: &bool, _, _|" in workspace
    and "Pre-arm UI ownership before AppKit sees mouseDown" in workspace
    and "native_window::set_titlebar_window_movable(false);" in workspace,
)
check(
    "topbar capture reinforces ambient native window suppression on press",
    ".capture_any_mouse_down" in workspace
    and "native_window::set_titlebar_window_movable(false);" in workspace,
)
check(
    "both explicit blank titlebar regions pre-arm and confirm native window movement",
    workspace.count(".on_hover(cx.listener(move |_, hovered: &bool, _, _|") >= 2
    and workspace.count("native_window::set_titlebar_window_movable(true);") >= 7
    and '.id("window-drag-area")' in workspace
    and '.id("workspace-tab-gap")' in workspace
    and workspace.count(".window_control_area(WindowControlArea::Drag)") >= 2,
)
check(
    "mouse release outside and normal release restore native movability",
    ".capture_any_mouse_up" in workspace
    and ".on_mouse_up_out(" in workspace
    and workspace.count("native_window::set_titlebar_window_movable(true);") >= 7,
)
check(
    "drop path restores native movability before completing tab drag state",
    ".on_drop::<TabDragPayload>" in workspace
    and "native_window::set_titlebar_window_movable(true);\n                            let final_index" in workspace,
)
check(
    "window remains normally movable outside UI-owned topbar gestures",
    "is_movable: true" in main,
)
check(
    "typed GPUI tab DnD and Warp-style placeholder remain authoritative",
    ".on_drag(" in workspace
    and ".on_drag_move::<TabDragPayload>" in workspace
    and ".on_drop::<TabDragPayload>" in workspace
    and ".when(dragging_source, |this| this.opacity(0.0))" in workspace
    and "tab placeholder moved; neighboring tabs reflowed around it" in workspace,
)
render_top_bar = workspace[workspace.find("fn render_top_bar"):workspace.find("fn render_top_bar") + 26000]
check(
    "raw pressed-button tab drag workaround was not reintroduced",
    "pressed_button" not in render_top_bar and "suppress_tab_click" not in workspace,
)
check(
    "iteration 90 validator runs before Cargo gates",
    "python3 scripts/validate-iteration-90.py" in check_sh
    and check_sh.find("python3 scripts/validate-iteration-90.py") < check_sh.find("cargo fmt"),
)
check(
    "iteration metadata preserves the iteration-90 source contract",
    project.get("iteration", 0) >= 90
    and (
        project.get("iteration") > 90
        or (
            "archive_v89.zip" in project.get("source", "")
            and "iteration-90" in project.get("candidate_path", "")
        )
    ),
)
check(
    "Russian iteration-90 report records gesture-ownership fix",
    "## Статус: PARTIAL" in report
    and "владение жестом" in report.lower()
    and "native Rust" in report,
)

if FAILURES:
    print(f"\nIteration 90 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 90 validation passed: {PASSED}/{PASSED}")
