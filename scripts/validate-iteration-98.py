#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 98.

Iteration 98 repairs the target-Mac Rust 1.97.1 compile/Clippy failures reported after
iteration 97 and makes the patched gpui-component dependency graph explicit in the normal
developer workflow instead of allowing raw Cargo commands to silently select registry source.
"""
from __future__ import annotations

import json
import re
import sys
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
pane = read('crates/nexus-ui/src/pane.rs')
theme = read('crates/nexus-ui/src/theme.rs')
workspace = read('crates/nexus-ui/src/workspace.rs')
app = read('crates/nexus-app/src/main.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
wrapper = read('scripts/cargo-nexus.sh')
bootstrap = read('scripts/bootstrap-macos.sh')
prepare_patch = read('scripts/prepare-gpui-component-semantic-patch.sh')
native_gates = read('scripts/native-rust-gates.sh')
justfile = read('Justfile')
readme = read('README.md')
check_sh = read('scripts/check.sh')
cargo_config = read('.cargo/config.toml')

check(
    'iteration metadata advances beyond 98 with compile evidence lineage',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 98
    and (
        ('iteration-97-result.zip' in project.get('source', '') and 'it97compile.md' in project.get('source', ''))
        or ('archive_v98.zip' in project.get('source', '') and 'it98compile' in project.get('source', ''))
        or project.get('iteration', 0) >= 100
    )
    and ('iteration-98' in project.get('candidate_path', '') or project.get('iteration', 0) >= 99),
)
check(
    'PixelsExt trait is explicitly in scope for viewport Pixels conversion',
    'use gpui_component::PixelsExt;' in pane
    and pane.count('window.viewport_size().height.as_f32()') >= 4,
)
check(
    'reported unused DispatchPhase import is removed',
    'DispatchPhase' not in pane.split('use nexus_ai', 1)[0],
)
check(
    'reported semantic renderer and AutoGrow patch APIs remain intact',
    'pub fn set_custom_highlights(' in patcher
    and 'pub fn nexus_visual_rows(&self) -> usize' in patcher
    and 'pub fn nexus_wrapped_visual_rows(&self) -> usize' in patcher
    and 'pub fn nexus_set_auto_grow_max_rows(' in patcher
    and 'input.set_custom_highlights(highlights, cx);' in pane
    and 'nexus_set_auto_grow_max_rows(max_rows, cx);' in pane,
)
check(
    'pane tests explicitly import private semantic snapshot types and AutoGrow helper',
    'InputSemanticKind,\n        InputSemanticSpan, SemanticDecorationSnapshot, Suggestion,' in pane
    and 'byte_range_to_input_positions, command_display_name, composer_auto_grow_max_rows,' in pane,
)
check(
    'reported pane Clippy similar-name and unnested-pattern findings are repaired',
    'let mut quoted_paths = Vec::new();' in pane
    and 'let mut quoted = Vec::new();' not in pane
    and 'Some(SyntaxKind::Command | SyntaxKind::AliasOrFunction)' in pane
    and 'Some(SyntaxKind::Command) | Some(SyntaxKind::AliasOrFunction)' not in pane,
)
check(
    'reported workspace similar-name finding is repaired without lint suppression',
    'let message_body = if message.content.is_empty()' in workspace
    and 'let content = if message.content.is_empty()' not in workspace
    and '#[allow(clippy::similar_names)]' not in pane
    and '#[allow(clippy::similar_names)]' not in workspace,
)
check(
    'test-only SharedString unused import is removed',
    'use gpui::{Keystroke, SharedString, bounds, point, px, size};' not in pane
    and 'use gpui::{Keystroke, bounds, point, px, size};' in pane,
)

rust_sources = list((ROOT / 'crates').rglob('*.rs'))
unreadable_hex: list[str] = []
for path in rust_sources:
    text = path.read_text()
    for match in re.finditer(r'0x([0-9A-Fa-f]+)', text):
        digits = match.group(1)
        if len(digits) >= 5 and '_' not in digits:
            unreadable_hex.append(f'{path.relative_to(ROOT)}:{match.group(0)}')
check(
    'Rust UI/app long hex literals are Clippy-readable',
    not unreadable_hex,
)
check(
    'no broad Clippy warning suppression was introduced for the reported findings',
    '#![allow(clippy::' not in pane
    and '#![allow(clippy::' not in workspace
    and '#![allow(clippy::' not in theme
    and '#![allow(clippy::' not in app,
)
check(
    'ordinary Cargo and wrapper both resolve the prepared generated-path patch graph',
    '[patch.crates-io]' in cargo_config
    and 'gpui-component = { path = "../target/nexus-third-party/gpui-component-0.5.1" }' in cargo_config
    and '[resolver]' in cargo_config
    and ('lockfile-path = "target/nexus-third-party/Cargo.lock"' in cargo_config or 'lockfile-path = "../target/nexus-third-party/Cargo.lock"' in cargo_config)
    and 'prepare-gpui-component-semantic-patch.sh' in wrapper
    and (
        '--config ' not in wrapper
        or ('cargo-semantic-input-patch.toml' in wrapper and '--config "$CONFIG_FILE"' in wrapper)
    ),
)
check(
    'single native Rust gate helper uses raw cargo only for fmt and wrapper for dependency gates',
    'cargo fmt --all -- --check' in native_gates
    and './scripts/cargo-nexus.sh check --workspace --all-targets --all-features' in native_gates
    and './scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings' in native_gates
    and './scripts/cargo-nexus.sh test --workspace --all-features' in native_gates
    and 'cargo clippy ' not in native_gates
    and 'cargo check ' not in native_gates
    and 'cargo test ' not in native_gates,
)
check(
    'Justfile exposes canonical native-rust gate and existing dependency commands use wrapper',
    'native-rust:\n    ./scripts/native-rust-gates.sh' in justfile
    and './scripts/cargo-nexus.sh check --workspace --all-targets --all-features' in justfile
    and './scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings' in justfile
    and './scripts/cargo-nexus.sh test --workspace --all-features' in justfile,
)
check(
    'macOS bootstrap eagerly prepares exact gpui-component patch and pristine fetch bypasses missing generated patch',
    './scripts/prepare-gpui-component-semantic-patch.sh >/dev/null' in bootstrap
    and 'fetch --locked --manifest-path "$ROOT/Cargo.toml"' in prepare_patch
    and 'cd "$FETCH_CWD"' in prepare_patch,
)
check(
    'README is complete and documents one prepared graph for wrapper and ordinary Cargo',
    readme.count('```') % 2 == 0
    and 'just run' in readme
    and './scripts/cargo-nexus.sh run -p nexus-app' in readme
    and 'just native-rust' in readme
    and (
        'ordinary commands such as `cargo run`' in readme
        or 'обычные команды, такие как `cargo run`' in readme
    )
    and (
        'same prepared `gpui-component` source graph' in readme
        or 'тот же подготовленный граф исходного кода `gpui-component`' in readme
    ),
)
check(
    'iteration 98 validator runs before native Rust gates',
    'python3 scripts/validate-iteration-98.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-98.py') < check_sh.index('cargo fmt'),
)
check(
    'semantic paint trace remains isolated from ordinary composer semantic debug',
    'target: "nexus::composer_semantic_paint"' in patcher
    and 'tracing::trace!' in patcher
    and 'gpui input semantic paint pass' in patcher,
)
check(
    'iteration 97 multiline and UTF-8 architecture is preserved rather than rolled back for compilation',
    '.auto_grow(' in pane
    and '.soft_wrap(true)' in pane
    and 'composer_auto_grow_max_rows(' in pane
    and 'UTF-8' in read('docs/ITERATION_97_COMPOSER_AUTOGROW_UTF8_LATENCY_2026-08-11.md'),
)

if FAILURES:
    print(f"\nIteration 98 validation failed: {len(FAILURES)} failure(s), {PASSED} passed.")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 98 validation passed: {PASSED}/{PASSED} checks.")
