# Iteration 156C report: daemon-owned layout and CLI mutation (156C-1 + 156C-2)

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:**
`docs/working/nexus-terminal-iteration-156C-working.md`

## Status

**COMPLETE — 156C-1, the lifecycle/update stage and 156C-2 (GUI adoption, `LayoutChanged`
events, idempotent layout+spawn and CLI `new|run|split`) are delivered.**

The daemon is now the single layout writer. The window reads the daemon layout at startup, mirrors
local topology changes as one explicit command batch, and adopts a CLI change from a
`LayoutChanged` event without duplicating panes. `open-sessions.json` remains a derived
snapshot/draft cache, not a second layout. The GUI path was verified with the real window, an
isolated-HOME daemon backend and both in-process GUI actions and out-of-process CLI commands;
the headless gate plus the existing 152/155/156 restore tests remain green.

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
   `DaemonClient::layout()` and `mutate_layout()` expose both. The protocol was 3 at this stage;
   156D later raised it to 4 for client-resolved colors.
5. **End-to-end restart test** — **done**. A real daemon creates session/tab/pane, splits, rejects
   a stale revision, replays an idempotent create, then reloads revision 4 with the same pane keys
   after a process restart.
6. **GUI adapter** — **done (156C-2)**. Startup prefers the daemon layout and converts it with
   `nexus_activity::persisted_from_layout`; the archive supplies only snapshots, drafts and shell
   lineage. The topology clock builds a layout snapshot, diffs it against the last revision and
   sends one atomic batch. Dormant tabs inherit their last daemon entry, and pane entities are
   reused by `pane_key` during adoption.
7. **CLI commands** — **done (156C-2)**. `nexus new`, `nexus run` and `nexus split` are registered
   with `--cwd`, `--env`, `--split`, `--ratio`, `--focus`, `--keep-open` and `--wait` where each
   applies. They print full ids as JSON, run with the GUI closed and are local-only until 157.
8. **Layout events** — **done (156C-2)**. `LayoutChanged { revision }` is broadcast after every
   successful single or batch mutation. `DaemonClient::subscribe_layout_events()` is independent of
   the single-consumer event stream, so several windows can mirror one daemon.
9. **Batch mutation and focus contract** — **done (156C-2)**. `MutateLayoutBatch` applies session,
   tab and pane creation as one revision and persists once. New mirror commands
   (`CloseSession`, `CloseTab`, `MoveSession`, `MoveTab`, `UpdateTab`, `SetTabSplit`,
   `SetSessionActiveTab`, `SetTabFocus`) do not activate a pane; `--focus=false` is the CLI default
   and `new` creates its session in the background.
10. **Version-independent lifecycle channel** — **done**. `ClientMessage::Control { action }` and
   `ServerMessage::Control(ControlReply)` are handled before `Hello`, with
   `CONTROL_API_VERSION = 1` and `Status`/`Shutdown`/`ShutdownIfIdle`. A terminal-protocol bump can
   no longer make the daemon impossible to stop.
11. **Legacy daemon retirement** — **done**. Protocols 1–4 keep the same
    `Hello`/`ServerStatus`/`Shutdown` shape, so a protocol-4 client inspects and stops the installed
    protocol-2 daemon over the socket. No PID from a record is ever signalled. The client waits for
    the endpoint to close before spawning the new daemon.
12. **Automatic local replacement and idle semantics** — **done**. GUI startup uses
    `ReplaceOutdated` and can restore layout/archive after retiring a busy old daemon; the CLI and
    explicit Start use `IdleOnly` and return `Outdated` instead of killing shells. Same-protocol
    older product versions are also replaced. `--exit-empty` gives Rex's immediate empty stop;
    `--idle-timeout 0` still means never for the remote service.
13. **Remote helper update** — **done**. The bundled Linux helper is compared by SHA-256 with the
    remote `nexus-daemon`; a difference is uploaded atomically and the user service restarts only
    when the remote daemon is idle. `nexus server update HOST|--all [--force]` is the explicit
    form, and the app starts a background updater that retries every five minutes. Deferred updates
    never touch a daemon with live panes.
