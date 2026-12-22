# Iteration 180 report: restored tab activity, persisted Git Review pane, tab-scoped prompt history

**Project:** Nexus Terminal · **Date:** 2026-12-22 · **Working document:** `docs/working/nexus-terminal-iteration-180-working.md`

## Status

**PARTIAL**

All requested code items are implemented and the full gate passes (1133 tests, clippy `-D warnings`, fmt, static validation, i18n). Live GUI + daemon restart behavior was not visually verified on a running window.

## What was done

By task item number.

1. **Inactive restored tabs get live status without being opened — implemented (unit-tested mapping, live UI not visually verified).**
   `nexus_ipc::PaneInfo` now carries `running_command: Option<String>` (`#[serde(default)]`), filled by `PaneHost::pane_info` from the newest running block of the daemon's live snapshot (`crates/nexus-daemon/src/main.rs`, `crates/nexus-ipc/src/lib.rs`). While any restored tab is dormant, `WorkspaceView::ensure_daemon_status_clock` polls `DaemonClient::list_panes()` every 600 ms on a background executor and `apply_daemon_pane_status` writes focused-pane running command, agent status, cwd and total running-pane count into the dormant placeholder (`PaneView::apply_daemon_live_status`). `Tab::activity_summary` uses that summary for dormant tabs; `active_command_name`, `active_command_line` and `has_running_job` fall back to the live command. No pane is attached or resized by the poll. Evidence: code paths above; `./scripts/check.sh` passed.

2. **Git Review pane visibility/type persists and restores — implemented (unit-tested).**
   `LayoutPane` gains additive `git_review_root: Option<String>` and `LayoutCommand::SetPaneGitReview` applies/clears it (`crates/nexus-domain/src/layout.rs`); `layout_diff` emits the command on change (`crates/nexus-domain/src/layout_diff.rs`). The archive's `PersistedPaneState` gains `git_review_root: Option<PathBuf>` as fallback, mapped both ways in `crates/nexus-activity/src/layout_store.rs`. The GUI mirrors the open review root into the layout diff and archive signature (`workspace_layout_snapshot`, `persisted_workspace_state`), shows the `Git` title for dormant tabs (`new_archived` receives the persisted root), and restores the overlay through `PaneView::restore_git_review` on local/split activation, project restore and adopted-layout creation; `close_git_review` clears it. Git Diff mode has no UI switcher, so only open state and repository root are stored. Evidence: unit tests `git_review_marker_round_trips_and_clears`, `diff_updates_git_review_root_with_set_pane_git_review`, `persisted_layout_unifies_tab_lineage_and_keeps_git_review_root` passed; ADR-0107.

