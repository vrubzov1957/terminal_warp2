#!/usr/bin/env python3
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[1]

def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding='utf-8')

pane = read('crates/nexus-ui/src/pane.rs')
workspace = read('crates/nexus-ui/src/workspace.rs')
app = read('crates/nexus-app/src/main.rs')
history = read('crates/nexus-history/src/lib.rs')
intel = read('crates/nexus-intelligence/src/shell_history.rs')
update = read('crates/nexus-update/src/lib.rs')
search = read('crates/nexus-workspace-search/src/lib.rs')
session = read('crates/nexus-session/src/session.rs')
font_support = read('crates/nexus-ui/src/font_support.rs')
check_sh = read('scripts/check.sh')
project = json.loads(read('.llm/project.json'))

checks: list[tuple[str, bool, str]] = []
def check(name: str, ok: bool, detail: str = '') -> None:
    checks.append((name, ok, detail))

# User supplied iteration-113 compiler/Clippy failures.
check('font picker no longer references an out-of-scope Window',
      'render_terminal_font_picker(window, cx)' not in workspace
      and 'fn render_terminal_font_picker(&mut self, cx: &mut Context<Self>)' in workspace)
check('PixelsExt is imported for Pixels::as_f32',
      'use gpui_component::{PixelsExt, scroll::ScrollableElement};' in workspace)
check('update hashing buffer is heap-backed for Clippy large_stack_arrays',
      'vec![0_u8; 64 * 1024].into_boxed_slice()' in update
      and 'let mut buffer = [0_u8; 64 * 1024]' not in update)
check('history Clippy doc/collapsible-if findings are repaired',
      'Persistent `SQLite` search' in history
      and ') && let Err(error) = transition_writer.observe' in history)
check('public shell-history parser is explicitly must_use',
      '#[must_use]\npub fn parse_shell_history_bytes' in intel)

# Re-audit of research plan / Warp-inspired boundaries.
check('path provider matches contiguous full-path tokens and ranks leaf hits',
      'fn path_match_score' in search
      and 'relative_path.to_string_lossy().to_lowercase()' in search
      and 'drea' in search
      and 'path_match_score("func", Path::new("function_helpers.rs"))' in search
      and 'let mut ranked = BinaryHeap' in search)
check('path row highlighting also uses contiguous ranges rather than fuzzy subsequences',
      'let primary_match_ranges = contiguous_query_ranges(&primary, query);' in pane
      and 'workspace_search_path_highlights_only_contiguous_leaf_tokens' in pane)
check('multi-match TAB affordance is still projected before n/N',
      '"TAB"' in pane and 'variant_count' in pane and 'variant_index' in pane)
check('remote Next Command transitions are host-template scoped in persistent and hot paths',
      "AND (?3 = 0 OR ?7 = '' OR session_template_id = ?7)" in history
      and 'remote_transition_candidates_are_scoped_to_the_same_ssh_host_template' in history)
check('Next Command transient completion states remain retryable',
      'NextCommandSuppressReason::PromptUnavailable' in pane
      and 'NextCommandSuppressReason::DraftBusy' in pane
      and pane.count('maybe_trigger_next_command_prediction(window, cx)') >= 3)
check('terminal render cache key carries model-owned cell width',
      'struct TerminalDynamicGlyphKey' in pane and 'cell_width: u8' in pane)
check('styled terminal wrapping and hit-testing consume authoritative cell widths',
      'fn styled_line_hard_wrap_ranges' in pane
      and 'fn byte_offset_for_styled_line_column' in pane
      and 'styled_line_slice_preserves_terminal_cell_width_metadata' in pane
      and 'transcript_backed_hit_testing_uses_authoritative_cell_widths' in pane)
check('DEC 2026 synchronized output keeps a bounded 100-150ms watchdog',
      ('SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(100)' in session
       or 'SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(150)' in session)
      and 'synchronized_output' in session)
check('running block selection guard covers navigation and context selection',
      'fn block_allows_whole_selection' in pane
      and 'visible_timeline_block_ids()' in pane
      and 'fn prepare_block_context_selection' in pane
      and 'restore_running_block_selection_state(block_id)' in pane)
check('font discovery uses renderer-visible families with lazy cached monospace probing',
      'struct SystemFontCatalog' in workspace
      and 'all_font_names()' in workspace
      and 'fn ensure_font_catalog_scan' in workspace
      and ('font_family_is_monospace' in workspace or 'font_family_is_terminal_monospace' in workspace)
      and ('for _ in 0..16' in workspace or 'for _ in 0..4' in workspace))
check('runtime font fallback is separated from persisted user choice',
      'resolve_runtime_terminal_font_family' in font_support
      and 'apply_runtime_terminal_font_fallback' in pane
      and 'using runtime fallback without changing user settings' in app
      and 'font_family_customized = true' in workspace)
check('empty Hack placeholders are never registered',
      'FACES.iter().any(|face| face.is_empty())' in app
      and all((ROOT / f'assets/fonts/hack/Hack-{face}.ttf').exists() for face in ['Regular','Bold','Italic','BoldItalic']))
check('line-height control and reset remain in Settings',
      'Line height' in workspace and ('1.18' in workspace or 'TERMINAL_LINE_HEIGHT_DEFAULT' in workspace) and 'line_height' in workspace)
check('Cmd plus/minus uses coherent persisted window zoom in 5 percent steps',
      'self.adjust_text_size(0.05, window, cx);' in workspace
      and 'self.adjust_text_size(-0.05, window, cx);' in workspace
      and 'Window zoom' in workspace
      and 'appearance.zoom' in workspace)
check('updater verifies byte size before hash/stage and avoids stack buffer',
      '.and_then(|()| verify_byte_size(destination, metadata.asset.byte_size))' in update
      and 'SizeMismatch' in update
      and 'byte_size_mismatch_is_rejected_before_hashing_or_staging' in update)
check('updater remains a typed/manual foundation without invented default endpoint',
      'enum UpdateState' in update
      and 'trait UpdateSource' in update
      and 'trait UpdateInstaller' in update
      and 'UpdateState::Idle' in update
      and 'endpoint' not in update.lower())

check('iteration 114 metadata remains registered in later candidates',
      project.get('iteration', 0) >= 114
      and project.get('candidate_path', '').endswith(
          f"/iteration-{project.get('iteration', 0)}-work"))
check('iteration 114 architecture/report records are present',
      (ROOT / 'docs/ITERATION_114_COMPILER_AND_RESEARCH_HARDENING_2026-08-13.md').is_file()
      and (ROOT / 'docs/iteration_reports/nexus-terminal-iteration-114-report.md').is_file())
check('iteration 114 validator is wired before native Rust gates',
      'python3 scripts/validate-iteration-114.py' in check_sh
      and check_sh.index('python3 scripts/validate-iteration-114.py') < check_sh.index('cargo fmt'))

passed = 0
for name, ok, detail in checks:
    status = 'PASS' if ok else 'FAIL'
    print(f'{status}: {name}' + (f' — {detail}' if detail else ''))
    passed += int(ok)
print(f'\nIteration 114 validation: {passed}/{len(checks)} passed')
raise SystemExit(0 if passed == len(checks) else 1)
