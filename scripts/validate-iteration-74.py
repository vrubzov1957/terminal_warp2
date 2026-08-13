#!/usr/bin/env python3
"""Dependency-free contracts for iteration 74 target-Mac feedback repairs."""
from pathlib import Path
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
PANE = (ROOT / "crates/nexus-ui/src/pane.rs").read_text()
APP = (ROOT / "crates/nexus-app/src/main.rs").read_text()
BACKEND = (ROOT / "crates/nexus-local-intent/src/backend.rs").read_text()
WORKER = (ROOT / "crates/nexus-local-intent/src/worker.rs").read_text()
RUNTIME = (ROOT / "crates/nexus-cactus-runtime/src/lib.rs").read_text()
ELIGIBILITY = (ROOT / "crates/nexus-local-intent/src/eligibility.rs").read_text()
PREPARE = (ROOT / "scripts/prepare-cactus-needle.sh").read_text()
SETUP = (ROOT / "scripts/setup-cactus-needle.sh").read_text()
RUN = (ROOT / "scripts/run-dev.sh").read_text()
DEV = (ROOT / "scripts/dev-macos.sh").read_text()
PACKAGE = (ROOT / "scripts/package-macos.sh").read_text()
JUST = (ROOT / "Justfile").read_text()
CHECK = (ROOT / "scripts/check.sh").read_text()
PROJECT = json.loads((ROOT / ".llm/project.json").read_text())
CHANGELOG = (ROOT / "CHANGELOG.md").read_text()
BUILD = (ROOT / "BUILD_AND_VALIDATION_NOTE.md").read_text()
DECISIONS = (ROOT / ".llm/decisions.md").read_text()
REPORT = ROOT / "docs/iteration_reports/nexus-terminal-iteration-74-report.md"

schedule_start = PANE.find("fn schedule_intent_tip")
schedule_end = PANE.find("fn accept_intent_tip", schedule_start)
schedule = PANE[schedule_start:schedule_end]
cancel_start = PANE.find("fn cancel_overlay")
cancel_end = PANE.find("fn submit_prompt", cancel_start)
cancel = PANE[cancel_start:cancel_end]
pinned_start = PANE.find('"running-status-dot"')
pinned_end = PANE.find("let editor_surface", pinned_start)
pinned = PANE[pinned_start:pinned_end]

