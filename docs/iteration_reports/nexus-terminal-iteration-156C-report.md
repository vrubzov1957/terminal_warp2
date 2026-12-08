# Iteration 156C report: daemon-owned layout (156C-1)

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:**
`docs/working/nexus-terminal-iteration-156C-working.md`

## Status

**PARTIAL — 156C-1 landed; 156C-2 (GUI adoption + CLI) is not started.**

The lean layout model, the atomic daemon store, the one-time schema-4 import and protocol 3 are
implemented and tested. The GUI still owns and writes `open-sessions.json`, and
`nexus new|run|split` are deliberately not registered: shipping them before the GUI can adopt a
daemon-created leaf would produce an invisible pane or a second layout writer.

## What was done

1. **Lean layout model** — **done**. `nexus_domain::layout::WorkspaceLayout` holds sessions → tabs
   → a split tree of `pane_key` leaves and the owning `SessionEndpoint`. It stores no output,
   drafts or snapshots. `LayoutCommand` covers create session/tab/pane, split, move, close, focus,
   activate and rename; every success bumps one revision. `normalize()` repairs trees and stale
   focus; `validate()` is strict. Seven unit tests.
2. **Atomic store and one-time import** — **done**. `LayoutStore` writes `layout.json` with a temp
   file + fsync + rename, 0600 permissions and an 8 MiB guard. `layout_from_persisted` maps the
   schema-4 GUI topology once, preserves `pane_key`, generates a key only when the old archive had
   none, and converts persisted split indices to pane leaves. An empty topology imports as empty
   and creates no file. Four unit tests.
3. **Daemon-owned service** — **done**. `LayoutService` loads the layout at daemon start behind one
   mutex, applies one command at a time, persists before swapping memory, rejects a stale
   `expected_revision` with `Conflict`, and replays an idempotency key from a bounded 64-entry
   cache. A corrupt store disables reads/mutations with an explicit error instead of overwriting
   the file. Five unit tests.
4. **Protocol 3 and client API** — **done**. `nexus-ipc` adds `GetLayout` and
   `MutateLayout { expected_revision, idempotency_key, command }` plus `Response::Layout`.
   `DaemonClient::layout()` and `mutate_layout()` expose both. `PROTOCOL_VERSION` is 3.
5. **End-to-end restart test** — **done**. A real daemon creates session/tab/pane, splits, rejects
   a stale revision, replays an idempotent create, then reloads revision 4 with the same pane keys
   after a process restart.
6. **GUI adapter** — **not done**. The workspace still serializes its own topology and does not
   read `layout.json`; no layout change events exist yet.
7. **CLI commands** — **not done**. `nexus new|run|split` are blocked on the GUI adapter so a
   daemon-created pane cannot be invisible.
