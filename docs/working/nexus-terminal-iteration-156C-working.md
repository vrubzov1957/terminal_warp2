# Working document: iteration 156C — daemon-owned layout and CLI layout mutation

> **Document status: COMPLETE — 156C-1, the 156C lifecycle/update stage and 156C-2 (GUI
> adoption, layout events and `nexus new|run|split`) all landed.**
> Written 2026-12-09 after 156A (CLI) and before 157 (remote sessions); C0 revalidated after 157.
> 156C-1 added the lean layout model, the daemon-owned store and protocol 3. 156D later raised the
> protocol to 4. The lifecycle stage in §15 adds update-safe daemon replacement, the stable
> `Control` API, remote helper auto-update and the GUI/CLI switch. Layout decisions stay in
> `docs/adr/0050-layout-ownership-before-cli-mutation.md` and ADR-0053; update decisions are
> ADR-0055.
>
> **Numbering decision.** This stays **156C**, not 157. It is the same local daemon and the same
> protocol; it completes the state-ownership premise of 156 rather than adding a new external
> capability. Remote transport stays 157 and cleanup stays 158; neither worklog is renumbered.
> If 156C later needs to split, use 156C-1 (layout model/daemon/GUI) and 156C-2 (CLI mutation)
> without shifting 157/158. Do not fold this into 158: 158 is explicitly cleanup and should not
> carry a layout rewrite.

## 1. Why this iteration exists

Rex's server owns sessions, windows, blocks and layout, so `rex new`, `rex run` and `rex split`
work with no GUI. Nexus 156 deliberately moved only PTY/VT/projection/archive into
`nexus-daemon`; the GUI still owns `SessionRecord`, `Tab`, `SplitTree` and the topology file.
156A therefore shipped a thin read/input/capture/wait CLI and mirrored the existing workspace
session identity into `PaneMeta`, but it cannot create or move layout.

This is the remaining gap between "daemon owns terminal state" and "daemon owns session state".
It is architectural, not a missing flag: adding `new/run/split` on top of a GUI-owned tree would
create a second layout writer, invisible panes or a command that fails when the GUI is closed.

## 2. State after 156A (done, not 156C work)

| Area | Current state | Evidence |
|---|---|---|
| Wire protocol | Protocol 3: the 156A read/input/capture/wait surface plus `GetLayout`/`MutateLayout` | `crates/nexus-ipc/src/lib.rs` |
| CLI commands | `version`, `status`, `whoami`, `ls [--panes]`, `inspect`, `send`, `send-key`, `capture`, `wait`, `events`, `server start|status|stop`, `completion` | `crates/nexus-cli/src/main.rs` |
| Identity | GUI mirrors `workspace_session_id`/label into `PaneMeta`; `ls`/`whoami`/`-s` use the real session; legacy panes group by tab | `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/workspace.rs`, `crates/nexus-daemon/src/main.rs` |
| Layout mutation | **absent**; GUI is the only layout owner | ADR-0050 |
| Remote | deferred to 157 | `nexus-terminal-iteration-157-working.md` |
| Tray | deferred to 156B | `nexus-terminal-iteration-156B-working.md` |

## 3. Decisions locked for 156C

| ID | Decision | Status |
|---|---|---|
| C-D1 | The daemon becomes the single writer of local layout (sessions, tabs, split tree, active/focus). The GUI renders and issues intents; it no longer persists a competing layout file. | locked by ADR-0050 |
| C-D2 | The layout model is serializable domain state, not `Entity<PaneView>`. Reuse the shape of `PersistedWorkspaceState`/`PersistedSplitNode`; keep pane output and scrollback in the existing daemon store. | planned |
| C-D3 | The GUI imports the existing schema-4 `open-sessions.json` once; the daemon owns the migrated store afterwards. Migration is versioned and rollback-safe. | planned |
| C-D4 | CLI adds `new`, `run`, `split`, then `session/tab/pane rename|move|kill` and `focus`. `new` creates session + tab + pane and returns ids; `run` creates a tab (or `--split` beside a target); `split` splits the focused/target pane. | planned |
| C-D5 | CLI-created layout is visible to an open GUI and survives GUI close, daemon restart and GUI relaunch. No hidden panes and no second layout snapshot. | planned |
| C-D6 | Focus is explicit: CLI defaults to not stealing focus; `--focus` opts in, matching the Rex `--focus=false` intent where it makes sense. | planned |
| C-D7 | Protocol is bumped when an old peer cannot decode the layout messages. Requests are correlated and idempotency keys prevent a retried `new`/`split` from duplicating panes. | planned |
| C-D8 | 156C is local only. Remote layout is 157; tray is 156B; `api`/`skill` and Windows named-pipe remain separate deferred items. | locked |
| C-D9 | `NEXUS_SESSION_ID` remains the process-session identity used by shell integration. If a workspace-session env is needed, add a distinct `NEXUS_WORKSPACE_ID` (open question), not a silent redefinition. | proposed |
| C-D10 | The CLI keeps its thin-client rule: no GPUI, no PTY, no VT parsing; it only calls the daemon. | locked by ADR-0049 |

## 4. Verified code map (current tree)

These are the real seams a 156C implementation must change. Verify them again after 156B/157/158.

