#!/usr/bin/env python3
"""Fetch/update optional public training sources into an ignored developer cache.

No external corpus is needed to run Nexus. This command is release/developer tooling only. It
records the exact resolved commit in .intent-data/provenance.json so a model build can explain the
snapshot it used even though dataset_sources.json intentionally tracks upstream branch names.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONFIG = Path(__file__).with_name("dataset_sources.json")
CACHE = ROOT / ".intent-data" / "sources"
PROVENANCE = ROOT / ".intent-data" / "provenance.json"
TRACKED_PROVENANCE = ROOT / "assets" / "intent" / "training" / "source-provenance.json"


def run(*args: str, cwd: Path | None = None) -> str:
    result = subprocess.run(
        args, cwd=cwd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
    )
    if result.returncode != 0:
        raise SystemExit(f"command failed ({' '.join(args)}):\n{result.stdout}")
    return result.stdout.strip()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--reset", action="store_true", help="delete the cached clones before syncing"
    )
    parser.add_argument(
        "--locked",
        action="store_true",
        help="re-fetch exact commits from the tracked source-provenance.json instead of current upstream refs",
    )
    args = parser.parse_args()
    if shutil.which("git") is None:
        raise SystemExit("git is required to sync external intent datasets")
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    locked_by_id: dict[str, str] = {}
    if args.locked:
        if not TRACKED_PROVENANCE.exists():
            raise SystemExit(f"tracked provenance is missing: {TRACKED_PROVENANCE}")
        tracked = json.loads(TRACKED_PROVENANCE.read_text(encoding="utf-8"))
        locked_by_id = {
            item["id"]: item["commit"]
            for item in tracked.get("sources", [])
            if item.get("commit")
        }
        if not locked_by_id:
            raise SystemExit(
                "tracked provenance does not contain an external dataset snapshot"
            )
    CACHE.mkdir(parents=True, exist_ok=True)
    if args.reset and CACHE.exists():
        shutil.rmtree(CACHE)
        CACHE.mkdir(parents=True, exist_ok=True)
    resolved = []
    for source in config["sources"]:
        destination = CACHE / source["id"]
        if not destination.exists():
            run(
                "git",
                "clone",
                "--filter=blob:none",
                "--no-tags",
                source["url"],
                str(destination),
            )
        fetch_ref = locked_by_id.get(source["id"], source["ref"])
        run("git", "fetch", "--prune", "origin", fetch_ref, cwd=destination)
        run("git", "checkout", "--detach", "FETCH_HEAD", cwd=destination)
        commit = run("git", "rev-parse", "HEAD", cwd=destination)
        resolved.append({**source, "commit": commit})
        print(f"{source['id']}: {commit}")
    payload = {
        "schema_version": 1,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "sources": resolved,
    }
    PROVENANCE.parent.mkdir(parents=True, exist_ok=True)
    PROVENANCE.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(PROVENANCE)


if __name__ == "__main__":
    main()
