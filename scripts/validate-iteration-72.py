#!/usr/bin/env python3
"""Dependency-free contracts for iteration 72 Cactus/Needle command tips."""
from pathlib import Path
import json
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DOMAIN = (ROOT / "crates/nexus-domain/src/config.rs").read_text()
EXAMPLE = (ROOT / "config/nexus.example.toml").read_text()
ERGO = (ROOT / "crates/nexus-ergonomics/src/lib.rs").read_text()
LOCAL = (ROOT / "crates/nexus-local-intent/src/lib.rs").read_text()
ELIG = (ROOT / "crates/nexus-local-intent/src/eligibility.rs").read_text()
CATALOG_RS = (ROOT / "crates/nexus-local-intent/src/catalog.rs").read_text()
BACKEND = (ROOT / "crates/nexus-local-intent/src/backend.rs").read_text()
WORKER = (ROOT / "crates/nexus-local-intent/src/worker.rs").read_text()
RUNTIME = (ROOT / "crates/nexus-cactus-runtime/src/lib.rs").read_text()
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
SERVICES = (ROOT / "crates/nexus-ui/src/services.rs").read_text()
WORKSPACE = (ROOT / "crates/nexus-ui/src/workspace.rs").read_text()
PACKAGE = (ROOT / "scripts/package-macos.sh").read_text()
SETUP = (ROOT / "scripts/setup-cactus-needle.sh").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
LOCK = tomllib.loads((ROOT / "third_party/cactus/LOCK.toml").read_text())
RECIPES = tomllib.loads((ROOT / "assets/intent/command-recipes.toml").read_text())
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
DOC = ROOT / "docs/ITERATION_72_CACTUS_NEEDLE_COMMAND_TIPS_2026-08-08.md"
TZ = ROOT / "docs/NEXUS_CACTUS_NEEDLE_COMMAND_TIP_TZ.md"

