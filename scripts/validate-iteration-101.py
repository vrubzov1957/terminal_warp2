#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 101.

Iteration 101 rebases on the user-supplied archive_v99 snapshot, fixes composer baseline alignment,
decodes zsh metafied history before UTF-8, restores semantic custom ranges in native AutoGrow, and
removes duplicate semantic publications on the history/clear/newline hot paths.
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


def function_body(source: str, name: str) -> str:
    marker = re.search(rf"\bfn\s+{re.escape(name)}\b", source)
    if not marker:
        return ""
    start = source.find("{", marker.end())
    if start < 0:
        return ""
    depth = 0
    for index in range(start, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    return ""


project = json.loads(read('.llm/project.json'))
pane = read('crates/nexus-ui/src/pane.rs')
history = read('crates/nexus-intelligence/src/shell_history.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
prepare = read('scripts/prepare-gpui-component-semantic-patch.sh')
check_sh = read('scripts/check.sh')
cargo_config = read('.cargo/config.toml')

render = function_body(pane, 'render_composer')
clear_prompt = function_body(pane, 'clear_prompt_input')
apply_history = function_body(pane, 'apply_prompt_history_value')
insert_newline = function_body(pane, 'insert_composer_newline')
refresh_semantics = function_body(pane, 'refresh_editor_semantics')

check(
    'iteration 101 metadata uses supplied archive_v99 plus it100 runtime evidence',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 101
    and (
        (
            'archive_v99.zip' in project.get('source', '')
            and 'it100run.md' in project.get('source', '')
            and 'curresnt-100-1.png' in project.get('source', '')
        )
        or 'nexus-terminal-iteration-101-result.zip' in project.get('source', '')
        or 'nexus-terminal-iteration-102-result.zip' in project.get('source', '')
        or 'nexus-terminal-iteration-104-result.zip' in project.get('source', '')
    )
    and f"iteration-{project.get('iteration')}-work" in project.get('candidate_path', ''),
)
check(
    'shell history is parsed from bytes before any UTF-8 conversion',
    'pub fn parse_shell_history_bytes(' in history
    and 'fs::read(&path)' in history
    and 'parse_shell_history_bytes(source, &path, &contents)' in history
    and 'String::from_utf8_lossy(&contents)' not in history,
)
check(
    'zsh metafied history is unmetafied with exact Meta XOR semantics before UTF-8',
    'const ZSH_META_BYTE: u8 = 0x83;' in history
    and 'if byte == ZSH_META_BYTE' in history
    and 'decoded.push(escaped ^ 0x20);' in history
    and 'String::from_utf8(unmetafied)' in history,
)
check(
    'observed Cyrillic corruption has byte-exact zsh regression coverage',
    'decodes_zsh_metafied_cyrillic_before_utf8' in history
    and '0xD0, ZSH_META_BYTE, 0xB2' in history
    and 'Валом/subtitles/' in history
    and "contains('�')" in history,
)
check(
    'observed soft-sign corruption also has a byte-exact regression',
    'decodes_zsh_metafied_soft_sign_without_replacement_character' in history
    and '0xD1, ZSH_META_BYTE, 0xAC' in history
    and '"ь"' in history,
)
check(
    'bash history keeps valid UTF-8 exact and refuses to invent replacement characters',
    'parse_bash_history_bytes' in history
    and 'std::str::from_utf8(raw).ok()?' in history
    and 'skips_invalid_bash_record_without_corrupting_valid_utf8_neighbors' in history
    and 'String::from_utf8_lossy' not in history,
)
check(
    'remote SSH history uses the same source-aware byte parser',
    '(".bash_history", ShellHistorySource::Bash)' in pane
    and '(".zsh_history", ShellHistorySource::Zsh)' in pane
    and 'parse_shell_history_bytes(source, Path::new(path), &bytes)' in pane
    and 'parse_remote_shell_history' not in pane,
)
check(
    'custom HISTFILE source follows active zsh/bash shell before filename fallback',
    'history_source_for_histfile(&path, shell.as_deref())' in history
    and 'shell_name == "zsh"' in history
    and 'shell_name == "bash"' in history
    and 'histfile_source_prefers_active_shell_over_custom_filename' in history,
)
check(
    'single-row Input is content-sized instead of filling the full editor surface',
    'let input_content_height = composer_input_content_height(' in render
    and '.h(px(input_content_height))' in render
    and 'Input::new(&self.composer)' in render,
)
check(
    'single-row content is centered by the existing editor flex owner',
    '.items_center()' in render
    and '.h(px(metrics.editor_height - 2.0))' in render
    and 'composer_input_is_content_sized_for_centered_single_row_baseline' in pane,
)
check(
    'ghost suggestion is restricted to a real single visual row',
    'editor_line_count == 1 && visual_rows == 1' in render,
)
check(
    'semantic custom ranges are mode-independent in patched highlight_lines',
    'host semantic foreground ranges are mode' in patcher
    and (
        '_ => return (!custom_styles.is_empty()).then_some(custom_styles)' in patcher
        or ('complete_styles' in patcher and 'HighlightStyle::default()' in patcher)
    )
    and 'visible_byte_range.start' in patcher
    and 'visible_byte_range.end' in patcher,
)
check(
    'CodeEditor syntax remains merge-compatible while AutoGrow avoids an extra combine pass',
    'InputMode::CodeEditor {' in patcher
    and 'gpui::combine_highlights(custom_styles, styles)' in patcher
    and 'AutoGrow/TextArea have no syntax/diagnostic layer' in patcher,
)
check(
    'semantic setter remains idempotent and notifies only on changed ranges',
    'if self.custom_highlights == normalized' in patcher
    and 'self.custom_highlights = normalized;' in patcher
    and 'cx.notify();' in patcher,
)
check(
    'per-frame semantic paint logging remains opt-in TRACE only',
    'target: "nexus::composer_semantic_paint"' in patcher
    and 'tracing::trace!' in patcher
    and 'gpui input semantic paint pass' in patcher,
)
check(
    'renderer still receives the established command subcommand path semantic roles',
    'semantic_input_spans(' in refresh_semantics
    and 'semantic_input_highlights(&spans)' in refresh_semantics
    and 'input.set_custom_highlights(highlights, cx);' in refresh_semantics
    and 'InputSemanticKind::ExistingPath' in pane,
)
check(
    'history preview mutation has one semantic snapshot owner',
    'set_input_value_with_cursor(input, value, cursor_byte, window, cx);' in apply_history
    and (
        ('self.update_editor_snapshot(window, cx);' not in apply_history and 'InputEvent::Change' in apply_history)
        or (
            'self.update_editor_snapshot(window, cx);' in apply_history
            and 'skips semantic publication for this marked programmatic transition' in apply_history
        )
    ),
)
check(
    'prompt clear no longer publishes a duplicate empty semantic generation',
    'set_input_value(input, "", window, cx)' in clear_prompt
    and 'self.update_editor_snapshot(window, cx);' not in clear_prompt
    and 'self.refresh_editor_semantics(window, cx);' not in clear_prompt,
)
check(
    'Shift Enter newline no longer publishes a duplicate semantic generation',
    'input.insert("\\n", window, cx)' in insert_newline
    and 'self.update_editor_snapshot(window, cx);' not in insert_newline
    and 'InputEvent::Change owns AutoGrow reconciliation' in insert_newline,
)
check(
    'history/AutoGrow state-machine invariants from the prior task are preserved on archive_v99',
    'enum PromptHistoryNavigation' in pane
    and 'PromptHistoryNavigation::Browsing' in pane
    and 'nexus_cursor_visual_row()' in pane
    and 'nexus_reconcile_auto_grow_rows(cx)' in pane
    and 'nexus_reconcile_auto_grow_rows' in patcher,
)
check(
    'AutoGrow visible rows derive from wrapped truth so clear can shrink back to one',
    'if self.mode.is_auto_grow()' in patcher
    and '.text_wrapper' in patcher
    and '.clamp(self.mode.min_rows(), self.mode.max_rows())' in patcher,
)
check(
    'half-window cap and native internal scrolling stay intact',
    'viewport_height.max(0.0) * 0.5' in pane
    and 'nexus_set_auto_grow_max_rows(max_rows, cx)' in pane
    and 'wrapped_visual_rows > visual_rows' in pane,
)
check(
    'prepared gpui dependency invalidates when this renderer patch changes',
    'PATCH_FINGERPRINT=' in prepare
    and 'EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"' in prepare,
)
check(
    'ordinary Cargo and wrapper retain the exact prepared gpui-component graph',
    '[patch.crates-io]' in cargo_config
    and 'gpui-component = { path = "../target/nexus-third-party/gpui-component-0.5.1" }' in cargo_config
    and 'lockfile-path = "target/nexus-third-party/Cargo.lock"' in cargo_config,
)
check(
    'iteration 101 contract runs before native Cargo gates',
    'python3 scripts/validate-iteration-101.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-101.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 101 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 101 validation passed: {PASSED}/{PASSED}")