14. **GUI/CLI switch surface** — **done**. `nexus server status` reports an old daemon's real
    protocol and occupancy instead of "cannot connect"; `nexus server restart` replaces the local
    daemon; Background Sessions Status explains an outdated daemon and points to Restart.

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
| `crates/nexus-ipc/src/lib.rs` | modified | `CONTROL_API_VERSION`, `ControlAction`, `ControlReply`, `Control` client/server messages, round-trip test. |
| `crates/nexus-daemon/src/main.rs` | modified | Control handler before `Hello`, same-uid gate, `--exit-empty`, debug-only protocol override for replacement tests. |
| `crates/nexus-client/src/lib.rs` | modified | `DaemonInspection`, `inspect_daemon`, `control_daemon`, `stop_daemon`, legacy session, `StalePolicy`, app-start replacement, new error variants, tests. |
| `crates/nexus-client/src/remote.rs` | modified | Digest-based helper check, atomic upload, idle gate, service restart, background updater, helper lookup. |
| `crates/nexus-client/tests/lifecycle.rs` | new | Fake legacy/control daemons: inspect, stop, busy refusal, missing endpoint. |
| `crates/nexus-daemon/tests/daemon_client.rs` | modified | Real control status/shutdown and idle old-protocol auto-replacement. |
| `crates/nexus-cli/src/main.rs`, `context.rs`, `error.rs`, `commands/server.rs`, `commands/status.rs` | modified | `stop --if-idle`, `restart`, `update`, old-protocol status, lifecycle errors. |
| `crates/nexus-app/src/main.rs` | modified | App-start daemon replacement and background helper updater. |
| `crates/nexus-ui/src/workspace.rs` | modified | Background Sessions reports an outdated/newer daemon and the restart path. |
| `crates/nexus-domain/src/layout_diff.rs` | new | Pure GUI→daemon diff (rename/add/split/close/reorder, id preservation) with tests. |
| `crates/nexus-domain/src/layout.rs` | modified | Explicit ids on create, `project_workspace_id`, `tab_lineage_id`, mirror commands, schema 2, focus=false semantics, batch-safe revision. |
| `crates/nexus-activity/src/layout_store.rs` | modified | `persisted_from_layout` maps the daemon layout onto archive snapshots/drafts/lineage. |
| `crates/nexus-ipc/src/lib.rs` | modified | `MutateLayoutBatch`, `ServerEvent::LayoutChanged`, protocol-4 round-trip test. |
| `crates/nexus-client/src/lib.rs` | modified | Batch mutation, multi-subscriber layout events, `close_pane`, batch conflict detection. |
| `crates/nexus-daemon/src/layout.rs` | modified | One-revision batch, atomic rollback, idempotent replay, batch/focus tests. |
| `crates/nexus-daemon/src/main.rs` | modified | Batch handler and `LayoutChanged` broadcast. |
| `crates/nexus-cli/src/commands/layout.rs` | new | `new|run|split`, target resolution, pane spawn/rollback, idempotent conflict retry. |
| `crates/nexus-cli/src/main.rs` | modified | Clap commands and options for `new|run|split`. |
| `crates/nexus-cli/tests/cli_daemon.rs` | modified | Real daemon `new`/`run`/`split` and restart persistence. |
| `crates/nexus-ui/src/workspace.rs` | modified | Daemon-first restore, snapshot/diff mirror, event adoption, persistent pane reuse, focus guard. |
| `docs/adr/0055-daemon-and-helper-updates.md` | new | Lifecycle/control/update decision and rejected alternatives. |
| `docs/adr/0053-lean-daemon-owned-layout.md` | new | Model/store/protocol decision and alternatives. |
| `docs/working/nexus-terminal-iteration-156C-working.md` | modified | C0 revalidation, C1–C3 status, C-lifecycle decisions C-D11–C-D20, gaps. |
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
- **Protocol bump is explicit** — 3 in this stage, then 4 from 156D. A mismatched terminal peer is
  rejected with an actionable message.
- **Lifecycle control is not versioned by `PROTOCOL_VERSION`** — ADR-0055. `Control` v1 runs
  before `Hello` so a new app can always report and stop an old daemon; additive reply fields must
  stay optional.
- **No PID signalling** — ADR-0055. Stop always goes through the socket (stable control, then the
  protocol-1..4 handshake). A stale record cannot kill a reused PID.
- **Two replacement policies** — ADR-0055. GUI startup may retire a busy old daemon because it
  restores layout/output; the CLI refuses (`Outdated`) and offers `nexus server restart`.
- **Remote helper identity is the digest** — ADR-0055. Version strings miss local rebuilds; an
  atomic upload plus SHA-256 comparison also avoids versioned helper directories.
- **Remote updates are deferred while busy** — ADR-0055. The background updater waits for an idle
  remote daemon and retries every five minutes instead of ending someone's remote work.

## Architecture review (156C-1 + 156C-2)

**Verdict: the layout transition is complete for the 156C contract and remains small enough for a
two-person team to reason about from `layout.json` and one command enum.**

- **One writer, actually switched.** `LayoutService` is the only component that mutates
  `layout.json`. The GUI reads it at startup, mirrors local changes as explicit commands and
  adopts external revisions. `open-sessions.json` is now a derived snapshot/draft cache; it is no
  longer a competing topology.
- **Convergence without duplicate panes.** Stable session/tab/pane ids and `pane_key` reuse are the
  contract. A GUI change is a diff of the last observed revision; a CLI change is a batch on the
  same store. The window reuses entities by `pane_key`, and CLI commands retry an idempotent batch
  after a revision conflict instead of failing between GUI writes.