| Concern | Current location and shape |
|---|---|
| UI split tree | `crates/nexus-ui/src/split_tree.rs`: `SplitTree { root: SplitNode, focused: PaneId, ... }`; leaves hold `Entity<PaneView>`; axes hold flexes. UI-bound, not serializable. |
| Persisted tree | `crates/nexus-activity/src/lib.rs`: `PersistedSplitNode::{Leaf, Axis}`, `PersistedTabState { panes, split, focused_pane, session_id, ... }`, `PersistedWorkspaceState { schema_version, tabs, sessions, active_session }`. |
| Schema | `crates/nexus-activity/src/lib.rs`: `TOPOLOGY_SCHEMA_VERSION = 4`; `SessionTopologyStore` writes/reads `open-sessions.json` with a coalescing background writer. |
| Daemon archive use | `crates/nexus-daemon/src/main.rs`: `archived_pane_snapshot` opens `SessionTopologyStore::at_data_dir(data_dir)`. The daemon already depends on `nexus-activity`, so it can host the store without a new crate edge. |
| GUI persistence | `crates/nexus-ui/src/workspace.rs`: `persisted_workspace_state`, `persisted_split_node`, topology clock/signature, restore paths (`restored_tabs`, sessions, active tab). |
| Sessions | `crates/nexus-domain/src/workspace_session.rs`: `SessionRecord`, `SessionEndpoint`, tabs/active tab, schema. |
| Pane identity/metadata | `crates/nexus-ipc/src/lib.rs`: `PaneMeta`, `PaneInfo`, `PaneAttach...`; `crates/nexus-ui/src/pane.rs`: `workspace_meta`, `set_workspace_session`. |
| Protocol | `crates/nexus-ipc/src/lib.rs`: `PROTOCOL_VERSION = 3`, `Request`/`Response`, `PaneSpawnSpec`, `SetPaneMeta`, `GetLayout`/`MutateLayout`. |
| Daemon handlers | `crates/nexus-daemon/src/main.rs`: create/attach, close, input, resize, command, set-meta, list; layout is absent. |
| CLI surface | `crates/nexus-cli/src/main.rs`: `Command` has no `New`/`Run`/`Split`; `target.rs` resolves sessions/panes but has no tab layout mutation. |
| App lifecycle | `crates/nexus-app/src/main.rs`: resident macOS window-close/reopen behaviour; 156B will add a tray over it. |

## 5. Staged plan and status

| Stage | Work | Status | Exit gate |
|---|---|---|---|
| C0 | Revalidate code and schema: confirm `TOPOLOGY_SCHEMA_VERSION`, `SessionTopologyStore` ownership, `SplitTree`/`PersistedSplitNode` mapping and current protocol. Stop if the code moved in a way that invalidates ADR-0050. | **done** (§13) | A short validation note with exact current symbols/paths; ADR updated if assumptions changed. |
| C1 | Extract serializable layout state into `nexus-domain`/`nexus-activity`: session → tabs → split tree → focused pane, with stable tab/pane/split ids and pure mutation operations. | **done** | Unit tests for split/close/focus/move; no GPUI or `Entity` dependency. |
| C2 | Daemon-owned store: import schema-4 GUI topology once, persist layout atomically, restore at daemon start, and keep pane output/snapshots in the existing archive. | **done (store)** | Restart daemon with CLI-created layout; exact session/tab/pane ids and flexes survive. Pane spawning/CLI is C5. |
| C3 | Protocol: add layout requests/responses/events (create session/tab/pane, split, close, focus, move), bump `PROTOCOL_VERSION`, add idempotency keys and a compatibility message for old peers. | **done (read/mutate)** | Old peer gets a clear protocol error, not a silent fallback; round-trip tests cover every message. Layout events are deferred until C4 needs them. |
| C4 | GUI adapter: render daemon layout, send intents, reconcile when another client (CLI) changes state, and preserve the existing split/close animation, drag/drop and focus feel. | **done** (§16) | Two windows/CLI+GUI do not diverge; no duplicate panes; existing 152/155 restore tests pass. |
| C5 | CLI commands: `new`, `run`, `split` with `--cwd`, `--env`, `--split`, `--ratio`, `--focus`, `--wait`/`--keep-open` where applicable; then rename/move/kill/focus. Keep JSON ids and exit codes. | **done** (§16; rename/move/kill/focus stay in the CLI follow-up below) | `nexus new` works with no GUI; GUI open adopts it; `nexus split` adds one pane; no focus steal by default. |
| C6 | Migration and recovery: schema upgrade, rollback path, crash between layout write and pane spawn, daemon restart with live/dead panes, stale `pane_key` handling. | **done** (§16) | Corrupt/partial store fails safe; no orphan pane; documented downgrade/backup. |
| C7 | Tests: headless daemon e2e for every layout command; GUI adoption test; restore/relaunch; protocol compatibility; target/exit-code tests. | **done** (§16; GUI adoption is covered by conversion/diff unit tests plus the headless CLI e2e, not a visual run) | Suite green on macOS; portable CLI unit tests on Linux/Windows unchanged. |
| C8 | Docs: ADR update, CHANGELOG, working doc statuses, report, `check_report.py`; update the 157 dependency note. | **done** | Report checker clean; code map and statuses current. |
| C9 | `nexus api` / `nexus skill` | **deferred** | Needs its own schema/versioning and agent contract; do not add as an escape hatch during 156C. |
| C10 | Remote layout over SSH | **deferred to 157** | 157; local layout model must be transport-neutral but remote policy is its own iteration. |
| C11 | Windows named-pipe and non-macOS packaging | **deferred** | Platform follow-up; 156C must keep the CLI/domain layers portable. |

