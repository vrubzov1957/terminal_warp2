#!/usr/bin/env python3
"""One-command reproducible training/evaluation pipeline for Nexus pre-Cactus models."""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BUNDLE = ROOT / "assets/intent/model-bundle-v1.json"
PROVENANCE_CACHE = ROOT / ".intent-data/provenance.json"
PROVENANCE_RELEASE = ROOT / "assets/intent/training/source-provenance.json"


def run(script: str, *args: str) -> None:
    command = [sys.executable, str(HERE / script), *args]
    print("+", " ".join(command))
    subprocess.run(command, cwd=ROOT, check=True)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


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
    args = parser.parse_args()

    if args.sync_external:
        run("sync_datasets.py")
        run("build_external_corpus.py")
    elif args.use_cached_external:
        run("build_external_corpus.py")

    run("build_dataset.py")
    run("build_action_dataset.py")
    run("build_tip_gate_dataset.py")
    run("train_router.py")
    run("train_action_router.py")
    run("train_tip_gate.py")
    run("evaluate_router.py")
    run("evaluate_action_router.py")
    run("evaluate_tip_gate.py")
    run("evaluate_tip_policy.py")
    run("export_needle_dataset.py")

    using_external = args.sync_external or args.use_cached_external
    if using_external:
        if not PROVENANCE_CACHE.exists():
            raise SystemExit(
                "external training requires .intent-data/provenance.json; run sync_datasets.py first "
                "(or sync_datasets.py --locked for a reproduced snapshot)"
            )
        PROVENANCE_RELEASE.write_text(
            PROVENANCE_CACHE.read_text(encoding="utf-8"),
            encoding="utf-8",
        )
    else:
        PROVENANCE_RELEASE.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "mode": "bundled_curated_only",
                    "note": "No optional external dataset snapshot was used for this committed model build.",
                },
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )

    artifacts = [
        ROOT / "assets/intent/router-v1.bin",
        ROOT / "assets/intent/action-router-v1.bin",
        ROOT / "assets/intent/tip-gate-v1.bin",
        ROOT / "assets/intent/confidence-v1.json",
    ]
    BUNDLE.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "runtime_policy": "release model artifacts are committed; raw third-party datasets and venvs are ignored",
                "artifacts": [
                    {
                        "path": str(path.relative_to(ROOT)),
                        "bytes": path.stat().st_size,
                        "sha256": sha256(path),
                    }
                    for path in artifacts
                ],
                "source_provenance": str(PROVENANCE_RELEASE.relative_to(ROOT)),
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(f"model bundle written: {BUNDLE}")


if __name__ == "__main__":
    main()
