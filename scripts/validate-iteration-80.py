#!/usr/bin/env python3
"""Dependency-free source/ML contract for Nexus Terminal iteration 80."""
from __future__ import annotations

import json
import subprocess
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


def run(path: str) -> tuple[int, str]:
    result = subprocess.run(
        [sys.executable, str(ROOT / path)],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    return result.returncode, result.stdout.strip()


worker = read("crates/nexus-local-intent/src/worker.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
session = read("crates/nexus-session/src/session.rs")
workspace_search = read("crates/nexus-workspace-search/src/lib.rs")
actions = read("crates/nexus-ui/src/actions.rs")
pane = read("crates/nexus-ui/src/pane.rs")
justfile = read("Justfile")
gitignore = read(".gitignore")
train_pipeline = read("tools/intent-training/train_pipeline.py")
external_builder = read("tools/intent-training/build_external_corpus.py")
build_action = read("tools/intent-training/build_action_dataset.py")
build_family = read("tools/intent-training/build_dataset.py")
build_gate = read("tools/intent-training/build_tip_gate_dataset.py")
pyproject = read("tools/intent-training/pyproject.toml")
training_readme = read("tools/intent-training/README.md")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# 1. Exact target-Mac warnings from it79check are addressed rather than suppressed.
worker_prefix = worker.split("#[cfg(test)]", 1)[0]
check(
    "it79check local-intent warnings are repaired",
    "IntentTipInvocation" not in worker_prefix
    and "selection.gate.first()" in worker
    and "gate_probability" in worker,
)
check(
    "it79check session unnested-or-pattern is repaired",
    "Some(\n                            WorkerMessage::Bytes(Err(_))\n                            | WorkerMessage::Command(Ok(CoreCommand::Shutdown) | Err(_)),\n                        ) => break" in session,
)
check(
    "it79check workspace-search Clippy findings are repaired",
    "fn run_search(request: &WorkspaceSearchRequest" in workspace_search
    and "spawn(move || run_search(&request, &tx))" in workspace_search
    and "let Ok(reader) = thread::Builder::new()" in workspace_search
    and "extension.eq_ignore_ascii_case(\"pem\")" in workspace_search
    and "extension.eq_ignore_ascii_case(\"key\")" in workspace_search,
)

# 2. Tests exercise semantic invariants independently from the precision-first automatic gate.
check(
    "semantic Rust regressions use explicit routing where product auto-gating is not under test",
    'explicit_request_for(\n                "convert demo.mov to mp4"' in retrieve
    and "incomplete_strong_intents_abstain_instead_of_falling_through" in retrieve
    and "bare_port_can_never_offer_ssh_but_keeps_port_inspection" in retrieve
    and "russian_ping_ssh_and_trace_queries_choose_the_specific_action" in retrieve,
)
check(
    "worker safety tests assert the invariant rather than one internal suppression stage",
    "already_rendered_shell_command_is_not_recommended_again" in worker
    and "!matches!(result, IntentTipResult::Suggestion(_))" in worker
    and "bare_port_query_cannot_be_rendered_as_ssh_even_if_backend_tries" in worker,
)

# 3. Explicit Cactus invocation moved to Ctrl+Y and modified Enter remains available to Input.
check(
    "Ctrl+Y is the only explicit Cactus keybinding in prompt/input contexts",
    actions.count('KeyBinding::new("ctrl-y", RequestIntentTip') == 2
    and 'KeyBinding::new("cmd-enter", RequestIntentTip' not in actions
    and 'KeyBinding::new("ctrl-enter", RequestIntentTip' not in actions
    and 'Some("NexusPrompt && Input")' in actions,
)
check(
    "explicit request handler is installed on the active composer and UI advertises Ctrl+Y",
    ".on_action(cx.listener(Self::request_intent_tip))" in pane
    and "schedule_intent_tip(IntentTipInvocation::Explicit" in pane
    and "⌃Y ask Cactus" in pane,
)
check(
    "plain/Shift Enter ownership is explicit while Cmd/Ctrl+Enter are not intercepted by Cactus",
    "if is_enter_key(key) && modifiers.shift" in pane
    and "if is_enter_key(key) && plain" in pane
    and "Cmd+Enter/Ctrl+Enter are left to the input widget" in pane,
)

# 4. Training runs under one pinned Python environment instead of silently changing interpreters.
check(
    "intent ML tooling pins CPython 3.11 through uv",
    'requires-python = ">=3.11,<3.12"' in pyproject
    and "uv sync --project tools/intent-training --python 3.11" in justfile
    and justfile.count("uv run --project tools/intent-training --python 3.11") >= 5
    and "uv venv .venv-intent" not in justfile,
)

# 5. External weak data is bounded, multilingual-balanced and cannot train the product auto gate.
check(
    "external weak action corpus is bounded and language-balanced",
    "MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE = 24" in external_builder
    and "balanced_weak_rows" in external_builder
    and "defaultdict(lambda: defaultdict(deque))" in external_builder
    and "for language in languages" in external_builder,
)
check(
    "external weak rows have low semantic weight and no augmentation",
    '"weight": 0.10' in build_action
    and '"weight": 0.10' in build_family
    and 'simple_variants(row["text"]) if row_weight >= 1.0 else {row["text"]}' in build_action,
)
check(
    "external positive-only CLI descriptions cannot train TipGate AUTO_TIP",
    'float(item.get("weight", 1.0)) < 0.75' in build_gate
    and "public positive-only command descriptions cannot collapse NO_TIP/EXPLICIT_ONLY" in build_gate,
)

# 6. A rejected external experiment cannot poison committed Rust-embedded model files.
check(
    "model training is transactional and promotes only after all evaluators",
    'TemporaryDirectory(prefix=".intent-build-"' in train_pipeline
    and train_pipeline.find('"evaluate_tip_policy.py"') < train_pipeline.find("promote(stage_root, using_external=using_external)")
    and train_pipeline.find('run(stage_root, current_script)') < train_pipeline.find("promote(stage_root, using_external=using_external)")
    and "candidate rejected" in train_pipeline
    and "accepted release artifacts were not modified" in train_pipeline,
)
check(
    "external derived JSONL is not redistributed when a weak-data model is accepted",
    "if using_external:" in train_pipeline
    and "Start from the accepted curated asset tree" in train_pipeline
    and "distributable = (" in train_pipeline
    and '"training/source-provenance.json"' in train_pipeline
    and "external_training_rows_redistributed" in train_pipeline,
)
check(
    "training crash/cache paths are ignored but committed model binaries remain source artifacts",
    "/.intent-data/" in gitignore
    and "/tools/intent-training/.venv/" in gitignore
    and "/.intent-build-*/" in gitignore
    and "/assets/.intent-next-*/" in gitignore
    and "assets/intent/action-router-v1.bin" not in gitignore,
)

# 7. Current bundle size/layout and quality gates are executable without native Cactus.
rc, out = run("tools/intent-training/validate_model_bundle.py")
check(
    "pre-Cactus model bundle has exact hashes/layout and stays below 4 MiB",
    rc == 0 and "1.095 MiB" in out and "budget 4 MiB" in out,
    out.splitlines()[-1] if out else "no output",
)
rc, out = run("tools/intent-training/evaluate_router.py")
check(
    "Family Router keeps high held-out top-3 recall",
    rc == 0 and "'top3': 0.9928057553956835" in out and "FAIL:" not in out,
    out.splitlines()[-1] if out else "no output",
)
rc, out = run("tools/intent-training/evaluate_action_router.py")
check(
    "Action Router keeps 100% reviewed top-3 and 16/16 critical semantic cases",
    rc == 0 and "'top3': 1.0" in out and "'critical_top1': 16" in out and "'exact_phrase_leakage': 0" in out,
    out.splitlines()[-1] if out else "no output",
)
rc, out = run("tools/intent-training/evaluate_tip_gate.py")
check(
    "TipGate thresholded automatic visible precision is 100% on reviewed holdout",
    rc == 0 and "visible_precision=1.0000" in out and "exact_phrase_leakage=0" in out,
    out.splitlines()[-1] if out else "no output",
)
rc, out = run("tools/intent-training/evaluate_tip_policy.py")
check(
    "combined selective-tip policy remains precision-first",
    rc == 0 and "reviewed_visible_precision=1.0000" in out and "failures=0" in out,
    out.splitlines()[-1] if out else "no output",
)

# 8. User-facing/release workflow documents the interpretation and target checks.
check(
    "training documentation records model sizes, metrics, Ctrl+Y and transactional recovery",
    "770908 bytes" in training_readme
    and "328006 bytes" in training_readme
    and "49211 bytes" in training_readme
    and "Ctrl+Y" in training_readme
    and "candidate rejected" in training_readme
    and "cargo clippy --workspace --all-targets --all-features -- -D warnings" in training_readme,
)
check(
    "check pipeline runs model-bundle and iteration-80 validation before native Cargo gates",
    "python3 tools/intent-training/validate_model_bundle.py" in check_sh
    and "python3 scripts/validate-iteration-80.py" in check_sh
    and check_sh.find("validate-iteration-80.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-80 metadata/report are registered",
    project.get("iteration", 0) >= 80
    and (
        project.get("iteration") != 80
        or project.get("candidate_path", "").endswith("iteration-80-work")
    )
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-80-report.md").exists(),
)

if FAILURES:
    print(f"\nIteration 80 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 80 validation passed: {PASSED}/{PASSED}")
