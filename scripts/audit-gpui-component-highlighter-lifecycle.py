#!/usr/bin/env python3
"""Audit the gpui-component 0.5.1 InputState highlighter lifecycle.

This is a diagnostic helper, not a substitute for Cargo or target-macOS tests.
Pass an explicit state.rs path, or let the script search CARGO_HOME / ~/.cargo.
The audit exits non-zero when a discovered source does not match the lifecycle
assumptions behind the iteration-93 diagnosis and iteration-94 compatibility rebuild.
"""
from __future__ import annotations

import os
import re
import sys
from pathlib import Path


def candidates() -> list[Path]:
    if len(sys.argv) > 1:
        return [Path(sys.argv[1]).expanduser()]
    homes = []
    cargo_home = os.environ.get("CARGO_HOME")
    if cargo_home:
        homes.append(Path(cargo_home))
    homes.append(Path.home() / ".cargo")
    found: list[Path] = []
    for home in homes:
        registry = home / "registry" / "src"
        if not registry.is_dir():
            continue
        found.extend(registry.glob("*/gpui-component-0.5.1/src/input/state.rs"))
    return found


def body(source: str, name: str) -> str:
    match = re.search(rf"(?:pub\s+)?fn\s+{re.escape(name)}\b", source)
    if not match:
        raise ValueError(f"missing function: {name}")
    start = source.find("{", match.end())
    if start < 0:
        raise ValueError(f"missing body: {name}")
    depth = 0
    for i in range(start, len(source)):
        ch = source[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    raise ValueError(f"unterminated body: {name}")


paths = candidates()
if not paths:
    print("SKIP: gpui-component 0.5.1 source not found; pass path to src/input/state.rs explicitly")
    sys.exit(0)

path = paths[0]
source = path.read_text(errors="replace")
set_body = body(source, "set_highlighter")
set_value_body = body(source, "set_value")
render_body = body(source, "render")

checks = {
    "set_highlighter clears live highlighter": "*highlighter.borrow_mut() = None;" in set_body,
    "set_highlighter does not request pending rebuild": "_pending_update" not in set_body,
    "render rebuild is gated by pending flag": "if self._pending_update" in render_body,
    "render clears pending flag": "self._pending_update = false;" in render_body,
    "same-value reseed suppresses undo history": "self.history.ignore = true;" in set_value_body
    and "self.history.ignore = false;" in set_value_body,
    "set_value requests code-editor rebuild": "self._pending_update = true;" in set_value_body,
    "set_value resets selection so Nexus must gate and restore cursor": "self.selected_range.clear();" in set_value_body,
}
failed = [name for name, ok in checks.items() if not ok]
for name, ok in checks.items():
    print(f"{'PASS' if ok else 'FAIL'}: {name}")
print(f"source: {path}")
if failed:
    print(f"Lifecycle audit failed: {len(failed)} assumption(s) changed")
    sys.exit(1)
print("Lifecycle audit confirmed iteration-93 blocker and iteration-94 rebuild assumptions")
