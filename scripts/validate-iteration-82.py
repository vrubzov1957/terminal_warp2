#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 82."""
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
ai_manifest = read("crates/nexus-ai/Cargo.toml")
config = read("crates/nexus-domain/src/config.rs")
pane = read("crates/nexus-ui/src/pane.rs")
workspace = read("crates/nexus-ui/src/workspace.rs")
session = read("crates/nexus-session/src/session.rs")
run_dev = read("scripts/run-dev.sh")
justfile = read("Justfile")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Target-Mac compile/test/lint failures from it81run.md.
check(
    "workspace tests import provider profile and local selector helper",
    "use nexus_domain::AiProviderProfile;" in workspace
    and "ai_provider_selection_label," in workspace
    and "next_ai_provider_selection" not in workspace,
)
check(
    "recorded config clippy diagnostics are repaired",
    "Empty for `OpenRouter` means the built-in <https://openrouter.ai/api/v1> endpoint." in config
    and "runtime.profile_id.clone_from(&profile.id);" in config
    and "profile.model.trim().clone_into(&mut runtime.model);" in config
    and "trim_string_in_place(&mut self.ai.profile_id);" in config
    and "trim_url_in_place(&mut self.ai.endpoint);" in config,
)
check(
    "recorded pane unused-context warning is repaired or superseded with removed wheel canvas",
    "move |bounds, _, window, _cx|" in pane
    or (
        project.get("iteration", 0) >= 97
        and ".auto_grow(" in pane and "composer_auto_grow_max_rows(" in pane
        and "editor_line_count <= COMPOSER_MAX_ROWS" not in pane
    ),
)

# Protected local AI credential store; no AI Keychain dependency.
check(
    "AI crate no longer depends on or imports keyring",
    "keyring.workspace" not in ai_manifest and "use keyring::Entry" not in ai,
)
check(
    "AI credential values are authenticated-encrypted with AES-256-GCM",
    "AES_256_GCM" in ai
    and "seal_in_place_append_tag" in ai
    and "open_in_place" in ai
    and "CREDENTIAL_STORE_MAGIC" in ai,
)
check(
    "credential store uses app data, atomic replacement and private Unix permissions",
    "AppConfig::data_dir()" in ai
    and "atomic_write_private" in ai
    and "from_mode(0o700)" in ai
    and "from_mode(0o600)" in ai
    and "fs::rename(&temporary, path)" in ai,
)
check(
    "credential ciphertext regression rejects plaintext storage",
    "local_credential_ciphertext_round_trips_without_plaintext_secret" in ai
    and 'contains("sk-secret-value")' in ai,
)
check(
    "AI settings explain the non-Keychain encrypted store",
    '"API key · encrypted local store"' in workspace
    and "no macOS Keychain prompt" in workspace
    and "API key (encrypted local store)" in workspace,
)

# Clear provider routing UX.
check(
    "provider cards assign Main and Cactus directly",
    '"Use for Main"' in workspace
    and '"Main ✓"' in workspace
    and '"Use for Cactus"' in workspace
    and '"Cactus ✓"' in workspace
    and "set_chat_provider" in workspace
    and "set_cactus_provider" in workspace,
)
check(
    "routing summary and explicit clear actions remain visible",
    '"Provider routing"' in workspace
    and '"Clear Main"' in workspace
    and '"Clear Cactus"' in workspace,
)

