#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 100.

Iteration 100 restores shell-style history browsing on top of the native soft-wrapped AutoGrow
composer. History browsing is an explicit state machine, while normal vertical movement remains
owned by gpui-component and AutoGrow must shrink as symmetrically as it grows.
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
    for i in range(start, len(source)):
        if source[i] == "{":
            depth += 1
        elif source[i] == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    return ""


project = json.loads(read('.llm/project.json'))
pane = read('crates/nexus-ui/src/pane.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
prepare = read('scripts/prepare-gpui-component-semantic-patch.sh')
check_sh = read('scripts/check.sh')

navigate = function_body(pane, 'navigate_prompt_history')
change_handler_region = pane[pane.find('fn subscribe_composer'):pane.find('fn subscribe_composer') + 9000]
vertical_route = function_body(pane, 'composer_vertical_route')
key_handler = function_body(pane, 'handle_composer_key_down')
mouse_render = function_body(pane, 'render_composer')
set_with_cursor = function_body(pane, 'set_input_value_with_cursor')

check(
    'iteration metadata uses archive_v99 as authoritative iteration-100 source',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 100
    and ('archive_v99.zip' in project.get('source', '') or 'nexus-terminal-iteration-101-result.zip' in project.get('source', '') or 'nexus-terminal-iteration-102-result.zip' in project.get('source', '')
        or 'nexus-terminal-iteration-104-result.zip' in project.get('source', ''))
    and ('iteration-100' in project.get('candidate_path', '') or project.get('iteration', 0) >= 101),
)
check(
    'history browsing is an explicit Editing/Browsing state machine',
    'enum PromptHistoryNavigation' in pane
    and 'Editing,' in pane
    and 'Browsing {' in pane
    and 'values: Vec<String>' in pane
    and 'index: usize' in pane
    and 'draft: String' in pane
    and 'draft_cursor_byte: usize' in pane
    and 'prompt_history_index' not in pane
    and 'prompt_history_draft:' not in pane,
)
check(
    'first Up freezes exact draft and UTF-8 cursor before building prefix matches',
    'input_cursor_byte(&input)' in navigate
    and 'prompt_history_matches(' in navigate
    and 'draft: current' in navigate
    and 'draft_cursor_byte: cursor_byte' in navigate,
)
check(
    'browsing Up/Down steps candidates and Down past newest restores frozen draft',
    'fn step(&mut self, older: bool) -> PromptHistoryStep' in pane
    and 'PromptHistoryStep::Preview' in pane
    and 'PromptHistoryStep::RestoreDraft' in pane
    and 'else if index == 0' in pane
    and '*self = Self::Editing;' in pane,
)
check(
    'history preview replacement preserves a requested cursor byte',
    'set_input_value_with_cursor(input, value, cursor_byte, window, cx);' in pane
    and 'PromptHistoryStep::RestoreDraft { value, cursor_byte }' in navigate,
)
check(
    'Right accepts history preview and the next Up starts a new prefix search',
    'accept_prompt_history_preview()' in key_handler
    and 'cx.stop_propagation();' in key_handler
    and 'self.prompt_history_navigation = PromptHistoryNavigation::Editing;' in function_body(pane, 'accept_prompt_history_preview'),
)
check(
    'Left and mouse leave browsing while keeping preview editable for native caret placement',
    'edit_prompt_history_preview()' in key_handler
    and 'Do not stop propagation' in function_body(pane, 'capture_input_move_left')
    and 'edit_prompt_history_preview()' in mouse_render
    and 'before InputState places the cursor' in mouse_render,
)
check(
    'Escape cancels preview and restores original draft plus cursor',
    'cancel_prompt_history_preview(window, cx)' in key_handler
    and 'cancel_and_restore()' in function_body(pane, 'cancel_prompt_history_preview')
    and 'apply_prompt_history_value(&draft, cursor_byte' in function_body(pane, 'cancel_prompt_history_preview'),
)
check(
    'real typing exits history browsing while programmatic preview changes do not',
    'let programmatic_change = this.programmatic_history_change;' in change_handler_region
    and 'this.programmatic_history_change = false;' in change_handler_region
    and 'this.reset_prompt_history_navigation();' in change_handler_region,
)
check(
    'history boundary uses exact soft-wrapped caret row and does not steal selected text',
    'pub fn nexus_cursor_visual_row(&self) -> usize' in patcher
    and '.offset_to_display_point(self.cursor().min(self.text.len()))' in patcher
    and 'pub fn nexus_has_selection(&self) -> bool' in patcher
    and 'input.nexus_cursor_visual_row() == 0 && !input.nexus_has_selection()' in pane,
)
check(
    'editing owns multiline Up/Down except top-row Up; browsing owns both arrows on every row',
    'if history_browsing' in vertical_route
    and '"up" => ComposerVerticalRoute::OlderHistory' in vertical_route
    and '"down" => ComposerVerticalRoute::NewerHistory' in vertical_route
    and '"up" if cursor_visual_row == 0 => ComposerVerticalRoute::OlderHistory' in vertical_route
    and 'ComposerVerticalRoute::Editor' in vertical_route,
)
check(
    'AutoGrow host geometry derives current visible rows from the wrapped buffer',
    'pub fn nexus_visual_rows(&self) -> usize' in patcher
    and 'if self.mode.is_auto_grow()' in patcher
    and '.text_wrapper' in patcher
    and '.clamp(self.mode.min_rows(), self.mode.max_rows())' in patcher,
)
check(
    'AutoGrow has an idempotent shrink/grow reconciliation seam',
    'pub fn nexus_reconcile_auto_grow_rows(&mut self, cx: &mut Context<Self>)' in patcher
    and 'let before = self.mode.rows();' in patcher
    and 'self.mode.update_auto_grow(&self.text_wrapper);' in patcher
    and 'if self.mode.rows() != before' in patcher,
)
check(
    'every composer Change reconciles native AutoGrow before host geometry reads it',
    'input.nexus_reconcile_auto_grow_rows(cx)' in change_handler_region,
)
check(
    'programmatic value changes also reconcile AutoGrow and restore cursor on a UTF-8 boundary',
    'input.nexus_reconcile_auto_grow_rows(cx);' in set_with_cursor
    and 'floor_char_boundary(value, cursor_byte.min(value.len()))' in set_with_cursor
    and 'byte_offset_to_input_position(value, cursor_byte)' in set_with_cursor,
)
check(
    'half-window cap and native internal overflow scrolling remain intact',
    'viewport_height.max(0.0) * 0.5' in pane
    and 'nexus_set_auto_grow_max_rows(max_rows, cx)' in pane
    and 'wrapped_visual_rows > visual_rows' in pane
    and '.overflow_hidden()' in pane
    and 'Input::new(&self.composer)' in pane,
)
check(
    'regressions cover multiline browsing, draft restoration and UTF-8 cursor restoration',
    'history_navigation_browses_multiline_candidates_and_restores_draft_cursor' in pane
    and 'history_navigation_escape_restores_original_utf8_cursor' in pane
    and 'composer_vertical_navigation_uses_visual_boundary_only_to_enter_history' in pane
    and 'ArrowLeft' in pane,
)
check(
    'generated gpui-component cache invalidates when the iteration-100 seam changes',
    'PATCH_FINGERPRINT=' in prepare
    and 'EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"' in prepare,
)
check(
    'iteration-100 contract runs before native Cargo gates',
    'python3 scripts/validate-iteration-100.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-100.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 100 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 100 validation passed: {PASSED}/{PASSED}")
