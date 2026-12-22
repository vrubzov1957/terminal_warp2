# Working document: iteration 179 — Git Review live refresh, text selection/copy, file activation, syntax highlighting check

> Document status: done (report written; UI visual check open)
> Started: 2026-12-21 · Last updated: 2026-12-21
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Git Review diff stays current after in-place edits that keep the same changed-file counters (for example typo fixes in an already modified file); study how Zed refreshes git | `GitContext` carries a cheap working-tree fingerprint (dirty paths + size/mtime + index mtime) computed in the existing Git worker; a fingerprint change triggers the existing silent refresh while the review is open; unit test proves the fingerprint changes when a dirty file is edited in place; no extra `git` process and no new dependency | done (verified by test) | `crates/nexus-intelligence/src/git.rs` `worktree_fingerprint` + test passed |
| 2 | Select and copy text in the Git Review diff preview as one canvas; right-click context menu with Copy when the review is focused | Drag selects text across diff rows with a visible highlight; Cmd/Ctrl+C copies; Cmd/Ctrl+A selects all; right-click opens a context menu with Copy and Select all; unit tests for selection range and copied text | done (test; not visually verified) | `pane.rs` selection model, handlers, menu; `git_review_selection_copies_rows_joined_with_newlines` passed |
| 3 | File header links in Git Review, unified with the top-pane path: plain click or Cmd/Ctrl+click on the file name opens the file; plain click or Cmd/Ctrl+click on the parent path opens the system file manager at that folder; Alt/Option+click opens the containing folder; pointer cursor appears over links | Wheel surface hit-tests the file header row; name opens via the existing local target opener; path/reveal opens the containing directory cross-platform via `reveal_local_target`; plain click waits for mouse-up unless a drag selects text; hover shows pointer cursor; status message reports success/failure | done (not visually verified) | `pane.rs` `git_review_link_target_at`, `activate_git_review_link`, hover cursor; plain-text test |
| 4 | Code syntax highlighting in Git Review if a ready mechanism exists; otherwise record as deferred | If no ready multi-language highlighter exists in the workspace, record the finding and the deferred plan in the report | not done (deferred as agreed; no ready highlighter) | No tree-sitter/syntect dependency; `nexus-intelligence/src/syntax.rs` only analyzes shell commands for the composer |
| 5 | While focus is on the Git Review pane, the tab primary name shows `Git` (the dim path stays the same) | Pane exposes `git_review_tab_title`; tab title resolver uses it before agent/running/directory names when the review is open; path input is unchanged; unit test covers the override | done (verified by test) | `pane.rs` `git_review_tab_title`; `workspace.rs` `focused_pane_tab_title_with_review`; test passed |
| 6 | Tab activity keeps showing when focus moves to a pane that is not running while another pane of the tab runs; several running panes show slightly offset overlapping dots and the title gutter widens for them (single dot minimum if stacking is not feasible) | Tab aggregates activity across all panes (`Tab::activity_summary`): running if any pane has a running job, else unread failure/success; spinner or dot does not disappear on focus switch; running panes 2..3 render overlapping dots with darker right dots and extra title gap; horizontal and vertical tab strips use the aggregate | done (test for dot count; not visually verified) | `workspace.rs` `activity_summary`, `tab_status_indicator`, `tab_status_dot_count`; test passed |

States: `not started` · `in progress` · `partial (remaining: …)` · `done` · `unclear (question: …)` · `not done (reason: …)`

## 2. Initial repository state

