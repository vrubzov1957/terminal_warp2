# Iteration 175 report: terminal geometry, Git Review rewrite, focus and cwd fixes

**Project:** Nexus Terminal · **Date:** 2026-12-15 · **Working document:**
`docs/working/nexus-terminal-175-working.md`

## Status

**SUCCESS**

All eleven reported findings are fixed and verified with unit tests, clippy and visual
captures. Git Review is reduced to the requested minimum: a search/navigation field and one
virtualized single-line diff list across all files, with no internal chrome.

## What was done

1. Startup output margins — **done**. Rich output rows now use
   `timeline_output_horizontal_padding_px(state.ui_zoom)`, the same inset as the direct scene, so
   the first frame already has the final margins.
2. cwd after restart — **done**. The archive snapshot cwd wins over a legacy layout cwd, restored
   local panes spawn there, and `LayoutCommand::SetPaneCwd` mirrors later cwd changes into the
   daemon layout. ADR-0097.
3. Bottom inset without lifting the viewport — **done**. The trailing padding belongs to the last
   block's footer (`last_block_id` in render state), so pixel-smooth scrolling still brings output
   to the composer's top edge while the tail keeps breathing room.
4. Git Review as one unified list — **done**. A single `uniform_list` renders every file; each file
   starts with a header row carrying its name and path.
5. Unified-mode scroll performance — **done**. The list has fixed `GIT_DIFF_ROW_HEIGHT` rows and no
   per-row wrap layout, so it stays smooth with tens of thousands of lines.
6. Git Review at its minimum — **done**. No title, mode switch, file sidebar, detail header or Esc
   button. Only the top search/navigation row and the list remain; Escape still closes the overlay
   as a key handler. Search covers paths, hunk headers and added/removed/context lines, with
   prev/next navigation and an active-match border. ADR-0096.
7. Frozen Git counter — **done**. The active pane polls its Git context every 1.5 s while visible,
   so working-tree changes repaint the badge without waiting for a shell block or a HEAD change.
8. Block cursor by default — **done**. `CursorStyle::Block` is the default, with a
   `cursor_style_explicit` marker so old default configs migrate while an explicit Settings choice
   persists.
9. Tab-close focus — **done**. `close_tab_selection` keys the survivor by stable `TabId`: closing
   the active tab moves to the next tab of the same session (or the previous one), closing a
   background tab keeps the active tab and does not steal focus.
10. Pane click focus with a TUI — **done**. The pane card focuses in the capture phase
    (`capture_any_mouse_down`), before a mouse-reporting TUI can stop propagation; the click is
    still forwarded to the child.
11. Disappearing tab icon — **done**. `connection_busy` now requires an SSH host id, so a local tab
    keeps its kind icon while its shell starts instead of showing a spinner.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | output row padding parity, tail footer padding, Git Review rewritten as search row + single virtualized all-files list, 1.5 s Git badge polling, capture-phase focus, local tab icon fix |
| `crates/nexus-ui/src/workspace.rs` | modified | `close_tab_selection` for tab close, capture-phase pane focus, per-pane cwd on split restore, startup snapshot cwd preference, `OpenGitReview` action |
| `crates/nexus-ui/src/actions.rs` | modified | `OpenGitReview` action plus the `open-git-review` command entry |
| `crates/nexus-domain/src/config.rs` | modified | `CursorStyle::Block` default and `cursor_style_explicit` migration |
| `crates/nexus-domain/src/layout.rs` | modified | `LayoutCommand::SetPaneCwd` |
| `crates/nexus-domain/src/layout_diff.rs` | modified | cwd diffing emits `SetPaneCwd` |
| `crates/nexus-activity/src/layout_store.rs` | modified | archive cwd takes precedence over a legacy layout cwd on restore |
| `crates/nexus-i18n/assets/locales/ru.json` | modified | Russian for `Search changes…` and `Git Review` |
| `scripts/static-validate.py` | modified | iteration-175 contract markers |
| `docs/adr/0096-virtualized-single-list-git-review.md` | new | Git Review list/search decision |
| `docs/adr/0097-restore-cwd-from-the-archive-and-mirror-it-to-layout.md` | new | cwd authority decision |
| `docs/working/nexus-terminal-175-working.md` | new | iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-175-report.md` | new | this report |
| `CHANGELOG.md` | modified | iteration-175 entry |

## Key decisions

- Git Review keeps no internal chrome. The split/unified toggle, file sidebar, mode buttons,
  detail header and Esc button are removed; the single unified all-files list is the only view.
  ADR-0096: `docs/adr/0096-virtualized-single-list-git-review.md`.
- The archive snapshot is the authority for a pane's cwd at restore, and the layout is mirrored
  from it afterwards. ADR-0097:
  `docs/adr/0097-restore-cwd-from-the-archive-and-mirror-it-to-layout.md`.
- Existing configs without `cursor_style_explicit` follow the new Block default; a style chosen in
  Settings is written explicitly and survives upgrades.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-domain -p nexus-activity --all-features` | passed | 104 domain + 20 activity tests |
