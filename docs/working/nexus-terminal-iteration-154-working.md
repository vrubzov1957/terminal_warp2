# Working document: iteration 154 — Sessions as first-class workspaces (in-process)

> **Document status: DRAFT.**
> Started 2026-12-07 after 151. This iteration implements the **grouping model** from
> `tmp/rec145-5.md` (Step 1) without moving PTYs out of the app: sessions own tabs, tabs own split
> trees, leaves own sessions. The daemon (155) and remote daemon (156) build on this model.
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

- The daemon (155) needs an owner for “which tabs exist when no window is open”. Defining the
  session record now means the IPC contract carries a stable domain object instead of UI state.
- It is independently shippable: no IPC, no process split, no reconnect semantics.
- It forces the tab-strip and palette to stop assuming a single flat tab list, which is the same
  refactor the daemon will need.

## 3. Code map and current state

| Area | Today | Change |
|---|---|---|
| Tab storage | `WorkspaceView.tabs: Vec<Tab>`, `active_tab: usize` | Add `sessions: Vec<SessionRecord>` + `active_session`; keep one flat `tabs` vector with `tab.session_id`, or store tabs per session (decide by measurement) |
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
  the field is what 155/156 will populate. Do not add remote transport yet.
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
- Shows an endpoint icon (laptop for Local, server when 156 lands), the label (ellipsized), and the
  activity dot (waiting = accent, done = muted accent, failed = error).
- Click opens the session switcher; it is not a tab and never participates in tab overflow.

### 6.2 Session switcher (`Cmd+K`)

- Overlay modelled on the command palette (same focus ownership, same `Esc` handling, same theme
  tokens).
- Rows: active session, other local sessions, then a “New Session” row. Each row shows label, tab
  count, root/cwd and activity summary.
- Inactive sessions render from metadata only (no pane attach, no frame work).
- Typing filters by label/root/tab titles; `Enter` switches; `Cmd+Enter` is reserved for “open in new
  window” in a later iteration (no multi-window in 154).

### 6.3 Commands and shortcuts

| Command | Behaviour |
|---|---|
| `New Session` (`Cmd+Shift+S`) | New local session with one local tab at the current cwd |
| `Rename Session` | Inline input in the pill, or palette row action |
| `Close Session` | Confirm if any leaf requires it; terminate that session's panes only |
| `Next / Previous Session` | Cycle deterministically; palette + optional `Cmd+Alt+]`/`[` |
| `Open Project Workspace` | Find a session bound to the workspace or create one, then switch |

- `Cmd+K` is chosen because `Cmd+P` already owns the command palette; document the conflict with
  any future “go to line”.
- Session switching must not steal focus from a running TUI in the new session: reuse the existing
  `focus_active` path and the palette focus guard.

### 6.4 Title and chrome

- Window title becomes `<session label> — Nexus` (or the product title format).
- The tab strip shows only the active session's tabs; the strip stays content-sized and keeps the
  151 group/pill geometry.
- The session pill does not animate width on switch in 154; a cross-fade of the tab group is enough.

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

### Stage 4 — Verification and docs

- Visual runs: two sessions with different tab counts; switch; rename; close guard; restart restore.
- Manifest assertions for session label and tab counts (extend 152's harness mode).
- ADR 0047: session record, schema 4, project-workspace mapping.
- Gates and static validation; `iteration_154_contracts()`.

## 8. Acceptance checklist

- [ ] A window holds ≥2 local sessions; each keeps its own tabs, focus and closed-tab history.
- [ ] The pill shows the active session and cross-session activity; the tab strip follows.
- [ ] `Cmd+K` switches sessions; inactive sessions do no pane/frame work.
- [ ] New/rename/close session work; close confirms and names live panes.
- [ ] Project Workspace opens or focuses its session.
- [ ] Restart restores sessions, tab ownership, active tab and drafts; v3 files migrate to “Main”.
- [ ] No regression in 151 chrome, split motion, palette focus or 152 leaf kinds.
- [ ] Gates, static validation and visual evidence updated.

## 9. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Flat `tabs` vs per-session storage | A missed index uses the wrong session | One accessor (`active_session_mut`) and `session_id` checks; compile-driven migration |
| `Cmd+K` conflicts | Users lose a shortcut they expect | Document; allow rebinding later |
| Focus theft on switch | Keys land in another session's TUI | Reuse `focus_active` and the overlay focus guard |
| Schema 4 migration | Lost tabs | Reader for ≤4, dedupe, tests; never write a half-migrated file |
| Scope creep into the daemon | 154 stalls on IPC | No transport, no reconnect, no process split in 154 |
| Memory (more sessions) | Topology file is heavy | Existing bounded writer; measure after Stage 1 |

## 10. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# two sessions, switch, restart
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-154-sessions \
  --action new-session --action new-tab --action next-session \
  --screenshot switched=8 --wait 5
```

## 11. Open questions

- Question: is `Cmd+K` acceptable given the current shortcut map? → cautious option: ship it in the
  palette first, add the chord behind the rebinding layer.
- Question: should each session keep its own window later? → yes, but multi-window is out of scope
  until 155; `SessionRecord` already has an id for it.
- Question: does a session need its own shell environment/profile? → start with the tab defaults;
  project workspaces already carry environment on panes.
