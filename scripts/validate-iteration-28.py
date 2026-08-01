#!/usr/bin/env python3
"""Static iteration-28 acceptance checks for environments without Rust/macOS."""

from __future__ import annotations

import hashlib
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
    # Not a Rust parser. It catches accidental unmatched delimiters while cargo is
    # unavailable; strings/comments are skipped conservatively.
    for relative in [
        "crates/nexus-activity/src/lib.rs",
        "crates/nexus-intelligence/src/open_target.rs",
        "crates/nexus-ssh/src/openssh.rs",
        "crates/nexus-ssh/src/service.rs",
        "crates/nexus-ui/src/pane.rs",
        "crates/nexus-ui/src/workspace.rs",
    ]:
        text = read(relative)
        stack: list[tuple[str, int]] = []
        pairs = {')': '(', ']': '[', '}': '{'}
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
                elif ch == "'":
                    # Lifetimes are followed by identifiers; only treat obvious
                    # quoted character literals as char state.
                    if i + 2 < len(text) and text[i + 2] == "'":
                        state = "char"
                elif ch == "r" and nxt in {'"', '#'}:
                    j = i + 1
                    while j < len(text) and text[j] == '#':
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


def check_lock_edges() -> None:
    lock = read("Cargo.lock")
    activity = lock[lock.index('name = "nexus-activity"'):]
    activity = activity[: activity.index("[[package]]", 10)]
    for dep in ["directories", "serde_json", "tempfile", "thiserror 2.0.19"]:
        if f'"{dep}"' not in activity:
            raise AssertionError(f"Cargo.lock nexus-activity missing {dep}")
    ui = lock[lock.index('name = "nexus-ui"'):]
    ui = ui[: ui.index("[[package]]", 10)]
    if '"nexus-activity"' not in ui:
        raise AssertionError("Cargo.lock nexus-ui missing nexus-activity")


def main() -> int:
    require(
        "crates/nexus-intelligence/src/open_target.rs",
        "pub fn open_local_target",
        "/Applications/Zed.app/Contents/MacOS/cli",
        "/usr/bin/open",
    )
    require(
        "crates/nexus-ui/src/pane.rs",
        "empty_workspace_search",
        "open_target_local",
        "Esc or empty Backspace returns to Shell",
        "SessionBootstrapPhase::Dormant",
        "persistence_generation",
    )
    require(
        "crates/nexus-activity/src/lib.rs",
        "SessionTopologyStore",
        "open-sessions.json",
        "fs::rename(&temporary, path)",
        "0o600",
        "MAX_TOPOLOGY_FILE_BYTES",
    )
    require(
        "crates/nexus-ui/src/workspace.rs",
        "activate_persisted_tab",
        "persisted_workspace_state",
        "toggle-ssh-search",
        "toggle-project-workspace-search",
        "+ SSH Server",
        "+ Workspace",
        "System prompt · optional",
        "queue_dropped_uploads",
    )
    reject("crates/nexus-ui/src/workspace.rs", "ai_setup_open")
    require(
        "crates/nexus-ssh/src/service.rs",
        "local_file_stamp",
        "local_file_fingerprint",
        "RemoteEditState::Uploading",
        "missing_polls",
    )
    require(
        "crates/nexus-ssh/src/openssh.rs",
        "pub fn poll_connections",
        "OpenSSH master is no longer reachable",
    )
    require(
        "crates/nexus-domain/src/config.rs",
        "pub system_prompt: String",
        "take(16_384)",
    )
    require(
        "crates/nexus-ai/src/lib.rs",
        "User-configured agent preset instructions",
        "&config.system_prompt",
    )
    check_toml()
    check_balanced_rust()
    check_lock_edges()
    subprocess.run(
        [sys.executable, str(ROOT / "scripts/static-validate.py")],
        cwd=ROOT,
        check=True,
    )
    digest = hashlib.sha256(read("crates/nexus-ui/src/workspace.rs").encode()).hexdigest()[:12]
    print(f"Iteration 28 static validation passed; workspace.rs {digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
