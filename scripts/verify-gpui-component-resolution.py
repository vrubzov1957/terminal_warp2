#!/usr/bin/env python3
"""Verify that Cargo metadata resolves gpui-component 0.5.1 to Nexus' prepared source."""
from __future__ import annotations

import json
import sys
from pathlib import Path


def fail(message: str) -> None:
    print(f"[nexus-semantic-input] dependency graph verification failed: {message}", file=sys.stderr)
    raise SystemExit(2)


def main() -> None:
    if len(sys.argv) != 2:
        fail("usage: verify-gpui-component-resolution.py <expected-source-dir>")
    expected = Path(sys.argv[1]).resolve()
    try:
        metadata = json.load(sys.stdin)
    except (json.JSONDecodeError, OSError) as exc:
        fail(f"invalid cargo metadata JSON: {exc}")

    matches = [
        package
        for package in metadata.get("packages", [])
        if package.get("name") == "gpui-component" and package.get("version") == "0.5.1"
    ]
    if len(matches) != 1:
        fail(f"expected exactly one gpui-component 0.5.1 package, found {len(matches)}")

    package = matches[0]
    manifest = Path(package.get("manifest_path", "")).resolve()
    if manifest != expected / "Cargo.toml":
        fail(f"resolved {manifest}, expected {expected / 'Cargo.toml'}")
    if package.get("source") is not None:
        fail(f"expected path source with source=null, got {package.get('source')!r}")

    print(f"[nexus-semantic-input] verified gpui-component 0.5.1 path source: {expected}")


if __name__ == "__main__":
    main()
