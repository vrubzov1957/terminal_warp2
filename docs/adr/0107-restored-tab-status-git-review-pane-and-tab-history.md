# ADR-0107: Restore live tab status, Git Review panes and tab-scoped prompt history in the daemon model

**Status:** accepted
**Date:** 2026-12-22
**Iteration:** 180

## Context

Three behaviors regressed after the move to a daemon-owned PTY/layout model and split tabs:

1. After a GUI restart with a live daemon, inactive tabs are dormant placeholders that are not
   attached. Their archived snapshot marks old running blocks as interrupted, so the tab strip
   showed idle state and the folder name until the tab was activated.
2. The built-in Git Review surface is UI state on a normal local shell pane (`git_review_open`
   plus a repository root). It was stored neither in the daemon layout nor in the session archive,
   so it disappeared after a GUI restart, after a daemon restart, or with cold shells.
3. Split panes were created without inheriting the tab's `tab_lineage_id`, local Up/Down read
   only the pane's live blocks plus the global shell-history file (`~/.zsh_history`), and dormant
   archive saves overwrote the daemon pane key with a fresh placeholder key. Other tabs' commands
   therefore replaced the tab's own history, and lineage/archive matching broke on the next
   restart.

## Decision

1. **Dormant tab live status from the daemon.** `nexus_ipc::PaneInfo` gains an additive
   `running_command: Option<String>` field (`#[serde(default)]`), derived from the daemon pane's
   newest running block. While any tab is dormant, the GUI polls `ListPanes` every 600 ms on a
   background executor and writes the focused pane's running command, agent status, cwd and the
   count of running panes into the dormant placeholder. `Tab::activity_summary` uses that summary
   for dormant tabs. No pane is attached or resized by the poll.
2. **Git Review type persisted with the pane.** `LayoutPane` gains an additive
   `git_review_root: Option<String>` field and a new explicit `LayoutCommand::SetPaneGitReview`.
   The archive's `PersistedPaneState` gains `git_review_root: Option<PathBuf>` as a fallback. The
   GUI mirrors the open state into the layout diff, keeps the marker in dormant layout snapshots,
   shows the `Git` tab title on dormant tabs, and calls `PaneView::restore_git_review(root)` on
   activation, layout adoption and project restore. Closing the review clears the marker. Git
   Diff mode has no UI switcher, so only open state and repository root are persisted.
3. **One lineage per tab; tab-scoped local history.** Split, SSH, remote and duplicated-pane
   constructors take the source tab's lineage. Layout/archive merge assigns one
   `tab_lineage_id` to every leaf of the tab. Dormant archive saves preserve the daemon pane key,
   split tree, pane list and Git Review marker instead of replacing them with placeholder values.
   Local panes prefetch `HistoryService::search` filtered by `tab_lineage_id` and Up/Down combines
   the lineage hot cache, the pane's live blocks and that prefetch. Global shell history remains
   available through Ctrl+R, and direct SSH / remote-daemon panes keep their existing
   host/template history plus remote shell-file prefetch.

## Alternatives

- Attach every restored tab at startup to get snapshots: rejected; it would start PTY/resize
  work for inactive tabs and defeat dormant restoration.
- Persist Git Review as a new `LayoutPaneKind`: rejected; the pane is still a normal local shell
  and every kind check (spawn, project/SSH restore, homogeneous-tab validation) would need a new
  branch. A nullable marker on the pane is additive and keeps old layouts readable.
- Subscribe all panes for frame traffic to observe dormant tabs: rejected; a small `ListPanes`
  poll is read-only and cheaper.
- Keep the global shell-history file in local Up/Down as a fallback: rejected; it leaks commands
  from other tabs, which is the reported bug.

## Consequences

- Inactive tabs show running program names and dots/spinner shortly after launch with a live
  daemon, including split tabs, without visiting them.
- Git Review visibility and repository root survive GUI restart, daemon restart, cold shells and
  layout round-trips. The review diff is re-requested on restore.
- Local Up/Down is tab-scoped across panes and restarts. SSH and remote-daemon history behavior
  is unchanged.
- `LayoutPane` and `PaneInfo` changes are additive (optional fields with serde defaults); no
  protocol version bump is needed for JSON/self-describing layouts, while new `SetPaneGitReview`
  commands require the matching daemon build.