## 6. CLI contract target for 156C

```text
nexus new [LABEL] [--cwd DIR] [--env NAME[=VALUE]]... [-- COMMAND...]
nexus run [--session SESSION] [--tab TAB] [--split right|down] [--ratio PERCENT]
          [--focus=false] [--keep-open] [--wait] [-- COMMAND...]
nexus split [TARGET] [--direction right|down] [--ratio PERCENT] [--focus=false]
            [--keep-open] [--wait] [-- COMMAND...]
nexus session|tab|pane rename|move|focus|kill ...
```

Rules that must not be weakened:

- IDs stay immutable and are printed in full in JSON; labels remain human hints.
- Target resolution stays exact id → case-insensitive label → 1-based position → unique suffix
  (≥4) and ambiguity exits `3` before mutation.
- Exit codes stay `0/1/2/3/4`; a child `wait` code is passed through.
- `--json` is one object for mutations and stable NDJSON for `events`.
- No shell injection: commands are `PaneSpawnSpec`/`PaneCommand` values, not a concatenated shell
  string.
- `--focus=false` must not move the GUI's focus or resize ownership.

## 7. Acceptance checklist

- [x] `nexus new` creates a session + tab + pane with the daemon running and the GUI closed.
- [x] `nexus run` opens a tab (or `--split` pane) and returns the created ids; a GUI that is open
      adopts it on the next layout event/tick, with no duplicate.
- [x] `nexus split` splits the target/focused pane; `--focus=false` leaves GUI focus unchanged.
- [x] CLI-created sessions/tabs/panes survive daemon restart, GUI close and GUI relaunch.
- [x] Exactly one writer owns the layout store; the GUI no longer writes a competing snapshot.
- [x] Schema migration from the current GUI topology is one-way/versioned and a bad store fails safe.
- [x] Old protocol peers are rejected with an actionable message; new peers round-trip all layout
      messages.
- [x] Layout mutation never attaches, resizes or steals focus as a side effect of listing/capture.
- [x] CLI still has no GPUI/PTY dependency and its portable unit tests pass.
- [x] Existing 152 split feel, 155 session switcher and 156 restore tests still pass.

## 8. Sequence, dependencies and effort

```text
156 core (done) ─► 156A CLI (done) ─► 156B tray (small, independent)
                         │
                         └────────► 156C layout ownership ─► 157 remote ─► 158 cleanup
```

- **156C before 157 is recommended.** Remote sessions will use the same session/tab/pane model;
  migrating layout after remote lands would touch the remote restore and host UI twice.
- 156B is independent and can ship before or in parallel with 156C. If only one stream exists,
  treat 156C as the critical path for `new/run/split`.
- 158 remains cleanup and must not absorb 156C.
- Effort: **about 1–2 focused weeks** (roughly 8–12 engineering days). C1–C3 are the model/protocol
  core; C4 (GUI adapter) is the highest-risk stage; C5 is comparatively mechanical once C4 is
  stable. Split into 156C-1/156C-2 at the C4/C5 gate if the budget slips; do not renumber 157/158.

## 9. Risks and open questions

| Risk / question | Handling |
|---|---|
| GUI adapter rewrites the split feel | Keep the existing `SplitTree` presentation/animation layer; adapt it to read daemon state instead of owning it. Gate on 152's split/close tests and visual harness. |
| Two writers during migration | One-time import, then the GUI opens read-only/attaches; reject concurrent writes with a clear version/lock error. |
| Schema migration and rollback | Version the store, keep the old file, fail safe and document a manual backup. Do not silently discard tabs or output. |
| Focus/active-tab semantics across CLI and GUI | Define "focused pane per tab" and "active tab per session"; CLI default `--focus=false`; add an explicit focus request. |
| Layout event storms / loops | Coalesce events, compare revisions, and never echo a GUI-originated intent back as a second mutation. |
| Resize ownership | Keep 156's attach/resize ownership rules; layout changes must not let an observer steal geometry. |
| Pane output persistence | Layout references pane keys; output/snapshots stay in the daemon archive. Do not duplicate terminal state in the layout store. |
| Env naming | `NEXUS_SESSION_ID` is process-session; decide whether `NEXUS_WORKSPACE_ID` is needed and document it before adding. |
| Remote/multi-endpoint | 156C is local; 157 owns endpoint selection. Keep `SessionEndpoint` in the model but do not add remote policy here. |
| Windows/Linux | CLI/domain code must stay portable; the daemon pipe and installers are not 156C. |
| Crash between layout write and pane spawn | Make creation idempotent; on restart reconcile layout panes with live/dead `pane_key`s. |

## 10. Reconciliation before implementation

Because 156B, 157 and 158 may land first, revalidate the following before C1. Do not trust line
numbers or symbol names from this plan without a current check.

1. `crates/nexus-activity/src/lib.rs`: read `TOPOLOGY_SCHEMA_VERSION`, `PersistedWorkspaceState`,
   `PersistedTabState`, `PersistedSplitNode`, `SessionTopologyStore` and its migration tests.
