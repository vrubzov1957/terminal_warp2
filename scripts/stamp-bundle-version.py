#!/usr/bin/env python3
"""Stamp a macOS Info.plist with the centralized workspace version.

`Cargo.toml` is the only place the product version is written. The plists contain
`__NEXUS_VERSION__` and `__NEXUS_BUILD__` placeholders; packaging and the dev bundle replace them
here. The build number is the git commit count, which is monotonic and needs no manual update.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r"^\[workspace\.package\][^\[]*?^version\s*=\s*\"([^\"]+)\"",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if match is None:
        raise SystemExit("Cargo.toml: [workspace.package].version is missing")
    return match.group(1)


def build_number() -> str:
    try:
        return subprocess.check_output(
            ["git", "rev-list", "--count", "HEAD"],
            cwd=ROOT,
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        return "0"


def main() -> int:
    if len(sys.argv) < 2:
        print(f"usage: {sys.argv[0]} INFO_PLIST...", file=sys.stderr)
        return 2
    version = workspace_version()
    build = build_number()
    for argument in sys.argv[1:]:
        path = Path(argument)
        text = path.read_text(encoding="utf-8")
        text = text.replace("__NEXUS_VERSION__", version)
        text = text.replace("__NEXUS_BUILD__", build)
        path.write_text(text, encoding="utf-8")
        print(f"[bundle-version] {path}: {version} ({build})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
