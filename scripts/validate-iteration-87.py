#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 87."""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def check(name: str, condition: bool, detail: str = "") -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}" + (f" — {detail}" if detail else ""))
    else:
        FAILURES.append(name + (f": {detail}" if detail else ""))
        print(f"FAIL: {name}" + (f" — {detail}" if detail else ""))


context = read("crates/nexus-context/src/lib.rs")
ergo = read("crates/nexus-ergonomics/src/lib.rs")
pane = read("crates/nexus-ui/src/pane.rs")
sftp = read("crates/nexus-ssh/src/sftp.rs")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))

# Exact native compile blocker from it86compile.md: Option<&Path> cannot clone Path.
check(
    "context display-root conversion creates PathBuf instead of cloning unsized Path",
    "display_root\n                .map(Path::to_path_buf)" in context
    and "display_root\n                .cloned()" not in context,
)
check(
    "context redaction contract remains borrowed Path based",
    "display_root: Option<&Path>" in context
    and "workspace_root: Option<&Path>" in context,
)

# Exact new ergonomics Clippy inventory from target Rust 1.97.1.
check(
    "environment PATH cache complexity is named once",
    "type EnvironmentPathCatalog = Option<Vec<String>>;" in ergo
    and "type EnvironmentPathCacheMap = HashMap<String, EnvironmentPathCatalog>;" in ergo
    and "type EnvironmentPathCaches = Arc<RwLock<EnvironmentPathCacheMap>>;" in ergo
    and "environment_path_caches: EnvironmentPathCaches" in ergo
    and "caches: &EnvironmentPathCaches" in ergo,
)
check(
    "environment PATH refresh borrows digest instead of owning String",
    "pub fn refresh_environment_path_cache(&self, digest: &str, path: OsString)" in ergo
    and "caches.insert(digest.to_owned(), None);" in ergo
    and "if caches.contains_key(digest)" in ergo,
)
check(
    "pane passes environment digest as str without cloning",
    ".refresh_environment_path_cache(context.environment_digest.as_str(), path);" in pane
    and ".refresh_environment_path_cache(context.environment_digest.clone(), path);" not in pane,
)

# Exact SFTP unreadable-literal diagnostics.
for literal in ("0o170_000", "0o040_000", "0o100_000", "0o120_000"):
    check(f"SFTP readable octal literal {literal}", literal in sftp)
check(
    "old unreadable SFTP mode literals are absent",
    all(value not in sftp for value in ("0o170000", "0o040000", "0o100000", "0o120000")),
)

# Repository-wide audits for the same defect classes so the repair is not line-local.
rust_files = list((ROOT / "crates").rglob("*.rs")) + list((ROOT / "tools").rglob("*.rs"))
unreadable_octal: list[str] = []
for path in rust_files:
    text = path.read_text(encoding="utf-8")
    for match in re.finditer(r"(?<![A-Za-z0-9_])0o[0-7]{6,}(?![A-Za-z0-9_])", text):
        unreadable_octal.append(f"{path.relative_to(ROOT)}:{match.group(0)}")
check(
    "repository-wide long octal literals use separators",
    not unreadable_octal,
    ", ".join(unreadable_octal[:6]),
)

check(
    "no regression to the exact Option<&Path>.cloned compile pattern",
    "display_root\n                .cloned()" not in context,
)
check(
    "iteration 87 validator is wired before Cargo gates",
    "python3 scripts/validate-iteration-87.py" in check_sh,
)
check(
    "iteration metadata remains at or beyond candidate 87",
    project.get("iteration", 0) >= 87
    and project.get("candidate_path", "").endswith(f"iteration-{project.get('iteration')}-work"),
)

print(f"\nIteration 87 validation: {PASSED}/{PASSED + len(FAILURES)} passed")
if FAILURES:
    print("Failures:")
    for failure in FAILURES:
        print(f"- {failure}")
    sys.exit(1)