8. **Layout events** — **not done**. C4 needs `layout_changed` with a revision to let an open GUI
   adopt external changes without polling or a second writer.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-domain/src/layout.rs` | new | Lean layout types, commands, revision, normalize/validate, 7 tests. |
| `crates/nexus-domain/src/lib.rs` | modified | Register/export the layout module. |
| `crates/nexus-activity/src/layout_store.rs` | new | Atomic `layout.json`, one-time topology import, 4 tests. |
| `crates/nexus-activity/src/lib.rs` | modified | Layout store module and exports. |
| `crates/nexus-activity/Cargo.toml` | modified | `uuid` for parsing persisted ids and generating missing pane keys. |
| `crates/nexus-daemon/src/layout.rs` | new | `LayoutService`: load, mutate, persist, conflict/idempotency, 5 tests. |
| `crates/nexus-daemon/src/main.rs` | modified | `mod layout`, `DaemonState.layout`, `GetLayout`/`MutateLayout` handlers, store at `<data-dir>/layout.json`. |
| `crates/nexus-ipc/src/lib.rs` | modified | Protocol 3, layout requests/response, `LayoutCommand`/`LayoutResult` imports. |
| `crates/nexus-client/src/lib.rs` | modified | `layout()` and `mutate_layout()`. |
| `crates/nexus-daemon/tests/daemon_client.rs` | modified | Layout create/split/conflict/idempotency/restart e2e. |
| `crates/nexus-cli/tests/cli_daemon.rs` | modified | Status protocol expectation 3. |
| `docs/adr/0053-lean-daemon-owned-layout.md` | new | Model/store/protocol decision and alternatives. |
| `docs/working/nexus-terminal-iteration-156C-working.md` | modified | C0 revalidation, C1–C3 status, implementation log, gaps. |
| `docs/working/nexus-terminal-roadmap-152-158.md` | modified | 156C-1 partial, 156C-2 next. |
| `CHANGELOG.md` | modified | 156C-1 entry and the deliberate C2 boundary. |

## Key decisions

- **Lean model, not `PersistedWorkspaceState`** — ADR-0053. The topology carries output and drafts;
  a layout read must not copy megabytes or touch the terminal archive.
- **Explicit commands, not a full-layout write** — ADR-0053. A stale writer gets `Conflict` instead
  of silently overwriting a CLI split; every command maps to the same GUI action.
- **One-time import, then the daemon is the only writer** — ADR-0053. The import preserves
  `pane_key`; the GUI adapter is the remaining switch.
- **Corrupt layout fails closed** — an unreadable `layout.json` blocks mutations rather than
  replacing the user's sessions with an empty layout.
- **CLI stays blocked until the GUI can adopt** — 156C-2. The alternative (registering the
  commands now) would create panes no window shows, which is exactly the failure ADR-0050 forbids.
- **Protocol bump is explicit** — 3. A 2 peer is rejected with an actionable message; remote
  helpers from 157 must be rebuilt/reinstalled before a 3 client uses them.

## Architecture review (156C-1)

**Verdict: the foundation is sound for a small team, but 156C is not functionally complete.**

- **Single writer is prepared, not switched.** `LayoutService` is the only component that mutates
  `layout.json`, and handlers never touch it directly. However, the GUI still writes
  `open-sessions.json`; until 156C-2 the daemon layout is a parallel, test-only store. This is safe
  only because no CLI command is registered yet. Registering `new/run/split` before the GUI adapter
  would create exactly the invisible-pane/second-writer failure ADR-0050 forbids.
- **Transport-neutral identity.** Sessions carry `SessionEndpoint` and leaves carry `pane_key`, so
  local and remote daemons use the same model and the 157 reconnect path reattaches the same key.
  Output/drafts stay in the archive; the layout is a few kilobytes, not a second terminal store.
- **Predictable concurrency.** One mutex, one revision, explicit commands, `Conflict` on a stale
  writer, and a bounded idempotency cache. No CRDT, no merge, no event loop to reason about.
- **Fail-closed persistence.** Atomic write before the in-memory swap; a corrupt file disables
  mutation instead of erasing sessions. This is the right default for user data.
- **Maintainability.** Roughly 900 lines across domain/activity/daemon including tests, with one
  obvious seam per layer. A small team can debug it from `layout.json` plus the command enum.
- **Why it is not Rex-functional yet.** Rex creates sessions/tabs/panes from the CLI and adopts
  them in an open app. Nexus has the model, store and protocol calls, but no layout event, no GUI
  reconciler and no `nexus new|run|split`. Those are C4/C5, and the report must stay PARTIAL until
  they land.
- **Next risks.** Live adoption in C4 is the hard part: map daemon leaves to existing pane entities
  by `pane_key`, preserve split/close animation and drafts, and ignore the echo of a GUI-originated
  command. Pane creation must be ordered with the layout write so a crash cannot orphan a leaf.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-domain layout` | passed | 7 tests: round-trip, split/revision, close/collapse, move, normalize, duplicate/empty, focus=false. |