- **Predictable focus.** `FocusPane` remains the activating command; the mirror commands only set
  session/tab focus. `--focus=false` is the CLI default, `new` creates a background session, and
  adoption only moves keyboard focus when the active tab or focused pane actually changed.
- **Crash ordering both ways.** The CLI spawns the pane first and closes it if the layout batch
  fails; the GUI writes the layout first and lets the next attach create a missing process. Neither
  order can leave an invisible pane or an orphan process.
- **Transport-neutral identity.** Sessions carry `SessionEndpoint` and leaves carry `pane_key`, so
  local and remote daemons use the same model. Output/drafts stay in the archive; the layout is a
  few kilobytes, not a second terminal store.
- **Fail-closed persistence.** Atomic write before the in-memory swap; a corrupt file disables
  mutation instead of erasing sessions. A batch is one revision even when it contains several
  commands, so one user action produces one event.
- **Known limits.** External adoption of a remote or project leaf created by another client is
  deferred to 157; such a tab stays dormant and uses the normal connect path on activation.
  156C-2 CLI creation is local-shell only. Rename/move/kill/focus CLI verbs beyond
  `new|run|split` remain a small follow-up even though the daemon commands exist.
- **Why the report is complete now.** C4, C5, C6 and C7 are implemented and verified: the GUI
  adapter, the CLI commands, recovery ordering, the headless tests (diff, batch, protocol, real
  daemon CLI and restart persistence), and the visual two-writer run above.

## Visual verification (2026-12-09)

The screenshot harness was extended for the client/server architecture and run against the real
window with `NEXUS_SESSION_BACKEND=daemon` in `/tmp/nexus-156c2-visual`:

- `--external NAME=SECONDS=COMMAND` runs real CLI commands against the harness daemon while the GUI
  is open, with the isolated HOME/XDG tree, a shim `nexus` pointing at the freshly built CLI and
  `NEXUS_DAEMON_BIN` pointing at the sibling daemon.
- `--no-restored-actions` stops layout-mutating actions from being replayed on relaunch.
- `--assert-daemon-layout` compares the final `nexus ls --panes --json` snapshot with the GUI
  topology. Topology JSON now includes `pane_key` and the real pane list of a dormant tab.
- A nonzero external exit or a layout mismatch exits 5 and is recorded in `manifest.json`.

The run executed GUI `split-right` and `new-tab`, then CLI `nexus split`, `nexus run`,
`nexus new`, and `nexus ls --panes --json` at 8/10/13/16/20 s, followed by
`--relaunch --no-restored-actions`.

Result: six pane keys (three GUI-created and three CLI-created), **no duplicate keys**, and the
daemon pane set equals the GUI topology in both runs. The restored run reused the same daemon PID
and had an identical topology summary (`matches_run1: true`, empty `differences`).
`layout.json` ended at revision 6 with `Main` holding three tabs of 2, 2 and 1 panes, a separate
`cli-new` session with one tab, and `active_session` still `Main` — proving `nexus new` did not
steal focus. Screenshots: `initial.png` and `restored.png`.

