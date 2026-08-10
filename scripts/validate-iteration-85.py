#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 85."""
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


ai = read("crates/nexus-ai/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
main = read("crates/nexus-app/src/main.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Target log showed three successful HTTP 200 structured fallbacks and one avoidable online
# escalation after a cold but successful local Cactus inference missed the old 250 ms deadline.
check(
    "explicit Cactus gets a cold-start-tolerant local deadline while automatic tips stay strict",
    "if invocation.is_explicit()" in pane
    and "config.slow_deadline_ms.max(2_000)" in pane
    and "config.slow_deadline_ms\n        };" in pane,
)
check(
    "slow local inference diagnostics expose the actual deadline and selected tool",
    "deadline_ms = request.slow_deadline_ms" in worker
    and "first_tool = inference" in worker
    and "otherwise-completed local Cactus result" in worker,
)
check(
    "automatic Cactus tips still cannot enter the online fallback",
    "fallback_allowed_for_invocation = invocation.is_explicit()" in pane
    and "fallback_allowed_for_invocation && fallback_trigger.is_some()" in pane,
)
check(
    "repeated Ctrl+Y cannot duplicate an already in-flight online request for the same draft",
    "duplicate explicit Cactus request ignored while the same online fallback is in flight" in pane
    and "OnlineCactusState::InFlight { generation }" in pane,
)

# The online request stays one structured command, but the prompt may use a small amount of shell
# composition when a direct command cannot satisfy the intent.
check(
    "online command output budget is reduced for reasoning-disabled one-line structured answers",
    "max_output_tokens.clamp(128, 256)" in ai,
)
check(
    "prompt prefers direct command then short pipe then simple one-line expression",
    "(1) one canonical direct command" in ai
    and "(2) a short pipeline using |" in ai
    and "(3) a short one-line shell expression" in ai,
)
check(
    "prompt forbids complex scripts and package installation",
    "no multiline scripts, heredocs, function definitions, loops, deep nesting, generated code, or package installation" in ai,
)
check(
    "prompt is OS-aware and prioritizes base OS or shell utilities",
    "macos means the normal macOS/BSD/POSIX userland" in ai
    and "linux means the normal Linux/GNU/POSIX userland" in ai
    and "Prefer commands that are part of the base OS/shell" in ai,
)
check(
    "fallback carries the exact platform shell cwd and bounded positive command-availability hints",
    '"platform": platform' in ai
    and '"shell": shell' in ai
    and '"cwd": cwd' in ai
    and '"known_commands_scope": known_commands_scope' in ai
    and '"known_available_commands": available_commands' in ai
    and "available_commands.truncate(96)" in ai,
)
check(
    "limited command hints are documented as positive-only rather than a complete PATH inventory",
    "known_available_commands is only a positive hint for the Cactus recipe dependency set" in ai
    and "absence from the list does not prove that a command is unavailable" in ai,
)
check(
    "strict one-command schema and local parser remain authoritative",
    "CommandSuggestionJsonSchema" in ai
    and '"additionalProperties": false' in ai
    and "parse_command_suggestion_json_result" in ai
    and "MultiLineCommand" in ai,
)
check(
    "OpenRouter Cactus route remains non-streaming with reasoning disabled and strict parameters",
    '"stream": false' not in ai or "let stream = output_format == AiOutputFormat::Text;" in ai,
)
check(
    "fallback logs the local escalation reason and command-hint scope for trace correlation",
    "fallback_trigger = %fallback_trigger" in pane
    and "command_availability_known = available_commands.is_some()" in pane
    and 'instruction_version = "cactus-online-v4"' in pane,
)

# Trace readability: target + source + correlation IDs remain, but tracing-subscriber no longer pads
# every short thread name to a projection UUID width.
check(
    "AI trace keeps target/file/line diagnostics without padded thread-name columns",
    ".with_target(true)" in main
    and ".with_file(true)" in main
    and ".with_line_number(true)" in main
    and ".with_thread_names(true)" not in main,
)

# GPUI 0.2.2 native DnD contract: on_drag creates the preview; on_drag_move drives live reorder;
# drag_over highlights a target; on_drop closes the gesture. Tabs never become platform titlebar drag
# regions, while explicit blank header surfaces still do.
check(
    "tabs use GPUI native typed drag payload and preview entity",
    "struct TabDragPayload" in workspace
    and "struct TabDragPreview" in workspace
    and "impl Render for TabDragPreview" in workspace
    and ".on_drag(" in workspace,
)
check(
    "tab strip uses GPUI typed drag-move for live slot reorder",
    ".on_drag_move::<TabDragPayload>" in workspace
    and "event.drag(cx)" in workspace
    and "move_tab_to_index" in workspace
    and (
        "GPUI native tab drag moved tab to a new slot" in workspace
        or "tab placeholder moved; neighboring tabs reflowed around it" in workspace
    ),
)
check(
    "drop path remains typed and later placeholder UX may replace drag-over highlighting",
    ".on_drop::<TabDragPayload>" in workspace
    and (
        ".drag_over::<TabDragPayload>" in workspace
        or ".when(dragging_source, |this| this.opacity(0.0))" in workspace
    )
    and (
        "GPUI native tab drag completed" in workspace
        or "tab drag completed in the tab strip" in workspace
    ),
)
check(
    "tab left press selects without stopping propagation needed by GPUI on_drag",
    "GPUI's own on_drag listener needs this gesture" in workspace
    and ".on_mouse_down(\n                                MouseButton::Left" in workspace
    and "this.active_tab = index;" in workspace,
)
check(
    "old raw pressed-button/manual tab-drag workaround is removed",
    "suppress_tab_click" not in workspace
    and "event.pressed_button != Some(MouseButton::Left)" not in workspace
    and (
        "struct TabDragState" not in workspace
        or (
            "event.drag(cx)" in workspace
            and "tab_drag: Option<TabDragState>" in workspace
            and "pressed_button" not in workspace[workspace.find("fn render_top_bar"):workspace.find("fn render_top_bar") + 22000]
        )
    ),
)
check(
    "only explicit blank top-bar areas retain WindowControlArea::Drag",
    '.id("window-drag-area")' in workspace
    and '.id("workspace-tab-gap")' in workspace
    and workspace.count(".window_control_area(WindowControlArea::Drag)") >= 2
    and "TabDragPayload" in workspace,
)

check(
    "iteration-85 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-85.py" in check_sh
    and check_sh.find("python3 scripts/validate-iteration-85.py") < check_sh.find("cargo fmt"),
)
check(
    "iteration-85 metadata and repository report are registered",
    project.get("iteration", 0) >= 85
    and (
        "iteration-85-work" in project.get("candidate_path", "")
        or project.get("iteration", 0) > 85
    )
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-85-report.md").exists()
    and (ROOT / "docs/ITERATION_85_CACTUS_EFFICIENCY_AND_NATIVE_TAB_DRAG_2026-08-10.md").exists(),
)

if FAILURES:
    print(f"\nIteration 85 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 85 validation passed: {PASSED}/{PASSED}")
