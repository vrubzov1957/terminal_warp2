# Working document: iteration 155 — Sessions as first-class workspaces (in-process)

> **Document status: DONE (2026-12-08).**
> Started 2026-12-07 after 151. This iteration implements the **grouping model** from
> `tmp/rec145-5.md` (Step 1) without moving PTYs out of the app: sessions own tabs, tabs own split
> trees, leaves own sessions. The daemon (156) and remote daemon (157) build on this model.
> Revalidate against the tree after 152 (leaf kinds) and 153 (engine default).

## 1. Objective

Introduce a `Session` entity so one window can hold several independent work contexts, each with
its own tabs, split trees, history and activity, while keeping the current process model.

User-visible contract:

1. A session pill sits at the left of the tab strip (after the macOS traffic lights): icon, label,
   and a small activity dot when another session has an agent waiting or done.
2. `Cmd+K` opens a session switcher. Switching replaces the tab bar with that session's tabs.
3. `New Session`, `Rename Session`, `Close Session`, `Next/Previous Session` are palette commands;
   closing a session with live processes asks for confirmation and names the running panes.
4. Every local tab belongs to exactly one session. Project Workspace activation opens or focuses a
   session named after the workspace.
5. Sessions and their tabs survive an app restart (the existing topology file plus ownership); no
   PTY is resurrected in this iteration.

## 2. Why before the daemon

- The daemon (156) needs an owner for “which tabs exist when no window is open”. Defining the
  session record now means the IPC contract carries a stable domain object instead of UI state.
- It is independently shippable: no IPC, no process split, no reconnect semantics.
- It forces the tab-strip and palette to stop assuming a single flat tab list, which is the same
  refactor the daemon will need.

## 2a. Recon after 154 and the Rex screenshots (2026-12-08)

Revalidated against `main` at `b50ba9d`:

- `WorkspaceView` still owns one flat `tabs: Vec<Tab>` plus a global `active_tab`; every tab
  operation (render, drag, next/previous, palette, persistence) addresses that vector directly.
  There is no session ownership edge yet.
- Persistence is `nexus_activity::TOPOLOGY_SCHEMA_VERSION = 3`
  (`PersistedWorkspaceState { schema_version, active_index, tabs }`, no session fields). The writer
  is already coalescing and bounded, so sessions can extend the same archive.
- `nexus-domain::SessionId` already exists in `ids.rs`; there is no session record type.
- The project-workspace crate exposes `ProjectWorkspaceDefinition { id, name, root, ... }` and
  `WorkspaceSessionPlan`; activation currently inserts one tab into the flat vector.
- Cmd+N is `NewTab`, Cmd+K is `ClearVisualHistory`, Cmd+1..9 are unbound. `Cmd+Shift+N` is only
  used by the optional side-panel build (`OpenSessionLauncher`).

Rex screenshots supplied with this iteration show the exact shape to reproduce:

- the session selector is a **pill immediately left of the tabs**, after the traffic lights and the
  sidebar button; it shows a host icon and the session label;
- clicking it opens a **dropdown anchored under the pill**, not a centred modal:
  - a `Filter or create…` field at the top;
  - a `This Mac` host group, then the local sessions, the active one checked;
  - `⌘1`, `⌘2`, `⌘3`… shortcut hints on the session rows;
  - a separator, then `New Session` with `⌘N`, and `Add Remote Host…`;
- right-clicking a session row opens `New Tab in Session`, `Rename Session…`, `Move Session Up`,
  `Move Session Down` (disabled at the edges), `Close Session`;
- session names are memorable two-word slugs such as `electric-oasis` and `morning-cove`.

Decisions taken from the additions:

- A **session is a tab group bound to one endpoint** (`Local` now, `RemoteDaemon(host)` in 157).
  Tabs remain the existing split trees; the ownership edge is `tab.session_id`. The daemon can
  reuse `SessionRecord` unchanged because the endpoint lives on the record, not in the UI.
- The switcher is the **pill dropdown**; Cmd+K opens the same dropdown. Cmd+N becomes New Session
  (Rex parity), New Tab moves to Cmd+Shift+N, and Cmd+1..8 switch sessions. The palette also gains
  New/Rename/Close/Next/Previous Session.
- New sessions get a `word-word` label from a small local generator
  (`adjective-noun`, 64 × 64 combinations, collision-checked); typed text in
  `Filter or create…` can name a session explicitly.
- `Add Remote Host…` opens the existing Hosts manager. It does not create a remote session in
  155 because the remote daemon arrives in 157; the row and the endpoint field are the
  architectural seam.

## 3. Code map and current state