- Branch `main` at `80de541` ("docs: screenshot update"); iteration 178 changes are committed.
- Uncommitted changes at start: none.
- Previous iteration report: `docs/iteration_reports/nexus-terminal-iteration-178-report.md` (PARTIAL — visual/manual checks open).
- `repo_recon.py`: not run yet; manual recon of `crates/nexus-git-review`, `crates/nexus-intelligence/src/git.rs`, `crates/nexus-ui/src/pane.rs`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-intelligence/src/git.rs` | Git status polling (`query_context`) | Add `GitContext.worktree_fingerprint`; hash status lines, dirty file size/mtime, index mtime | unit test in `git.rs` |
| `crates/nexus-ui/src/pane.rs` (`GitReviewRenderRow`, `git_review_render_rows`, `git_review_segments`, `render_git_review_unified_row`, `render_git_review`) | Git Review rendering and input | Selection state, row plain-text mapping, drag selection, copy, select all, context menu, modifier-click file activation | unit tests + `cargo check` |
| `crates/nexus-ui/src/pane.rs` (`apply_git_review_snapshot_refresh`, `rebuild_git_review_rows`, `close_git_review`, `open_git_review*`) | Review lifecycle | Clear selection/menu when rows change or the review closes | code read |
| `crates/nexus-i18n/assets/locales/ru.json` | Russian catalog | New strings `Copied diff selection`, `Select all` | `python3 scripts/i18n_catalog.py --check` |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Partial updates do not refresh because `request_git_refresh` only refreshes the review when `GitContext` (counters) or the HEAD signature changes; in-place typo fixes keep counters and HEAD unchanged | Read `request_git_refresh` and `git_watch_signature`; `git_watch_signature` only reads `.git/HEAD` and the ref | confirmed | add a working-tree fingerprint to `GitContext` (Zed uses a debounced filesystem watcher + git status; without a watcher dependency, statting only dirty paths on the existing poll is the cheap equivalent) |
| H2 | Diff text cannot be selected because the wheel surface owns mouse events and the rows are non-selectable divs | Read `render_git_review` wheel surface and `render_git_review_unified_row` | confirmed | add a selection model in the pane plus hit-testing from body bounds/scroll offsets |
| H3 | File header clicks cannot reach row handlers because the absolute wheel surface stops propagation | Read `render_git_review` | confirmed | handle modifier clicks in the wheel surface mouse-down before starting selection |
| H4 | No ready code syntax highlighter exists in the workspace | `grep` Cargo manifests for syntect/tree-sitter; read `nexus-intelligence/src/syntax.rs` | confirmed | defer; record in report |
| H5 | Tab name ignores Git Review because `focused_pane_tab_title` only takes command/agent/directory/shell inputs | Read `focused_pane_tab_title` and its four call sites | confirmed | add `PaneView::git_review_tab_title` and a review-title parameter on the tab title resolver |
| H6 | Tab status disappears on focus switch because both tab strips read only `tab.active_pane().tab_activity()` / `agent_status()` | Read horizontal strip (`render_top_bar`) and vertical rail (`render_vertical_tabs`) | confirmed | aggregate over `tab.panes()` in `Tab::activity_summary`; stack running dots and widen gutter |

## 5. Work plan

- [x] Step 1 — Working-tree fingerprint in `nexus-intelligence/src/git.rs` + test.
- [x] Step 2 — Selection state, row plain-text helpers, copy/select-all and position mapping in `pane.rs`.
- [x] Step 3 — Render wiring: selection highlight, mouse drag handlers, keyboard copy/select all, context menu, file-header link activation (file/path/alt, hover cursor).
- [x] Step 4 — Tab primary name `Git` while the review pane is focused (pane method + resolver + test).
- [x] Step 5 — Tab activity aggregation across panes and stacked running dots with wider title gutter.
- [x] Step 6 — i18n keys and checks (`i18n_catalog --check`, `cargo check`, targeted tests, fmt/clippy).
- [x] Step 7 — ADR, CHANGELOG, iteration report, deferred syntax highlighting note; `check_report.py`.

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: no new filesystem-watcher dependency; compute the working-tree fingerprint in the existing Git worker from `git status` paths and file metadata. ADR to be written (`docs/adr/0104-...`).
- Decision: selection copies diff line content without line numbers, joined with `\n`; file headers copy name + parent folder as rendered; hunk headers copy the `@@` header.
- Decision: syntax highlighting deferred because there is no existing multi-language highlighter or grammar dependency; adding one is a larger dependency decision.
- Must not break: Git Review wheel axis lock, silent refresh scroll preservation, search highlight, existing Escape close, workspace search review behavior.

## 7. Open questions

- Question: should a plain click (without modifier) on a file name also open the file? → cautious option: no, plain click/drag selects text; only Cmd/Ctrl opens the file and Alt/Option reveals the folder, as asked.
- Question: should right-click keep a selection made elsewhere? → cautious option: keep the current selection; Copy is a no-op when the selection is empty.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-21 | `grep -rn "syntect\|tree-sitter" Cargo.toml crates/*/Cargo.toml` | passed (no matches) | no ready code highlighter |
| 2026-12-21 | `python3 scripts/i18n_catalog.py --check` | passed | 984 source ids |
| 2026-12-21 | `./scripts/cargo-nexus.sh test -p nexus-ui --lib -- git_review tab_title tab_cwd_label running_tab_dots git_review_focused_pane agent_status_ring` | passed | 14 tests, 0 failed |
| 2026-12-21 | `./scripts/cargo-nexus.sh test -p nexus-intelligence --lib -- worktree_fingerprint` | passed | 1 test |
| 2026-12-21 | `./scripts/check.sh` (first run) | failed | clippy `-D warnings`: `focused_pane_tab_title` dead code in non-test build; fixed with `#[cfg(test)]` |
| 2026-12-21 | `./scripts/check.sh` (second run) | passed | exit 0; 1129 workspace tests passed, 0 failed |
| 2026-12-21 | visual / manual UI check | not run | selection, menu, links, stacked dots and `Git` tab title need a real-window check |

## 9. Step log

- 2026-12-21 — Recon of Git refresh, review rendering, selection and file opening; working doc created; fingerprint and selection helpers started.
- 2026-12-21 — User added file-path links (Cmd/Ctrl on path opens folder, plain click unifies with top-pane path), `Git` tab name while review is focused, and tab-wide activity dots across panes. Recon confirmed `focused_pane_tab_title` and tab strips read only the active pane; plan steps 4–5 added.
