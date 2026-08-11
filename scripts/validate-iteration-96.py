#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 96.

Iteration 96 stabilizes Warp-like semantic input highlighting after target-Mac
iteration-95 traces exposed two independent hot-path bugs:

* cursor-oriented path extraction was reused for semantic highlighting, causing
  ordinary command/argument tokens to be async filesystem validated and then
  allowing NotFound path truth to overwrite valid command semantics;
* semantic renderer DEBUG tracing emitted per-frame paint logs even when the
  editor presentation had not changed.

The contract also freezes the product rule that a command *prefix* is green only
while that token is still the live draft token. Once whitespace commits it, a
non-exact local command is a definitive miss and therefore red.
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
path_rs = read('crates/nexus-intelligence/src/path.rs')
ergonomics = read('crates/nexus-ergonomics/src/lib.rs')
pane = read('crates/nexus-ui/src/pane.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
check_sh = read('scripts/check.sh')
run_dev = read('scripts/run-dev.sh')
justfile = read('Justfile')
request_path = function_body(pane, 'request_path_validation')
span_merge = function_body(pane, 'semantic_input_spans')
command_prefix_live = function_body(ergonomics, 'command_prefix_is_live')

check(
    'iteration metadata advances to 96 from supplied iteration-95 archive',
    project.get('project_id') == 'nexus-terminal'
    and project.get('iteration', 0) >= 96
    and ('archive_v95.zip' in project.get('source', '') or 'archive_v98.zip' in project.get('source', '') or 'archive_v99.zip' in project.get('source', '') or 'nexus-terminal-iteration-101-result.zip' in project.get('source', '') or 'nexus-terminal-iteration-102-result.zip' in project.get('source', '') or 'nexus-terminal-iteration-104-result.zip' in project.get('source', ''))
    and ('iteration-96' in project.get('candidate_path', '') or 'iteration-97' in project.get('candidate_path', '') or 'iteration-98' in project.get('candidate_path', '') or 'iteration-99' in project.get('candidate_path', '') or project.get('iteration', 0) >= 100),
)
check(
    'semantic path extraction is distinct from cursor-driven completion extraction',
    'fn extract_path_tokens_with_cursor_policy' in path_rs
    and 'include_cursor_token: bool' in path_rs
    and 'pub fn extract_path_highlight_tokens' in path_rs
    and 'include_cursor_token && range.start <= cursor_byte' in path_rs
    and 'extract_path_tokens_with_cursor_policy(buffer, cursor_byte, cwd, safe_env_expansion, true)' in path_rs
    and (', false)' in function_body(path_rs, 'extract_path_highlight_tokens') or 'false,' in function_body(path_rs, 'extract_path_highlight_tokens')),
)
check(
    'semantic path extraction has regression coverage for plain tokens and explicit paths',
    'semantic_path_extraction_ignores_plain_cursor_token' in path_rs
    and 'semantic_path_extraction_keeps_explicit_paths_only' in path_rs
    and 'semantic_path_validation_reports_existing_directory' in path_rs
    and 'PathValidationState::ExistingDirectory' in path_rs
    and 'assert!(semantic.is_empty())' in path_rs,
)
check(
    'ergonomics semantic path candidates use strict highlight extractor',
    'extract_path_highlight_tokens' in ergonomics
    and 'pub fn likely_path_decorations' in ergonomics
    and 'extract_path_highlight_tokens(' in function_body(ergonomics, 'likely_path_decorations')
    and 'extract_path_tokens(' not in function_body(ergonomics, 'likely_path_decorations'),
)
check(
    'plain command and argument tokens are excluded from async path validation',
    'semantic_path_candidates_do_not_include_plain_command_or_argument_tokens' in ergonomics
    and 'assert_eq!(tokens.len(), 1);' in ergonomics
    and '/Users/user/Desktop/subtitles/' in ergonomics,
)
check(
    'known command prefix is green only while its token remains live',
    'prefix_known && command_prefix_is_live(&snapshot.text, token.range)' in ergonomics
    and 'range.end == buffer.len()' in command_prefix_live,
)
check(
    'freebuff acceptance contract covers live prefix committed miss and exact command',
    'command_prefix_turns_missing_after_shell_token_is_committed' in ergonomics
    and 'semantic_test_snapshot("freeb")' in ergonomics
    and 'semantic_test_snapshot("freeb ")' in ergonomics
    and 'semantic_test_snapshot("freebuff")' in ergonomics
    and 'semantic_test_snapshot("freebuff ")' in ergonomics
    and ergonomics.count('CommandValidityState::KnownExecutable') > 2,
)
check(
    'previous-generation path ranges are cleared before synchronous classification trace',
    'self.path_decorations.clear();\n        self.trace_semantic_classification("sync-command");' in pane,
)
check(
    'path result is generation-gated and no longer unconditionally repaints twice',
    'batch.generation == generation' in request_path
    and 'generation == this.controller.editor_generation' in request_path
    and 'this.refresh_editor_semantics(window, cx);' in request_path
    and 'cx.notify();' not in request_path,
)
check(
    'path truth can override command semantics only for direct path-shaped command tokens',
    'fn command_token_uses_path_resolution' in pane
    and 'command_token_uses_path_resolution(text, command.range)' in span_merge
    and "raw.contains('/') || raw.starts_with('~')" in function_body(pane, 'command_token_uses_path_resolution'),
)
check(
    'defensive merge test rejects ordinary command NotFound path override',
    'ordinary_command_prefix_cannot_be_overridden_by_path_not_found' in pane
    and 'InputSemanticKind::CommandPrefix' in pane
    and 'PathValidationState::NotFound' in pane,
)
check(
    'direct command paths still use executable filesystem truth',
    'direct_command_path_uses_path_truth_for_command_color' in pane
    and 'PathValidationState::ExistingExecutable' in pane
    and 'InputSemanticKind::CommandExact' in pane
    and 'InputSemanticKind::CommandMissing' in pane,
)
check(
    'semantic DEBUG is change-driven while per-frame paint evidence is TRACE-only',
    'gpui input accepted custom semantic highlight ranges' in patcher
    and 'gpui input accepted semantic highlight range' in patcher
    and 'tracing::trace!(' in patcher
    and 'gpui input semantic paint pass' in patcher
    and 'gpui input semantic paint range' in patcher
    and 'Per-frame renderer logging is TRACE-only' in patcher,
)
# Reject a regression where the paint messages are moved back to tracing::debug!.
for message in ('gpui input semantic paint pass', 'gpui input semantic paint range'):
    idx = patcher.find(message)
    prefix = patcher[max(0, idx - 500):idx] if idx >= 0 else ''
    check(
        f'{message} is not emitted through DEBUG',
        idx >= 0 and prefix.rfind('tracing::trace!(') > prefix.rfind('tracing::debug!('),
    )
check(
    'deep per-frame paint evidence requires an explicit trace opt-in',
    'NEXUS_SEMANTIC_PAINT_TRACE' in run_dev
    and ('nexus::composer_semantics=trace' in run_dev or 'nexus::composer_semantic_paint=trace' in run_dev)
    and 'nexus::composer_semantics=debug' in run_dev
    and 'run-semantic-paint-trace:' in justfile
    and 'NEXUS_SEMANTIC_PAINT_TRACE=1' in justfile,
)
check(
    'iteration 96 validator is wired before native Cargo gates',
    'python3 scripts/validate-iteration-96.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-96.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 96 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 96 validation passed: {PASSED}/{PASSED}")
