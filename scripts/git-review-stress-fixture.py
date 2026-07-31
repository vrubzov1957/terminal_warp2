#!/usr/bin/env python3
"""Create a deterministic Git Review performance fixture.

The resulting repository contains one text file whose working-tree diff is
exactly 2,000 additions and 400 deletions. It is intentionally left on disk so
Nexus can be opened in that repository for Instruments/manual FPS testing.
"""
from __future__ import annotations

import argparse
import shutil
import subprocess
from pathlib import Path


def run(*args: str, cwd: Path) -> str:
    completed = subprocess.run(
        args,
        cwd=cwd,
        check=True,
        capture_output=True,
        text=True,
    )
    return completed.stdout.strip()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument(
        "--force",
        action="store_true",
        help="remove an existing fixture directory before recreating it",
    )
    args = parser.parse_args()
    root = args.directory.expanduser().resolve()

    if root.exists():
        if not args.force:
            parser.error(f"{root} already exists; pass --force to replace it")
        shutil.rmtree(root)
    root.mkdir(parents=True)

    run("git", "init", "-q", cwd=root)
    run("git", "config", "user.name", "Nexus Fixture", cwd=root)
    run("git", "config", "user.email", "fixture@nexus.invalid", cwd=root)

    target = root / "large_diff.txt"
    baseline = [f"stable line {index:04d}\n" for index in range(800)]
    target.write_text("".join(baseline), encoding="utf-8")
    run("git", "add", "large_diff.txt", cwd=root)
    run("git", "commit", "-q", "-m", "baseline", cwd=root)

    modified = baseline[:400]
    modified.extend(f"replacement line {index:04d}\n" for index in range(400))
    modified.extend(f"added line {index:04d}\n" for index in range(1600))
    target.write_text("".join(modified), encoding="utf-8")

    numstat = run("git", "diff", "--numstat", "--", "large_diff.txt", cwd=root)
    if not numstat.startswith("2000\t400\t"):
        raise RuntimeError(f"unexpected fixture diff: {numstat!r}")

    patch_lines = run(
        "git",
        "diff",
        "--unified=3",
        "--",
        "large_diff.txt",
        cwd=root,
    ).count("\n") + 1
    print(f"fixture: {root}")
    print(f"numstat: {numstat}")
    print(f"patch lines: {patch_lines}")
    print("open this directory in Nexus and click the +− Git Review chip")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
