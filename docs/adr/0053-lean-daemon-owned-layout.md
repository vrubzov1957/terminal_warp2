# ADR-0053: A lean, daemon-owned layout with explicit commands

**Status:** accepted · **Date:** 2026-12-09 · **Iteration:** 156C-1

## Context

156 made `nexus-daemon` the single owner of PTYs, the VT model and the archive. The GUI still owns
sessions, tabs and the split tree and persists them in `open-sessions.json` (schema 4). That is why
156A can read, type, capture and wait, but cannot create or split anything: a CLI-created pane in a
GUI-owned tree would be invisible or would need a second layout writer.

ADR-0050 locked the direction: the daemon becomes the only layout writer. The open question was
the shape. Reusing `PersistedWorkspaceState` would drag `ProjectionSnapshot`, drafts and the
per-tab output archive into every layout read and write; a full-snapshot API would also let two
clients overwrite each other silently.

## Decision

**One lean model, explicit commands, one revision.**

- `nexus_domain::layout::WorkspaceLayout` holds sessions → tabs → a split tree of `pane_key`
  leaves, plus the owning `SessionEndpoint`. It never stores terminal output, drafts, snapshots
  or a GUI entity. Output stays in the existing archive, addressed by the same `pane_key`.
- Mutations are `LayoutCommand` values (`CreateSession`, `CreateTab`, `AddPane`, `SplitPane`,
  `MovePane`, `ClosePane`, `FocusPane`, rename, activate). Every successful command bumps one
  monotonic `revision`; a failed command changes nothing.
- A creating command takes `focus: bool`. The CLI default is `false`, so `nexus new/run/split`
  does not steal focus from an open GUI; the GUI passes `true` for its own actions.
- `LayoutStore` persists `layout.json` atomically (temp file, fsync, rename, 0600, 8 MiB cap). On
  the first start with no layout file it imports schema-4 `open-sessions.json` once. An empty
  topology imports as an empty layout and writes no file. Panes without a stored `pane_key` get a
  fresh key because there is no PTY to reattach.
- A corrupt/unreadable layout disables layout reads and mutations with an explicit error. It is
  never replaced by an empty layout, so a bad file cannot silently erase sessions.
- Protocol 3 adds `GetLayout` and `MutateLayout { expected_revision, idempotency_key, command }`.
  A stale `expected_revision` returns `Conflict`. A reused idempotency key returns the first
  reply from a bounded 64-entry cache, so a retried `new`/`split` cannot duplicate a pane.
- The daemon owns the service behind one mutex; handlers never mutate layout directly. The GUI
  adapter (156C-2) will read this revision and send commands instead of writing topology.

## Why not the alternatives

- **Reuse `PersistedWorkspaceState`** — it embeds up to 100 output blocks and a draft per tab.
  Layout reads would copy megabytes and every CLI call would touch the terminal archive.
- **Full-layout `PUT` with a revision** — simpler wire, but a client that read slightly late loses
  the other client's change or needs a merge. Explicit commands keep intent and make
  `move`/`split` deterministic.
- **Event sourcing / CRDT** — unnecessary for one daemon on one machine; revisions plus commands
  already reject stale writers and are far easier for a small team to maintain.

## Consequences

- Protocol 3 is a hard break: a 2 peer cannot decode layout messages. The daemon already rejects a
  mismatched protocol with an actionable message. Remote helpers installed by 157 must be rebuilt
  and reinstalled before a protocol-3 client can use them.
- Before 156C-2 the GUI still wrote `open-sessions.json` and the daemon layout was exercised only
  by tests. 156C-2 switched the GUI to daemon-first restore and explicit commands; keeping the
  order was still right because shipping `nexus new/run/split` first would have created invisible
  panes.
- The split tree nests a new axis at the split leaf instead of flattening a same-axis parent. It is
  valid and simple; flattening can be a presentation optimisation later.
- `layout.json` grows with tabs/panes, not with output; the 8 MiB cap is a corruption guard, not a
  normal limit.
- Idempotency is per-process. A daemon restart forgets keys; clients that retry across a restart
  must first read the revision and compare ids.
- Remote panes fit without a second model: the session carries `RemoteDaemon { host_id }`, the leaf
  carries the same `pane_key` the reconnect path already reattaches.

## 156C-2 addendum (2026-12-09)

The GUI is now a client of this model. The following details extend, and do not replace, the
decision above.

- **Startup reads the daemon first.** The window reads `GetLayout` and converts the layout into its
  restore shape with `nexus_activity::persisted_from_layout`; `open-sessions.json` contributes only
  snapshots, drafts and shell lineage. The archive is no longer a competing topology.
- **Mirroring is a diff, not a snapshot write.** `nexus_domain::layout_diff::diff_layouts(base,
  current)` turns one local topology change into explicit commands. `CreateSession` and
  `CreateTab` accept the id the GUI already minted, so a mirrored object keeps its identity.
  `LayoutSession.project_workspace_id`, `LayoutTab.tab_lineage_id` and dormant-tab entries survive
  the round trip; `LAYOUT_SCHEMA_VERSION` is 2.
- **One action, one revision, one event.** `MutateLayoutBatch` applies several commands atomically,
  persists once and sets the revision once. The daemon then broadcasts
  `ServerEvent::LayoutChanged { revision }`. The client exposes it through a multi-subscriber
  channel separate from the single-consumer pane event stream, so every window can mirror it.
- **Adoption is daemon-authoritative.** A newer revision is adopted when the GUI has no unsynced
  local change. When both changed, the GUI adopts the daemon layout and reports the discarded local
  change. Pane entities are reused by `pane_key`; a CLI-added pane is created lazily and attached
  through the normal daemon path.
- **Focus stays explicit.** `FocusPane` activates. The mirror-only commands (`CloseSession`,
  `CloseTab`, `MoveSession`, `MoveTab`, `UpdateTab`, `SetTabSplit`, `SetSessionActiveTab`,
  `SetTabFocus`) do not change app-wide focus. A CLI `new`/`run`/`split` defaults to `focus:false`;
  adoption moves keyboard focus only if the active tab or focused pane actually changed.
- **Ordering is crash-safe both ways.** The CLI spawns the pane before the batch and closes it if
  the batch fails; the GUI writes the layout before the pane bootstrap attaches. A crash in either
  window leaves a layout leaf whose process appears on the next attach, never a hidden pane.
- **Batch idempotency composes with revision guards.** The GUI derives an idempotency key from the
  base revision and the command list, so a retried batch returns the first reply. The CLI retries a
  conflicted batch on the newer layout with the same key. Idempotency remains per-process, as
  recorded above.
- **Scope.** CLI layout mutation is local-only; `ssh://` endpoints are refused until 157 owns
  remote layout. External adoption of a remote/project leaf created by another client is also 157:
  the tab stays dormant and uses the normal connect path on activation.
