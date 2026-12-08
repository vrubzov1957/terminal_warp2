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
- Until 156C-2 lands, the GUI still writes `open-sessions.json`; the daemon layout is exercised
  only by tests. Do **not** ship `nexus new/run/split` against this store before the GUI adopts it,
  or a CLI-created pane would be invisible.
- The split tree nests a new axis at the split leaf instead of flattening a same-axis parent. It is
  valid and simple; flattening can be a presentation optimisation later.
- `layout.json` grows with tabs/panes, not with output; the 8 MiB cap is a corruption guard, not a
  normal limit.
- Idempotency is per-process. A daemon restart forgets keys; clients that retry across a restart
  must first read the revision and compare ids.
- Remote panes fit without a second model: the session carries `RemoteDaemon { host_id }`, the leaf
  carries the same `pane_key` the reconnect path already reattaches.
