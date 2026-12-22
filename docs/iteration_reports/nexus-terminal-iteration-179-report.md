# Iteration 179 report: Git Review live edits, selection/copy, file links, tab indicators and title

**Project:** Nexus Terminal · **Date:** 2026-12-21 · **Working document:** `docs/working/nexus-terminal-iteration-179-working.md`

## Status

**PARTIAL**

All requested code items are implemented and the full gate passes (1129 tests, clippy `-D wars`→`-D warnings`, fmt, static validation, i18n). UI behavior was not visually verified on a running window; code syntax highlighting was deliberately deferred as agreed.

## What was done

By task item number.

1. **Git Review refreshes after in-place working-tree edits — done (unit-tested).** `GitContext` now has `worktree_fingerprint` (`crates/nexus-intelligence/src/git.rs`): the existing Git worker hashes the `git status --porcelain=v2` lines, the size and mtime of each dirty path, and `.git/index` mtime. `PaneView::request_git_refresh` already compares old and new `GitContext`; a changed fingerprint triggers the existing silent review refresh. No new dependency and no extra `git` process. Zed's approach (debounced filesystem watcher + git refresh) was reviewed; without a watcher dependency the dirty-path stat fingerprint is the cheap equivalent. Evidence: unit test `worktree_fingerprint_changes_when_a_dirty_file_is_edited_in_place` passed; ADR-0104.

2. **Select and copy text in the Git Review diff — implemented, not visually verified.** A drag on the diff selects text across rows with an accent highlight; Cmd/Ctrl+C copies; Cmd/Ctrl+A selects all; right-click on the focused review opens a menu with `Copy` and `Select all`. Selection copies diff line content without line numbers, hunk headers as-is, file headers as rendered (`name parent`), joined by newlines and snapped to UTF-8 boundaries. Selection and menu clear when rows change or the review closes. Evidence: `GitReviewSelection` model, `git_review_selected_text`, `git_review_position_for_point`, wheel-surface handlers, context menu; unit test `git_review_selection_copies_rows_joined_with_newlines` passed; ADR-0105.

3. **File-header links — implemented, not visually verified.** Plain click on the file name opens the file through `open_local_target`; plain click on the parent path opens the containing folder via `reveal_local_target` (the cross-platform path used elsewhere in the app, matching the top-pane folder click); Cmd/Ctrl+click does the same (name → file, path → folder); Alt/Option+click opens the containing folder from either part. A drag starting on a header still selects text; the pointer shows a hand cursor over links. Evidence: `git_review_link_target_at`, `activate_git_review_link`, `git_review_row_plain_text` test asserts `lib.rs src`; ADR-0105.

4. **Code syntax highlighting in Git Review — deferred (as agreed by the user if not cheap).** The workspace has no ready multi-language highlighter or grammar dependency: no `syntect`/`tree-sitter` in any Cargo manifest, and `crates/nexus-intelligence/src/syntax.rs` only analyzes shell commands for the composer. Adding grammars/highlighter is a separate dependency decision; recorded here and in the working document. No code change.

5. **`Git` tab name while the Git Review pane is focused — done (unit-tested).** `PaneView::git_review_tab_title` returns `Git` while the review is open; `focused_pane_tab_title_with_review` uses it before agent/running/directory names in all four title call sites (horizontal strip, vertical rail, both drag pills). The dim path stays the pane working directory. Evidence: `git_review_focused_pane_names_the_tab_git_and_keeps_the_path` passed; ADR-0106.