| Area | Today | Change |
|---|---|---|
| Tab storage | `WorkspaceView.tabs: Vec<Tab>`, `active_tab: usize` | Add `sessions: Vec<SessionRecord>` + `active_session: usize`; keep one flat `tabs` vector with `tab.session_id` (fewer call-site changes and the render path filters by session) |
| Persistence | `nexus_activity::PersistedWorkspaceState { schema_version: 3, active_index, tabs }` | Schema 4: add `sessions` and `session_id` per tab; reader accepts ≤4 and assigns all v3 tabs to “Main” |
| Tab strip | `render_top_bar` renders one flat list | Session pill + tabs of the active session |
| Palette | `actions.rs` commands operate on the active tab | Add session commands; filter tab commands to the active session |
| Project Workspaces | `nexus-project-workspace` has `SessionTemplateConfig`, `WorkspacePaneContext`, `WorkspaceSessionPlan` | Map a workspace to a session; open/focus the session instead of adding a tab to the current one |
| Activity | `nexus-activity` aggregates agent state per tab | Aggregate per session; the pill dot reads the cross-session summary |
| Closed tabs | `reopen_closed_tab` | Per-session closed-tab stack |
| Title | Tab title from the focused pane | Session label in the window title prefix (`session — app`) |

## 4. Domain model

```rust
pub struct SessionId(Uuid);

pub struct SessionRecord {
    pub id: SessionId,
    pub label: String,
    pub root_cwd: Option<PathBuf>,
    pub project_workspace_id: Option<ProjectWorkspaceId>,
    pub tabs: Vec<TabId>,
    pub active_tab: Option<TabId>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}
```

- `EndpointId { Local, RemoteDaemon(RemoteHostId) }` is introduced now but only `Local` is produced;
  the field is what 156/157 will populate. Do not add remote transport yet.
- `SessionRecord` lives in `nexus-domain` (or a new `nexus-session-model` module) so the daemon can
  reuse it without `nexus-ui`.
- The app always has at least one local session. A fresh profile gets `Main` with the existing tab.
- Tab ids stay globally unique; `tab.session_id` is the ownership edge. Split trees remain per tab.

## 5. Persistence and migration

- Extend `PersistedWorkspaceState` to the next free schema (4 if 152 kept 3; 5 if 152 already bumped
  it for leaf metadata — confirm in Stage 0):
  - `sessions: Vec<PersistedSessionState> { id, label, root_cwd, project_workspace_id, tabs, active_tab }`;
  - `PersistedTabState` gains `session_id`.
- Reader rules: any earlier schema → one session “Main” containing every tab; missing `session_id` →
  “Main”; duplicate tab references → deduplicate in favour of the session that lists it first; an
  empty session list → one “Main” session.
- Writer normalises to 4 and keeps the bounded save behaviour from `SessionTopologyStore` (one
  pending state, no thread-per-change; see `nexus-activity` memory note).
- Size guard: sessions add little; the file is dominated by tab snapshots. Keep the 128 MiB hard cap
  and the existing compaction path.
- Tests: v3 → v4 migration, label/active-tab round-trip, session deletion removing only its tabs,
  corrupt owner id falling back to “Main”.

## 6. UI and interaction

### 6.1 Session pill

- Placed immediately after the traffic-light inset, before the tab group; compact height (28 px)
  inside the 40 px strip.
- Shows an endpoint icon (laptop for Local, server when 157 lands), the label (ellipsized), and the
  activity dot (waiting = accent, done = muted accent, failed = error).
- Click opens the session switcher; it is not a tab and never participates in tab overflow.

### 6.2 Session switcher (`Cmd+K` and a click on the pill)

- A dropdown anchored under the session pill (Rex shape), same `Esc` and outside-click handling as
  the tab menu, not a centred command palette.
- `Filter or create…` field at the top. It filters by label, endpoint and tab titles. When the query
  matches no session, `Enter` creates a session with that label; otherwise `Enter` switches to the
  highlighted row.
- `This Mac` group heading, then the local sessions. The active row is checked; each row shows the
  label, tab count and `⌘1…⌘8`. Inactive sessions render from metadata only (no pane attach, no
  frame work).
- Right-click a row: `New Tab in Session`, `Rename Session…`, `Move Session Up`, `Move Session
  Down` (disabled at the edges), `Close Session`.
- Footer: `New Session` with `⌘N`, then `Add Remote Host…` (opens the Hosts manager; remote daemon
  sessions arrive in 157).

### 6.3 Commands and shortcuts

| Command | Behaviour |
|---|---|
| `New Session` (`Cmd+N`) | New local session with a generated `word-word` label and one local tab at the current cwd. New Tab moves to `Cmd+Alt+N`; `Cmd+Shift+N` stays with the existing Hosts/session launcher because iteration 18's contract owns it |
| `Rename Session` | Rename mode inside the switcher filter; `Enter` commits |
| `Close Session` | Confirm if any leaf requires it, naming the running panes; terminate only that session's panes |
| `Next / Previous Session` | Cycle deterministically over local sessions; palette plus the switcher rows |
| `Switch to Session 1…8` (`Cmd+1…8`) | Direct switch; inactive sessions stay dormant |
| `Open Project Workspace` | Find a session bound to the workspace or create one, then switch |
| `Go to Session` (`Cmd+K`) | Open the pill dropdown; `Clear Terminal` moves to `Cmd+Shift+K` |

