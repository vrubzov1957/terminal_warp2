# Working document: iteration 175 — terminal geometry, Git Review rewrite, focus and cwd fixes

> Document status: complete; all checks passed
> Started: 2026-12-15 · Last updated: 2026-12-15
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user reviewed the current build and supplied a batch of findings and two clarifications.
The Git Review pane is explicitly reduced to its minimum: no chrome at all (no title, buttons,
mode/layout switches, file sidebar or Esc button), only a top search/navigation field and a
single-line virtualized diff list with a file header (name and path) per file.

| # | Task item | Acceptance criterion (verifiable) | State |
|---|---|---|---|
| 1 | On startup the terminal output side margins are larger than normal and shrink after a couple of seconds | Initial rich rows and the direct scene use the same horizontal padding (`timeline_output_horizontal_padding_px`), so the first frame already has the final margins | done — rich output row now uses `timeline_output_horizontal_padding_px(state.ui_zoom)`; unit padding test + visual check (`tmp/visual175-bottom` capture chain) |
| 2 | Active tab cwd sometimes becomes a folder from another tab / an older folder, usually after a restart | The archive snapshot cwd wins over a legacy layout cwd, restored local panes spawn there, and the daemon layout mirrors cwd via `SetPaneCwd` | done — ADR-0097; `archive_cwd_wins_over_a_legacy_layout_cwd_on_restore` and `diff_updates_pane_cwd_with_set_pane_cwd` passing |
| 3 | Add a bottom inset below terminal output without lifting the viewport: padding belongs to the last element so pixel-smooth scrolling can still bring output to the composer's top edge | The last block footer owns trailing padding; smooth scrolling lets content touch the composer edge while the tail keeps breathing room | done — `timeline_tail_bottom_padding_px` + `last_block_id` footer padding; visual capture (`tmp/visual175-bottom`) |
| 4 | Git Review: single unified list across all files instead of the left file list | One virtualized list renders all files; per-file header rows carry the file name and path | done — `GitReviewRenderRow::FileHeader` + `git_review_render_rows`; unit test covers two files |
| 5 | Git Review Unified mode scrolls at 5–10 fps while Split is fast | Unified rendering uses one `uniform_list` with fixed row height and no per-row wrap layout | done — `uniform_list("git-review-virtual-diff", ...)` with `GIT_DIFF_ROW_HEIGHT` rows |
| 6 | Simplify Git Review to the maximum: remove all chrome (even Esc), top search/navigation field only (including deleted and added lines), one-line standardized change rows, virtualized for tens of thousands of lines | The pane contains only the search/navigation row and the virtual list; diff rows are fixed-height single lines; search jumps across added/removed/context lines | done — only search row + list; Esc key closes; `Search changes…` localized; search test covers added/removed/path; ADR-0096 |
| 7 | Git changed-files counter is sometimes wrong or frozen while files change every couple of seconds (for example opencode) | The active pane polls Git context while visible so working-tree changes update the badge without waiting for a shell block or HEAD change | done — active pane polls every 1.5 s and bypasses the 1.5 s freshness gate; visual file-change check (`tmp/visual175-badge`: badge repainted after an untracked file appeared) |
| 8 | Make the input field cursor a block by default | Default `TerminalConfig.cursor_style` is `Block`, with an explicitness marker so old default configs migrate while an explicit user choice persists | done — `iteration_175_cursor_style_defaults_to_block_and_keeps_explicit_choice` passing |
| 9 | Closing a non-active tab steals focus; closing the active tab must move to the adjacent tab in the list | `close_tab_at` preserves the active tab id when another tab closes, and picks the neighbouring tab within the session when the active tab closes | done — `close_tab_selection` + unit test; `focus_after_tab_close` only when active closes |
| 10 | With two panes, clicking a pane running a TUI (opencode) does not focus it (it stays dim); only the header works, while log panes work; clicking terminal output should also focus | Pane-card focus is captured before child mouse handlers can stop propagation, so clicks anywhere in a pane (including TUI output) focus it | done — pane card uses capture AnyMouseDown left focus; child TUI forwarding still receives the click |
| 11 | Active tab icon sometimes disappears, for example after Split and viewing git changes for the current path | Local tabs no longer replace their kind icon with a spinner on shell start; the icon remains the tab's kind icon | done — `connection_busy` now requires an SSH host id; local Starting shells keep the kind icon |

## 2. Initial repository state

- Branch `main` at `c7a9865` (iteration 174 committed and pushed); working tree clean.
- Iteration 174 gate baseline: `CARGO_INCREMENTAL=0 ./scripts/check.sh` passed with 87 test
  binaries and 0 failures; static validation and the 980-id i18n catalog audit passed.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`render_timeline_virtual_output_row`) | Rich/DisplayFallback output row layout before direct scene | Replace `px_2` + `px_3` (20 px) with `timeline_output_horizontal_padding_px(ui_zoom)` (10 px) so first frames match the direct scene | unit test for padding + visual startup margin |