2. `crates/nexus-ui/src/split_tree.rs`: confirm `SplitNode`/`SplitTree::from_parts` and the split/
   close/focus operations still match the persisted shape.
3. `crates/nexus-ui/src/workspace.rs`: inspect `persisted_workspace_state`, restore paths,
   `rebuild_session_links`, topology clock/signature and all session/tab mutation sites.
4. `crates/nexus-ipc/src/lib.rs`: read `PROTOCOL_VERSION`, `Request`/`Response`, `PaneSpawnSpec`,
   `PaneMeta`; verify no later iteration already added layout messages.
5. `crates/nexus-daemon/src/main.rs`: verify `archived_pane_snapshot`, `SessionTopologyStore` use,
   pane lifecycle and idle timeout before making the daemon the layout writer.
6. `crates/nexus-cli/src/main.rs`, `target.rs`, `commands/`: verify the current command surface,
   target resolution and exit codes; add commands without breaking 156A.
7. `crates/nexus-app/src/main.rs`: if 156B added a tray, make sure Open/layout adoption uses the
   same window path and does not create a second window.
8. `docs/working/nexus-terminal-iteration-157-working.md`: if 157 started first, reconcile its
   remote session/restore assumptions with the daemon layout model before C3/C4.

If any of these changed materially, update this document and ADR-0050 before implementing; the
correct response is to re-plan the stage, not to force the old file paths.

## 11. Deferred ledger and status

| Item | Source | Current state | Lands in | Gate |
|---|---|---|---|---|
| Daemon-owned layout + `nexus new/run/split` | 156 deferred scope, ADR-0050 | not started; CLI read/input/session mirror done | **156C** | this document |
| Tray/menu-bar controls | 156 (user approved deferral) | not started; palette controls ship | **156B** | independent, macOS-first |
| Remote sessions over SSH | 156/ADR-0048 | draft worklog | **157** | after local layout model preferred |
| Cleanup/perf/Settings window | 154/158 | planned | **158** | must not absorb 156C |
| `nexus api` / `nexus skill` | 156A deferral | not implemented | later | needs schema/agent contract |
| Windows named-pipe and non-macOS packaging | 156/156A | compile-gated `Unsupported`; CI checks CLI only | platform follow-up | Windows/Linux host verification |
| `wait --for` timeout exit code | 156A limitation | exits `1` | minor follow-up | decide code without colliding with child codes |
| `NEXUS_WORKSPACE_ID` env (if needed) | 156C open question | not defined | 156C decision | avoid redefining process `NEXUS_SESSION_ID` |

## 12. Status summary

- **156C: complete.** 156C-1 landed the lean model, daemon-owned store and protocol 3; 156C-2
  landed daemon-first GUI restore/adoption, `LayoutChanged` events, idempotent layout+spawn and
  `nexus new|run|split`. The archive remains a derived snapshot/draft cache, not a layout writer.
- **156B: planned, not started.** It is the tray; independent and smaller.
- **157/158: unchanged and not shifted.** 157 remains remote transport; 158 remains cleanup.
- **156A: done.** The session identity mirror already landed; 156C builds on it.
- **Why not 157:** remote is a different transport, not the local layout transition.
- **Why not 158:** 158 is cleanup/perf and explicitly should not carry a layout rewrite.

## 13. C0 revalidation after 157 (2026-12-09)

Rechecked the seams in `§4` after remote sessions landed. ADR-0050 still holds; no assumption was
invalidated, but two shapes changed enough to record before C1.

| Check | Current fact | Consequence for 156C |
|---|---|---|
| Protocol | C0 found `PROTOCOL_VERSION = 2` with no layout requests; 156C-1 then added protocol 3. | C3 read/mutate landed; events wait for C4. |
| Remote backend | `SessionBackend::Remote { host_id, client }`; remote panes are ordinary daemon panes on another client (`crates/nexus-ui/src/services.rs`). | The layout model must carry `SessionEndpoint`/host id and `pane_key`, not a GUI-only type. |
| Reconnect | `pane_key` reattach is the identity contract; `session_epoch` discards stale readers (ADR-0052). | Layout mutation and restore must never mint a second pane for the same leaf; preserve `pane_key`. |
| Topology store | `TOPOLOGY_SCHEMA_VERSION = 4`; `PersistedPaneState` embeds `ProjectionSnapshot` and `draft` (`crates/nexus-activity/src/lib.rs`). | Do **not** use this as the layout wire/store model. C1 needs a lean projection; output and drafts stay in the existing archive. |
| GUI writer | `persisted_workspace_state`/`persisted_split_node` in `crates/nexus-ui/src/workspace.rs` still serialize the whole UI tree. | C4 remains the risky stage; one-time import, then the GUI must stop writing. |
| Daemon | Already depends on `nexus-activity` and opens `SessionTopologyStore` for pane archives. | It can host a separate lean layout store without a new crate edge. |
| CLI | No `new`/`run`/`split`; 157 added `hosts`/`server` only. | C5 can build on target resolution unchanged. |
| Tray/158 | No tray yet; 158 untouched. | No interaction with this plan. |

### Lean shape proposed for C1/C3

Keep the daemon as the single writer and the wire small:

- `WorkspaceLayout { revision, active_session, sessions }` with sessions → tabs → split leaves.
- A leaf stores `pane_key`, `title`, `pane_kind` and the owning endpoint (`Local` or
  `RemoteDaemon { host_id }`); it never stores terminal output, drafts or a `ProjectionSnapshot`.