- `Cmd+K` is chosen because `Cmd+P` owns the command palette; the old `Cmd+K` clear-terminal chord
  is re-bound rather than silently dropped.
- Session switching must not steal focus from a running TUI in the new session: reuse the existing
  `focus_active` path and the palette focus guard.

### 6.4 Title and chrome

- Window title becomes `<session label> — Nexus` (or the product title format).
- The tab strip shows only the active session's tabs; the strip stays content-sized and keeps the
  151 group/pill geometry.
- The session pill does not animate width on switch in 155; a cross-fade of the tab group is enough.

## 7. Staged plan

### Stage 0 — Revalidate

- Confirm 152's leaf model and 153's engine default; read `nexus-activity` schema and
  `nexus-project-workspace` plan types.
- Inventory every `active_tab`/`tabs` read that must become session-scoped (grep `self.tabs`).

### Stage 1 — Model and persistence

- Add `SessionRecord`/`SessionId` and schema 4 with migration.
- Keep one flat tab vector during the transition with a `session_id` on each tab; split it into
  per-session vectors only if measurements show a win.
- Unit tests for migration, ownership and deletion.

### Stage 2 — Tab strip and switcher

- Session pill + active-session filtering in `render_top_bar`.
- `Cmd+K` switcher overlay with metadata rows and filtering.
- Per-session closed-tab stack and active tab.

### Stage 3 — Commands and project workspaces

- Add palette commands and shortcuts; route actions through helpers that resolve the active session.
- Map project workspace activation to a session; reuse `WorkspaceSessionPlan` for the initial tabs.
- Activity aggregation per session; pill dot.

### Stage 4 — Verification and docs (implementation status)

- Domain: `nexus-domain/src/workspace_session.rs` — `SessionEndpoint`, `SessionRecord`,
  `generated_session_label`.
- Persistence: schema 4 (`sessions`, `active_session`, `PersistedTabState::session_id`) with a
  load-time migration from ≤3 to one `Main` session.
- UI: session pill left of the tabs, anchored switcher with filter/rows/hotkeys/context menu,
  `Cmd+K`/`Cmd+N`/`Cmd+1..8`, palette commands, per-session closed-tab stack, session close guard,
  project-workspace session mapping, activity dot from the existing pane running/failure signals.
- Visual harness: session count/label/tab count in the topology manifest; new-session, next-session,
  rename and close-guard runs.


