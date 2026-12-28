#!/usr/bin/env python3
"""Transactional reproducible training/evaluation pipeline for Nexus pre-Cactus models.

All model/data generation happens in an isolated staging tree. The real `assets/intent` release
bundle is promoted only after every evaluator and model-bundle validator passes. This prevents a
failed external weak-data experiment from poisoning the Rust build/tests with half-trained models.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
INTENT_ASSETS = ROOT / "assets/intent"
PROVENANCE_CACHE = ROOT / ".intent-data/provenance.json"
TRAINING_REPORT = ROOT / ".intent-data/last-training-report.json"


def run(root: Path, script: str, *args: str) -> None:
    command = [sys.executable, str(root / "tools/intent-training" / script), *args]
    print("+", " ".join(command), flush=True)
    subprocess.run(command, cwd=root, check=True)


def run_real(script: str, *args: str) -> None:
    command = [sys.executable, str(HERE / script), *args]
    print("+", " ".join(command), flush=True)
    subprocess.run(command, cwd=ROOT, check=True)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_training_report(
    *, status: str, mode: str, failed_script: str | None = None
) -> None:
    TRAINING_REPORT.parent.mkdir(parents=True, exist_ok=True)
    TRAINING_REPORT.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "status": status,
                "mode": mode,
                "failed_script": failed_script,
                "python": sys.version.split()[0],
                "generated_at_utc": datetime.now(timezone.utc).isoformat(),
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )


def write_bundle(stage_root: Path) -> None:
    assets = stage_root / "assets/intent"
    bundle = assets / "model-bundle-v1.json"
    artifacts = [
        assets / "router-v1.bin",
        assets / "action-router-v1.bin",
        assets / "tip-gate-v1.bin",
        assets / "confidence-v1.json",
    ]
    total_bytes = sum(path.stat().st_size for path in artifacts)
    bundle.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "runtime_policy": (
                    "release model artifacts are committed; raw third-party datasets and venvs are ignored"
                ),
                "training_python": sys.version.split()[0],
                "training_python_policy": "CPython 3.11 via uv project environment",
                "total_artifact_bytes": total_bytes,
                "artifacts": [
                    {
                        "path": str(path.relative_to(stage_root)),
                        "bytes": path.stat().st_size,
                        "sha256": sha256(path),
                    }
                    for path in artifacts
                ],
                "source_provenance": "assets/intent/training/source-provenance.json",
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(
        f"model bundle staged: {bundle} "
        f"({total_bytes} bytes / {total_bytes / (1024 * 1024):.3f} MiB)",
        flush=True,
    )


def prepare_stage(stage_root: Path) -> None:
    (stage_root / "assets").mkdir(parents=True, exist_ok=True)
    (stage_root / "tools").mkdir(parents=True, exist_ok=True)
    shutil.copytree(INTENT_ASSETS, stage_root / "assets/intent")
    shutil.copytree(
        HERE,
        stage_root / "tools/intent-training",
        ignore=shutil.ignore_patterns(".venv", "__pycache__", "*.pyc"),
    )
    intent_data = ROOT / ".intent-data"
    if intent_data.exists():
        os.symlink(intent_data, stage_root / ".intent-data", target_is_directory=True)


def annotate_training_source(stage_root: Path, *, using_external: bool) -> None:
    """Record whether release weights used private cached weak data without redistributing it."""
    mode = "external_weak_augmented" if using_external else "bundled_curated_only"
    for name in ("router-v1.json", "action-router-v1.json", "tip-gate-v1.json"):
        path = stage_root / "assets/intent" / name
        payload = json.loads(path.read_text(encoding="utf-8"))
        payload["training_source_mode"] = mode
        payload["external_training_rows_redistributed"] = False
        payload["source_provenance"] = "assets/intent/training/source-provenance.json"
        if using_external and name == "router-v1.json":
            # The staged training JSONL contains weak external rows and is intentionally not
            # promoted into Git/result archives. Provenance + model hash are the release record.
            payload["training_source"] = (
                "staged external weak corpus (not redistributed)"
            )
        path.write_text(
            json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
        )


def promote(stage_root: Path, *, using_external: bool) -> None:
    """Promote only an accepted candidate; external derived corpora never enter release assets."""
    staged = stage_root / "assets/intent"
    next_dir = INTENT_ASSETS.parent / f".intent-next-{os.getpid()}"
    backup = INTENT_ASSETS.parent / f".intent-prev-{os.getpid()}"
    shutil.rmtree(next_dir, ignore_errors=True)
    shutil.rmtree(backup, ignore_errors=True)

    if using_external:
        # Start from the accepted curated asset tree and replace only distributable model outputs.
        # This preserves reviewed JSONL/eval corpora and avoids silently redistributing CC-BY/MIT
        # derived weak rows merely because they were present in a developer cache.
        shutil.copytree(INTENT_ASSETS, next_dir)
        distributable = (
            "router-v1.bin",
            "router-v1.json",
            "action-router-v1.bin",
            "action-router-v1.json",
            "tip-gate-v1.bin",
            "tip-gate-v1.json",
            "confidence-v1.json",
            "model-bundle-v1.json",
        )
        for name in distributable:
            shutil.copy2(staged / name, next_dir / name)
        shutil.copy2(
            staged / "training/source-provenance.json",
            next_dir / "training/source-provenance.json",
        )
    else:
        shutil.copytree(staged, next_dir)

    try:
        INTENT_ASSETS.rename(backup)
        next_dir.rename(INTENT_ASSETS)
    except Exception:
        if not INTENT_ASSETS.exists() and backup.exists():
            backup.rename(INTENT_ASSETS)
        raise
    else:
        shutil.rmtree(backup)


def train(args: argparse.Namespace) -> None:
    using_external = args.sync_external or args.use_cached_external
    mode = "external_weak_augmented" if using_external else "bundled_curated_only"

    # Network/cache synchronization is outside the release artifact tree and therefore safe to do
    # before staging. A failed sync cannot mutate the accepted runtime models.
    if args.sync_external:
        try:
            run_real("sync_datasets.py")
        except subprocess.CalledProcessError as error:
            write_training_report(
                status="sync_failed", mode=mode, failed_script="sync_datasets.py"
            )
            raise SystemExit(
                f"[nexus-intent-ml] external dataset sync failed (exit={error.returncode}); "
                "release models were not touched"
            ) from None

    # Stage in the system temp dir, never in the repository root: a crash must not leave
    # multi-hundred-MB staging folders in the working tree. promote() copies only the
    # distributable result into assets/intent/ on the same filesystem.
    with tempfile.TemporaryDirectory(prefix="nexus-intent-build-") as temporary:
        stage_root = Path(temporary)
        prepare_stage(stage_root)
        current_script: str | None = None
        try:
            if using_external:
                if not (ROOT / ".intent-data").exists():
                    raise RuntimeError(
                        "external training requested but .intent-data cache does not exist"
                    )
                current_script = "build_external_corpus.py"
                run(stage_root, current_script)

            for current_script in (
                "build_dataset.py",
                "build_action_dataset.py",
                "build_tip_gate_dataset.py",
                "train_router.py",
                "train_action_router.py",
                "train_tip_gate.py",
                "evaluate_router.py",
                "evaluate_action_router.py",
                "evaluate_tip_gate.py",
                "evaluate_tip_policy.py",
                "export_needle_dataset.py",
            ):
                run(stage_root, current_script)

            provenance_release = (
                stage_root / "assets/intent/training/source-provenance.json"
            )
            if using_external:
                if not PROVENANCE_CACHE.exists():
                    raise RuntimeError(
                        "external training requires .intent-data/provenance.json; "
                        "run sync_datasets.py first (or sync_datasets.py --locked)"
                    )
                provenance_release.write_text(
                    PROVENANCE_CACHE.read_text(encoding="utf-8"),
                    encoding="utf-8",
                )
            else:
                provenance_release.write_text(
                    json.dumps(
                        {
                            "schema_version": 1,
                            "mode": "bundled_curated_only",
                            "note": (
                                "No optional external dataset snapshot was used for this committed model build."
                            ),
                        },
                        indent=2,
                    )
                    + "\n",
                    encoding="utf-8",
                )

            annotate_training_source(stage_root, using_external=using_external)
            write_bundle(stage_root)
            current_script = "validate_model_bundle.py"
            run(stage_root, current_script)
            promote(stage_root, using_external=using_external)
            write_training_report(status="accepted", mode=mode)
            print(
                "[nexus-intent-ml] candidate accepted and promoted atomically",
                flush=True,
            )
        except subprocess.CalledProcessError as error:
            write_training_report(
                status="rejected_without_promotion",
                mode=mode,
                failed_script=current_script,
            )
            message = f"training candidate rejected by {current_script}; accepted release artifacts were not modified"
            if using_external and not args.strict_external:
                print(
                    f"[nexus-intent-ml] {message}; external weak data was not promoted",
                    flush=True,
                )
                return
            raise SystemExit(
                f"[nexus-intent-ml] {message} (exit={error.returncode})"
            ) from None
        except Exception as error:  # noqa: BLE001 - release tooling must fail closed.
            write_training_report(
                status="failed_without_promotion",
                mode=mode,
                failed_script=current_script,
            )
            raise SystemExit(
                f"[nexus-intent-ml] training failed during {current_script or 'stage setup'}; "
                f"accepted release artifacts were not modified: {error}"
            ) from None


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--sync-external",
        action="store_true",
        help="fetch tldr/Fig/NL2Bash before training (requires network + git)",
    )
    parser.add_argument(
        "--use-cached-external",
        action="store_true",
        help="rebuild weak corpus from already-cached .intent-data/sources",
    )
    parser.add_argument(
        "--strict-external",
        action="store_true",
        help="return non-zero when an external weak-data candidate is rejected by quality gates",
    )
    args = parser.parse_args()
    if args.sync_external and args.use_cached_external:
        parser.error("--sync-external and --use-cached-external are mutually exclusive")
    print(
        f"[nexus-intent-ml] python={sys.version.split()[0]} executable={sys.executable}",
        flush=True,
    )
    train(args)


if __name__ == "__main__":
    main()
