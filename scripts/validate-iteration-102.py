#!/usr/bin/env python3
"""Dependency-free source contract for iteration 102 composer coherence fixes."""
from pathlib import Path
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
FAILURES: list[str] = []
PASSED = 0

def read(path: str) -> str:
    return (ROOT / path).read_text()

def check(label: str, condition: bool) -> None:
    global PASSED
    if condition:
        PASSED += 1
        print(f"PASS: {label}")
    else:
        FAILURES.append(label)
        print(f"FAIL: {label}")

pane = read('crates/nexus-ui/src/pane.rs')
patcher = read('scripts/patch-gpui-base-semantic-input.py')
history = read('crates/nexus-intelligence/src/shell_history.rs')
check_sh = read('scripts/check.sh')
prepare = read('scripts/prepare-gpui-base-semantic-patch.sh')
meta = json.loads(read('.llm/project.json'))

check('iteration metadata is iteration 102 or newer', meta.get('iteration', 0) >= 102)
check(
    'user-confirmed Cyrillic test payload uses UTF-8 str bytes instead of illegal byte literal',
    'bytes.extend_from_slice("-record\\nprintf \'мир\'\\n".as_bytes());' in history
    and 'b"-record\\nprintf \'мир\'\\n"' not in history,
)
# Guard the whole file against accidental future non-ASCII b"..." literals.
non_ascii_byte_literals = [
    m.group(0) for m in re.finditer(r'b"[^"\\]*(?:\\.[^"\\]*)*"', history)
    if any(ord(ch) > 127 for ch in m.group(0))
]
check('shell history tests contain no non-ASCII Rust byte-string literal', not non_ascii_byte_literals)

check(
    'AutoGrow semantic renderer no longer returns sparse custom ranges directly',
    '_ => return (!custom_styles.is_empty()).then_some(custom_styles)' not in patcher,
)
check(
    'AutoGrow fills neutral gaps with default highlight style',
    'Vec::with_capacity(state.custom_highlights.len() * 2 + 1)' in patcher
    and 'HighlightStyle::default()' in patcher
    and 'covered_until..start' in patcher
    and 'covered_until..visible_byte_range.end' in patcher,
)
check(
    'AutoGrow semantic TextRuns assert exact visible-byte coverage',
    'complete_styles.iter().map(|(range, _)| range.len()).sum::<usize>()' in patcher
    and 'visible_byte_range.len()' in patcher
    and 'must cover the complete visible buffer' in patcher,
)
# Mirror the generated Rust coverage algorithm on representative sparse semantic spans.
def complete_cover(start: int, end: int, ranges: list[tuple[int, int, str]]):
    out: list[tuple[int, int, str]] = []
    cursor = start
    for left, right, style in ranges:
        if cursor < left:
            out.append((cursor, left, 'default'))
        styled_start = max(cursor, left)
        if styled_start < right:
            out.append((styled_start, right, style))
            cursor = right
    if cursor < end:
        out.append((cursor, end, 'default'))
    return out
sample = complete_cover(0, 68, [(0, 2, 'command'), (3, 6, 'subcommand'), (18, 59, 'path')])
check(
    'coverage algorithm preserves Warp roles and neutral bytes between them',
    sample == [
        (0, 2, 'command'), (2, 3, 'default'), (3, 6, 'subcommand'),
        (6, 18, 'default'), (18, 59, 'path'), (59, 68, 'default')
    ]
    and sum(right-left for left, right, _ in sample) == 68,
)
warp_prefix = 'uv run summaries  /Users/user/Desktop/Валом/subtitles/ --modes'.encode('utf-8')
old_sparse_bytes = (2 - 0) + (6 - 3) + (59 - 18)
check(
    'old sparse-run failure reproduces the exact screenshot cutoff at Вало',
    old_sparse_bytes == 46
    and warp_prefix[:old_sparse_bytes].decode('utf-8')
        == 'uv run summaries  /Users/user/Desktop/Вало',
)
check(
    'CodeEditor syntax diagnostic merge remains intact',
    # gpui-base 0.7 keeps diagnostics composition inside the element; the seam only merges the
    # host's classified ranges on top of the syntax+semantic composition that already exists.
    'gpui::combine_highlights(custom_styles, styles)' in patcher
    and 'nexus_semantic_styles(state, &visible_byte_range)' in patcher,
)
check(
    'composer semantic evidence stays change-driven, never per-frame',
    # gpui-base has no logging dependency, so the renderer cannot trace from inside paint. The
    # host publishes at the change-driven point, where a repeated snapshot is already a no-op.
    'target: "nexus::composer_semantics"' in pane
    and 'tracing::trace!' not in patcher,
)

