# Iteration 180 — Restore live tab status, Git Review panes and tab-scoped prompt history

Status: PARTIAL — code and automated checks complete; live daemon/UI manual check not run

## Task intake

User request (translated from Russian):

1. After a GUI restart with a live daemon (programs keep running), inactive tabs restore their
   status indicators (colored dots / spinner and the running program name in the tab's active
   pane) only after the tab is opened. The status must be restored immediately from the running
   daemon without switching to the tab.
2. A pane that is the built-in Git Review surface must restore its visibility and type after an
   app or daemon restart. The pane kinds must come from persisted storage (daemon layout plus
   archive) even when the daemon crashed or restarted and when the shell processes are cold, and
   certainly when the daemon is still alive.
3. Finish and adapt tab-specific prompt history (originally modeled after Warp) to the
   client/daemon architecture and split panes. Up/Down history in a tab/pane must show that tab's
   own history and must not fall back to the global shell history shared with other tabs.
4. Keep the architecture coherent: no duplicate history implementations, respect the
   client/server daemon model and split panes.

## Recon summary

- Tab strip reads status and title from the focused `PaneView` (`active_command_name`,
  `agent_tab_title`, `git_review_tab_title`, `activity_summary`). After a restart, inactive tabs
  are created as dormant placeholders from the archive. Their snapshot marks old running blocks
  as interrupted, and they are not attached to the daemon, so the strip shows idle state and the
  folder name until activation.
- `nexus-daemon` `PaneHost::latest_snapshot` contains the live blocks and agent status, but
  `PaneInfo` (`Request::ListPanes`) exposes only agent status and title. A background GUI poll of
  `ListPanes` can feed dormant tabs without blocking the UI thread.
- Git Review is UI state (`PaneView::git_review_open` plus a repository root) inside a normal
  local shell pane. It is written neither to the archive (`PersistedPaneState`) nor to the daemon
  layout (`LayoutPane`). Closing it clears only in-memory state.
- Tab-specific history identifiers (`tab_lineage_id`) exist in history storage, layout and archive,
  but split/duplicate panes are created with `new_local_at_cwd` / `new_workspace_from_command`,
  which allocate a fresh random lineage. Up/Down only reads the pane's own blocks plus the global
  `~/.zsh_history` prefetch (`prefetch_shell_history` -> `services.shell_history.search`), never
  the tab lineage in `HistoryService`. Dormant archive save also overwrites the focused pane key
  with the placeholder's fresh UUID, which breaks archive/layout matching for pane lineage,
  snapshots and drafts on the next restart.

## Acceptance criteria

1. With a live daemon, an inactive restored tab shows its running-program name (focused pane) and
   running-pane dots/spinner as soon as the daemon status arrives, without activation. Split tabs
   count running panes across all leaves.
2. A Git Review pane persists `repository_root` in both the daemon layout and the session archive.
   It restores the `Git` tab title on dormant tabs and reopens the review overlay after activation,
   with a live daemon, after a daemon restart, and with cold shells.
3. All panes of one tab (split, duplicate, SSH/local, restored) share one `tab_lineage_id`. Up/Down
   in any local pane uses that tab's own recorded commands (live blocks + hot cache + persistent
   history by lineage) and does not read global shell history. Ctrl+R remains the global search.
   History and lineage survive daemon restart and GUI restart for dormant tabs.
4. Existing builds/tests pass; new regression tests cover lineage unification, Git Review
   persistence mapping and tab-scoped history filtering.

## Code map

- `crates/nexus-ipc/src/lib.rs`: `PaneInfo` — add running command summary.
- `crates/nexus-daemon/src/main.rs`: `PaneHost::pane_info` — derive running command from the live
  snapshot.
- `crates/nexus-ui/src/workspace.rs`: dormant tab live status poll, tab title/activity/tooltip
  overlay, lineage propagation for splits, Git Review persistence mapping and restore.
- `crates/nexus-ui/src/pane.rs`: dormant live status fields, Git Review repository root field and
  restore, tab-scoped prompt history prefetch and Up/Down.
- `crates/nexus-domain/src/layout.rs`, `layout_diff.rs`: additive `LayoutPane::git_review_root`
  and `SetPaneGitReview` command.
- `crates/nexus-activity/src/lib.rs`, `layout_store.rs`: archive field and layout mapping.
- `crates/nexus-history/src/lib.rs`: hot-cache candidates filtered by `tab_lineage_id`.

## Plan

1. Add daemon `PaneInfo::running_command`; add dormant-tab status poll in workspace; update
   placeholder pane live fields; count running panes and agent state for split tabs.
2. Persist Git Review root through layout/archive, mirror through layout diff, restore on
   activation/adoption, and show `Git` title for dormant panes.
3. Fix lineage propagation and dormant pane-key preservation; replace local shell-history prefetch
   with tab-lineage history query; use lineage hot cache + prefetched history in Up/Down.
4. Add regression tests, run targeted tests and `./scripts/check.sh`, write ADR/CHANGELOG/report.

## Open questions

- None blocking. Git Diff mode has no UI switcher, so only open state and repository root are
  persisted.

## Verification log

- `./scripts/cargo-nexus.sh test -p nexus-history --lib tab_lineage_scopes` — passed (1 test).
- `./scripts/cargo-nexus.sh test -p nexus-activity --lib persisted_layout_unifies` — passed (1 test).
- `./scripts/cargo-nexus.sh test -p nexus-domain --lib git_review` — passed (2 tests).
- `./scripts/cargo-nexus.sh test -p nexus-domain --lib diff_updates_git_review` — passed (1 test).
- `./scripts/cargo-nexus.sh fmt --all` and `./scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` — passed after removing a duplicated attribute in `new_archived`.
- First `./scripts/check.sh` background run was interrupted during shell-syntax checks; test log showed 0 failed binaries, but no exit code was captured.
- Second `./scripts/check.sh` — passed, exit 0: static validation, i18n catalog, fmt, check, clippy `-D warnings`, workspace tests 1133 passed / 0 failed (87 test binaries/filters).
- Live GUI + daemon restart check — not run (working app/processes were not touched).

## Outcome notes

- SSH (direct) and remote-daemon history behavior was preserved per user instruction: host/template hot
  cache and remote shell-file prefetch remain for remote panes.
- Local tab history uses one shared `tab_lineage_id`, lineage-filtered hot cache and persistent
  history prefetch, and no longer reads the global shell-history file in Up/Down.
- Dormant archive saving now preserves daemon pane keys, split tree, per-pane records and the Git
  Review marker, so archive/layout matching no longer breaks on restart.
- `LayoutPane.git_review_root` and `PaneInfo.running_command` are additive optional fields with
  serde defaults; `SetPaneGitReview` requires the matching daemon build.
