#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 81."""
from __future__ import annotations

import json
import sys
import tomllib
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


config = read("crates/nexus-domain/src/config.rs")
ai = read("crates/nexus-ai/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
example = read("config/nexus.example.toml")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# 1. Composer placeholder ownership and one-line wheel behavior.
check(
    "Run command placeholder is overlay-owned and cannot overlap a zero-state ghost",
    '.placeholder("Run command")' not in pane
    and '.child("Run command")' in pane
    and "show_run_command_placeholder" in pane
    and "inline_ghost.is_none()" in pane
    and "cactus_tip.is_none()" in pane,
)
check(
    "composer wheel routing remains bounded or is superseded by native AutoGrow scrolling",
    (
        "window.on_mouse_event(" in pane
        and "phase == DispatchPhase::Capture" in pane
        and "editor_line_count <= COMPOSER_MAX_ROWS" in pane
        and "bounds.contains(&event.position)" in pane
        and "cx.stop_propagation();" in pane
    )
    or (
        project.get("iteration", 0) >= 97
        and ".auto_grow(" in pane and "composer_auto_grow_max_rows(" in pane
        and "nexus_visual_rows" in pane
        and "composer capped at 50% of window" in pane
        and "editor_line_count <= COMPOSER_MAX_ROWS" not in pane
    ),
)
check(
    "prompt icon and editor share explicit height/font/line-height alignment",
    ".h(px(metrics.editor_height - 2.0))" in pane
    and "COMPOSER_PROMPT_COLUMN_WIDTH" in pane
    and (
        ".text_size(px(self.config.terminal.font_size))" in pane
        or ".text_size(px(self.config.effective_terminal_font_size()))" in pane
    )
    and ".line_height(input_line_height)" in pane,
)

# 2. Emoji width remains terminal-cell/grapheme based after input changes.
check(
    "complex multi-emoji transcript regression remains present",
    "complex_emoji_sequences_never_expand_beyond_two_cells_per_grapheme" in transcript
    and "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️" in transcript,
)
check(
    "direct renderer still validates composed emoji as 2-cell graphemes",
    "complex_emoji_sequences_use_terminal_cell_width_not_scalar_count" in pane
    and "styled_line_display_width(&line), 6" in pane
    and "vec![0, 2, 4]" in pane
    and "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️" in pane,
)

# 3. Tab reorder owns tab gestures; only explicit blank titlebar regions drag the window.
check(
    "tabs own their drag gesture while blank titlebar regions own window movement",
    (
        "transparent macOS title bar must not steal this press" in workspace
        and "this.tab_drag = Some" in workspace
    )
    or (
        "struct TabDragPayload" in workspace
        and ".on_drag(" in workspace
        and ".on_drag_move::<TabDragPayload>" in workspace
        and "GPUI's own on_drag listener needs this gesture" in workspace
    ),
)
check(
    "blank tab-strip gap remains a native window drag region",
    '.id("workspace-tab-gap")' in workspace
    and ".window_control_area(WindowControlArea::Drag)" in workspace,
)

# 4. Cactus online fallback is explicit-only, local-first and bounded.
check(
    "online fallback is configurable but disabled by default",
    "pub online_fallback_enabled: bool" in config
    and "online_fallback_enabled: false" in config
    and "online_fallback_enabled = false" in example,
)
check(
    "only explicit Cactus invocation can enter the online fallback",
    "fallback_allowed_for_invocation = invocation.is_explicit()" in pane
    and "if should_fallback" in pane
    and "schedule_online_cactus_fallback" in pane,
)
check(
    "explicit fallback also treats a closed local result channel as model unavailability",
    "let Ok(result) = receiver.recv_async().await else" in pane
    and "IntentTipSuppressReason::ModelUnavailable" in pane[pane.find("let Ok(result) = receiver.recv_async().await else"):pane.find("if cancellation.is_cancelled()", pane.find("let Ok(result) = receiver.recv_async().await else") + 80) + 2000]
    and "fallback_allowed_for_invocation" in pane[pane.find("let Ok(result) = receiver.recv_async().await else"):pane.find("if cancellation.is_cancelled()", pane.find("let Ok(result) = receiver.recv_async().await else") + 80) + 2000],
)
check(
    "explicit Ctrl+Y hides passive ghost so Cactus progress/result owns the tip surface",
    "fallback_suggestion_hidden_generation = Some(self.controller.editor_generation)" in pane
    and "self.controller.hide_suggestion();" in pane
    and pane.find("self.controller.hide_suggestion();", pane.find("fn request_intent_tip"))
    < pane.find("self.schedule_intent_tip(IntentTipInvocation::Explicit", pane.find("fn request_intent_tip")),
)
check(
    "online tip exposes waiting/success/failure states and Tab only for a real command",
    '"Cactusing..."' in pane
    and '"Cactus couldn\'t find a command."' in pane
    and "OnlineCactusState::Ready" in pane
    and "current_online_cactus_command" in pane,
)
check(
    "online Cactus request is bounded and returns exactly one structured command",
    (
        "request_timeout_ms.clamp(10_000, 20_000)" in ai
        or "request_timeout_ms.clamp(5_000, 20_000)" in ai
        or "request_timeout_ms.clamp(5_000, 15_000)" in ai
    )
    and (
        "max_output_tokens.clamp(512, 1_024)" in ai
        or "max_output_tokens.clamp(128, 256)" in ai
        or "max_output_tokens.min(128)" in ai
    )
    and '"command": {"type": "string"}' in ai
    and '"additionalProperties": false' in ai
    and "parse_command_suggestion_json" in ai,
)
check(
    "OpenRouter preset requests JSON Schema while generic compatible endpoints keep prompt JSON mode",
    "CommandSuggestionJsonSchema" in ai
    and "CommandSuggestionJson" in ai
    and '"response_format"' in ai
    and "AiProviderProfileKind::OpenRouter" in ai,
)

# 5. Provider profiles and role selectors are separated from credentials.
check(
    "AI config supports multiple named provider profiles and independent chat/Cactus selectors",
    "pub providers: Vec<AiProviderProfile>" in config
    and "pub chat_provider_id: Option<String>" in config
    and "pub cactus_fallback_provider_id: Option<String>" in config
    and "selected_chat_runtime" in config
    and "selected_cactus_fallback_runtime" in config,
)
check(
    "settings expose provider list/add form and independent selectors",
    '"LLM providers"' in workspace
    and '"Add provider"' in workspace
    and '"OpenAI-compatible providers require a base endpoint"' in workspace
    and (
        '"Main chat provider"' in workspace
        or '"Use for Main"' in workspace
    )
    and (
        '"Cactus fallback provider"' in workspace
        or '"Use for Cactus"' in workspace
    )
    and "store_api_key" in workspace,
)
check(
    "example config documents profile metadata without a plaintext API key",
    "[[ai.providers]]" in example
    and 'kind = "open_router"' in example
    and 'kind = "open_ai_compatible"' in example
    and not any(
        line.strip().lower().startswith(("api_key =", "# api_key ="))
        for line in example.splitlines()
    ),
)

# 6. Settings split and Cactus hint/preview controls.
check(
    "Git review/search presentation and AI/Cactus are separate settings sections",
    "ReviewSearch" in workspace
    and 'Self::ReviewSearch, "Review & search"' in workspace
    and 'Self::Ai, "AI & Cactus"' in workspace
    and '"general-git-review-toggle"' not in workspace,
)
check(
    "AI settings own Cactus visibility controls",
    '"Cactus command tips"' in workspace
    and '"Show Ctrl+Y Cactus hint"' in workspace
    and '"Cactus online fallback"' in workspace
    and "show_shortcut_hint" in pane,
)
check(
    "workspace search preview can be disabled without disabling search",
    "pub show_preview: bool" in config
    and "show_preview: true" in config
    and "show_preview = true" in example
    and '"File preview is disabled in Review & search settings"' in pane,
)

# 7. The example remains valid TOML and the source validator understands the new placeholder contract.
try:
    tomllib.loads(example)
    example_valid = True
except tomllib.TOMLDecodeError as error:
    example_valid = False
    example_error = str(error)
check("example configuration remains valid TOML", example_valid, "" if example_valid else example_error)

static_validator = read("scripts/static-validate.py")
check(
    "static validator protects overlay placeholder ownership",
    'if \'.placeholder("Run command")\' in pane:' in static_validator
    and "must be an overlay" in static_validator,
)

# 8. Iteration metadata/report and check pipeline remain future-compatible.
check(
    "iteration-80 metadata gate is future-compatible",
    'project.get("iteration", 0) >= 80' in read("scripts/validate-iteration-80.py"),
)
check(
    "iteration-81 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-81.py" in check_sh
    and check_sh.find("validate-iteration-81.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-81 metadata and repository report are registered",
    project.get("iteration", 0) >= 81
    and (
        project.get("iteration") != 81
        or project.get("candidate_path", "").endswith("iteration-81-work")
    )
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-81-report.md").exists(),
)

if FAILURES:
    print(f"\nIteration 81 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 81 validation passed: {PASSED}/{PASSED}")
