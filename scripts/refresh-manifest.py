#!/usr/bin/env python3
"""Regenerate MANIFEST.sha256 from the current tracked tree.

The manifest hashes every tracked file except itself, in sorted path order, using the
`<sha256>  <path>` format accepted by `shasum -a 256 -c MANIFEST.sha256`. Ignored local
caches (such as `.intent-data/`, `target/`, `tmp/`) never enter the manifest.
"""

from __future__ import annotations

import hashlib
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = "MANIFEST.sha256"


def main() -> None:
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode(
        "utf-8"
    )
    paths = sorted(p for p in tracked.split("\0") if p and p != MANIFEST)
    lines = [
        f"{hashlib.sha256((ROOT / path).read_bytes()).hexdigest()}  {path}\n"
        for path in paths
    ]
    (ROOT / MANIFEST).write_text("".join(lines), encoding="utf-8")
    print(f"{MANIFEST}: {len(paths)} entries")


if __name__ == "__main__":
    main()