- Mutations are explicit commands (`create_session`, `create_tab`, `split`, `close`, `focus`,
  `move`) with an expected revision and an idempotency key, not a full GUI snapshot.
- Daemon persists the layout atomically beside the archive; the GUI imports schema-4 once, then
  renders the daemon revision and sends commands. A stale revision is `conflict`, not a merge.
- Pane spawning stays the existing `CreateOrAttachPane`; layout creation and pane creation are
  ordered so a crash cannot leave a leaf without a pane or a hidden pane.

This is the "small team" version: one writer, one revision, explicit commands, no second topology
file. It still needs the C4 GUI adapter and is not a single-session change; split it into
**156C-1** (model + daemon store + protocol) and **156C-2** (GUI adoption + CLI) if the budget
slips.

## 14. 156C-1 implementation log (2026-12-09)

### Delivered

| Concern | File | Notes |
|---|---|---|
| Lean model + mutations | `crates/nexus-domain/src/layout.rs` | `WorkspaceLayout`, session/tab/pane/split types, `LayoutCommand`, `LayoutResult`, `LayoutCreated`; revision bumps only on success; `normalize` repairs trees, `validate` is strict. 7 unit tests: round-trip, split, close/collapse, move, normalize, duplicate/empty keys, focus=false. |
| Atomic store + one-time import | `crates/nexus-activity/src/layout_store.rs` | `LayoutStore` writes `layout.json` (temp + fsync + rename, 0600, 8 MiB cap). `layout_from_persisted` maps schema-4 topology, preserves `pane_key`, generates keys only when absent. Empty topology imports as empty and writes no file. 4 unit tests. |
| Daemon service | `crates/nexus-daemon/src/layout.rs` | `LayoutService` owns the loaded layout behind one mutex; `expected_revision` -> `Conflict`, idempotency cache (64), atomic save before memory swap, corrupt store disables mutations instead of overwriting. 5 unit tests. |
| Protocol 3 | `crates/nexus-ipc/src/lib.rs` | `PROTOCOL_VERSION = 3`; `GetLayout`, `MutateLayout { expected_revision, idempotency_key, command }`, `Response::Layout`. |
| Client API | `crates/nexus-client/src/lib.rs` | `DaemonClient::layout()` and `mutate_layout()`. |
| Daemon handler | `crates/nexus-daemon/src/main.rs` | `DaemonState.layout`, `GetLayout`, `MutateLayout`; status/capture/list untouched. |
| End-to-end test | `crates/nexus-daemon/tests/daemon_client.rs` | Create session/tab/pane, split, conflict, idempotent replay, daemon restart reloads revision 4 and the same keys. |
| Decision | `docs/adr/0053-lean-daemon-owned-layout.md` | model/store/protocol shape and rejected alternatives. |

### Gaps then open (closed by 156C-2 in §16)

- The GUI still wrote `open-sessions.json`; it did not read `layout.json` or send `LayoutCommand`.
- `nexus new|run|split` are not registered. Shipping them before C4 would create invisible panes.
- Layout change events (`layout_changed` with a revision) are not emitted yet; C4 needs them for
  live adoption by an open GUI.
- Pane spawning is still a separate `CreateOrAttachPane`; C5 must order layout + spawn idempotently.

### Verification