| `crates/nexus-ui/src/pane.rs` (timeline render state / footer) | Virtual list tail geometry | Add `last_block_id` to render state and trailing bottom padding to the last block footer | tests + visual tail gap |
| `crates/nexus-ui/src/pane.rs` (Git Review) | Git diff pane | Replace file sidebar/modes/layout/chrome with top search+navigation row and one virtualized single-line unified list across all files; highlight matches; jump to matches | unit tests for row build, search matches, navigation; visual capture; performance trace |
| `crates/nexus-ui/src/pane.rs` (`git_watch` / `request_git_refresh`) | Git context badge refresh | Poll active pane every ~1.5 s while visible so working-tree status changes reach the badge | test/visual with changing files; git service tests |
| `crates/nexus-ui/src/workspace.rs` (`close_tab_at`) | Tab close selection/focus | Preserve active tab id on background close; choose adjacent tab in session on active close; only request refocus when active tab closed | unit tests for both cases |
| `crates/nexus-ui/src/workspace.rs` (`render_pane_card`, tab icon) | Pane focus click + tab kind icon | Use capture-phase mouse-down on pane card for focus; stop showing the local-tab spinner in place of the kind icon | tests/contract markers + visual split/TUI scenario |
| `crates/nexus-domain/src/config.rs` | Terminal cursor default | Default `CursorStyle::Block` plus `cursor_style_explicit` migration; Settings writes explicit choice | config tests |
| `crates/nexus-domain/src/layout.rs`, `layout_diff.rs`, `crates/nexus-activity/src/layout_store.rs`, `crates/nexus-ui/src/workspace.rs` | Persisted cwd truth | Add `SetPaneCwd`, diff it, prefer layout cwd when hydrating archive snapshots, and prefer restored local session cwd in `seed_restored_snapshot` | layout diff/apply tests + persisted_from_layout test |
| `docs/adr/0096-…` | Decision record | Record Git Review list/search and cwd authority decisions (and split into more ADRs if needed) | checked by report review |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Startup margins differ because rich output rows add `px_2 + px_3` (20 px) while the direct scene paints with a 10 px horizontal inset; after the scene pipeline takes over the margin shrinks | Read `render_timeline_virtual_output_row`, `render_timeline_virtual_terminal_scene_chunk` and `paint_terminal_scene_chunk_at_bounds` | confirmed in code | use the direct-scene padding for rich rows too |
| H2 | Cwd flips after restart because the daemon layout never receives cwd updates (`diff_panes` ignores `cwd`), and restore prefers the archive snapshot's cwd over the layout pane cwd | Read `layout_diff.rs`, `layout_store.rs::persisted_from_layout`, `workspace.rs` startup restore and `seed_restored_snapshot` | confirmed in code | add `SetPaneCwd`; layout cwd wins on hydration; local restored pane uses session start cwd |
| H3 | Unified Git Review is slow because it renders all rows as GPUI children in a plain flex column instead of a virtual list; Split already uses `uniform_list` | Read `render_git_review`: Unified path `.children(rows.iter().enumerate().map(...))`, Split path `uniform_list(...)` | confirmed in code | replace with single `uniform_list` |
| H4 | `close_tab_at` uses the old numeric `active_tab` index after removal, so closing any tab before the active one shifts the active selection to a different tab and sets `focus_after_tab_close` unconditionally | Read `close_tab_at` | confirmed in code | key active selection by stable `TabId`; refocus only when active tab closed |
| H5 | TUI pane clicks do not focus because `render_capture`'s mouse-tracking handler calls `stop_propagation`, so the card's bubble `on_mouse_down` focus handler never runs; log panes do not negotiate mouse reporting and bubble normally | Read `render_capture` and `render_pane_card` | confirmed in code | move pane card focus to capture phase |
| H6 | Tab icon disappears because `connection_busy` includes any non-dormant `SessionStatus::Starting`; a newly split local pane (including the Git Review split) replaces the kind icon with a spinner while starting | Read tab renderer `connection_busy` and `open_git_review_split` | confirmed in code | restrict the spinner to SSH connection states |
| H7 | Git badge freezes because the 2 s watcher only compares `.git/HEAD` and refs and ignores working-tree changes; `request_git_refresh` also gates on a 1.5 s cache | Read `git_watch` and `git_watch_signature` | confirmed in code | refresh the active pane context on a short poll while visible |
| H8 | Composer beam default comes from `TerminalConfig::default().cursor_style = CursorStyle::Beam`; existing configs serialize `beam` | Read config default and `sync_composer_caret_style` | confirmed in code | default to Block with explicit-choice marker migration |

