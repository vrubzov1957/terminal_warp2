#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 83."""
from __future__ import annotations

import json
import sys
import tomllib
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


ai_manifest_text = read("crates/nexus-ai/Cargo.toml")
ai_source = read("crates/nexus-ai/src/lib.rs")
lock = tomllib.loads(read("Cargo.lock"))
root_manifest = tomllib.loads(read("Cargo.toml"))
static_validate = read("scripts/static-validate.py")
check_sh = read("scripts/check.sh")
project = json.loads(read(".llm/project.json"))
toolchain = tomllib.loads(read("rust-toolchain.toml"))

nexus_ai_lock = next(
    (package for package in lock.get("package", []) if package.get("name") == "nexus-ai" and package.get("source") is None),
    {},
)
lock_dependencies = {str(item).split(" ", 1)[0] for item in nexus_ai_lock.get("dependencies", [])}

# Exact target-Mac blocker from it82run.md: nexus-ai instrumentation used tracing::
# without declaring the direct dependency in the crate manifest.
check(
    "nexus-ai declares tracing as a direct workspace dependency",
    "tracing.workspace = true" in ai_manifest_text,
)
check(
    "Cargo.lock local nexus-ai package records tracing",
    "tracing" in lock_dependencies,
)
check(
    "the dependency repairs the namespace actually used by AI diagnostics",
    "tracing::info!(" in ai_source
    and "tracing::warn!(" in ai_source
    and "tracing::debug!(" in ai_source,
)

# Prevent another archive from passing dependency-free validation with the same
# class of manifest/lock defect.
check(
    "static validation catches direct tracing namespace use without a dependency",
    "def direct_namespace_dependencies()" in static_validate
    and '"tracing": "tracing"' in static_validate
    and "source uses {namespace}:: but Cargo dependency" in static_validate,
)
check(
    "static validation catches local manifest versus Cargo.lock dependency drift",
    "def local_package_lock_dependencies()" in static_validate
    and "missing dependency entries" in static_validate,
)
check(
    "both dependency guards run before source contract checks",
    static_validate.find("direct_namespace_dependencies()", static_validate.find("def main()"))
    < static_validate.find("rust_source_sanity()", static_validate.find("def main()"))
    and static_validate.find("local_package_lock_dependencies()", static_validate.find("def main()"))
    < static_validate.find("rust_source_sanity()", static_validate.find("def main()")),
)

# This compile-repair iteration intentionally does not solve transitive future
# compatibility warnings by forking crates or migrating the pinned UI stack.
check(
    "pinned Rust and GPUI baselines are not changed opportunistically",
    toolchain.get("toolchain", {}).get("channel") == "1.97.1"
    and root_manifest.get("workspace", {}).get("dependencies", {}).get("gpui") == "0.2.2",
)
check(
    "no crates-io patch override was introduced for transitive warning packages",
    "patch" not in root_manifest or "crates-io" not in root_manifest.get("patch", {}),
)

# Iteration wiring and traceability.
check(
    "iteration-83 validator runs before native Cargo gates",
    "python3 scripts/validate-iteration-83.py" in check_sh
    and check_sh.find("validate-iteration-83.py") < check_sh.find("cargo fmt --all"),
)
check(
    "iteration-83 metadata points at the tested iteration-82 candidate lineage",
    project.get("iteration", 0) >= 83
    and project.get("candidate_path", "").endswith(f"iteration-{project.get('iteration')}-work")
    and (
        "iteration-82-result.zip" in project.get("source", "")
        or project.get("iteration", 0) > 83
    ),
)
check(
    "iteration-83 compile preflight note is present",
    (ROOT / "docs/ITERATION_83_COMPILE_PREFLIGHT_2026-08-10.md").is_file(),
)
check(
    "iteration-83 report is registered in repository",
    (ROOT / "docs/iteration_reports/nexus-terminal-iteration-83-report.md").is_file(),
)

if FAILURES:
    print(f"\nIteration 83 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 83 validation passed: {PASSED}/{PASSED}")