| Command | Result |
|---|---|
| `cargo test -p nexus-domain layout` | 7 passed |
| `cargo test -p nexus-activity layout_store` | 4 passed |
| `cargo test -p nexus-daemon layout` | 5 passed |
| `cargo test -p nexus-daemon --test daemon_client layout_mutations` | 1 passed (restart persisted revision 4) |
| `cargo test -p nexus-client --test lifecycle` | 4 passed (legacy inspect/stop, stable control, busy refusal, missing endpoint) |
| `cargo test -p nexus-daemon --test daemon_client` | 5 passed (reattach, idle exit, layout restart, control status/shutdown, protocol-2 replacement) |
| `cargo clippy -p nexus-domain -p nexus-activity -p nexus-ipc -p nexus-daemon -p nexus-client -p nexus-cli -p nexus-ui -p nexus-app --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 889 passed / 78 suites / 0 failed |
| Protocol-3 remote helper | built 6.8 MB x86_64 musl (`68ec5248…`), installed on `root@203.0.113.10`; `-S nexus-remote status` reports `protocol: 3`; remote pane e2e passed |

### Operational note

A terminal-protocol break is no longer a hard dead end. A new local client retires an installed
older daemon through the stable control channel or the protocol-1..4 handshake and starts this
build's daemon; the GUI restores layout/output, the CLI refuses a busy daemon and offers
`nexus server restart`. A remote helper is updated by digest from the app (or explicitly with
`nexus server update HOST|--all`), and a busy remote daemon defers the update until it is idle.
No manual process deletion is part of the supported path.

### Out of scope: terminal color ownership

156C does not change how cell colors travel. The daemon still resolves ANSI/256 colors to RGB in
`TextStyle`, so a remote daemon's theme decides the GUI's terminal colors. That is a distinct
frame/archive contract change and is planned as **156D**
(`docs/working/nexus-terminal-iteration-156D-working.md`). Do not mix it into the layout adapter;
156D replaces `Option<RgbColor>` with a client-resolved `TerminalColor` and bumps the protocol when
it ships.

## 15. C-lifecycle: daemon update, remote helper update, GUI/CLI switch (2026-12-09)

> **Status: IN PROGRESS.** This section extends 156C after the 156D protocol bump. 156C-2 (GUI
> layout adoption and `nexus new|run|split`) is still open; the report must stay **PARTIAL**.
> Findings here override earlier assumptions that a protocol mismatch is a terminal error.

### 15.1 Why this is 156C work

Installing a new app must not leave the previous daemon in place. Before this stage the packaged
app spoke protocol 4 while the still-running daemon spoke protocol 2, so `connect_or_spawn`
returned `Unavailable` and the GUI silently fell back to in-process sessions. The old daemon kept
the socket and the user had to remove it by hand. That is a lifecycle/ownership bug in the same
local daemon 156C already owns, not a new iteration.

### 15.2 Rex model observed (reference, not copied blindly)

- Rex installs versioned server bundles under
  `~/Library/Application Support/com.superlogical.rex/RexServer/Versions/<build>/Rex Server.app`
  with a `Current` view and saves sessions in `snapshot.db`.
- `rex server stop` works "with a server of any version"; `--if-idle` stops only with no sessions
  and no other client; `--discard` also deletes saved sessions.
- `rex server run --exit-empty` stops when no sessions or control connections remain; `--restore`
  (default true) restores saved sessions. Stopping the server ends the programs in its sessions,
  and the next server restores the session/scrollback state.
- The client-facing control protocol (`rex.control.v1`) and an `api_revision` are versioned
  separately from the app version.

Nexus does not need Rex's versioned app directories today: the macOS app bundle is the install
medium, and the Linux helper is one static file. What Nexus does need is the same *contract*: a
version-independent way to ask a running daemon to report and exit, plus an explicit rule for
when replacing it is safe.

### 15.3 Decisions added

| ID | Decision | Status |
|---|---|---|
| C-D11 | Lifecycle control is a stable wire channel (`ClientMessage::Control { action }` / `ServerMessage::Control(ControlReply)`), handled **before** `Hello` and never gated by `PROTOCOL_VERSION`. `CONTROL_API_VERSION = 1`; `Status`, `Shutdown`, `ShutdownIfIdle`. | implemented |
| C-D12 | Protocols 1–4 keep the same `Hello`/`ServerStatus`/`Shutdown` shape, so a new client inspects/stops an already-installed old daemon through a legacy handshake instead of signalling a PID. | implemented |
| C-D13 | Staleness = older terminal protocol, or same protocol with an older product version. A newer daemon is never downgraded; a remote daemon is never auto-killed. | implemented |
| C-D14 | Policy split: the CLI and an explicit Start use `IdleOnly` (busy old daemon -> actionable `Outdated` error); GUI startup uses `ReplaceOutdated` because it restores the layout/archive and reattaches fresh shells. | implemented |
| C-D15 | No PID sending from a record. Stop goes through the socket; wait for endpoint close; only then spawn. A daemon that does not close refuses the spawn rather than racing a second listener. | implemented |
| C-D16 | `--exit-empty` is the Rex-parity immediate stop when no pane and no client remain; `--idle-timeout N` is the grace period and `0` still means "never" for the remote systemd unit. A live pane intentionally keeps the daemon alive. | implemented |
| C-D17 | Remote helper update is digest-driven, not only semver: SHA-256 of the local Linux helper vs `sha256sum` on the host. Same version, rebuilt binary still updates. Upload is atomic (`.new` + `mv`) and the service restarts only when the remote daemon is idle unless forced. | implemented |
| C-D18 | Remote helper update runs in the background from the app and is also available as `nexus server update [HOST|--all] [--force]`; `nexus server install` remains the first-install path. No versioned helper directories: one atomic file plus digest is simpler and has no cleanup debt for a 1–2 person team. | implemented |
| C-D19 | `nexus server stop [--if-idle]`, `nexus server restart`, and `nexus server status` (including an old-protocol status) are the CLI surface; the existing Background Sessions menu is the GUI surface. Both share `nexus-client` lifecycle calls. | implemented |
| C-D20 | GUI/CLI do not run two local daemons: the app auto-replaces an outdated local daemon at startup; the CLI attaches or starts the same endpoint; remote hosts remain separate endpoints reached over SSH. | implemented |

### 15.4 Implementation map

| Concern | File |
|---|---|
| Stable control message + `ControlReply`, `CONTROL_API_VERSION` | `crates/nexus-ipc/src/lib.rs` |
| Control handler before `Hello`, same-uid check, status/shutdown/idle | `crates/nexus-daemon/src/main.rs` |
| `--exit-empty`, debug-only protocol override for tests | `crates/nexus-daemon/src/main.rs` |
| Inspect / stop / retire helpers, legacy session, protocol/version comparison | `crates/nexus-client/src/lib.rs` |
| Remote digest check, atomic upload, idle gate, service restart, background updater | `crates/nexus-client/src/remote.rs` |
| `server stop --if-idle`, `server restart`, `server update`, `server status` fallback | `crates/nexus-cli/src/commands/server.rs`, `status.rs` |
| Background helper updater + app startup replacement | `crates/nexus-app/src/main.rs` |
| Background Sessions status for an old daemon | `crates/nexus-ui/src/workspace.rs` |

### 15.5 Not in this stage

- Live PTY handoff between daemon versions (Rex snapshots and restarts programs; Nexus restores
  layout/output and starts fresh shells). No SCM_RIGHTS transfer is attempted.
- Versioned local server directories. The app bundle already provides rollback; the daemon's
  executable is replaced by the OS update, and only the running process needs retiring.
- A remote-update UI progress toast. The updater logs outcomes; `nexus server status`/`hosts check`
  show the resulting version, and failures keep the old helper running.

### 15.6 Verification

| Command | Result |
|---|---|
| `cargo test -p nexus-client --test lifecycle` | 4 passed: legacy inspect/stop, stable control on a newer protocol, busy old daemon refused without spawning, missing endpoint. |
| `cargo test -p nexus-daemon --test daemon_client` | 5 passed: reattach, idle exit, layout restart, real control status/shutdown, idle protocol-2 daemon replaced by protocol 4. |
| `cargo test -p nexus-ipc lifecycle_control` | passed: `Control` request/reply round-trip outside the versioned `Response`. |
| `cargo test -p nexus-cli --test cli_daemon` | 3 passed: real daemon/PTY e2e; a missing daemon still exits 4 with the actionable "cannot reach" message. |
| `cargo test --workspace` | 889 passed / 78 suites / 0 failed. |
| `cargo clippy ... --all-targets -- -D warnings` | clean on the touched crates. |
| `python3 scripts/static-validate.py` | passed (including the new lifecycle contract checks). |

## 16. 156C-2 implementation log (2026-12-09)

> **Status: COMPLETE.** This section closes the C4/C5/C6/C7 gaps and the 156C-2 column of the
> status report. The GUI path was verified with the real window, the isolated-HOME daemon backend
> and scripted in-process plus out-of-process CLI changes (§16.1); the headless gate remains the
> regression net.

### Delivered

| Concern | File | Notes |
|---|---|---|
| Daemon-first startup | `crates/nexus-ui/src/workspace.rs` | The window reads `client.layout()` first and converts it with `nexus_activity::persisted_from_layout`; the archive contributes only snapshots, drafts and shell lineage. The previous `open-sessions.json` is used only when no local daemon is available. |
| GUI → daemon mirror | `crates/nexus-ui/src/workspace.rs`, `crates/nexus-domain/src/layout_diff.rs` | The 500 ms topology clock builds a `WorkspaceLayout` snapshot, diffs it against the last observed revision and sends one atomic command batch. Stable session/tab/pane ids preserve GUI-created objects; dormant tabs inherit their last daemon entry. |
| Daemon → GUI adoption | `crates/nexus-ui/src/workspace.rs`, `crates/nexus-client/src/lib.rs` | `LayoutChanged { revision }` is broadcast by the daemon and exposed as a multi-subscriber `subscribe_layout_events()`. The GUI adopts a newer revision when it has no unsynced local change; a simultaneous local change adopts the daemon and shows a notice. Pane entities are reused by `pane_key`, so an open window does not reattach or duplicate its own panes. |
| Batch mutation + events | `crates/nexus-ipc/src/lib.rs`, `crates/nexus-daemon/src/main.rs`, `crates/nexus-daemon/src/layout.rs` | `MutateLayoutBatch` applies session + tab + pane creation as one revision, persists once and broadcasts one event. The idempotency cache still replays a retried request; a revision conflict leaves the store untouched. |
| GUI mirror commands | `crates/nexus-domain/src/layout.rs` | `CloseSession`, `CloseTab`, `MoveSession`, `MoveTab`, `UpdateTab`, `SetTabSplit`, `SetSessionActiveTab` and `SetTabFocus` express GUI topology without using the activating `FocusPane`. `CreateSession`/`CreateTab` accept explicit ids so a GUI-created identity survives the sync. `LayoutSession` carries `project_workspace_id`; `LayoutTab` carries `tab_lineage_id`; `LAYOUT_SCHEMA_VERSION` is 2. |
| CLI `new|run|split` | `crates/nexus-cli/src/main.rs`, `crates/nexus-cli/src/commands/layout.rs` | `new` creates session + tab + pane and returns ids. `run` appends a tab (or `--split` beside a target). `split` splits the target/focused pane with `--direction`, `--ratio`, `--focus`, `--keep-open` and `--wait`. A pane is spawned first and closed again if the batch fails, so a failed command leaves no orphan. A revision conflict retries the same idempotent batch on the newer layout instead of failing between GUI writes. |
| No focus steal | `crates/nexus-domain/src/layout.rs`, `crates/nexus-cli/src/commands/layout.rs` | `--focus=false` is the CLI default. `new` creates its session in the background, `CreateTab` touches only the session active tab, and `SplitPane`/`MovePane` change tab focus only when `focus:true`. The GUI does not move keyboard focus while adopting a CLI change unless the active tab or focused pane actually changed. |
| Remote guard | `crates/nexus-cli/src/commands/layout.rs` | Layout mutation is local-only in 156C-2: `ssh://` endpoints return a usage error that names 157 as the remote owner. |
| Tests | `crates/nexus-domain/src/layout_diff.rs`, `crates/nexus-daemon/src/layout.rs`, `crates/nexus-ipc/src/lib.rs`, `crates/nexus-cli/tests/cli_daemon.rs`, `crates/nexus-ui/src/workspace.rs` | Diff/round-trip tests, batch atomicity/idempotency, focus=false, protocol round-trip, a real daemon CLI `new`/`run`/`split` + restart test, and `persisted_from_layout`/batch-key unit tests. |

