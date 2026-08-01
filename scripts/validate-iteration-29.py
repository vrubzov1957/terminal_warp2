#!/usr/bin/env python3
"""Static iteration-29 acceptance checks for environments without Rust/macOS."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(path: str, *needles: str) -> None:
    text = read(path)
    missing = [needle for needle in needles if needle not in text]
    if missing:
        raise AssertionError(f"{path}: missing {missing}")


def reject(path: str, *needles: str) -> None:
    text = read(path)
    found = [needle for needle in needles if needle in text]
    if found:
        raise AssertionError(f"{path}: forbidden legacy markers remain: {found}")


def check_toml() -> None:
    for path in sorted(ROOT.rglob("*.toml")):
        if any(part in {"target", ".git"} for part in path.parts):
            continue
        with path.open("rb") as handle:
            tomllib.load(handle)


def check_balanced_rust() -> None:
    for relative in [
        "crates/nexus-intelligence/src/open_target.rs",
        "crates/nexus-ssh/src/store.rs",
        "crates/nexus-ui/src/pane.rs",
        "crates/nexus-ui/src/workspace.rs",
    ]:
        text = read(relative)
        stack: list[tuple[str, int]] = []
        pairs = {")": "(", "]": "[", "}": "{"}
        i = 0
        state = "code"
        raw_hashes = 0
        while i < len(text):
            ch = text[i]
            nxt = text[i + 1] if i + 1 < len(text) else ""
            if state == "line":
                if ch == "\n":
                    state = "code"
            elif state == "block":
                if ch == "*" and nxt == "/":
                    state = "code"
                    i += 1
            elif state == "string":
                if ch == "\\":
                    i += 1
                elif ch == '"':
                    state = "code"
            elif state == "char":
                if ch == "\\":
                    i += 1
                elif ch == "'":
                    state = "code"
            elif state == "raw":
                if ch == '"' and text.startswith("#" * raw_hashes, i + 1):
                    i += raw_hashes
                    state = "code"
            else:
                if ch == "/" and nxt == "/":
                    state = "line"
                    i += 1
                elif ch == "/" and nxt == "*":
                    state = "block"
                    i += 1
                elif ch == '"':
                    state = "string"
                elif ch == "'" and i + 2 < len(text) and text[i + 2] == "'":
                    state = "char"
                elif ch == "r" and nxt in {'"', '#'}:
                    j = i + 1
                    while j < len(text) and text[j] == "#":
                        j += 1
                    if j < len(text) and text[j] == '"':
                        raw_hashes = j - (i + 1)
                        state = "raw"
                        i = j
                elif ch in "([{":
                    stack.append((ch, i))
                elif ch in ")]}":
                    if not stack or stack[-1][0] != pairs[ch]:
                        raise AssertionError(f"{relative}: unmatched {ch} at {i}")
                    stack.pop()
            i += 1
        if stack:
            raise AssertionError(f"{relative}: unclosed delimiters {stack[-5:]}")


def main() -> int:
    require(
        "crates/nexus-intelligence/src/open_target.rs",
        "pub fn open_local_target_checked",
        "wait_timeout(Duration::from_millis(750))",
        "spawn_checked",
        "None => Ok(())",
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "target_open_generation",
        "open_local_target_with_system_checked",
        "overlay.opening_target = true",
        "empty_workspace_search_or_cursor_at_start",
        "input_cursor_byte(&input) == 0",
        "tab_active",
        "snapshot_has_meaningful_activity",
        "meaningful_background_activity && !this.tab_active",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        "348.0 + mascot_width",
        "272.0 + mascot_width",
        ".when(unread && !selected",
        "SshSessionOpenIntent",
        "SshTabPresence",
        "open_existing_ssh_tab",
        "connect_new_ssh_session",
        '"session ended"',
        "remote_browser_contains",
        "refresh_remote_browser(window, cx)",
        "default_infrastructure_workspace_root",
        "open-ssh-config-folder",
        "import-ssh-config",
        "refresh-project-workspaces",
        "delete-project-workspace",
        "parse::<std::net::IpAddr>()",
        ".justify_center()",
    )
    reject(
        "crates/nexus-ui/src/workspace.rs",
        '"Import SSH config"',
        '"Refresh"',
        ".when(false",
    )
    require(
        "crates/nexus-ssh/src/store.rs",
        "pub fn default_infrastructure_workspace_root",
    )
    require(
        "assets/mascot/nexus-mascot.toml",
        "frame_hold = 8",
    )
    check_toml()
    check_balanced_rust()
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/validate-iteration-28.py")],
        cwd=ROOT,
        check=True,
    )
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/static-validate.py")],
        cwd=ROOT,
        check=True,
    )
    print("Iteration 29 static validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
