#!/usr/bin/env python3
"""Validate the curated and vendored completion dictionaries.

Fails when a path is duplicated, when the curated layer repeats data that the vendored Fig
tree already provides (a sign the two files are drifting), or when a policy value is unknown.
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CURATED = ROOT / "assets/completions/commands.toml"
VENDORED = ROOT / "assets/completions/vendor/fig.toml"
POLICIES = {"none", "entries", "directories"}


def load(path: Path) -> list[dict]:
    if not path.is_file():
        raise SystemExit(f"missing dictionary: {path}")
    data = tomllib.loads(path.read_text())
    if data.get("version") != 1:
        raise SystemExit(f"{path}: expected version = 1")
    return data.get("command", [])


def path_of(entry: dict) -> str:
    return (entry.get("path") or entry.get("name") or "").strip()


def check_duplicates(entries: list[dict], label: str) -> list[str]:
    seen: set[str] = set()
    duplicates: list[str] = []
    for entry in entries:
        path = path_of(entry)
        if not path:
            duplicates.append(f"{label}: entry without a path/name")
            continue
        if path in seen:
            duplicates.append(f"{label}: duplicate path {path!r}")
        seen.add(path)
    return duplicates


def main() -> int:
    curated = load(CURATED)
    vendored = load(VENDORED)
    errors = check_duplicates(curated, "curated") + check_duplicates(vendored, "vendored")

    vendor_paths = {path_of(entry): entry for entry in vendored}
    for entry in curated:
        path = path_of(entry)
        policy = entry.get("policy")
        if policy is not None and policy not in POLICIES:
            errors.append(f"curated {path!r}: unknown policy {policy!r}")
        vendor = vendor_paths.get(path)
        if vendor is None or entry.get("replace") is True:
            continue
        repeated = sorted(
            set(entry.get("subcommands", [])) & set(vendor.get("subcommands", []))
        )
        repeated += sorted(set(entry.get("options", [])) & set(vendor.get("options", [])))
        if repeated:
            errors.append(
                f"curated {path!r} repeats vendored values: {', '.join(repeated)}"
            )

    if errors:
        print("completion dictionaries are inconsistent:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(
        f"completion dictionaries OK: {len(curated)} curated, {len(vendored)} vendored nodes"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