- Visual runs: two sessions with different tab counts; switch; rename; close guard; restart restore.
- Manifest assertions for session label and tab counts (extend 152's harness mode).
- ADR 0047: session record, schema 4, project-workspace mapping.
- Gates and static validation; `iteration_155_contracts()`.

## 8. Acceptance checklist

- [x] A window holds ≥2 local sessions; each keeps its own tabs, focus and closed-tab history.
- [x] The pill shows the active session and cross-session activity; the tab strip follows.
- [x] `Cmd+K` switches sessions; inactive sessions do no pane/frame work.
- [x] New/rename/close session work; close confirms and names live panes.
- [x] Project Workspace opens or focuses its session.
- [x] Restart restores sessions, tab ownership, active tab and drafts; v3 files migrate to `Main`.
- [x] No regression in 151 chrome, split motion, palette focus or 152 leaf kinds.
- [x] Gates, static validation and visual evidence updated.

## 12. Implementation ledger

| Item | State | Evidence |
|---|---|---|
| Session record and endpoint | done | `nexus-domain/src/workspace_session.rs`: `SessionRecord`, `SessionEndpoint::{Local, RemoteDaemon}`, `generated_session_label` (64 × 64 adjective-noun pairs, collision-checked) |
| Schema 4 and migration | done | `nexus-activity`: `TOPOLOGY_SCHEMA_VERSION = 4`, `PersistedSessionState`, `PersistedTabState::session_id`, `migrate_topology`; a v3 archive becomes one `Main` session and keeps every tab |
| Tab ownership | done | `Tab.session_id`; the flat `tabs` vector stays authoritative, `rebuild_session_links()` derives `SessionRecord::tabs` after create/close/drag/restore |
| Session pill | done | left of the tab strip, endpoint icon, semibold label, activity dot; no outline, rounded surface, Rex proportions |
| Session switcher | done | anchored under the pill; `Filter or create…`, `This Mac` group, checked active row, `⌘1…⌘8`, New Session `⌘N`, Add Remote Host; right-click menu with New Tab in Session / Rename / Move Up / Move Down / Close |
| Commands and chords | done | palette: Go to Session, New/Rename/Close/Next/Previous Session; `Cmd+K` switcher, `Cmd+N` new session, `Cmd+Alt+N` new tab, `Cmd+1…8` direct switch; Clear Terminal moves to `Cmd+Shift+K` |
| Per-session closed tabs | done | `reopen_closed_tab` searches the active session's archive only |
| Close guard | done | `render_session_close_confirmation` names affected panes and terminates only that session's tabs |
| Project Workspace mapping | done | `create_project_workspace_tab` finds/creates a session bound to `ProjectWorkspaceId`, adopts tabs restored without an owner, and focuses it on later activation |
| Restart | done | sessions, labels, endpoints, per-session tabs and active session persist; the visual harness compares `session_count`, `active_session_label`, `active_session_tab_count` |
| Activity dot | done | aggregated from the existing pane running/close-confirmation/background-failure signals; OSC 7501 feeds the same point in 157 |

### 12.1 Verification

- `cargo test --workspace`: **811 passed, 0 failed**.
- `cargo test -p nexus-activity -p nexus-domain`: 14 + 81 passed, including schema-3 migration, owner fallback, endpoint round-trip and the label generator.
- `cargo clippy -p nexus-ui -p nexus-activity -p nexus-domain -p nexus-app --all-targets -- -D warnings`: clean.
- `python3 scripts/static-validate.py`: passed with `iteration_155_contracts()`.
- `/tmp/nexus-visual-155-final/app-captures/app-0008.png`: two sessions, second with two tabs, pill `bold-stream`, compact rounded switcher with `⌘1`/`⌘2`, New Session `⌘N`, Add Remote Host.
- `/tmp/nexus-visual-155-rename/initial.png`: Rename Session typed `api-work` into the switcher filter and committed with Enter.
- `/tmp/nexus-visual-155-guard/app-captures/app-0010.png`: close guard names `terminal_warp2` and offers Cancel / Terminate and close.
- `/tmp/nexus-visual-155-relaunch/manifest.json`: three sessions (`Main` 1 tab, `amber-timber` 2 tabs, `brave-haven` 1 tab) restore identically; `matches_run1: true`.
- `/tmp/nexus-visual-155-switch2/topology-run1.json`: `Cmd+1` returns to `Main`, `Cmd+2` selects the generated session; each keeps its own tab count.
- `/tmp/nexus-visual-155-chords/topology-run1.json`: a real `Cmd+N` key event creates `dawn-ember`, and `Cmd+Alt+N` adds its second tab without touching `Main`.

### 12.2 Deviations and limits

- **New Tab chord.** `Cmd+Shift+N` belongs to the existing Hosts/session launcher (iteration 18
  contract), so New Tab is `Cmd+Alt+N`. The session model and Rex switcher are unaffected.
- **Remote sessions.** `SessionEndpoint::RemoteDaemon` and the `Add Remote Host…` row are the
  architectural seam; no remote PTY is created until the daemon iterations (156/157). The row
  opens the existing Hosts manager.
- **Activity source.** The dot currently reflects running/close-confirmation/background-failure
  signals. OSC 7501 agent states are not emitted by the current shell integration; the summary
  function is the single place that will map them.
- **Project Workspace visual run.** The registry/plan path is wired and compiled, but the harness
  has no one-shot action for opening a seeded workspace; verification is by code inspection plus
  the existing project-workspace tests.

## 9. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Flat `tabs` vs per-session storage | A missed index uses the wrong session | One accessor (`active_session_mut`) and `session_id` checks; compile-driven migration |
| `Cmd+K` conflicts | Users lose a shortcut they expect | Document; allow rebinding later |
| Focus theft on switch | Keys land in another session's TUI | Reuse `focus_active` and the overlay focus guard |
| Schema 4 migration | Lost tabs | Reader for ≤4, dedupe, tests; never write a half-migrated file |
| Scope creep into the daemon | 155 stalls on IPC | No transport, no reconnect, no process split in 155 |
| Memory (more sessions) | Topology file is heavy | Existing bounded writer; measure after Stage 1 |

## 10. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# two sessions, switch, restart
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-155-sessions \
  --action new-session --action new-tab --action next-session \
  --screenshot switched=8 --wait 5
```

## 11. Open questions

- Question: is `Cmd+K` acceptable given the current shortcut map? → cautious option: ship it in the
  palette first, add the chord behind the rebinding layer.
- Question: should each session keep its own window later? → yes, but multi-window is out of scope
  until 156; `SessionRecord` already has an id for it.
- Question: does a session need its own shell environment/profile? → start with the tab defaults;
  project workspaces already carry environment on panes.