### Recovery and ordering

- Layout and process creation are ordered both ways: the CLI creates the pane first and rolls it
  back on a failed batch; the GUI writes the layout first and the pane bootstrap attaches the same
  `pane_key`. A crash between the two leaves a layout leaf whose process is created on the next
  attach instead of a hidden pane.
- The daemon store is still the only layout writer. `open-sessions.json` remains a derived cache
  for snapshots, drafts and lineage, so the GUI never overwrites the daemon's sessions/tabs.
- Starting a GUI without a layout (or after the user closed every tab) creates a default local tab
  and the next mirror pass seeds the daemon layout with it.

### Residual limits

- External adoption of a remote or project leaf created by another client is deferred to 157. The
  GUI keeps such a tab dormant and uses the normal SSH/project connect path on activation; CLI
  creation in 156C-2 is local-shell only.
- The visual run uses local shell panes only. Remote/project adoption remains the 157 limit above.
- Rename/move/kill/focus CLI verbs beyond `new|run|split` remain the small follow-up listed in
  §11; the daemon commands already exist.

### Verification

| Command | Result |
|---|---|
| `cargo test -p nexus-domain layout` | passed (`layout_diff` + model tests) |
| `cargo test -p nexus-daemon --bin nexus-daemon` | 9 passed (includes batch atomicity, idempotency and focus=false) |
| `cargo test -p nexus-cli --test cli_daemon` | 4 passed with the built `nexus` on `PATH`: real daemon `new`/`run`/`split`, restart persistence, read/input/capture/wait, events, missing daemon |
| `cargo test -p nexus-ui --lib` | 264 passed (includes persisted-tab conversion and batch-key tests) |
| `cargo test --workspace` | 903 passed / 78 suites / 0 failed |
| `cargo clippy -p nexus-domain -p nexus-activity -p nexus-ipc -p nexus-client -p nexus-daemon -p nexus-cli -p nexus-ui --all-targets` | clean (only pre-existing manifest `unused_dependencies` warnings) |
| `python3 scripts/static-validate.py` | passed |
| `cargo test -p nexus-daemon --test daemon_client` | 7 passed, including the dead-pane reattach and close-pane regressions |
| GUI visual run (`NEXUS_SESSION_BACKEND=daemon`) | passed; see §16.1 |

