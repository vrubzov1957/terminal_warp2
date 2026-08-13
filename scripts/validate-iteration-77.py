#!/usr/bin/env python3
"""Dependency-free contracts for iteration 77 native repair + semantic command-tip quality."""
from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
checks: list[tuple[str, bool, str]] = []


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    checks.append((name, bool(condition), detail))


backend = read("crates/nexus-local-intent/src/backend.rs")
config = read("crates/nexus-domain/src/config.rs")
example = read("config/nexus.example.toml")
pane = read("crates/nexus-ui/src/pane.rs")
request = read("crates/nexus-local-intent/src/lib.rs")
action_router = read("crates/nexus-local-intent/src/action_router.rs")
family = read("crates/nexus-local-intent/src/family_router.rs")
compat = read("crates/nexus-local-intent/src/compatibility.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
entities = read("crates/nexus-local-intent/src/entities.rs")
validate = read("crates/nexus-local-intent/src/validate.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
ergonomics = read("crates/nexus-ergonomics/src/lib.rs")
git_review = read("crates/nexus-git-review/src/lib.rs")
filesystem = read("crates/nexus-intelligence/src/filesystem.rs")
transcript = read("crates/nexus-terminal/src/transcript.rs")
catalog_rs = read("crates/nexus-local-intent/src/catalog.rs")
catalog_text = read("assets/intent/command-recipes.toml")
catalog = tomllib.loads(catalog_text)
recipes = catalog.get("recipe", [])
ids = {recipe.get("id") for recipe in recipes}
project = json.loads(read(".llm/project.json"))
family_meta = json.loads(read("assets/intent/router-v1.json"))
action_meta = json.loads(read("assets/intent/action-router-v1.json"))
check_sh = read("scripts/check.sh")
justfile = read("Justfile")

# 1. Exact target-Mac compile blocker from iteration 76 cannot recur through stale config state.
check(
    "stale public Tool-RAG config/request field is removed",
    "pub tool_rag_top_k" not in config
    and "tool_rag_top_k =" not in example
    and "config.tool_rag_top_k" not in pane
    and "pub tool_rag_top_k" not in request,
)

# 2. Exact Clippy findings reported by the target Mac are repaired in source.
check(
    "iteration-76 local-intent Clippy findings are repaired",
    "0xcbf2_9ce4_8422_2325_u64" in family
    and "0x0100_0000_01b3" in family
    and ".split(['.', '_', '-'])" in compat
    and "#[default]" in request
    and "impl Default for IntentTipState" not in request
    and (
        "IntentTipSuppressReason::InvalidArguments | IntentTipSuppressReason::SemanticMismatch" in worker
        or (
            json.loads(read(".llm/project.json")).get("iteration", 0) >= 80
            and "IntentTipResult::NoMatch(IntentTipSuppressReason::BackendError)" in worker
            and "IntentTipSuppressReason::InvalidArguments | IntentTipSuppressReason::SemanticMismatch" not in worker
        )
    ),
)
check(
    "iteration-76 git/intelligence/terminal Clippy findings are repaired",
    "fn strip_diff_prefix(value: &str) -> &str" in git_review
    and "let Some(status) = child.wait_timeout(timeout).map_err(GitReviewError::Spawn)? else" in git_review
    and "#[allow(\n    clippy::struct_excessive_bools" in filesystem
    and "0x001d_2b3a" in transcript
    and "u16::try_from(index)" in transcript,
)

# 3. Cargo cleanup is delegated to Cargo itself, not a destructive custom filesystem script.
check(
    "Justfile provides safe workspace clean and rare full clean",
    "clean: clean-recent" in justfile
    and "clean-recent:\n    cargo clean --workspace" in justfile
    and "clean-full:\n    cargo clean" in justfile
    and "cargo check --workspace --all-targets --all-features" in justfile
    and "cargo clippy --workspace --all-targets --all-features -- -D warnings" in justfile
    and "cargo test --workspace --all-features" in justfile,
)

# 4. Composer multi-click behavior is explicit at the Nexus wrapper boundary.
check(
    "composer double-click selects Unicode word and triple-click selects all",
    "handle_composer_multi_click" in pane
    and "event.click_count >= 3" in pane
    and "Box::new(InputSelectAll)" in pane
    and "composer_word_range" in pane
    and "UnicodeSegmentation::split_word_bound_indices" in pane
    and ("Box::new(InputSelectRight)" in pane or "Box::new(InputSelectToNextWordEnd)" in pane)
    and "composer_word_range_uses_unicode_word_boundaries" in pane,
)

# 5. Meaning is learned at action level; production ontology has no per-language keyword rules.
check(
    "compact action router is shipped and language-data driven",
    "NXACTR1\\0" in action_router
    and "hashed_features" in action_router
    and "MIN_ACTION_SIGNAL_PROBABILITY" in action_router
    and "STRONG_ACTION_PROBABILITY" in action_router
    and (ROOT / "assets/intent/action-router-v1.bin").stat().st_size < 1_000_000
    and all(token not in catalog_rs for token in ["keywords_en", "keywords_ru", "examples_en", "examples_ru"])
    and all(token not in catalog_text for token in ["keywords_en", "keywords_ru", "examples_en", "examples_ru"]),
)

# 6. Current target-device failures are frozen as reviewed action-level regressions.
regression_rows = [
    json.loads(line)
    for line in read("assets/intent/eval/command-tip-regressions.jsonl").splitlines()
    if line.strip()
]
expected_current = {
    "подключись по ssh к 8.8.8.8": "remote.ssh_connect",
    "подключись по ssh": None,
    "трассировка до 8.8.8.8": "net.trace_route",
    "трассировка до": None,
    "доккер процессы": "docker.ps",
    "docker процессы": "docker.ps",
}
regression_map = {row["query"]: row.get("expected_action") for row in regression_rows}
check(
    "all six target-device semantic regressions are represented",
    all(regression_map.get(query) == action for query, action in expected_current.items()),
    f"rows={len(regression_rows)}",
)

# 7. Action-level evaluator must keep reviewed top-3 recall and all critical top-1 cases.
action_eval = subprocess.run(
    [sys.executable, str(ROOT / "tools/intent-training/evaluate_action_router.py")],
    cwd=ROOT,
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    check=False,
)
check(
    "shipped action router passes reviewed and critical semantic gates",
    action_eval.returncode == 0
    and "'top3': 1.0" in action_eval.stdout
    and "'critical_top1':" in action_eval.stdout
    and "FAIL:" not in action_eval.stdout,
    action_eval.stdout.strip(),
)

# 8. Traceroute is its own semantic action, never an alias for local route-table inspection.
trace = next((item for item in recipes if item.get("id") == "net.trace_route"), None)
check(
    "traceroute has host grounding and platform renderers",
    trace is not None
    and trace.get("family") == "network.connectivity"
    and trace.get("required_anchors") == ["host_like"]
    and {renderer.get("platform") for renderer in trace.get("renderer", [])}
    == {"macos", "linux", "windows"}
    and "net.routes" in trace.get("confusable_with", []),
)

# 9. Incomplete/unsupported text fails closed before Needle; strong typed entities retain rescue.
check(
    "retrieval uses calibrated abstention instead of unrelated fallback commands",
    "MIN_ACTION_SIGNAL_PROBABILITY" in retrieve
    and "top_action_is_other || action_signal_is_weak" in retrieve
    and "incomplete_strong_intents_abstain_instead_of_falling_through" in retrieve
    and "diffuse_action_signal_abstains_instead_of_guessing_an_unrelated_devops_action" in retrieve
    and "strong_typed_entity_rescue_survives_router_uncertainty" in retrieve,
)

# 10. Capability filtering is tri-state: a loading PATH cache is not treated as proof of absence.
check(
    "capability cache distinguishes unknown from definitely unavailable",
    "command_availability_known_for_environment" in ergonomics
    and "pub command_availability_known: bool" in request
    and "!request.command_availability_known" in compat
    and "loading_capability_cache_does_not_suppress_a_valid_strong_intent" in retrieve,
)

# 11. Known CLI commands stay authoritative while product-noun NL can reach semantics.
check(
    "known-command boundary distinguishes static subcommands from product-prefixed natural language",
    "is_known_static_invocation" in ergonomics
    and "docker processes" in ergonomics
    and "docker процессы" in ergonomics
    and "shell_operand_is_structural" in pane
    and "ActionRouter::global().rank(text, 2)" in pane
    and "already_rendered_shell_command_is_not_recommended_again" in worker,
)

# 12. Family model is advisory rather than a hard semantic veto; action model owns precision.
check(
    "family router is advisory after action-level routing",
    "selected action is outside the learned top-two semantic families" not in compat
    and "0.75 * action_probability + 0.25 * family_probability" in compat
    and "family_agreement.max(action_agreement)" in compat
    and "action_rank.is_none_or(|rank| rank > 5)" in compat,
)
family_eval = subprocess.run(
    [sys.executable, str(ROOT / "tools/intent-training/evaluate_router.py")],
    cwd=ROOT,
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    check=False,
)
check(
    "advisory family router keeps independent multilingual holdout recall",
    family_eval.returncode == 0
    and "top3': 0.9928057553956835" in family_eval.stdout
    and "top3': 0.9777777777777777" in family_eval.stdout,
    family_eval.stdout.strip(),
)

# 13. Cactus sees only a bounded semantic neighborhood plus mandatory no-match.
check(
    "Cactus remains deterministic one-shot function selection with mandatory abstention",
    '"force_tools": true' in backend
    and '"tool_rag_top_k": 0' in backend
    and '"confidence_threshold": 0.0' in backend
    and '"auto_handoff": false' in backend
    and '"temperature": 0.0' in backend
    and "nexus_no_match" in backend
    and "runtime.reset();" in backend,
)

# 14. Typed entities/grounding own factual validity; bare port can never become SSH host.
check(
    "entity and semantic grounding protect action arguments",
    "contains_grounded_span" in entities
    and "grounded_host" in entities
    and "validate_semantic_consistency" in compat
    and "argument {name} is not grounded in the user draft" in compat
    and "ssh_recipe_rejects_bare_port_but_accepts_real_host" in compat
    and "bare_port_can_never_offer_ssh" in retrieve,
)

# 15. DevOps ontology remains bounded but covers the high-confusion inspect/control areas.
needed = {
    "net.find_port", "net.close_port", "net.ping", "net.dns", "net.trace_route",
    "remote.ssh_connect", "docker.ps", "docker.logs", "docker.inspect", "docker.stop",
    "docker.restart", "proc.top", "proc.top_memory", "service.status", "service.logs",
    "service.start", "service.stop", "service.restart",
}
check(
    "DevOps semantic ontology covers network/process/docker/service confusable actions",
    len(recipes) >= 43 and needed <= ids,
    f"recipes={len(recipes)}",
)

# 16. Worker remains bounded: one inference plus one latest pending request.
check(
    "intent worker stays one-inference plus one-latest-pending",
    "flume::bounded::<()>(1)" in worker
    and "latest_job: Arc<Mutex<Option<Job>>>" in worker
    and "slot.replace(job)" in worker
    and "flume::unbounded::<Job>()" not in worker,
)

# 17. Quality/training artifacts stay compact and reproducible without runtime Python/ML deps.
check(
    "router artifacts and offline training/eval metadata are release-gated",
    family_meta.get("metrics", {}).get("all", {}).get("top3", 0) >= 0.97
    and family_meta.get("metrics", {}).get("ru", {}).get("top3", 0) >= 0.95
    and action_meta.get("metrics", {}).get("top3", 0) >= 0.97
    and action_meta.get("training_rows", 0) >= 600
    and "evaluate_action_router.py" in check_sh,
)

# 18. Historical terminal hot-path invariants and iteration metadata stay intact.
check(
    "terminal hot-path invariants and iteration metadata remain current",
    "TIMELINE_OUTPUT_CHUNK_LINES: usize = 24" in pane
    and (
        "TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256" in pane
        or ("struct TerminalChunkSourceKey" in pane and "render_terminal_viewport_scene_overlay" in pane)
    )
    and project.get("project_id") == "nexus-terminal"
    and project.get("iteration", 0) >= 77
    and project.get("candidate_path", "").endswith(
        f"iteration-{project.get('iteration')}-work"
    )
    and "python3 scripts/validate-iteration-77.py" in check_sh,
)

passed = sum(ok for _, ok, _ in checks)
for name, ok, detail in checks:
    suffix = f" — {detail}" if detail else ""
    print(f"[{'PASS' if ok else 'FAIL'}] {name}{suffix}")
print(f"iteration 77 validation: {passed}/{len(checks)}")
if passed != len(checks):
    raise SystemExit(1)