3. **Tab-specific prompt history adapted to daemon + splits — implemented (unit-tested, SSH preserved).**
   Split/SSH/remote pane constructors now take the source tab's `tab_lineage_id`, and `new_pane_like` plus SSH split/reconnect paths pass it (`crates/nexus-ui/src/workspace.rs`, `crates/nexus-ui/src/pane.rs`). `persisted_from_layout` assigns one tab lineage to every leaf, and dormant archive saves preserve daemon pane keys, pane list, split tree and lineage instead of overwriting them with placeholder keys. Local panes prefetch `HistoryService::search` filtered by `tab_lineage_id`; Up/Down combines `HistoryService::hot_candidates_for_tab_lineage` (new method in `crates/nexus-history/src/lib.rs`), pane blocks and that prefetch, and no longer reads the global shell-history file. Ctrl+R remains global. Per the user's note, direct SSH and remote-daemon panes keep the existing host/template hot cache and remote shell-file prefetch. Evidence: unit test `tab_lineage_scopes_sqlite_and_hot_cache_history` passed; ADR-0107.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ipc/src/lib.rs` | modified | `PaneInfo.running_command` additive field |
| `crates/nexus-daemon/src/main.rs` | modified | derive `running_command` in `pane_info` |
| `crates/nexus-domain/src/layout.rs` | modified | `LayoutPane.git_review_root`, `SetPaneGitReview` command and handling, test |
| `crates/nexus-domain/src/layout_diff.rs` | modified | emit `SetPaneGitReview`, test |
| `crates/nexus-activity/src/lib.rs` | modified | `PersistedPaneState.git_review_root`, `focused_git_review_root` helper |
| `crates/nexus-activity/src/layout_store.rs` | modified | map Git Review root both ways, unify tab lineage, regression test |
| `crates/nexus-history/src/lib.rs` | modified | `hot_candidates_for_tab_lineage`, regression test |
| `crates/nexus-ui/src/pane.rs` | modified | dormant live status fields, Git Review root restore/accessor, tab-scoped history prefetch and Up/Down |
| `crates/nexus-ui/src/workspace.rs` | modified | daemon status poll, dormant activity summary, Git Review persistence/restore, lineage propagation, dormant archive preservation |
| `crates/nexus-cli/src/commands/layout.rs`, `crates/nexus-cli/src/target.rs`, `crates/nexus-daemon/src/layout.rs`, `crates/nexus-daemon/tests/daemon_client.rs` | modified | struct literal fields for new optional layout/IPC fields |
| `docs/adr/0107-restored-tab-status-git-review-pane-and-tab-history.md` | new | architecture decision |
| `CHANGELOG.md` | modified | Iteration 180 section |
| `docs/working/nexus-terminal-iteration-180-working.md` | new | iteration memory |

## Key decisions

- Poll `ListPanes` off the UI thread while dormant tabs exist, instead of attaching them or subscribing all panes for frames — ADR-0107.
- Keep Git Review as a marker/root on a normal shell pane in layout and archive, instead of adding a new pane kind — ADR-0107.
- One `tab_lineage_id` per tab across all split leaves; local Up/Down uses lineage history only; direct SSH / remote-daemon keeps host/template history — ADR-0107 and user clarification.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `./scripts/cargo-nexus.sh test -p nexus-history --lib tab_lineage_scopes` | passed | 1 test |
| `./scripts/cargo-nexus.sh test -p nexus-activity --lib persisted_layout_unifies` | passed | 1 test |
| `./scripts/cargo-nexus.sh test -p nexus-domain --lib git_review` | passed | 2 tests |
| `./scripts/cargo-nexus.sh test -p nexus-domain --lib diff_updates_git_review` | passed | 1 test |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | after removing a duplicated attribute in `new_archived` |
| `./scripts/check.sh` (first background run) | interrupted | shell polling command was interrupted; log showed no failed test binaries but no exit code |
| `./scripts/check.sh` (second run) | passed | exit 0: static validation, i18n, fmt, check, clippy `-D warnings`, workspace tests 1133 passed / 0 failed |
| Visual / manual UI + live daemon restart check | not run | running app/processes were not touched; needs a manual check |

**Pre-existing errors** (existed before the iteration): none observed; `./scripts/check.sh` passed at the end.

**Fixed errors and their regression tests**:
- Duplicated `#[allow(clippy::too_many_arguments)]` on `new_archived` blocked clippy; removed one attribute; clippy passed.
- New layout_store test initially hit an out-of-range pane index and a borrowed-value compile error; test fixed and passes.

## Commands

```bash
# checks
./scripts/cargo-nexus.sh test -p nexus-history --lib tab_lineage_scopes
./scripts/cargo-nexus.sh test -p nexus-activity --lib persisted_layout_unifies
./scripts/cargo-nexus.sh test -p nexus-domain --lib git_review
./scripts/cargo-nexus.sh test -p nexus-domain --lib diff_updates_git_review
./scripts/check.sh

# run
just run
```

**Manual verification:**
1. Start the app with the daemon, run `sleep 60` in two tabs (one split into two panes running commands), quit and reopen the GUI. Without opening inactive tabs, check their strip titles (running program name) and dots/spinner.
2. Open Git Review in a split pane, quit and reopen the GUI; also restart the daemon or kill the shells and reopen. The pane must restore as `Git` and reopen the review diff for the same repository. Close the review, restart again, and confirm it restores as a normal shell.
3. In tab A run `echo tab-a`; in tab B run `echo tab-b`. Split tab A and press Up in the new pane: it must show tab A's commands, not tab B's or global shell history. Reopen the app/daemon and repeat in both panes. In an SSH tab confirm host history still appears.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live GUI + daemon restart visual check | Running app/daemon/DB were not touched; no visual harness run this iteration | Manual steps above; automated checks passed in `docs/working/nexus-terminal-iteration-180-working.md` |
| Persist Git Diff mode | No UI switcher or mode mutation exists; `git_review_mode` stays on its default | `crates/nexus-ui/src/pane.rs`; ADR-0107 |
| Tab-specific history for direct SSH / remote-daemon panes | Deliberately kept host/template history per user instruction to avoid overcomplicating SSH history | ADR-0107; `PaneView::navigate_prompt_history` |

## Notes for the next iteration

- Verify dormant live status against a live daemon: confirm `PaneHost.latest_snapshot` is updated for unattached panes and that the 600 ms poll matches tab strip expectations.
- If Git Review gains a diff-mode switcher, extend `LayoutPane.git_review_root` / archive to store the mode.
- Consider a `PaneInfo` test that asserts `running_command` follows the newest running block across command start/finish.