# Online Cactus contract and diagnostics.
check(
    "online fallback sends explicit request/platform/shell/cwd context",
    '"request": user_request' in ai
    and '"platform": platform' in ai
    and '"shell": shell' in ai
    and '"cwd": cwd' in ai,
)
check(
    "online prompt is platform-aware and specifies one example-backed JSON command contract",
    (
        "macos uses normal macOS/BSD userland" in ai
        or "macos means the standard macOS/BSD userland" in ai
        or "macos means the normal macOS/BSD/POSIX userland" in ai
    )
    and (
        'Return JSON only with exactly one string field' in ai
        or 'Return exactly one JSON object with one string field named command' in ai
    )
    and 'docker ps -a' in ai
    and 'ps aux --sort=-%mem | head' in ai,
)
check(
    "command fallback is non-streamed and tightly bounded",
    (
        "connect_timeout_ms.clamp(5_000, 10_000)" in ai
        or "connect_timeout_ms.clamp(2_000, 5_000)" in ai
    )
    and (
        "request_timeout_ms.clamp(10_000, 20_000)" in ai
        or "request_timeout_ms.clamp(5_000, 15_000)" in ai
    )
    and (
        "max_output_tokens.clamp(512, 1_024)" in ai
        or "max_output_tokens.clamp(128, 256)" in ai
        or "max_output_tokens.min(128)" in ai
    )
    and "let stream = output_format == AiOutputFormat::Text;" in ai,
)
check(
    "OpenRouter strict JSON Schema and generic local parser are both present",
    "CommandSuggestionJsonSchema" in ai
    and '"type": "json_schema"' in ai
    and "parse_command_suggestion_json" in ai,
)
check(
    "local Cactus decision and rejection reason are logged before fallback",
    "explicit local Cactus request produced no usable command" in pane
    and "reason = ?reason" in pane
    and "Needle selected function call before Nexus validation" in read("crates/nexus-local-intent/src/worker.rs"),
)
check(
    "fallback preparation logs correlation and safe runtime metadata",
    "prepared Cactus online fallback request" in pane
    and "%turn_id" in pane
    and (
        'instruction_version = "cactus-online-v4"' in pane
        or 'instruction_version = "cactus-online-v3"' in pane
        or 'instruction_version = "cactus-online-v2"' in pane
    )
    and 'response_contract = "single-line-command-json"' in pane
    and "provider_profile = %provider_profile" in pane
    and "platform = %platform" in pane
    and "shell = %shell" in pane
    and "cwd = %cwd" in pane,
)
check(
    "provider transport logs request, response and completion/failure",
    'target: "nexus::ai_provider"' in ai
    and "AI provider HTTP request prepared" in ai
    and "sending AI provider HTTP request" in ai
    and "AI provider response headers received" in ai
    and "AI provider non-stream response received" in ai
    and "AI provider turn failed" in ai
    and "AI provider credential resolution completed" in ai,
)
check(
    "trace mode exposes exact safe payload/response diagnostics without auth logging",
    'target: "nexus::ai_payload"' in ai
    and 'target: "nexus::ai_payload"' in pane
    and "NEXUS_AI_TRACE" in run_dev
    and "run-ai-trace" in justfile
    and "AI provider HTTP JSON body prepared; authorization headers are intentionally omitted" in ai
    and "Authorization header" not in run_dev,
)
check(
    "fallback parser outcome, cancellation and channel closure are visible",
    "parsed_command = command.is_some()" in pane
    and "Cactus online fallback raw structured response" in pane
    and "Cactus online fallback was canceled" in pane
    and "event channel closed without a terminal event" in pane,
)

# Tab/titlebar regression repair.
check(
    "tab left press selects immediately without stealing GPUI native drag",
    (
        "transparent macOS title bar must not steal this press" in workspace
        and "this.active_tab = index;" in workspace
    )
    or (
        ".on_mouse_down(\n                                MouseButton::Left" in workspace
        and "this.active_tab = index;" in workspace
        and "this.activate_persisted_tab(index, window, cx);" in workspace
        and "this.focus_active(window, cx);" in workspace
        and "GPUI's own on_drag listener needs this gesture" in workspace
    ),
)
check(
    "tab reorder uses a framework-owned drag gesture instead of raw dragging bits",
    (
        "event.pressed_button != Some(MouseButton::Left)" in workspace
        and "if event.dragging()" not in workspace
    )
    or (
        "struct TabDragPayload" in workspace
        and ".on_drag(" in workspace
        and ".on_drag_move::<TabDragPayload>" in workspace
        and ".on_drop::<TabDragPayload>" in workspace
        and "event.pressed_button != Some(MouseButton::Left)" not in workspace
    ),
)
check(
    "only explicit blank header regions keep native window drag ownership",
    '.id("window-drag-area")' in workspace
    and '.id("workspace-tab-gap")' in workspace
    and workspace.count(".window_control_area(WindowControlArea::Drag)") >= 2,
)

# Misleading timeout diagnostic repair.
check(
    "shell warm-up timer logs INFO only on a real fallback",
    "let fell_back = engine.integration_timeout();" in session
    and "if fell_back {" in session
    and "shell integration handshake timed out; switched to classic fallback" in session
    and "warm-up deadline elapsed after the session was already ready" in session
    and "snapshot_dirty |= fell_back;" in session,
)

# Metadata/docs/check wiring.
check(
    "iteration-82 validator is wired before native Cargo gates",
    "python3 scripts/validate-iteration-82.py" in check_sh
    and check_sh.find("validate-iteration-82.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-82 metadata and architecture docs are registered",
    project.get("iteration", 0) >= 82
    and project.get("candidate_path", "").endswith(f"iteration-{project.get('iteration')}-work")
    and (ROOT / "docs/adr/0025-ai-provider-routing-and-local-credential-store.md").exists()
    and (ROOT / "docs/ITERATION_82_CACTUS_TRACE_PROVIDER_ROUTING_TABS_CREDENTIALS_2026-08-10.md").exists(),
)

if FAILURES:
    print(f"\nIteration 82 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 82 validation passed: {PASSED}/{PASSED}")