### 16.1 Visual verification: two writers, one layout (2026-12-09)

The isolated-HOME screenshot harness now speaks the client/server architecture instead of assuming
an in-process window:

- `--external NAME=SECONDS=COMMAND` runs a real CLI command against the harness daemon while the
  GUI is open. It gets the isolated `HOME`/XDG tree, a shim `nexus` linked to the freshly built CLI
  (`nexus-cli` is built automatically when `--external` is present) and a `NEXUS_DAEMON_BIN`
  pointing at the sibling daemon build.
- `--no-restored-actions` keeps mutating actions such as `split-right` out of the relaunch, so the
  second run observes the daemon layout instead of creating a second split.
- `--assert-daemon-layout` compares the last `nexus ls --panes --json` snapshot with the GUI
  topology. The topology writer now emits each pane's `pane_key` and the real pane list of a dormant
  tab, not a placeholder.
- A failed external command or a layout mismatch exits 5 and is recorded in `manifest.json` under
  `external_commands` and `layout_checks`.

The run used `/tmp/nexus-156c2-visual`:

```
--action split-right --action new-tab
--external gui-ls=8=nexus ls --panes --json
--external cli-split=10=nexus split --json --cwd "$HOME"
--external cli-run=13=nexus run --json --cwd "$HOME" -- echo cli-run
--external cli-new=16=nexus new cli-new --window cli-new --json --cwd "$HOME"
--external final-ls=20=nexus ls --panes --json
--assert-daemon-layout --wait 28 --relaunch --relaunch-wait 10 --no-restored-actions
```

Result: six pane keys (three GUI-created, three CLI-created), no duplicate keys, and the daemon pane
set equals the GUI topology in **both** runs. The restored run reuses the same daemon PID and its
topology summary is identical (`matches_run1: true`, empty `differences`). `layout.json` is revision
6: `Main` has three tabs with 2, 2 and 1 panes, the separate `cli-new` session has one tab, and
`active_session` remains `Main`, proving `nexus new` did not steal focus. Screenshots:
`/tmp/nexus-156c2-visual/initial.png` and `restored.png`.

The run also exposed a real daemon bug. When the GUI reattached the pane created by `nexus run`
whose command had already exited, `create_or_attach` held `state.panes.read()` in the `if let`
scrutinee and then called `remove_pane()`, which takes `state.panes.write()`. The same thread
self-deadlocked, the queued write blocked the accept loop's read, and every later CLI connection
timed out. The fix binds the lookup to a local (`let existing = ...`) before calling `remove_pane`;
`daemon_reattaches_a_dead_pane_without_wedging` now proves the daemon stays responsive and respawns
the pane. `Request::ClosePane` had the same read-in-the-`if` pattern; it is fixed and covered by
`daemon_closes_a_live_pane_without_wedging`.