## 5. Work plan

- [x] Step 1 — Fix startup output horizontal padding; add trailing tail padding to the last element.
- [x] Step 2 — Fix cwd persistence (layout command, hydration, restored snapshot) with tests.
- [x] Step 3 — Rewrite Git Review into search row + virtualized single-line all-files list with match highlighting/navigation.
- [x] Step 4 — Fix Git badge polling, cursor default migration, tab close focus, TUI/terminal click focus, tab icon spinner.
- [x] Step 5 — Add unit tests, i18n entries (`Search changes…` and any new strings), static/contract checks.
- [x] Step 6 — Run gates, visual verification, documentation (ADR, CHANGELOG, working doc, iteration report).

## 6. Decisions, risks, must-not-break

- English remains the identity id in `nexus_i18n`; every new `tr`/`tr_args` id needs a Russian entry in
  `crates/nexus-i18n/assets/locales/ru.json` and the catalog audit must pass.
- Do not remove technical data; Git diff text/line numbers and paths stay verbatim.
- Existing split/pane focus and terminal keyboard ownership (`NexusForegroundProcess`,
  `foreground_input_focus`) must keep working; only focus routing changes.
- Terminal pointer forwarding to TUI mouse reporting must still receive the click; focus is captured
  first, propagation is still allowed to reach the child.
- Cwd restore must not break SSH/project tabs or the archive-only fallback path.

## 7. Open questions

- Question: should Git Review preserve split/unified modes? → decision: remove all internal chrome as
  requested; always render the single unified list across all files. Mention in report.
- Question: should existing saved `cursor_style = "beam"` be migrated? → decision: add
  `cursor_style_explicit`; old configs without the marker follow the new Block default, explicit
  Settings choices persist.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-15 | `git status --short` | passed | clean at `c7a9865` at start |
| 2026-12-15 | `cargo test -p nexus-domain -p nexus-activity --all-features` | passed | 104 domain + 20 activity tests; includes cursor migration, SetPaneCwd diff and archive cwd restore |
| 2026-12-15 | `cargo test -p nexus-ui --lib` | passed | 326 passed, 0 failed; includes Git Review rows/search and close-tab selection |
| 2026-12-15 | `cargo test -p nexus-ui --lib --features mascot` | passed | 329 passed, 0 failed; mascot-gated tests compile and pass |
| 2026-12-15 | `cargo clippy -p nexus-ui -p nexus-domain -p nexus-activity --all-targets --all-features` | passed | no warnings or errors |
| 2026-12-15 | Visual harness runs | passed | `tmp/visual175-git3` Git Review list in Russian UI, `tmp/visual175-search2` search typed into the field, `tmp/visual175-badge` badge repaint after a new file appeared, `tmp/visual175-bottom` tail padding |
| 2026-12-15 | `python3 scripts/i18n_catalog.py --check --report` | passed | 969 translated / 969 source ids (100.0 %), `Search changes…` translated |
| 2026-12-15 | `python3 scripts/static-validate.py` | passed | iteration-175 contract markers added |
| 2026-12-15 | `CARGO_INCREMENTAL=0 ./scripts/check.sh` | passed | exit 0; full gate log in `tmp/check175.log` |

## 9. Step log

- 2026-12-15 — Intake complete; working document created before any code edits; mapped all 11
  findings to code locations and hypotheses.
- 2026-12-15 — Started implementation: cursor default Block migration (`cursor_style_explicit`),
  `LayoutCommand::SetPaneCwd` + diff, then corrected the cwd authority so the GUI archive snapshot
  cwd wins over a legacy layout cwd and restored local panes spawn there.
- 2026-12-15 — Implemented terminal startup padding parity, tail padding owned by the last footer,
  the virtualized single-line all-files Git Review with search/navigation, 1.5 s Git badge polling,
  `close_tab_selection`, capture-phase pane focus and the local-icon spinner fix.
- 2026-12-15 — Unit tests green (`nexus-domain` 104, `nexus-activity` 20, `nexus-ui` 326 default /
  329 with mascot), clippy clean, i18n audit 970/970, static validation includes iteration-175
  contracts and ADR-0096/0097. Visual captures done (Git Review, search, badge repaint, tail
  padding).
- 2026-12-15 — Final cleanup: `git_watch_signature` is `#[cfg(test)]` (the active pane now polls
  the full Git context) and the mascot budget test is split from the unconditional topology
  polling test so the default feature set compiles.
- 2026-12-15 — Iteration report written and validated with `check_report.py`; full
  `CARGO_INCREMENTAL=0 ./scripts/check.sh` gate run.