checks = {
    "normal just run restores persistent Cactus artifacts before launching": (
        "run:\n    ./scripts/run-dev.sh" in JUST
        and "prepare-cactus-needle.sh" in RUN
        and (
            "exec cargo run -p nexus-app" in RUN
            or 'exec "$ROOT/scripts/cargo-nexus.sh" run -p nexus-app' in RUN
        )
        and "continuing without local command tips" in RUN
    ),
    "iteration-72 gitignored model/runtime are recovered into a durable cache": (
        'CACHE="${NEXUS_CACTUS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nexus-terminal/cactus}"' in PREPARE
        and 'zip="$CACHE/needle-cq4.zip"' in PREPARE
        and 'NEEDLE_SHA="a3423af7d7bd2a35e08ba1f262c4796f4e97963da0a3fbe124d3a8eaae9e4098"' in PREPARE
        and 'legacy_src="$CACHE/cactus-src"' in PREPARE
        and 'legacy_rev="$(git -C "$legacy_src" rev-parse HEAD' in PREPARE
        and 'cache_model="$CACHE/models/needle-cq4"' in PREPARE
        and 'cache_runtime="$CACHE/runtime/$platform/$arch/$lib_pattern"' in PREPARE
        and 'cache_model="$CACHE/models/needle-cq4"' in SETUP
        and 'cache_runtime="$CACHE/runtime/$platform/$arch/$lib_pattern"' in SETUP
    ),
    "fresh Cactus acquisition still requires explicit license consent": (
        "NEXUS_ACCEPT_CACTUS_LICENSE" in PREPARE
        and "Review third_party/cactus/LICENSE-CACTUS" in PREPARE
        and "[[ \"${NEXUS_ACCEPT_CACTUS_LICENSE:-0}\" == \"1\" ]]" in SETUP
        and "setup-cactus:\n    ./scripts/prepare-cactus-needle.sh" in JUST
    ),
    "runtime discovery also accepts the durable cache without repository assets": (
        "fn cactus_cache_root()" in RUNTIME
        and 'join(".cache/nexus-terminal/cactus")' in RUNTIME
        and 'path.join("models/needle-cq4")' in RUNTIME
        and 'roots.push(cache.join("runtime"));' in RUNTIME
        and 'roots.push(cache.join("cactus-src"));' not in RUNTIME
    ),
    "Cactus absence is retryable and no longer permanently disables the process": (
        "retry_runtime_after" in BACKEND
        and "RUNTIME_REDISCOVERY_COOLDOWN" in BACKEND
        and "backend became available" in BACKEND
        and "permanently_unavailable" not in BACKEND
        and "without requiring an app restart" in BACKEND
    ),
    "missing optional runtime does not open the 60-second inference circuit breaker": (
        'IntentTipResult::Unavailable' not in WORKER[WORKER.find("let unhealthy ="):WORKER.find("if unhealthy", WORKER.find("let unhealthy ="))]
        and "A missing optional runtime/model is not an inference health failure" in WORKER
        and "circuit breaker opened" in WORKER
    ),
    "Escape dismisses current or pending Cactus tip until actual input changes": (
        "intent_tip_dismissed_until_edit: bool" in PANE
        and "intent_tip_dismissed_until_edit: false" in PANE
        and "IntentTipSuppressReason::Dismissed" in schedule
        and "this.intent_tip_dismissed_until_edit = false;" in PANE
        and "self.intent_tip_dismissed_until_edit = true;" in cancel
        and "IntentTipState::Debouncing { .. } | IntentTipState::InFlight { .. }" in cancel
        and "local command tip dismissed by Escape until composer input changes" in cancel
        and "|| this.intent_tip_dismissed_until_edit" in schedule
        and "Dismissed," in ELIGIBILITY
        and "Esc dismiss" in PANE
    ),
    "pinned running-command Interrupt uses the soft danger action helper": (
        'interrupt_action_button(\n                    "interrupt-running-command",\n                    "Interrupt"' in pinned
        and ".text_color(Palette::danger())" in PANE
        and ".bg(Palette::danger_soft())" in PANE
    ),
    "macOS native application owns a real GPUI menu before first window": (
        "Menu, MenuItem, SystemMenuType" in APP
        and "actions, px, size" in APP
        and "configure_native_application(cx);" in APP
        and "cx.activate(true);" in APP
        and "cx.set_menus(vec![Menu" in APP
        and 'name: "Nexus Terminal".into()' in APP
        and 'MenuItem::os_submenu("Services", SystemMenuType::Services)' in APP
        and 'MenuItem::action("Quit Nexus Terminal", QuitNexus)' in APP
        and "fn quit_nexus" in APP
        and APP.find("configure_native_application(cx);") < APP.find("open_main_window(cx).expect")
    ),
    "macOS dev/package bundles include restored Cactus resources when available": (
        "prepare-cactus-needle.sh" in DEV
        and 'assets/models/needle-cq4' in DEV
        and 'assets/cactus/macos' in DEV
        and "prepare-cactus-needle.sh" in PACKAGE
        and 'assets/models/needle-cq4' in PACKAGE
        and 'assets/cactus/macos' in PACKAGE
    ),
    "terminal renderer and iteration-71 suggestion contracts remain semantically intact across cache/scene evolution": (
        "const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;" in PANE
        and (
            "const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;" in PANE
            or ("struct TerminalChunkSourceKey" in PANE and "render_terminal_viewport_scene_overlay" in PANE)
        )
        and "snapshot_unchanged_presentation_updates" in PANE
        and "fn accept_suggestion_right" in PANE
        and "if !self.accept_intent_tip(window, cx)" in PANE
    ),
    "iteration 74 records and validation wiring are present": (
        "python3 scripts/validate-iteration-74.py" in CHECK
        and PROJECT.get("project_id") == "nexus-terminal"
        and PROJECT.get("iteration", 0) >= 74
        and (
            PROJECT.get("iteration") > 74
            or PROJECT.get("candidate_path", "").endswith("iteration-74-work")
        )
        and (
            PROJECT.get("iteration") > 74
            or "it73log.md" in PROJECT.get("source", "")
        )
        and REPORT.is_file()
        and "## 0.3.74 — 2026-08-09" in CHANGELOG
        and "## Iteration 74 target-Mac feedback repair" in BUILD
        and "## Iteration 74 — target-Mac feedback repair" in DECISIONS
    ),
}

failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
if failed:
    print(f"iteration 74 validation failed: {len(failed)} check(s)", file=sys.stderr)
    raise SystemExit(1)
print(f"iteration 74 validation passed: {len(checks)}/{len(checks)}")
