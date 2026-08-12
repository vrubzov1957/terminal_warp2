#!/usr/bin/env python3
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def text(path: str) -> str:
    return (ROOT / path).read_text(errors="replace")


def check(name: str, condition: bool) -> None:
    global passed
    if not condition:
        print(f"FAIL: {name}")
        sys.exit(1)
    passed += 1
    print(f"PASS: {name}")


passed = 0
project = json.loads(text(".llm/project.json"))
pane = text("crates/nexus-ui/src/pane.rs")
ergo = text("crates/nexus-ergonomics/src/lib.rs")
zsh = text("assets/shell-integration/nexus-zsh-integration.zsh")
check_sh = text("scripts/check.sh")

check("project metadata is iteration 106 or newer", project.get("iteration", 0) >= 106)
check(
    "local startup keeps the native draft editor editable before shell Ready",
    "fn composer_draft_editable(&self) -> bool" in pane
    and "matches!(&self.snapshot.pane_kind, PaneKind::LocalShell)" in pane
    and "self.session_bootstrap_phase.is_pending()" in pane
    and pane.count("!foreground_input_active && self.composer_draft_editable()") == 2,
)
check(
    "startup draft still cannot submit bytes before the verified prompt",
    "Shell startup is still running; the draft is preserved and remains editable" in pane
    and "if !matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready)" in pane,
)
check(
    "startup editor defers history ghosts and contextual prediction until Ready",
    "!self.history_incognito && prompt_ready" in pane
    and ".contextual_next_command\n                && prompt_ready" in pane,
)
check(
    "startup editor returns before semantic/path filesystem work",
    "if !prompt_ready {" in pane
    and "no filesystem path probes, no shell-catalog paint, no history" in pane
    and pane.index("if !prompt_ready {") < pane.index("self.request_path_validation(window, cx);"),
)
check(
    "automatic Cactus work is suppressed until shell Ready",
    "The startup composer is deliberately draft-only" in pane
    and "IntentTipSuppressReason::NotNativePrompt" in pane,
)
check(
    "the unchanged startup draft is fully reprocessed after Ready",
    "self.update_editor_snapshot(window, cx);" in pane
    and "self.schedule_intent_tip(IntentTipInvocation::Automatic, window, cx);" in pane
    and "fn enhance_composer" in pane,
)
check(
    "startup UI distinguishes PTY attachment from user shell startup",
    'Self::WaitingForPrompt => "Starting shell"' in pane
    and "PTY connected · starting shell…" in pane
    and "Draft editing is live · shell startup continues" in pane
    and "Type while shell starts" in pane,
)
check(
    "identical global completion catalogs avoid redundant write replacement",
    "if *current == catalog" in ergo
    and "return false;" in ergo
    and "identical_shell_catalog_update_is_a_noop" in ergo,
)
check(
    "pane keeps local semantic refresh correctness even when global catalog is identical",
    "let catalog_changed = self.services.completion.update_shell_catalog(catalog);" in pane
    and "self.recompute_command_semantics(window, cx);" in pane
    and "catalog_changed" in pane,
)
check(
    "shell alias catalog remains asynchronous one-shot post-prompt work",
    "__nexus_schedule_catalog_once" in zsh
    and ") &!" in zsh
    and "bootstrap-precmd-ready" in zsh,
)
check(
    "no keypress-time process lookup was introduced",
    "command -v" not in ergo and "which " not in ergo,
)
check("check pipeline includes iteration 106", "validate-iteration-106.py" in check_sh)

print(f"Iteration 106 validation passed: {passed}/13")
