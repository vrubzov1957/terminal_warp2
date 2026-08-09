#!/usr/bin/env python3
from __future__ import annotations

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

family = read("crates/nexus-local-intent/src/family_router.rs")
worker = read("crates/nexus-local-intent/src/worker.rs")
retrieve = read("crates/nexus-local-intent/src/retrieve.rs")
catalog = read("crates/nexus-local-intent/src/catalog.rs")
compat = read("crates/nexus-local-intent/src/compatibility.rs")
trainer = read("tools/intent-training/train_router.py")
builder = read("tools/intent-training/build_dataset.py")
terminal = read("crates/nexus-terminal/src/transcript.rs")
projection = read("crates/nexus-terminal/src/projection.rs")
picker = read("crates/nexus-picker/src/lib.rs")
history = read("crates/nexus-history/src/lib.rs")
intelligence_out = read("crates/nexus-intelligence/src/output_target.rs")
intelligence_fs = read("crates/nexus-intelligence/src/filesystem.rs")
intelligence_git = read("crates/nexus-intelligence/src/git.rs")
intelligence_history = read("crates/nexus-intelligence/src/shell_history.rs")
ai = read("crates/nexus-ai/src/lib.rs")
project = json.loads(read(".llm/project.json"))
meta = json.loads(read("assets/intent/router-v1.json"))
check = read("scripts/check.sh")

checks: dict[str, bool] = {
    "Rust 1.97 const-evaluation blocker is removed": (
        "fn fnv1a64(bytes: &[u8]) -> u64" in family
        and "const fn fnv1a64" not in family
    ),
    "it75 terminal Clippy inventory has concrete source repairs": (
        "0x001d_2b3a" in terminal
        and "u8::try_from(index)" in terminal
        and "u16::from(index)" in terminal
        and "#[allow(clippy::large_enum_variant)]" in projection
        and "&& !matches!(" in projection
    ),
    "it75 picker/history/AI Clippy inventory has concrete source repairs": (
        "u32::try_from(query.chars().count()).ok()?" in picker
        and "Box<HistoryRecordDraft>" in history
        and "i64::try_from(millis)" in history
        and "let Ok(frame)" in ai
    ),
    "it75 intelligence Clippy inventory has concrete source repairs": (
        "FileScanBatchStatus" in intelligence_fs
        and "std::fs::DirEntry::file_name" in intelligence_fs
        and "let Some(status) = child.wait_timeout" in intelligence_git
        and 'r"(?x)' in intelligence_out
        and "worker_loop(receiver: &Receiver<ShellHistoryJob>)" in intelligence_history
    ),
    "intent worker is truly one-inference plus one-latest-pending": (
        "flume::bounded::<()>(1)" in worker
        and "latest_job: Arc<Mutex<Option<Job>>>" in worker
        and "slot.replace(job)" in worker
        and "flume::unbounded::<Job>()" not in worker
    ),
    "strong typed entity rescue no longer depends on a language-family threshold": (
        "ENTITY_RESCUE_MIN_PROBABILITY" not in retrieve
        and ("has_strong_entity_rescue" in retrieve or "has_strong_entity" in retrieve)
        and "EntityAnchor::HostLike" in retrieve
        and (
            "top_is_other && !has_strong_entity_rescue" in retrieve
            or ("top_action_is_other || action_signal_is_weak" in retrieve and "!has_strong_entity" in retrieve)
        )
    ),
    "open-ended technical questions still retain an abstention path": (
        'request_for("why is docker slow"' in retrieve
        and (
            "learned intent router abstained before Cactus inference" in retrieve
            or "learned action router abstained before Cactus inference" in retrieve
            or "automatic command-tip selective gate abstained before Cactus inference" in retrieve
        )
    ),
    "runtime recipe type cannot consume RU/EN keyword routing metadata": (
        "pub keywords_en" not in catalog
        and "pub keywords_ru" not in catalog
        and "pub examples_en" not in catalog
        and "pub examples_ru" not in catalog
    ),
    "catalog validates semantic confusion links and deterministic renderer selection": (
        "references unknown confusable action" in catalog
        and "lists itself as confusable" in catalog
        and "renderers_overlap" in catalog
        and "has ambiguous renderers" in catalog
    ),
    "semantic validator still grounds model arguments and separates technical context": (
        "argument {name} is not grounded in the user draft" in compat
        and "technical_context_matches" in compat
        and (
            "process-control action is not the learned router's primary semantic family" in compat
            or "state-changing action is not the learned router's primary semantic family" in compat
            or "state-changing action is not primary in the learned semantic neighborhood" in compat
        )
    ),
    "tiny router training now matches multinomial logistic design": (
        "Multinomial logistic regression" in trainer
        and (
            "error = (1.0 if family == truth else 0.0) - probability" in trainer
            or "error = sample_weight * ((1.0 if family == truth else 0.0) - probability)" in trainer
        )
        and meta.get("algorithm") == "hashed_unicode_char_3_5gram_plus_token_multinomial_logistic_regression"
        and "const LOGIT_SCALE: f32 = 1.0;" in family
    ),
    "generated router evaluation holds out whole templates before augmentation": (
        "Split by whole seed templates before augmentation" in builder
        and "eval_templates = templates[:eval_count]" in builder
        and "TRAIN_ONLY_SEEDS" in builder
    ),
    "router holdout top-3 recall passes the documented release gate": (
        meta.get("metrics", {}).get("all", {}).get("top3", 0) >= 0.97
        and meta.get("metrics", {}).get("multi", {}).get("top3", 0) >= 0.97
    ),
    "reviewed semantic regressions pass the shipped router": False,
    "iteration-76 records and standard check wiring are current": (
        project.get("project_id") == "nexus-terminal"
        and project.get("iteration", 0) >= 76
        and (
            project.get("iteration", 0) > 76
            or project.get("candidate_path", "").endswith("iteration-76-work")
        )
        and "python3 scripts/validate-iteration-76.py" in check
        and (ROOT / "docs/ITERATION_76_CACTUS_SEMANTIC_V2_REPAIR_AND_AUDIT_2026-08-09.md").exists()
    ),
}

family_proc = subprocess.run(
    ["python3", str(ROOT / "tools/intent-training/evaluate_router.py")],
    cwd=ROOT,
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    check=False,
)
action_evaluator = ROOT / "tools/intent-training/evaluate_action_router.py"
if action_evaluator.exists():
    action_proc = subprocess.run(
        ["python3", str(action_evaluator)],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    checks["reviewed semantic regressions pass the shipped router"] = (
        family_proc.returncode == 0
        and action_proc.returncode == 0
        and "'top3': 1.0" in action_proc.stdout
    )
else:
    checks["reviewed semantic regressions pass the shipped router"] = (
        family_proc.returncode == 0
        and "command-tip family regressions:" in family_proc.stdout
        and any(
            f"command-tip family regressions: {count}/{count}" in family_proc.stdout
            for count in range(45, 1000)
        )
    )

failed = []
for name, ok in checks.items():
    print(f"[{'PASS' if ok else 'FAIL'}] {name}")
    if not ok:
        failed.append(name)

if failed:
    raise SystemExit(f"iteration 76 validation failed: {len(failed)} check(s): {failed}")
print(f"iteration 76 validation: {len(checks)}/{len(checks)}")
