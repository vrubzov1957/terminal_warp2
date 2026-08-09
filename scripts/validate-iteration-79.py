#!/usr/bin/env python3
"""Dependency-free source contract for iteration 79 pre-Cactus ML pipeline."""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        suffix = f" — {detail}" if detail else ""
        print(f"PASS: {name}{suffix}")
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def run(path: str) -> tuple[int, str]:
    result = subprocess.run(
        [sys.executable, str(ROOT / path)], cwd=ROOT, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    return result.returncode, result.stdout.strip()


tip_gate = read("crates/nexus-local-intent/src/tip_gate.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
backend = read("crates/nexus-local-intent/src/backend.rs")
entities = read("crates/nexus-local-intent/src/entities.rs")
gitignore = read(".gitignore")
justfile = read("Justfile")
training_readme = read("tools/intent-training/README.md")
source_map = tomllib.loads(read("tools/intent-training/source-action-map.toml"))["mapping"]
catalog = tomllib.loads(read("assets/intent/command-recipes.toml"))["recipe"]
recipe_ids = {recipe["id"] for recipe in catalog}

check(
    "three-way learned TipGate is a committed Rust runtime boundary",
    'b"NXTGAT1\\0"' in tip_gate
    and "AutoTip" in tip_gate and "ExplicitOnly" in tip_gate and "NoTip" in tip_gate
    and 'include_bytes!("../../../assets/intent/tip-gate-v1.bin")' in tip_gate,
)

parse_at = retrieve.find("ParsedIntentInput::parse")
gate_at = retrieve.find("TipGate::global().rank")
family_at = retrieve.find("FamilyRouter::global().rank")
action_at = retrieve.find("ActionRouter::global().rank")
check(
    "TipGate runs before Family/Action routing and before Cactus candidate construction",
    0 <= parse_at < gate_at < family_at < action_at,
)

check(
    "automatic and explicit invocation have distinct precision-first behavior",
    "automatic_allows(&gate)" in retrieve
    and "explicit_hard_rejects(&gate)" in retrieve
    and "automatic_action_confident" in retrieve
    and "IntentTipInvocation::Explicit" in retrieve,
)

check(
    "technical facts remain deterministic rather than language-rule ML authority",
    "BTreeSet<String>" in entities
    and "EntityAnchor::HostLike" in entities
    and "common_file_extension" in entities
    and "keywords_ru" not in retrieve and "keywords_en" not in retrieve,
)

check(
    "service validates all committed tiny-model artifacts at startup",
    "TipGate::global" in worker and "FamilyRouter::global" in worker and "ActionRouter::global" in worker,
)

model_paths = [
    ROOT / "assets/intent/router-v1.bin",
    ROOT / "assets/intent/action-router-v1.bin",
    ROOT / "assets/intent/tip-gate-v1.bin",
]
model_bytes = sum(path.stat().st_size for path in model_paths if path.exists())
check(
    "pre-Cactus release models are tiny and checked into the source tree",
    all(path.exists() for path in model_paths) and model_bytes < 4 * 1024 * 1024,
    f"aggregate={model_bytes} bytes",
)

check(
    "raw external corpora and training venv are ignored while release models are not",
    "/.intent-data/" in gitignore
    and ("/.venv-intent/" in gitignore or "/tools/intent-training/.venv/" in gitignore)
    and "assets/intent/tip-gate-v1.bin" not in gitignore,
)

required_tools = [
    "tools/intent-training/train_pipeline.py",
    "tools/intent-training/build_tip_gate_dataset.py",
    "tools/intent-training/train_tip_gate.py",
    "tools/intent-training/evaluate_tip_gate.py",
    "tools/intent-training/sync_datasets.py",
    "tools/intent-training/build_external_corpus.py",
    "tools/intent-training/dataset_sources.json",
]
check("offline/release training pipeline is complete", all((ROOT / item).exists() for item in required_tools))

check(
    "Justfile exposes setup, curated, external, locked-repro and eval workflows",
    all(token in justfile for token in [
        "intent-ml-setup:", "intent-ml-train:", "intent-ml-train-external:",
        "intent-ml-train-locked:", "intent-ml-eval:",
    ]),
)

sync_source = read("tools/intent-training/sync_datasets.py")
check(
    "external dataset synchronization records commits and can reproduce a locked snapshot",
    ".intent-data" in sync_source and "--locked" in sync_source
    and "source-provenance.json" in sync_source and '"commit"' in sync_source,
)

external_builder = read("tools/intent-training/build_external_corpus.py")
check(
    "external weak supervision is conservative and cannot create runtime recipes",
    "FAMILY =" in external_builder and "map_command" in external_builder
    and "service.restart" in external_builder and "net.interfaces" in external_builder
    and "external-actions.jsonl" in external_builder,
)
check(
    "all curated external command mappings point only to existing Nexus actions",
    all(item["action"] in recipe_ids for item in source_map),
)

build_action = read("tools/intent-training/build_action_dataset.py")
train_action = read("tools/intent-training/train_action_router.py")
build_family = read("tools/intent-training/build_dataset.py")
train_family = read("tools/intent-training/train_router.py")
check(
    "weak external rows are down-weighted and cannot overwrite stronger duplicate examples",
    (
        (
            json.loads(read(".llm/project.json")).get("iteration", 0) >= 80
            and '"weight": 0.10' in build_action
            and '"weight": 0.10' in build_family
            and "MAX_EXTERNAL_ROWS_PER_ACTION_SOURCE = 24" in external_builder
            and "balanced_weak_rows" in external_builder
            and 'float(item.get("weight", 1.0)) < 0.75' in read("tools/intent-training/build_tip_gate_dataset.py")
        )
        or (
            json.loads(read(".llm/project.json")).get("iteration", 0) < 80
            and '"weight": 0.35' in build_action
            and '"weight": 0.35' in build_family
        )
    )
    and "sample_weight" in train_action and "sample_weight" in train_family
    and "weighted_train" in build_family and "float(row.get(\"weight\", 1.0))" in build_action,
)

bundle = json.loads(read("assets/intent/model-bundle-v1.json"))
bundle_ok = True
for item in bundle.get("artifacts", []):
    path = ROOT / item["path"]
    if not path.exists() or path.stat().st_size != item["bytes"]:
        bundle_ok = False
        continue
    if hashlib.sha256(path.read_bytes()).hexdigest() != item["sha256"]:
        bundle_ok = False
check("model bundle pins release artifact size and SHA-256", bundle_ok and len(bundle.get("artifacts", [])) >= 4)

rc, out = run("tools/intent-training/evaluate_tip_gate.py")
check(
    "TipGate reviewed operating point is precision gated and leak-free",
    rc == 0 and "visible_precision=1.0000" in out and "exact_phrase_leakage=0" in out,
    out.splitlines()[-1] if out else "no output",
)

rc, out = run("tools/intent-training/evaluate_tip_policy.py")
check(
    "combined automatic/explicit pre-Cactus policy preserves reviewed visible precision",
    rc == 0 and "reviewed_visible_precision=1.0000" in out and "failures=0" in out,
    out.splitlines()[-1] if out else "no output",
)

rc, out = run("tools/intent-training/evaluate_action_router.py")
check(
    "action router keeps reviewed top-3 and critical DevOps regressions",
    rc == 0 and "top3': 1.0" in out and "exact_phrase_leakage': 0" in out,
    out.splitlines()[-1] if out else "no output",
)

check(
    "Rust tests separate product-gate behavior from semantic routing and do not require native Needle",
    "precision_first_gate_can_hide_valid_docker_intent_until_explicit_invocation" in retrieve
    and "explicit_request_for" in retrieve
    and "obvious_actionable_request_is_auto_tip" in tip_gate
    and "Cactus" not in tip_gate,
)

check(
    "Cactus remains one-shot bounded tool calling with Nexus-owned abstention",
    '"force_tools": true' in backend
    and '"tool_rag_top_k": 0' in backend
    and '"auto_handoff": false' in backend
    and "nexus_no_match" in backend,
)

check(
    "training documentation states committed-model and ignored-dataset policy plus target native gates",
    ("are committed to Git" in training_readme or "должны быть закоммичены" in training_readme)
    and ("Raw third-party repositories" in training_readme or "не должны попадать" in training_readme)
    and "cargo clippy --workspace --all-targets --all-features -- -D warnings" in training_readme
    and ("sync_datasets.py --locked" in training_readme or "intent-ml-train-locked" in training_readme),
)

project = json.loads(read(".llm/project.json"))
check(
    "iteration-79 project metadata and report are registered",
    project.get("iteration", 0) >= 79
    and (
        project.get("iteration") != 79
        or project.get("candidate_path", "").endswith("iteration-79-work")
    )
    and (ROOT / "docs/iteration_reports/nexus-terminal-iteration-79-report.md").exists(),
)

if FAILURES:
    print("\niteration 79 validation failed:")
    for failure in FAILURES:
        print(f"- {failure}")
    raise SystemExit(1)
print(f"\nIteration 79 validation passed: {PASSED}/{PASSED}")
