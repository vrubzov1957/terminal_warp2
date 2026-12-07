# ADR 0045 — Kind-aware splits, split restore and the composer-attached picker

- **Status:** accepted (iteration 152)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0040 (split panes), ADR 0044 (Rex chrome and overlay focus), iteration 152 working
  document and report

## Context

Iteration 152 had to finish the split work from 151 and remove the remaining usability failures the
maintainer hit while using the build:

- SSH and project tabs could not split at all; only a local tab could.
- A split SSH tab or project tab came back as one pane after a restart: the archived `panes` array
  and `split` tree were written but ignored for non-local kinds.
- History and file search were a composer-attached list with two-line rows and a descriptive footer,
  then briefly a centered command-palette panel; the maintainer asked for a tighter shape pinned
  exactly above the input.
- The Hosts manager still had a 228 px navigation column and five placeholder pages.
- There was no automated proof that tabs, leaves, focus or the active title survive a restart.
- Switching vertical tabs and toggling vertical mode paid a synchronous PTY resize/reflow on the
  newly visible pane and could stall for 1–2 s.

## Decision

### 1. Pane kind is pane data, not a tab enum

`PaneView` already knows its `SessionCommand` and, for project leaves, its `WorkspacePaneContext`.
`new_pane_like` clones the local cwd or the stored project command/context, so Split and Duplicate
produce the same kind as the source pane. The old "local tab only" split guard is gone. A tab stays
homogeneous because the split factory derives from the source leaf, not from a global mode.

### 2. SSH splits open a connection, project splits clone the session plan

- An SSH split resolves the saved host and calls `services.ssh.open_terminal` asynchronously. The new
  pane is inserted at the pane id captured before the await, so a focus change during connection
  setup cannot move the split.
- A project split clones the stored `SessionCommand` and `WorkspacePaneContext` through
  `new_workspace_from_command`; each leaf gets its own environment/startup context.
- Status and authentication prompts remain keyed by host. That is a documented limitation, not a
  hidden one: two leaves of the same host share the status row.

### 3. Persistence stays schema 3; restore rebuilds the tree

`PersistedPaneState.pane_kind` and `PersistedSplitNode` already describe every leaf. Schema 4 would
add resumable connection metadata, which is not needed for the topology itself. The dormant-tab
activation now:

- rebuilds every archived leaf (`new_restored_ssh` / `new_restored_workspace`),
- seeds each leaf's snapshot and draft,
- runs `build_restored_split` and `SplitTree::from_parts` with the archived focused pane.

SSH leaves reuse the control-master terminal command, so OpenSSH multiplexes the channels. Project
leaves clone the archived `WorkspaceSessionPlan`. A missing or partial node still falls back to the
first recoverable leaf; nothing is silently merged. If archived leaves disagree with the tab-level
kind (or SSH host / project root) — for example a hand-edited or downgraded archive — restore logs a
warning, raises a Warning notification (SSH also appends it to the host log) and keeps only the
focused leaf instead of faking a homogeneous tab. One project tab owns one
`(workspace_id, generation)` plan; split and duplicate clone the captured command and context and
never re-resolve the definition.

### 4. Search is a compact composer-attached panel

`History` and `WorkspaceSearch` are one-line 28 px rows, anchored above the composer at the console
width and painted with the console background. There is no title row, no footer hint and no empty
card: when the picker has no matches the panel paints nothing. The rank order stays inverted
(best/newest nearest the input). Completion, commands and skills keep their existing presentation.

### 5. Hosts is one full-width page

The 228 px navigation column and the five placeholder pages are removed. Hosts renders as a
full-width page with a Back button, header actions, and one even row per host in the 151 visual
language. `open-hosts` is a first-class command; the old `Toggle Hosts / SSH` entry point still opens
the side panel for live-session management.

### 6. The harness proves restore, not just pixels

`scripts/visual_test.sh --relaunch` starts a second process on the same isolated HOME. With
`NEXUS_VISUAL_TEST_TOPOLOGY_PATH` set, the app writes `topology-runN.json` (tabs, titles, pinned
flags, leaf kinds, project flag, focus, drafts). The manifest gains a `restored` section and exits 4
when the active tab's title, pane count, kinds, drafts or focus differ from the first run. The same
harness gained `--seed-history` so history/search screenshots do not depend on the developer's real
shell history.

### 7. Surface frame reads never block the UI thread

`terminal_surface.rs` and `ghostty_surface.rs` expose `try_frame_for_active_block` and
`try_frame_for_viewport`. A pane that loses the engine mutex keeps its cached frame and requests
another repaint instead of waiting for the PTY resize/reflow.

## Consequences

- Split/duplicate is uniform across local, SSH and project tabs.
- A restart preserves SSH and project split topology on schema 3.
- Per-leaf SSH status is keyed by `connection_id`, a failed leaf can be reconnected in place through
  `SplitTree::replace_pane`, and the auth sheet names the owning pane.
- The relaunch assertion only compares the active tab in detail because other tabs stay dormant until
  opened; tab count and active index are still compared.
- Latency is measured with an in-app action→first-render probe (self-capture pollutes frame time).
  Layout-only config changes are persisted off the UI thread and installed fonts are cached, which
  removed the two ~120 ms hotspots; measured p95 is ≤ ~18 ms.
