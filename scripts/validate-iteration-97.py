#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 97.

Iteration 97 keeps the now-correct semantic coloring while removing remaining input hot-path
waste, restores a native soft-wrap-aware growing composer capped at half the window, and freezes
UTF-8 byte preservation across command preparation, PTY transport and SQLite history.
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
prepare_patch = read('scripts/prepare-gpui-component-semantic-patch.sh')
run_dev = read('scripts/run-dev.sh')
check_sh = read('scripts/check.sh')
domain_command = read('crates/nexus-domain/src/command.rs')
session = read('crates/nexus-session/src/session.rs')
history = read('crates/nexus-history/src/lib.rs')
projection = read('crates/nexus-terminal/src/projection.rs')
request_path = function_body(pane, 'request_path_validation')
refresh = function_body(pane, 'refresh_editor_semantics')
vertical_route = function_body(pane, 'composer_vertical_route')

check(
    'iteration metadata advances to 97 from iteration-96 lineage',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 97
    and ('iteration-96-result.zip' in project.get('source', '') or 'archive_v98.zip' in project.get('source', '') or 'archive_v99.zip' in project.get('source', '') or 'nexus-terminal-iteration-101-result.zip' in project.get('source', '') or 'nexus-terminal-iteration-102-result.zip' in project.get('source', '') or 'nexus-terminal-iteration-104-result.zip' in project.get('source', ''))
    and ('iteration-97' in project.get('candidate_path', '') or 'iteration-98' in project.get('candidate_path', '') or 'iteration-99' in project.get('candidate_path', '') or project.get('iteration', 0) >= 100),
)
check(
    'composer lifetime uses native AutoGrow rather than fixed CodeEditor rows',
    '.auto_grow(' in pane and 'composer_auto_grow_max_rows(' in pane
    and '.soft_wrap(true)' in pane
    and '.code_editor("text")' not in pane
    and 'COMPOSER_MAX_ROWS' not in pane
    and 'explicit_editor_rows' not in pane,
)
check(
    'patched InputState exposes its native visual-row count for host geometry only',
    'pub fn nexus_visual_rows(&self) -> usize' in patcher
    and 'self.mode.rows()' in patcher
    and 'pub fn nexus_wrapped_visual_rows(&self) -> usize' in patcher
    and 'pub fn nexus_set_auto_grow_max_rows(' in patcher
    and 'self.mode.update_auto_grow(&self.text_wrapper);' in patcher
    and 'self.composer.read(cx).nexus_visual_rows().max(1)' in pane,
)
check(
    'composer geometry grows with visual rows and caps complete composer at half viewport',
    'fn composer_height_limit(viewport_height: f32)' in pane
    and 'viewport_height.max(0.0) * 0.5' in pane
    and 'composer_auto_grow_max_rows(' in pane
    and 'sync_composer_auto_grow_limit' in pane
    and 'observe_window_bounds' in pane
    and 'composer_visible_metrics(' in pane
    and '.max_h(px(composer_height_limit(' in pane
    and 'window.viewport_size().height.as_f32(),' in pane
    and 'composer capped at 50% of window' in pane,
)
check(
    'old wheel suppression is removed so capped native input owns internal scrolling',
    'editor_line_count <= COMPOSER_MAX_ROWS' not in pane
    and '.overflow_hidden()' in pane
    and 'Input::new(&self.composer)' in pane
    and '.h_full()' in pane,
)
check(
    'soft-wrapped visual multiline retains native up/down cursor routing',
    (
        ('if visual_rows > 1' in vertical_route
         and 'return ComposerVerticalRoute::Editor;' in vertical_route)
        or (project.get('iteration', 0) >= 100
            and 'cursor_visual_row == 0' in vertical_route
            and 'history_browsing' in vertical_route
            and 'nexus_cursor_visual_row()' in pane
            and 'PromptHistoryNavigation::Browsing' in pane)
    )
    and 'input.nexus_wrapped_visual_rows().max(1)' in function_body(pane, 'handle_composer_key_down'),
)
check(
    'path validation has a short exact-token generation-safe reuse cache',
    'struct PathValidationCache' in pane
    and 'tokens: Vec<PathToken>' in pane
    and 'PATH_VALIDATION_CACHE_TTL' in pane
    and 'cache.reusable_for(&tokens)' in request_path
    and 'trace_semantic_classification("path-cache")' in request_path
    and 'PathValidationState::TimedOut | PathValidationState::Unknown' in pane,
)
check(
    'unchanged cached paths bypass a second async validation request and stale decorations clear',
    request_path.index('cache.reusable_for(&tokens)') < request_path.index('PathValidationRequest {')
    and 'self.path_validation_cache = None;' in request_path
    and 'generation == this.controller.editor_generation' in request_path,
)
check(
    'patched dependency cache invalidates when Nexus patch implementation changes',
    'PATCH_FINGERPRINT=' in prepare_patch
    and 'EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"' in prepare_patch,
)
check(
    'per-frame paint is isolated on a dedicated TRACE-only tracing target',
    'target: "nexus::composer_semantic_paint"' in patcher
    and 'gpui input semantic paint pass' in patcher
    and 'gpui input semantic paint range' in patcher
    and 'nexus::composer_semantic_paint=trace' in run_dev
    and 'nexus::composer_semantics=debug' in run_dev,
)
for message in ('gpui input semantic paint pass', 'gpui input semantic paint range'):
    idx = patcher.find(message)
    prefix = patcher[max(0, idx - 500):idx] if idx >= 0 else ''
    check(
        f'{message} remains TRACE-only',
        idx >= 0 and prefix.rfind('tracing::trace!(') > prefix.rfind('tracing::debug!('),
    )
check(
    'command preparation has exact UTF-8 regression coverage',
    'prepared_command_preserves_utf8_payload_byte_for_byte' in domain_command
    and '/Desktop/subtitles/' in domain_command
    and 'raw.as_bytes()' in domain_command,
)
check(
    'PTY submission has exact UTF-8 byte regression coverage',
    'submission_transport_preserves_utf8_bytes' in session
    and 'command.as_bytes()' in session
    and 'encode_command(command, false, false)' in session
    and 'encode_command(&format!("{command}\\necho готово"), true, false)' in session,
)
check(
    'semantic block projection preserves the same UTF-8 command string',
    'submitted_block_preserves_utf8_command_exactly' in projection
    and '/Desktop/subtitles/' in projection
    and 'assert_eq!(block.command.as_bytes(), raw.as_bytes());' in projection,
)
check(
    'SQLite history has exact UTF-8 round-trip regression coverage',
    'sqlite_history_round_trip_preserves_utf8_command_exactly' in history
    and 'assert_eq!(entries[0].command, command);' in history
    and 'assert_eq!(entries[0].command.as_bytes(), command.as_bytes());' in history,
)
check(
    'production command path remains String-to-raw-UTF8 with no lossy conversion',
    '.extend_from_slice(command.as_bytes())' in session
    and 'writer.write_all(&bytes)' in session
    and 'entry.command,\n            entry.normalized_command,' in function_body(history, 'insert_sqlite')
    and 'command: draft.command.clone()' in history,
)
check(
    'iteration 97 validator is wired before native Cargo gates',
    'python3 scripts/validate-iteration-97.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-97.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 97 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 97 validation passed: {PASSED}/{PASSED}")