| `cargo test -p nexus-activity layout_store` | passed | 4 tests: round-trip/missing, newer schema, topology import/keys, no reimport. |
| `cargo test -p nexus-daemon layout` | passed | 5 tests: persist/reload, conflict, idempotency, split/close, corrupt store. |
| `cargo test -p nexus-daemon --test daemon_client layout_mutations` | passed | Real daemon; revision 4 and pane keys survive a restart; stale write rejected. |
| `cargo clippy -p nexus-domain -p nexus-activity -p nexus-ipc -p nexus-daemon -p nexus-client -p nexus-cli -p nexus-ui -p nexus-app --all-targets -- -D warnings` | passed | No warnings. |
| `cargo test --workspace` | passed | 867 tests / 76 suites, 0 failed. |
| `scripts/static-validate.py` | passed | Static contract checks. |
| Protocol-3 helper rebuild + install on `root@203.0.113.10` | passed | 6.8 MB musl helper (`68ec5248…`), `-S nexus157 status` → `protocol: 3`, remote pane detach/reattach e2e passed. |
| GUI visual run | not run | No GUI-visible change in 156C-1; the existing 152/155/156/157 tests are the gate for C4. |

**Pre-existing errors:** none found in the touched crates on the base commit.

**Fixed errors and their regression tests:**
- Importing an empty topology synthesized an empty `Main` session and persisted it — fixed by
  returning `WorkspaceLayout::default()` when both topology tabs and sessions are empty; covered by
  the store round-trip test.
- A corrupt `layout.json` could have been replaced on the next mutation — `LayoutService` keeps
  `load_error` and fails closed; covered by `corrupt_layout_disables_mutations`.
- A stale writer could overwrite a newer layout — `expected_revision` returns `Conflict`; covered
  by the service and daemon e2e tests.

## Commands

```bash
# model/store/daemon unit tests
cargo test -p nexus-domain layout
cargo test -p nexus-activity layout_store
cargo test -p nexus-daemon layout

# real daemon layout e2e (create, split, conflict, idempotency, restart)
cargo test -p nexus-daemon --test daemon_client layout_mutations -- --nocapture

# checks
cargo clippy -p nexus-domain -p nexus-activity -p nexus-ipc -p nexus-daemon \
  -p nexus-client -p nexus-cli -p nexus-ui -p nexus-app --all-targets -- -D warnings
cargo test --workspace
scripts/static-validate.py
```

**Manual verification:**
1. Start `nexus-daemon --socket /tmp/layout.sock --data-dir /tmp/layout-home`.
2. With a protocol-3 client, `GetLayout` returns `revision: 0`; create a session/tab/pane.
3. Stop and restart the daemon with the same `--data-dir`; `GetLayout` returns the same revision
   and pane keys.
4. Send an old `expected_revision`; the reply is `Conflict` and the layout is unchanged.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| GUI reads/sends the layout | C4 is a live-workspace migration and needs layout events | working doc §14; `persisted_workspace_state` unchanged |
| `nexus new|run|split` | Blocked on GUI adoption; otherwise invisible panes | working doc C5, ADR-0053 |
| Layout change events | C4 needs them; no consumer before the adapter | `nexus-ipc` has no `ServerEvent::LayoutChanged` |
| Pane spawn ordering | C5 must create layout + `CreateOrAttachPane` idempotently | working doc C6 |
| Protocol 3 remote helper | Remote helpers installed by 157 speak protocol 2 | `scripts/build-linux-helper.sh` + reinstall |
| Move/rename UI/CLI surface | Commands exist in the model; no client uses them yet | `LayoutCommand::{MovePane, Rename*}` |

## Notes for the next iteration

- 156C-2 should add a `layout_changed { revision }` event and a GUI reconciler: read once, render
  the revision, send commands, ignore an echo of its own command. Preserve `SplitTree` animation by
  mapping daemon panes to the existing entities by `pane_key`.
- Register `nexus new|run|split` only after that adapter. `new` should create layout then spawn the
  pane with the same `pane_key`; a retry reuses the idempotency key.
- Rebuild the static helper and reinstall it on the 157 test host before any protocol-3 remote
  check; the old helper will correctly reject a 3 client.
- Keep `layout.json` lean. If C4 needs per-tab UI state (scroll position, composer draft), put it in
  the existing GUI archive, not in the layout store.
