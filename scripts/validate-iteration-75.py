#!/usr/bin/env python3
"""Dependency-free release contracts for iteration 75 Cactus DevOps Semantic Engine v2."""
from __future__ import annotations

import json
import struct
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
checks: list[tuple[str, bool, str]] = []


def check(name: str, condition: bool, detail: str = "") -> None:
    checks.append((name, bool(condition), detail))


def text(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

# 1. Production path no longer uses per-language intent keyword dictionaries.
retrieve = text("crates/nexus-local-intent/src/retrieve.rs")
eligibility = text("crates/nexus-local-intent/src/eligibility.rs")
check(
    "runtime routing is language-rule independent",
    "keywords_en" not in retrieve
    and "keywords_ru" not in retrieve
    and "natural_intent_score" not in eligibility
    and "structurally_natural_text" in eligibility,
)

# 2. Technical entities and the catastrophic bare-port/SSH invariant exist.
entities = text("crates/nexus-local-intent/src/entities.rs")
compatibility = text("crates/nexus-local-intent/src/compatibility.rs")
check(
    "language-neutral typed entities guard SSH host semantics",
    all(token in entities for token in ["DottedNumericHost", "HostLike", "bare_port_number_is_not_a_host"])
    and "required_anchors" in compatibility
    and "anchors_compatible" in compatibility,
)

# 3. Learned router artifact is present, bounded and multilingual-evaluated.
router_bin = ROOT / "assets/intent/router-v1.bin"
router_meta = json.loads(text("assets/intent/router-v1.json"))
magic = router_bin.read_bytes()[:8] if router_bin.exists() else b""
check(
    "tiny learned family router is shipped",
    magic == b"NXROUT1\0"
    and router_meta.get("schema_version") == 1
    and router_meta.get("feature_dim") == 4096
    and router_meta.get("metrics", {}).get("all", {}).get("top3", 0) >= 0.97
    and router_meta.get("metrics", {}).get("en", {}).get("rows", 0) > 0
    and router_meta.get("metrics", {}).get("ru", {}).get("rows", 0) > 0
    and router_meta.get("metrics", {}).get("multi", {}).get("rows", 0) > 0,
    f"size={router_bin.stat().st_size if router_bin.exists() else 0}",
)

# 4. Catalog has semantic families/names/anchors and has grown beyond the old 26-rule MVP.
catalog = tomllib.loads(text("assets/intent/command-recipes.toml"))
recipes = catalog.get("recipe", [])
ids = {recipe.get("id") for recipe in recipes}
semantic_names = [recipe.get("semantic_tool_name", "") for recipe in recipes]
check(
    "semantic DevOps ontology/catalog contracts",
    len(recipes) >= 37
    and all(recipe.get("family") for recipe in recipes)
    and all(name for name in semantic_names)
    and len(set(semantic_names)) == len(semantic_names)
    and {"net.find_port", "net.close_port", "remote.ssh_connect", "service.status", "service.logs"} <= ids,
    f"recipes={len(recipes)}",
)
ssh = next(recipe for recipe in recipes if recipe["id"] == "remote.ssh_connect")
port = next(recipe for recipe in recipes if recipe["id"] == "net.find_port")
check(
    "bare numeric port cannot satisfy SSH action",
    ssh.get("required_anchors") == ["host_like"] and port.get("required_anchors") == ["integer"],
)

# 5. Cactus gets a bounded semantic neighborhood plus an explicit abstention tool.
backend = text("crates/nexus-local-intent/src/backend.rs")
worker = text("crates/nexus-local-intent/src/worker.rs")
check(
    "Cactus one-shot tool selection has explicit no-match",
    "nexus_no_match" in backend
    and '"force_tools": true' in backend
    and '"auto_handoff": false' in backend
    and '"tool_rag_top_k"' in backend
    and "ModelNoMatch" in worker,
)

# 6. Post-model validation owns semantics, grounding and app-level confidence.
confidence = text("crates/nexus-local-intent/src/confidence.rs")
check(
    "semantic grounding and calibrated selective prediction",
    "validate_semantic_consistency" in compatibility
    and "argument_is_grounded" in compatibility
    and (
        "process-control action is not the learned router's primary semantic family" in compatibility
        or "state-changing action is not the learned router's primary semantic family" in compatibility
        or "state-changing action is not primary in the learned semantic neighborhood" in compatibility
    )
    and "IntentConfidenceCalibrator" in confidence
    and "calibrated_confidence" in worker
    and "needle_confidence" in worker,
)
calibrator = json.loads(text("assets/intent/confidence-v1.json"))
check(
    "risk-specific confidence thresholds are shipped",
    calibrator.get("schema_version") == 1
    and set(calibrator.get("risk_thresholds", {}))
    == {"read_only", "local_write", "process_control", "network_request"},
)

# 7. Platform/dependency filtering occurs as possibility mask; renderer remains deterministic.
render = text("crates/nexus-local-intent/src/render.rs")
check(
    "platform/capability mask precedes deterministic renderer",
    "runtime_possible" in retrieve
    and "renderer_for" in compatibility
    and "render_command" in worker
    and "quote_for_shell" in render,
)

# 8. Training/eval toolchain exists and is runtime-independent.
required_training = [
    "tools/intent-training/build_dataset.py",
    "tools/intent-training/train_router.py",
    "tools/intent-training/evaluate_router.py",
    "tools/intent-training/export_needle_dataset.py",
    "tools/intent-training/calibrate.py",
    "assets/intent/training/router-training.jsonl",
    "assets/intent/training/needle-devops.jsonl",
    "assets/intent/eval/command-tip-regressions.jsonl",
]
check(
    "offline multilingual training/eval tooling is present",
    all((ROOT / path).is_file() for path in required_training)
    and "python" not in text("crates/nexus-local-intent/Cargo.toml").lower(),
)
regressions = [
    json.loads(line)
    for line in text("assets/intent/eval/command-tip-regressions.jsonl").splitlines()
    if line.strip()
]
check(
    "reviewed EN/RU/multilingual regression corpus covers port-vs-SSH",
    len(regressions) >= 40
    and any(row["query"] == "кто занимает порт 8080" and row["expected_action"] == "net.find_port" for row in regressions)
    and any(row.get("language") == "en" for row in regressions)
    and any(row.get("language") == "ru" for row in regressions)
    and any(row.get("language") not in {"en", "ru"} for row in regressions),
    f"rows={len(regressions)}",
)

# 9. Run the read-only shipped-router regression evaluator as part of this validator.
result = subprocess.run(
    [sys.executable, str(ROOT / "tools/intent-training/evaluate_router.py")],
    cwd=ROOT,
    text=True,
    capture_output=True,
    check=False,
)
check("shipped router passes reviewed family regressions", result.returncode == 0, result.stdout.strip())

# 10. Existing hot-path ownership invariants must remain untouched.
pane = text("crates/nexus-ui/src/pane.rs")
check(
    "terminal virtualization/repaint ownership remains intact across cache/scene evolution",
    "TIMELINE_OUTPUT_CHUNK_LINES: usize = 24" in pane
    and (
        "TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256" in pane
        or ("struct TerminalChunkSourceKey" in pane and "render_terminal_viewport_scene_overlay" in pane)
    ),
)

# 11. Iteration 75 exposed Tool RAG as an opt-in experiment. Forward revisions may
# hard-disable it in production to preserve the mandatory nexus_no_match tool.
config_rs = text("crates/nexus-domain/src/config.rs")
example = text("config/nexus.example.toml")
project = json.loads(text(".llm/project.json"))
if project.get("iteration", 0) >= 77:
    tool_rag_safe = (
        "pub tool_rag_top_k: usize" not in config_rs
        and "tool_rag_top_k =" not in example
        and '"tool_rag_top_k": 0' in backend
        and "mandatory" in backend.lower()
        and "nexus_no_match" in backend
    )
else:
    tool_rag_safe = (
        "pub tool_rag_top_k: usize" in config_rs
        and "tool_rag_top_k: 0" in config_rs
        and "tool_rag_top_k = 0" in example
        and "tool_rag_top_k.min(4)" in backend
    )
check("Cactus Tool RAG policy preserves abstention", tool_rag_safe)

# 12. Iteration metadata/docs/report scaffolding is updated.
check(
    "iteration metadata is 75",
    project.get("iteration", 0) >= 75
    and (
        project.get("iteration") > 75
        or "iteration-75-work" in project.get("candidate_path", "")
    ),
)
check(
    "iteration-75 architecture document exists",
    (ROOT / "docs/ITERATION_75_CACTUS_DEVOPS_SEMANTIC_ENGINE_V2_2026-08-09.md").is_file(),
)

passed = sum(ok for _, ok, _ in checks)
for name, ok, detail in checks:
    suffix = f" — {detail}" if detail else ""
    print(f"[{'PASS' if ok else 'FAIL'}] {name}{suffix}")
print(f"iteration 75 validation: {passed}/{len(checks)}")
if passed != len(checks):
    raise SystemExit(1)
