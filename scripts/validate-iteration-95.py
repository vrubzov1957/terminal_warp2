#!/usr/bin/env python3
"""Dependency-free source contract for Nexus Terminal iteration 95.

Iteration 95 supersedes the dynamic Tree-sitter literal bridge with explicit UTF-8
byte-range HighlightStyle spans in the same gpui-component InputState renderer.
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
cargo = read('Cargo.toml')
pane = read('crates/nexus-ui/src/pane.rs')
theme = read('crates/nexus-ui/src/theme.rs')
patcher = read('scripts/patch-gpui-component-semantic-input.py')
prepare = read('scripts/prepare-gpui-component-semantic-patch.sh')
wrapper = read('scripts/cargo-nexus.sh')
cargo_config = read('.cargo/config.toml')
run_dev = read('scripts/run-dev.sh')
app = read('crates/nexus-app/src/main.rs')
check_sh = read('scripts/check.sh')
justfile = read('Justfile')
refresh = function_body(pane, 'refresh_editor_semantics')
span_merge = function_body(pane, 'semantic_input_spans')
style_map = function_body(pane, 'semantic_input_highlights')
patch_setter = function_body(patcher, 'set_custom_highlights')

iteration = project.get('iteration')
check(
    'iteration metadata preserves iteration-95-or-newer lineage',
    isinstance(iteration, int)
    and iteration >= 95
    and (
        (iteration == 95 and 'nexus-terminal-iteration-94-result.zip' in project.get('source', ''))
        or iteration > 95
    )
    and f'iteration-{iteration}' in project.get('candidate_path', ''),
)
check(
    'pinned dependency remains exact gpui-component 0.5.1',
    'gpui-component = { version = "0.5.1"' in cargo,
)
check(
    'dependency patch adds presentation-only custom byte-range API',
    'NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1' in patcher
    and 'pub fn set_custom_highlights' in patcher
    and 'Vec<(Range<usize>, HighlightStyle)>' in patcher
    and 'cx.notify();' in patch_setter
    and 'set_value(' not in patch_setter
    and 'selected_range' not in patch_setter
    and 'ime_marked_range' not in patch_setter
    and 'history' not in patch_setter,
)
check(
    'patched renderer merges direct ranges in the existing TextElement layout',
    'custom_highlights' in patcher
    and 'gpui input semantic paint range' in patcher
    and (
        ('gpui::combine_highlights(custom_styles, styles)' in patcher and 'No mirrored text layer' in patcher)
        or (
            project.get('iteration', 0) >= 101
            and 'host semantic foreground ranges are mode' in patcher
            and (
                '_ => return (!custom_styles.is_empty()).then_some(custom_styles)' in patcher
                or ('complete_styles' in patcher and 'HighlightStyle::default()' in patcher)
            )
        )
    ),
)
check(
    'stale custom ranges are cleared on real text and IME edits',
    patcher.count('self.custom_highlights.clear();') >= 2,
)
check(
    'patch bootstrap is repo-local, exact-version and does not mutate registry source',
    'cargo fetch --locked' in prepare
    and 'gpui-component-0.5.1' in prepare
    and 'target/nexus-third-party' in prepare
    and 'cp -R "$SOURCE" "$DEST"' in prepare
    and 'chmod -R u+w "$DEST"' in prepare
    and '"$ROOT/scripts/patch-gpui-component-semantic-input.py" "$DEST" >&2' in prepare,
)
check(
    'cargo wrapper and checked-in config supply one repo-local patch graph without mutating source lockfile',
    'prepare-gpui-component-semantic-patch.sh' in wrapper
    and '[patch.crates-io]' in cargo_config
    and 'gpui-component = { path = "../target/nexus-third-party/gpui-component-0.5.1" }' in cargo_config
    and '[resolver]' in cargo_config
    and ('lockfile-path = "target/nexus-third-party/Cargo.lock"' in cargo_config or 'lockfile-path = "../target/nexus-third-party/Cargo.lock"' in cargo_config)
    and 'cp "$ROOT/Cargo.lock" "$PATCH_LOCKFILE"' in prepare,
)
check(
    'composer uses one native editor and direct semantic ranges',
    ('.code_editor("text")' in pane or (project.get('iteration', 0) >= 97 and '.auto_grow(' in pane and 'composer_auto_grow_max_rows(' in pane))
    and 'semantic_input_spans(' in refresh
    and 'semantic_input_highlights(' in refresh
    and 'input.set_custom_highlights(highlights, cx)' in refresh,
)
check(
    'old dynamic Tree-sitter semantic bridge is removed from production',
    'register_semantic_shell_language' not in pane
    and 'semantic_shell_highlight_query' not in pane
    and 'semantic_shell_tokens' not in pane
    and '.set_highlighter(' not in refresh
    and '.set_value(' not in refresh
    and 'consume_semantic_highlighter_rebuild_change' not in pane,
)
check(
    'semantic merge preserves byte positions and generation/text freshness',
    'snapshot.generation != generation' in span_merge
    and 'snapshot.text.as_ref() != text' in span_merge
    and 'text.get(span.range.start..span.range.end).is_some()' in span_merge
    and 'span.range.start' in span_merge
    and 'span.range.end' in span_merge,
)
check(
    'Nexus semantic palette maps all requested product roles directly',
    'SEMANTIC_COMMAND_VALID_HEX: u32 = 0x005e_e561' in theme
    and 'SEMANTIC_COMMAND_INVALID_HEX: u32 = 0x00f0_5f68' in theme
    and 'SEMANTIC_SUBCOMMAND_HEX: u32 = 0x0017_e1dc' in theme
    and 'SEMANTIC_EXISTING_PATH_HEX: u32 = 0x007b_ad9b' in theme
    and 'CommandExact | InputSemanticKind::CommandPrefix' in style_map
    and 'InputSemanticKind::PlainText => return None' in style_map,
)
check(
    'semantic trace covers input classification published ranges and actual paint',
    'NEXUS_SEMANTIC_TRACE' in run_dev
    and 'SEMANTIC_TRACE=1' in run_dev
    and 'nexus::composer_semantics=debug' in run_dev
    and 'composer input snapshot captured for semantic classification' in pane
    and 'command classification' in pane
    and 'composer semantic render range' in pane
    and 'gpui input semantic paint range' in patcher,
)
check(
    'semantic trace file/line mode is enabled independently of AI tracing',
    'NEXUS_SEMANTIC_TRACE' in app
    and 'with_file(true)' in app
    and 'with_line_number(true)' in app
    and 'run-semantic-trace:' in justfile,
)
check(
    'sensitive semantic debug previews stay redacted',
    'return format!("<redacted:{} bytes>", value.len());' in pane
    and 'likely_sensitive_draft' in refresh,
)
check(
    'range renderer has regression tests for duplicate literals stale snapshots UTF-8 and paths',
    'semantic_input_ranges_preserve_same_literal_at_distinct_positions' in pane
    and 'semantic_input_ranges_keep_duplicate_literals_with_distinct_semantic_roles' in pane
    and 'semantic_input_ranges_reject_stale_snapshot' in pane
    and 'semantic_input_ranges_reject_invalid_utf8_boundaries' in pane
    and 'direct_command_path_uses_path_truth_for_command_color' in pane,
)
check(
    'iteration 95 validator is wired before native Cargo gates',
    'python3 scripts/validate-iteration-95.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-95.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 95 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 95 validation passed: {PASSED}/{PASSED}")