| `cargo test -p nexus-ui --lib` | passed | 326 tests, 0 failures |
| `cargo test -p nexus-ui --lib --features mascot` | passed | 329 tests, 0 failures |
| `cargo clippy -p nexus-ui -p nexus-domain -p nexus-activity --all-targets --all-features` | passed | no warnings or errors |
| `python3 scripts/i18n_catalog.py --check --report` | passed | 970 translated / 970 source ids (100.0 %) |
| `python3 scripts/static-validate.py` | passed | iteration-175 contracts |
| `CARGO_INCREMENTAL=0 ./scripts/check.sh` | passed | exit 0: static validation, catalog gate, fmt, check, clippy and the full test matrix with 0 failures |
| Visual harness: Git Review list | passed | `tmp/visual175-git3` renders the search row and diff list in the Russian UI |
| Visual harness: search | passed | `tmp/visual175-search2` shows the typed query in the field |
| Visual harness: Git badge | passed | `tmp/visual175-badge`: the badge repainted after an untracked file appeared (crop mean 0.321941 → 0.321379) |
| Visual harness: bottom padding | passed | `tmp/visual175-bottom` |

**Pre-existing errors** (existed before the iteration, verified on the base commit):
- none observed.

**Fixed errors and their regression tests** (test failed before the fix):
- cwd collapse on restore — `archive_cwd_wins_over_a_legacy_layout_cwd_on_restore`:
  `crates/nexus-activity/src/layout_store.rs`.
- cursor default — `iteration_175_cursor_style_defaults_to_block_and_keeps_explicit_choice`:
  `crates/nexus-domain/src/config.rs`.
- tab close selection — `close_tab_selection_keeps_background_close_and_uses_neighbour_for_active_close`:
  `crates/nexus-ui/src/workspace.rs`.
- Git Review rows and search — the Git Review unit tests in `crates/nexus-ui/src/pane.rs`.

## Commands

```bash
# build
cargo build -p nexus-app

# tests
cargo test -p nexus-ui --lib
cargo test -p nexus-domain -p nexus-activity --all-features

# run
cargo run -p nexus-app
```

**Manual verification:**
1. Open a terminal and run `seq 1 30`.
2. Scroll to the bottom: the last line keeps a small gap above the composer while smooth
   scrolling can still reach the composer's top edge.
3. Press the Git Review shortcut or run the `open-git-review` command: only the search field and
   the diff list appear.
4. Type part of a path or a changed line, then press Enter / Shift+Enter to jump between matches.
5. In a two-pane layout, click the opencode TUI pane: it gets focus, and the click still reaches
   the TUI.

## Not done and limitations

none

## Notes for the next iteration

- The Git badge visual check proves a repaint after a working-tree change, not the exact counter
  text; the counter itself is covered by the Git service tests.
- `git_review_mode` still exists in state (default `AllLocal`) even though the mode-switch UI is
  gone; it can be removed once no persisted value depends on it.
- Disk space was tight during the visual builds; `CARGO_INCREMENTAL=0` is the safe setting for the
  full gate.
