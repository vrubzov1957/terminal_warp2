#!/usr/bin/env python3
"""Dependency-free structural validation for Nexus Terminal iteration 78."""
from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
failures: list[str] = []
passes = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global passes
    if condition:
        passes += 1
        print(f"PASS: {name}")
    else:
        failures.append(f"{name}: {detail}" if detail else name)
        print(f"FAIL: {name}{': ' + detail if detail else ''}")


pane = read("crates/nexus-ui/src/pane.rs")
actions = read("crates/nexus-ui/src/actions.rs")
session_bootstrap = read("crates/nexus-session/src/bootstrap.rs")
session_integration = read("crates/nexus-session/src/integration.rs")
session_io = read("crates/nexus-session/src/io.rs")
session_profile = read("crates/nexus-session/src/profile.rs")
session = read("crates/nexus-session/src/session.rs")
testkit = read("crates/nexus-testkit/src/lib.rs")
entities = read("crates/nexus-local-intent/src/entities.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
compat = read("crates/nexus-local-intent/src/compatibility.rs")
request_rs = read("crates/nexus-local-intent/src/lib.rs")
action_router = read("crates/nexus-local-intent/src/action_router.rs")
eligibility = read("crates/nexus-local-intent/src/eligibility.rs")
backend = read("crates/nexus-local-intent/src/backend.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
validate = read("crates/nexus-local-intent/src/validate.rs")
catalog_rs = read("crates/nexus-local-intent/src/catalog.rs")
catalog_text = read("assets/intent/command-recipes.toml")
catalog = tomllib.loads(catalog_text)
recipes = catalog.get("recipe", [])
ids = {recipe.get("id") for recipe in recipes}
check_sh = read("scripts/check.sh")
justfile = read("Justfile")
project = json.loads(read(".llm/project.json"))

# 1. The exact target-Mac compile blocker from it77compile is gone.
check(
    "gpui-component multi-click uses public actions available in 0.5.1",
    "SelectRight as InputSelectRight" not in pane
    and "SelectToNextWordEnd as InputSelectToNextWordEnd" in pane
    and "Box::new(InputSelectToNextWordEnd)" in pane
    and "Box::new(InputSelectAll)" in pane,
)

# 2. The reported nexus-session/testkit Clippy inventory is repaired without broad suppression.
check(
    "iteration-77 session/testkit Clippy findings are repaired",
    'r#"if [[ -r' not in session_bootstrap
    and '.map(PathBuf::from)\n        .unwrap_or_else(|| PathBuf::from("/"))' not in session_bootstrap
    and "trim_end_matches(['\\r', '\\n'])" in session_integration
    and "trim_start_matches(['\\r', '\\n'])" in session_integration
    and "let Ok(first) = self.receiver.recv() else" in session_io
    and "Duration::from_secs(1)" in session_profile
    and "cast_signed()" in session
    and "and_then(|()| writer.flush())" in session
    and "format!(\n        \"\\x1b]133;A{OSC_ST}" in testkit,
)

# 3. The reported local-intent Clippy items and later safe-default Clippy risk are repaired.
check(
    "iteration-77 local-intent Clippy findings are repaired",
    "#[must_use]\n    pub fn has_anchor" in entities
    and "else if !(in_active_actions" in retrieve
    and "|| in_active_family && action_rank.is_some_and(|rank| rank < 10)" in retrieve
    and ".map_or_else(\n            || filename.clone()," in validate,
)

# 4. Automatic tips are deliberately selective while explicit invocation is a separate contract.
check(
    "automatic vs explicit intent-tip modes are distinct",
    "pub enum IntentTipInvocation" in request_rs
    and "Automatic" in request_rs
    and "Explicit" in request_rs
    and "automatic command-tip selective gate abstained before Cactus inference" in retrieve
    and "explicit command-tip request has no technical semantic signal; abstaining" in retrieve,
)
check(
    "explicit Cactus hotkey is bound without replacing normal Enter/Tab semantics",
    "RequestIntentTip" in actions
    and (
        (
            project.get("iteration", 0) >= 80
            and 'KeyBinding::new("ctrl-y", RequestIntentTip' in actions
            and 'KeyBinding::new("cmd-enter", RequestIntentTip' not in actions
            and 'KeyBinding::new("ctrl-enter", RequestIntentTip' not in actions
        )
        or (
            project.get("iteration", 0) < 80
            and 'KeyBinding::new("cmd-enter", RequestIntentTip' in actions
            and 'KeyBinding::new("ctrl-enter", RequestIntentTip' in actions
        )
    )
    and 'KeyBinding::new("enter", SubmitPrompt' in actions
    and 'KeyBinding::new("tab", AcceptSuggestion' in actions,
)

# 5. Normal automatic scheduling happens only on real edits; explicit invocation remains available.
check(
    "automatic suggestions are edit-triggered and Escape dismissal remains sticky until edit",
    "schedule_intent_tip(IntentTipInvocation::Automatic" in pane
    and "schedule_intent_tip(IntentTipInvocation::Explicit" in pane
    and "intent_tip_dismissed_until_edit" in pane
    and "InputEvent::Change" in pane,
)

# 6. Remote command tips use trusted remote platform/shell data, never the local host PATH.
check(
    "verified enhanced SSH owns target OS/shell authority",
    "remote_platform" in pane
    and "TargetPlatform::from_remote_platform" in pane
    and "IntegrationTrust::NexusVerified" in pane
    and "RemoteInteractionMode::Enhanced" in pane
    and "command_availability_known, available_commands" in pane
    and "if snapshot.remote_context {\n            (false, HashSet::new())" in pane
    and "RepositoryContext::Unknown" in pane
    and "runtime_uses_verified_remote_platform_instead_of_local_host_platform" in compat,
)
check(
    "remote distribution mapping covers common Linux families without guessing unsupported OSes",
    all(name in request_rs for name in ["debian", "ubuntu", "fedora", "rhel", "rocky", "alpine", "nixos"])
    and 'TargetPlatform::from_remote_platform("freebsd"), None' in request_rs,
)

# 7. Language understanding is learned; deterministic filters own only facts/invariants.
check(
    "runtime routing contains no per-language keyword catalog",
    all(token not in catalog_rs for token in ["keywords_en", "keywords_ru", "examples_en", "examples_ru"])
    and all(token not in catalog_text for token in ["keywords_en", "keywords_ru", "examples_en", "examples_ru"])
    and "human-language imperative dictionary" in eligibility
    and "canonicalize_action_text" in action_router,
)

# 8. Exact action holdout is honest and technical values are canonicalized before classification.
action_eval = subprocess.run(
    [sys.executable, str(ROOT / "tools/intent-training/evaluate_action_router.py")],
    cwd=ROOT,
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    check=False,
)
check(
    "action router passes leak-free reviewed top-3 and critical top-1 gates",
    action_eval.returncode == 0
    and "'top3': 1.0" in action_eval.stdout
    and "'exact_phrase_leakage': 0" in action_eval.stdout
    and "'critical_top1': 16" in action_eval.stdout
    and "FAIL:" not in action_eval.stdout,
    action_eval.stdout.strip(),
)

# 9. Product auto-tip behavior is explicitly optimized for visible precision over coverage.
tip_eval = subprocess.run(
    [sys.executable, str(ROOT / "tools/intent-training/evaluate_tip_policy.py")],
    cwd=ROOT,
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    check=False,
)
check(
    "selective automatic policy holds 100% reviewed visible precision",
    tip_eval.returncode == 0
    and "reviewed_visible_precision=1.0000" in tip_eval.stdout
    and "failures=0" in tip_eval.stdout,
    tip_eval.stdout.strip(),
)

# 10. Cactus remains a single bounded function selector with mandatory abstention and no cloud.
check(
    "Cactus request contract matches Needle's narrow single-shot tool-calling role",
    '"force_tools": true' in backend
    and '"tool_rag_top_k": 0' in backend
    and '"confidence_threshold": 0.0' in backend
    and '"auto_handoff": false' in backend
    and '"temperature": 0.0' in backend
    and "nexus_no_match" in backend
    and "runtime.reset();" in backend
    and "flume::bounded::<()>(1)" in worker
    and "latest_job: Arc<Mutex<Option<Job>>>" in worker,
)

# 11. Factual grounding blocks classic category errors such as port->SSH and hallucinated targets.
check(
    "typed grounding protects host/port/path arguments",
    "grounded_host" in entities
    and "validate_semantic_consistency" in compat
    and "argument {name} is not grounded in the user draft" in compat
    and "ssh_recipe_rejects_bare_port_but_accepts_real_host" in compat
    and "bare_port_can_never_offer_ssh" in retrieve,
)

# 12. The target examples are frozen as semantic regressions.
regressions = [
    json.loads(line)
    for line in read("assets/intent/eval/command-tip-regressions.jsonl").splitlines()
    if line.strip()
]
regression_map = {row["query"]: row.get("expected_action") for row in regressions}
expected = {
    "подключись по ssh к 8.8.8.8": "remote.ssh_connect",
    "подключись по ssh": None,
    "трассировка до 8.8.8.8": "net.trace_route",
    "трассировка до": None,
    "доккер процессы": "docker.ps",
    "docker процессы": "docker.ps",
    "кто занимает порт 8080": "net.find_port",
}
check(
    "reported DevOps failures are covered by reviewed regressions",
    all(regression_map.get(query) == action for query, action in expected.items()),
    f"regressions={len(regressions)}",
)

# 13. Cross-platform media/document tools remain bounded typed actions, not free-form shell output.
required_tools = {
    "media.video_mp4", "media.extract_audio", "media.probe", "image.convert", "image.resize",
    "image.identify", "document.convert", "net.trace_route", "remote.ssh_connect",
}
check(
    "DevOps/device/media ontology includes requested bounded tool families",
    required_tools <= ids and len(recipes) >= 46,
    f"recipes={len(recipes)}",
)
check(
    "ffmpeg ImageMagick and pandoc actions have all desktop renderers and safe derived outputs",
    "media_and_document_recipes_cover_all_supported_desktop_platforms" in catalog_rs
    and "derive_sibling_output" in validate
    and "image_and_document_defaults_never_require_an_invented_output_path" in validate
    and all(name in catalog_text for name in ['requires = ["ffmpeg"]', 'requires = ["ffprobe"]', 'requires = ["magick"]', 'requires = ["pandoc"]']),
)

# 14. Cargo cleanup is Cargo-owned and cannot delete source/project assets.
check(
    "Justfile exposes workspace clean plus rare full target clean",
    "clean: clean-recent" in justfile
    and "clean-recent:\n    cargo clean --workspace" in justfile
    and "clean-full:\n    cargo clean" in justfile,
)

# 15. Iteration metadata/check pipeline are wired for this candidate.
check(
    "iteration-78 metadata and QA wiring are current",
    project.get("iteration", 0) >= 78
    and (
        project.get("iteration") != 78
        or project.get("candidate_path", "").endswith("iteration-78-work")
    )
    and "python3 tools/intent-training/evaluate_tip_policy.py" in check_sh
    and "python3 scripts/validate-iteration-78.py" in check_sh
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-78-report.md").exists(),
)

if failures:
    print(f"\nIteration 78 validation failed: {len(failures)} failure(s), {passes} passed")
    for failure in failures:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 78 validation passed: {passes}/{passes}")