The run found one real daemon bug: reattaching a pane whose command had already exited deadlocked
`create_or_attach` because `state.panes.read()` lived for the whole `if let` block and
`remove_pane()` then requested `state.panes.write()`. The queued writer blocked the accept loop.
The lookup is now bound before the call, and `daemon_reattaches_a_dead_pane_without_wedging`
covers it.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-domain layout` | passed | 11 tests: model mutations plus the new `layout_diff` rename/add/split/close/reorder/id-preservation cases. |
| `cargo test -p nexus-activity layout_store` | passed | 4 tests: round-trip/missing, newer schema, topology import/keys, no reimport. |
| `cargo test -p nexus-daemon --bin nexus-daemon` | passed | 9 tests: persist/reload, conflict, idempotency, split/close, corrupt store, batch atomicity, focus=false. |
| `cargo test -p nexus-daemon --test daemon_client layout_mutations` | passed | Real daemon; revision 4 and pane keys survive a restart; stale write rejected. |
| `cargo test -p nexus-client --test lifecycle` | passed | 4 tests: legacy inspect/stop, stable control on a newer protocol, busy old daemon refused without spawning, missing endpoint. |
| `cargo test -p nexus-cli --test cli_daemon` | passed | 4 tests with the built `nexus` on `PATH`: real daemon `new`/`run`/`split`, restart persistence, read/input/capture/wait, events, missing daemon. |
| `cargo test -p nexus-ui --lib` | passed | 264 tests, including `persisted_from_layout` conversion and stable batch-key tests. |
| `cargo test -p nexus-daemon --test daemon_client` | passed | 7 tests: live reattach, dead-pane reattach and close-pane regressions, idle exit, layout restart, real control status/shutdown, idle protocol-2 daemon replaced by protocol 4. |
| `cargo test -p nexus-ipc lifecycle_control` | passed | `Control` request and reply round-trip outside `Response`. |
| `cargo clippy -p nexus-domain -p nexus-activity -p nexus-ipc -p nexus-daemon -p nexus-client -p nexus-cli -p nexus-ui --all-targets` | passed | No warnings in touched code; only pre-existing manifest `unused_dependencies` notices. |
| `cargo test --workspace` | passed | 903 tests / 78 suites, 0 failed (baseline 889 plus the 156C-2 tests and the two deadlock regressions). |
| `scripts/static-validate.py` | passed | Static contract checks. |
| Protocol-3 helper rebuild + install on `root@203.0.113.10` | passed | 6.8 MB musl helper (`68ec5248…`), `-S nexus-remote status` → `protocol: 3`, remote pane detach/reattach e2e passed. |
| GUI visual run (`NEXUS_SESSION_BACKEND=daemon`) | passed | Real window: GUI split/new-tab plus CLI `split`/`run`/`new` produced six unique panes, daemon and GUI topology matched, and relaunch restored the same layout with the same daemon PID. Screenshots in `/tmp/nexus-156c2-visual`. |

**Pre-existing errors:** none found in the touched crates on the base commit.

**Fixed errors and their regression tests:**
- Importing an empty topology synthesized an empty `Main` session and persisted it — fixed by
  returning `WorkspaceLayout::default()` when both topology tabs and sessions are empty; covered by
  the store round-trip test.
- A corrupt `layout.json` could have been replaced on the next mutation — `LayoutService` keeps
  `load_error` and fails closed; covered by `corrupt_layout_disables_mutations`.
- A stale writer could overwrite a newer layout — `expected_revision` returns `Conflict`; covered
  by the service and daemon e2e tests.
- A batch bumped one revision per command, so one GUI action could emit several events — the
  service now sets one revision for the whole batch; covered by `batch_applies_atomically_as_one_revision`.
- The CLI declared `last` together with `trailing_var_arg`, which clap rejects at parse time — the
  commands use `trailing_var_arg` only; covered by the real `nexus new|run|split` e2e.
- A CLI `new` created its session with `focus:true`, which would have switched the open GUI's
  session — creation now uses `focus:false` and only selects the tab inside its own session;
  covered by `unfocused_creation_does_not_steal_the_active_session`.
- Reattaching a pane whose command had already exited held `state.panes.read()` across
  `remove_pane()` and self-deadlocked the daemon — the lookup is bound to a local before the call;
  covered by `daemon_reattaches_a_dead_pane_without_wedging`. `ClosePane` had the same
  read-guard-in-the-`if` pattern; covered by `daemon_closes_a_live_pane_without_wedging`.

## Commands

```bash
# model/store/daemon unit tests
cargo test -p nexus-domain layout
cargo test -p nexus-activity layout_store
cargo test -p nexus-daemon layout

# real daemon layout e2e (create, split, conflict, idempotency, restart)
cargo test -p nexus-daemon --test daemon_client layout_mutations -- --nocapture

# 156C-2: real CLI new/run/split and restart persistence
cargo test -p nexus-cli --test cli_daemon layout_new_run_split_and_survive_a_daemon_restart -- --nocapture

# 156C-2: protocol batch/event round-trip and GUI conversion/diff units
cargo test -p nexus-ipc batch_layout_mutation_and_layout_event_round_trip
cargo test -p nexus-ui --lib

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
| Remote/project layout adoption | External adoption of a remote or project leaf created by another client needs the 157 connect path; such a tab stays dormant and uses the normal connect path on activation | working doc §16; ADR-0053 |
| Remote helper live-PTY handoff | Helper replacement ends its panes; layout/output restore, processes do not | ADR-0055 |
| Remote update UI notification | The updater logs; `server update`/`status` show the result; no toast yet | ADR-0055 |
| Move/rename/kill/focus CLI verbs | The daemon commands exist, but only `new|run|split` are exposed as thin CLI verbs | `LayoutCommand::{MovePane, Rename*}`, `nexus-cli` |

## Notes for the next iteration

- 157 extends the same explicit-command model to remote endpoints: remote `nexus new|run|split`,
  remote/project layout adoption and the `ssh://` guard now in `nexus-cli` are its scope.
- Keep the visual harness in the loop. `--external` plus `--assert-daemon-layout` is the
  two-writer regression; add a remote variant once 157 lands.
- Keep `layout.json` lean. Per-tab UI state (scroll position, composer draft) stays in the GUI
  archive, never in the layout store.
- The dead-pane reattach path is now covered; keep it when adding remote reattach.