recipes = RECIPES.get("recipe", [])
checks = {
    "Cactus command tips are separately configurable with bounded defaults": (
        "pub intent_tip: IntentTipConfig" in DOMAIN
        and "provider: \"cactus-needle\".to_owned()" in DOMAIN
        and "debounce_ms: 180" in DOMAIN
        and "max_candidate_tools: 8" in DOMAIN
        and "process_control_min_confidence: 0.80" in DOMAIN
        and "[ergonomics.autosuggestions.intent_tip]" in EXAMPLE
        and ('"Local command tips"' in WORKSPACE or '"Cactus command tips"' in WORKSPACE)
    ),
    "eligibility is cheap local and suppresses private remote known-shell modal and hot-input states": (
        "evaluate_eligibility" in ELIG
        and "if input.private" in ELIG
        and "if input.remote" in ELIG
        and "if input.known_command" in ELIG
        and "if input.ime_active" in ELIG
        and "if input.paste_active" in ELIG
        and "if input.overlay_active" in ELIG
        and "structurally_natural_text" in ELIG
        and "shell_like_score" in ELIG
    ),
    "dependency eligibility is cache-only and does not scan filesystem per keypress": (
        "available_commands_for_environment" in ERGO
        and "self.path_cache.read()" in ERGO
        and "environment_path_caches.read()" in ERGO
        and "available_commands_for_environment(" in PANE
        and "This is cache-only" in PANE
    ),
    "catalog retains the iteration-72 curated cross-platform recipe baseline": (
        RECIPES.get("schema_version") == 1
        and len(recipes) >= 25
        and all(len(r.get("renderer", [])) >= 3 for r in recipes[:26])
        and (
            (PROJECT.get("iteration", 0) >= 77 and all(
                key not in r
                for r in recipes
                for key in ("keywords_en", "keywords_ru", "examples_en", "examples_ru")
            ))
            or all(r.get("examples_en") and r.get("examples_ru") for r in recipes[:26])
        )
        and "include_str!(\"../../../assets/intent/command-recipes.toml\")" in CATALOG_RS
        and '"type": "function"' in CATALOG_RS
    ),
    "model returns typed tool calls and Nexus owns validation quoting and command rendering": (
        "validate_arguments" in WORKER
        and "render_command" in WORKER
        and "model_tool_name() == call.name" in WORKER
        and "quote_for_shell" in (ROOT / "crates/nexus-local-intent/src/render.rs").read_text()
        and "unexpected argument" in (ROOT / "crates/nexus-local-intent/src/validate.rs").read_text()
        and "command is not submitted" in PANE
    ),
    "one process-wide worker lazy-loads one Cactus model and collapses queued generations": (
        "OnceLock<IntentTipService>" in WORKER
        and "pub fn global()" in WORKER
        and "IntentTipService::global()" in SERVICES
        and 'name("nexus-cactus-needle"' in WORKER
        and (
            "while let Ok(newer) = receiver.try_recv()" in WORKER
            or (
                "flume::bounded::<()>(1)" in WORKER
                and "latest_job: Arc<Mutex<Option<Job>>>" in WORKER
                and "slot.replace(job)" in WORKER
            )
        )
        and "CactusBackend::default()" in WORKER
        and "CactusRuntime::discover_and_load()" in BACKEND
    ),
    "Cactus FFI is isolated logged local-only and reset between single-shot requests": (
        "#![allow(unsafe_code)]" in RUNTIME
        and 'library.symbol(b"cactus_complete\\0")' in RUNTIME
        and 'library.symbol(b"cactus_telemetry_shutdown\\0")' in RUNTIME
        and "(api.telemetry_shutdown)();" in RUNTIME
        and "cactus_log_bridge" in RUNTIME
        and 'target: "nexus::cactus"' in RUNTIME
        and '"auto_handoff": false' in BACKEND
        and "runtime.reset();" in BACKEND
        and "if parsed.cloud_handoff" in RUNTIME
    ),
    "debounce cancellation stale protection and bounded slow circuit breaker are wired in UI/worker": (
        "Timer::after(Duration::from_millis(config.debounce_ms))" in PANE
        and "CancellationToken::new()" in PANE
        and "cancellation.is_cancelled()" in PANE
        and "editor_generation != generation" in PANE
        and "slow_deadline_ms" in WORKER
        and "circuit breaker opened" in WORKER
        and "max_candidate_tools.clamp(1, 8)" in (ROOT / "crates/nexus-local-intent/src/retrieve.rs").read_text()
    ),
    "Tab accepts Cactus tip without submit while Right Arrow history ghost semantics remain": (
        "if !self.accept_intent_tip(window, cx)" in PANE
        and "CompletionTrigger::Tab" in PANE
        and "set_input_value(input, &command" in PANE
        and "command is not submitted" in PANE
        and "accept_suggestion_right" in PANE
        and (
            "Right-Arrow-only" in PANE
            or "shell-like Right Arrow acceptance boundary" in PANE
        )
    ),
    "tip is an absolute composer overlay and terminal virtualization intent remains intact": (
        ".absolute()" in PANE
        and 'child("TAB")' in PANE
        and "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and "snapshot_unchanged_presentation_updates" in PANE
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or (
                "struct TerminalChunkSourceKey" in PANE
                and "render_terminal_viewport_scene_overlay" in PANE
            )
        )
    ),
    "runtime/model acquisition is pinned verified automatic and package-aware": (
        LOCK["cactus"]["version"] == "2.0.1"
        and len(LOCK["cactus"]["git_revision"]) == 40
        and LOCK["needle"]["quantization"] == "cq4"
        and len(LOCK["needle"]["sha256"]) == 64
        and "NEXUS_ACCEPT_CACTUS_LICENSE" in SETUP
        and "sha256_file" in SETUP
        and "cactus build --python" in SETUP
        and "assets/models/needle-cq4" in PACKAGE
        and "Cactus-Engine-LICENSE.txt" in PACKAGE
    ),
    "iteration 72 research docs license notices and validation wiring are present": (
        DOC.is_file()
        and TZ.is_file()
        and (ROOT / "third_party/cactus/LICENSE-CACTUS").is_file()
        and (ROOT / "third_party/needle/LICENSE-NEEDLE").is_file()
        and "python3 scripts/validate-iteration-72.py" in CHECK
        and PROJECT.get("iteration", 0) >= 72
        and PROJECT.get("project_id") == "nexus-terminal"
        and (
            PROJECT.get("iteration") > 72
            or PROJECT.get("candidate_path", "").endswith("iteration-72-work")
        )
        and "## 0.3.72 — 2026-08-08" in CHANGELOG
        and "## Iteration 72 local Cactus/Needle command tips" in BUILD
        and "## Iteration 72 — local Cactus/Needle command tips" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 72 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 72 validation passed: {len(checks)}/{len(checks)}")
