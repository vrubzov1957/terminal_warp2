#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 99."""
from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0


def read(path: str) -> str:
    return (ROOT / path).read_text()


def check(name: str, condition: bool) -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {name}")
    else:
        FAILURES.append(name)
        print(f"FAIL: {name}")


project = json.loads(read('.llm/project.json'))
cargo_config = read('.cargo/config.toml')
wrapper = read('scripts/cargo-nexus.sh')
prepare = read('scripts/prepare-gpui-component-semantic-patch.sh')
verify_sh = read('scripts/verify-gpui-component-resolution.sh')
verify_py = read('scripts/verify-gpui-component-resolution.py')
pane = read('crates/nexus-ui/src/pane.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
bootstrap = read('scripts/bootstrap-macos.sh')
native = read('scripts/native-rust-gates.sh')
justfile = read('Justfile')
check_sh = read('scripts/check.sh')
run_dev = read('scripts/run-dev.sh')

check(
    'iteration 99 metadata uses archive_v98 plus it98 compile evidence',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 99
    and (('archive_v98.zip' in project.get('source', '') and 'it98compile' in project.get('source', '')) or project.get('iteration', 0) >= 100)
    and ('iteration-99' in project.get('candidate_path', '') or project.get('iteration', 0) >= 100),
)
check(
    'raw Cargo graph has checked-in exact gpui-component path patch',
    '[patch.crates-io]' in cargo_config
    and 'gpui-component = { path = "../target/nexus-third-party/gpui-component-0.5.1" }' in cargo_config
    and '[resolver]' in cargo_config
    and ('lockfile-path = "target/nexus-third-party/Cargo.lock"' in cargo_config or 'lockfile-path = "../target/nexus-third-party/Cargo.lock"' in cargo_config),
)
check(
    'wrapper independently supplies explicit absolute-path patch config',
    'cargo-semantic-input-patch.toml' in wrapper
    and '[patch.crates-io]' in wrapper
    and 'gpui-component = { path = "${PATCHED_SOURCE}" }' in wrapper
    and 'lockfile-path = "${PATCH_LOCKFILE}"' in wrapper
    and 'exec "$REAL_CARGO" --config "$CONFIG_FILE" "$@"' in wrapper,
)
check(
    'wrapper validates materialized source and lock before Cargo',
    'EXPECTED_SOURCE="$CONFIG_DIR/gpui-component-0.5.1"' in wrapper
    and 'if [[ "$PATCHED_SOURCE" != "$EXPECTED_SOURCE" ]]' in wrapper
    and 'if [[ ! -f "$PATCH_LOCKFILE" ]]' in wrapper,
)
check(
    'prepare remains exact-version repo-local and patcher-fingerprint invalidated',
    'gpui-component-0.5.1' in prepare
    and 'target/nexus-third-party' in prepare
    and 'PATCH_FINGERPRINT=' in prepare
    and 'EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"' in prepare
    and 'cp -R "$SOURCE" "$DEST"' in prepare,
)
check(
    'metadata verifier requires the one expected local gpui-component package',
    'package.get("name") == "gpui-component"' in verify_py
    and 'package.get("version") == "0.5.1"' in verify_py
    and 'manifest != expected / "Cargo.toml"' in verify_py
    and 'package.get("source") is not None' in verify_py,
)
check(
    'resolution preflight verifies both raw Cargo and wrapper graphs',
    '"$REAL_CARGO" metadata --format-version 1' in verify_sh
    and '"$ROOT/scripts/cargo-nexus.sh" metadata --format-version 1' in verify_sh
    and verify_sh.count('verify-gpui-component-resolution.py') == 2,
)
check(
    'bootstrap and native gates fail fast on dependency graph mismatch',
    './scripts/verify-gpui-component-resolution.sh' in bootstrap
    and './scripts/verify-gpui-component-resolution.sh' in native,
)
check(
    'Justfile exposes explicit dependency graph verification',
    'verify-gpui-patch:\n    ./scripts/verify-gpui-component-resolution.sh' in justfile,
)
check(
    'semantic and AutoGrow extension API is preserved in production calls',
    'input.set_custom_highlights(highlights, cx);' in pane
    and 'input.nexus_wrapped_visual_rows().max(1)' in pane
    and 'input.nexus_set_auto_grow_max_rows(max_rows, cx);' in pane,
)
check(
    'patcher still defines every extension method reported missing by target compile',
    'pub fn set_custom_highlights(' in patcher
    and 'pub fn nexus_visual_rows(&self) -> usize' in patcher
    and 'pub fn nexus_wrapped_visual_rows(&self) -> usize' in patcher
    and 'pub fn nexus_set_auto_grow_max_rows(' in patcher,
)
check(
    'no fake compatibility trait or no-op shim was added in nexus-ui',
    'trait NexusInputStateExt' not in pane
    and 'fn set_custom_highlights(&mut self' not in pane
    and 'fn nexus_wrapped_visual_rows(&self)' not in pane,
)
check(
    'run-dev remains on canonical wrapper path',
    'exec "$ROOT/scripts/cargo-nexus.sh" run -p nexus-app' in run_dev,
)
check(
    'native check clippy test all use canonical wrapper',
    './scripts/cargo-nexus.sh check --workspace --all-targets --all-features' in native
    and './scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings' in native
    and './scripts/cargo-nexus.sh test --workspace --all-features' in native,
)
check(
    'iteration 99 validator is wired before native Cargo gates',
    'python3 scripts/validate-iteration-99.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-99.py') < check_sh.index('cargo fmt'),
)
check(
    'target-local lockfile reuse remains keyed to repository Cargo.lock',
    'PATCH_LOCKFILE="$DEST_ROOT/Cargo.lock"' in prepare
    and 'LOCK_STAMP="$DEST_ROOT/.nexus-base-lock-sha256"' in prepare
    and 'BASE_LOCK_SHA=' in prepare
    and 'cp "$ROOT/Cargo.lock" "$PATCH_LOCKFILE"' in prepare,
)
check(
    'semantic paint diagnostics stay opt-in TRACE',
    'target: "nexus::composer_semantic_paint"' in patcher
    and 'tracing::trace!' in patcher
    and 'tracing::debug!' in patcher,
)
check(
    'source patch stays registry-cache safe',
    'cp -R "$SOURCE" "$DEST"' in prepare
    and 'chmod -R u+w "$DEST"' in prepare
    and 'patch-gpui-component-semantic-input.py" "$DEST"' in prepare,
)

if FAILURES:
    print(f"\nIteration 99 validation failed: {len(FAILURES)} failure(s), {PASSED} passed.")
    for failure in FAILURES:
        print(f" - {failure}")
    raise SystemExit(1)
print(f"\nIteration 99 validation passed: {PASSED}/{PASSED}")