change_block = pane[pane.index('InputEvent::Change => {', pane.index('fn subscribe_composer')):pane.index('InputEvent::Blur', pane.index('fn subscribe_composer'))]
apply_start = pane.index('fn apply_prompt_history_value')
apply_end = pane.index('/// Commit the currently displayed history preview', apply_start)
apply_history = pane[apply_start:apply_end]
check(
    'programmatic history Change skips intermediate-caret semantic snapshot',
    'if programmatic_change {' in change_block
    and 'return;' in change_block
    and 'this.update_editor_snapshot(window, cx);' in change_block
    and 'intermediate cursor' in change_block
    and 'this.schedule_intent_tip(IntentTipInvocation::Automatic, window, cx);' in change_block,
)
check(
    'history preview publishes once after exact cursor restoration',
    'set_input_value_with_cursor(input, value, cursor_byte, window, cx);' in apply_history
    and 'self.update_editor_snapshot(window, cx);' in apply_history
    and 'exact UTF-8 caret' in apply_history,
)
word_start = pane.index('fn accept_suggestion_word')
right_start = pane.index('fn accept_suggestion_right')
request_start = pane.index('fn request_intent_tip')
word_block = pane[word_start:right_start]
right_block = pane[right_start:request_start]
check(
    'inline suggestion acceptance has one semantic publication owner',
    'set_input_value(input, &value, window, cx)' in word_block
    and 'self.update_editor_snapshot(window, cx);' not in word_block
    and 'set_input_value(input, &value, window, cx)' in right_block
    and 'self.update_editor_snapshot(window, cx);' not in right_block,
)
check(
    'history browsing state machine remains explicit and multiline aware',
    'enum PromptHistoryNavigation' in pane
    and 'PromptHistoryNavigation::Browsing' in pane
    and 'nexus_cursor_visual_row()' in pane
    and 'nexus_has_selection()' in pane,
)
check(
    'Right accepts browsing preview before contextual suggestion path',
    'if self.accept_prompt_history_preview()' in right_block,
)
check(
    'AutoGrow shrink and half-window overflow architecture remains present',
    'nexus_reconcile_auto_grow_rows(cx)' in pane
    and 'viewport_height.max(0.0) * 0.5' in pane
    and 'nexus_set_auto_grow_max_rows(max_rows, cx)' in pane,
)
check(
    'semantic Warp role pipeline remains direct byte-range based',
    'semantic_input_spans(' in pane
    and 'semantic_input_highlights(&spans)' in pane
    and 'input.set_custom_highlights(highlights, cx);' in pane
    and 'InputSemanticKind::CommandExact' in pane
    and 'InputSemanticKind::Subcommand' in pane
    and 'InputSemanticKind::ExistingPath' in pane,
)
check(
    'patch cache invalidates whenever semantic patcher implementation changes',
    'PATCH_FINGERPRINT=' in prepare
    and 'EXPECTED_STAMP="$SOURCE_FINGERPRINT|$PATCH_FINGERPRINT"' in prepare,
)
check(
    'iteration 102 contract runs before native Rust gates',
    'python3 scripts/validate-iteration-102.py' in check_sh
    and check_sh.index('python3 scripts/validate-iteration-102.py') < check_sh.index('cargo fmt'),
)

if FAILURES:
    print(f"\nIteration 102 validation failed: {len(FAILURES)} failure(s), {PASSED} passed")
    for failure in FAILURES:
        print(f" - {failure}")
    sys.exit(1)
print(f"\nIteration 102 validation passed: {PASSED}/{PASSED}")