6. **Tab status stays visible across pane focus changes; stacked dots for several running panes — implemented, not visually verified.** `Tab::activity_summary` visits all panes in the tab: running if any pane has a running job, else unread failure/success, focused pane agent state first. Both tab strips use the summary for spinner, marker and gutter. 2–3 running panes draw overlapping dots offset 4 px to the right with progressively dimmer opacity; the horizontal title gutter grows by the extra dot width. Evidence: `tab_status_indicator`, `tab_status_dot_count`, `activity_summary`; unit test `running_tab_dots_stack_for_multiple_running_panes_only_while_running_shows` passed; ADR-0106.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-intelligence/src/git.rs` | modified | `GitContext.worktree_fingerprint`, `worktree_fingerprint`, `porcelain_v2_path`, unit test |
| `crates/nexus-ui/src/pane.rs` | modified | Git Review selection model, plain text/range helpers, mouse/keyboard handlers, body bounds canvas, context menu, file-header link hit-testing and activation, `git_review_tab_title`, tests |
| `crates/nexus-ui/src/workspace.rs` | modified | `Tab::activity_summary`, aggregated activity in horizontal/vertical strips and drag pills, stacked status dots with wider gutter, review title resolver, tests |
| `crates/nexus-i18n/assets/locales/ru.json` | modified | `Copied diff selection`, `Select all` |
| `docs/adr/0104-git-review-refreshes-on-worktree-fingerprint.md` | new | working-tree fingerprint decision |
| `docs/adr/0105-git-review-text-selection-and-header-links.md` | new | selection, context menu and file links decision |
| `docs/adr/0106-tab-status-aggregates-all-panes.md` | new | tab-wide status, stacked dots and `Git` tab title |
| `CHANGELOG.md` | modified | Iteration 179 section |
| `docs/working/nexus-terminal-iteration-179-working.md` | new | iteration memory |

## Key decisions

- Working-tree fingerprint on the existing Git poll instead of a filesystem-watcher dependency — ADR-0104.
- Selection lives in the pane and is hit-tested on the existing wheel surface; header links resolve on mouse-up unless dragged; open uses `open_local_target`, folder uses `reveal_local_target` — ADR-0105.
- Tab activity aggregates all panes; 2–3 running panes show overlapping dots and widen the title gutter; focused review names the tab `Git` — ADR-0106.
- Syntax highlighting deferred: no existing multi-language highlighter/grammar dependency — ADR-0105 consequence.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `python3 scripts/i18n_catalog.py --check` | passed | 984 source ids |
| `./scripts/cargo-nexus.sh test -p nexus-ui --lib -- git_review tab_title tab_cwd_label running_tab_dots git_review_focused_pane agent_status_ring` | passed | 14 tests, 0 failed |
| `./scripts/cargo-nexus.sh test -p nexus-intelligence --lib -- worktree_fingerprint` | passed | 1 test |
| `./scripts/check.sh` (first run) | failed | clippy `-D warnings`: `focused_pane_tab_title` dead code in non-test build after call sites switched to `_with_review`; fixed with `#[cfg(test)]` |
| `./scripts/check.sh` (second run) | passed | exit 0: static validation, i18n, fmt, check, clippy `-D warnings`, workspace tests 1129 passed / 0 failed |
| Visual / manual UI check | not run | No visual harness run this iteration; UI behavior (selection highlight, context menu, hover cursor, link clicks, stacked dots, `Git` tab name) needs a manual check |

**Pre-existing errors** (existed before the iteration): none observed; `./scripts/check.sh` passed after the dead-code fix.

**Fixed errors and their regression tests**:
- `focused_pane_tab_title` dead code after call sites moved to `_with_review` — compile/clippy failure from this iteration; fixed by marking it test-only; `check.sh` passed.

## Commands

```bash
# checks
python3 scripts/i18n_catalog.py --check
./scripts/cargo-nexus.sh test -p nexus-ui --lib -- git_review tab_title tab_cwd_label running_tab_dots git_review_focused_pane agent_status_ring
./scripts/cargo-nexus.sh test -p nexus-intelligence --lib -- worktree_fingerprint
./scripts/check.sh

# run
just run
```

**Manual verification:**
1. Open a repository with a modified file in Git Review; edit a typo in that already-modified file and wait about 2 seconds. The diff preview must show the new text without a commit.
2. Drag over several diff lines; release; press Cmd/Ctrl+C or right-click → Copy and paste elsewhere. Selected lines must be copied without line numbers.
3. Click a file header file name (plain or Cmd/Ctrl): the file opens. Click its parent path (plain or Cmd/Ctrl) or Alt/Option+click the name: the system file manager opens the containing folder. Hover must show a hand cursor.
4. With the Git Review open and focused, check the tab name shows `Git` with the unchanged dim path.
5. Split a tab, run `sleep 10` in one pane, focus the other pane. The tab spinner or dot must stay visible. Start a second long command in the other pane: two overlapping dots appear and the title shifts to clear them.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Visual/manual check of UI changes | No visual harness run in this iteration | items 2, 3, 5, 6 above list manual steps |
| Code syntax highlighting in Git Review | No ready multi-language highlighter/grammar dependency in the workspace; deferred as agreed | `grep syntect/tree-sitter` in Cargo manifests returned nothing; `crates/nexus-intelligence/src/syntax.rs` only lexes shell commands |
| Automated test for the full header link click path (mouse coordinates → file/folder action) | Requires a GPUI entity/window test harness; hit-test helpers are covered only through plain-text/row tests | ADR-0105 |
| Column hit-testing precision for proportional fonts in Git Review | Uses a fixed 5.7 px monospace character width | ADR-0105 consequences |

## Notes for the next iteration

- Verify the selection/context menu/cursor/link behavior and stacked tab dots on a real window; adjust character width or row header offsets if selection drifts.
- If syntax highlighting is wanted later, pick a grammar strategy (bundle `syntect`/`two-face` or a small pluggable lexer registry) and keep it off the UI thread per file.
- A `notify`-based filesystem watcher could replace the 1.5 s dirty-path stat poll for very large repositories.
