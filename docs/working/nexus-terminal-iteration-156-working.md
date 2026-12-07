# Working document: iteration 156 — Local daemon: hot sessions behind a Unix socket / named pipe

> **Document status: DRAFT.**
> Started 2026-12-07. Implements `tmp/rec145-4.md` (the two-process split and lifetime rules) and
> `tmp/rec145-5.md` Step 2. Depends on 153 (engine default decided) and 155 (SessionRecord).
> Revalidate the session IO surface and the archive write path before starting.

## 1. Objective

Move PTY ownership, the VT engine, session/tab/split state and the durable archive writer into a
local background process (`nexus-daemon`) so closing, killing or restarting the GUI leaves every
shell and TUI running. The GUI becomes a client that attaches to the panes it shows.

User-visible contract:

1. Close the window or kill `nexus-app`; the processes and their screens survive.
2. Reopen the app; panes reattach to the live sessions and show the current screen immediately.
3. `Cmd+Q`/window close detaches; an explicit `Quit & Kill Background Sessions` command stops the
   daemon and every PTY.
4. No daemon process is left behind after the last client and the last live tab (idle timeout).
5. The in-process backend remains available as a fallback.

## 2. Why now / why not earlier

- 150/151/152/153 have stabilised the engine, frame contract and layout. Moving the engine behind
  IPC before this would have serialised a changing frame format.
- 155 defines the session record that the daemon owns; without it the daemon would invent a second
  tab model.
- The daemon is the prerequisite for 157 (remote sessions over SSH), not a replacement for the
  engine work.

## 3. Current process model (baseline)

- `nexus-app` links `nexus-ui` → `nexus-session`; `SessionManager::spawn`/`spawn_command` creates the
  PTY, workers and `SessionIo`.
- `SessionIo` exposes the live `TerminalSurfaceHandle`, `terminal_wakeups`, `snapshots` (ordered
  `ProjectionSnapshot`), `events`, `SessionHandle` and `ResizeHandle`; `nexus-ui` reads the surface
  directly for frames.
- `nexus-process` owns process groups (Unix) and the Job Object (Windows, `KILL_ON_JOB_CLOSE`).
- `nexus-output-store` (SQLite) is written from the session completion path; `nexus-ui` reads it for
  paging.
- Restore today is cold (`open-sessions.json` + SQLite): new shells are spawned on relaunch.

## 4. Architecture

### 4.1 Processes

```text
nexus-app (GUI client)                 nexus-daemon (no GPUI)
  nexus-ui                               nexus-domain (SessionRecord, IDs)
  SessionClient trait                    nexus-session + nexus-process
    ├─ InProcSessionClient                 ├─ PTYs, workers, VT engine
    └─ IpcSessionClient  ── UDS/pipe ──►   ├─ tab/split state (source of truth)
  GPUI paint from frames                 ├─ nexus-output-store writer
                                         └─ background block archive
```

- The daemon contains no `gpui`/AppKit; it can build on servers and in CI.
- The GUI keeps a local UI cache of the last frame per attached pane; it never owns a PTY.

### 4.2 Wire contract (`nexus-ipc`)

Framing: `u32` little-endian length + `postcard` payload, hard cap per frame (e.g. 8 MiB), protocol
version in `Hello`. All IDs are the domain IDs already in `nexus-domain`.

| Direction | Message | Notes |
|---|---|---|
| C→D | `Hello { protocol, product_version, client_id }` | Version mismatch → structured refusal |
| D→C | `Welcome { protocol, daemon_version, sessions }` | Metadata only |
| C→D | `CreateSession / RenameSession / CloseSession` | Mirrors 155's commands |
| C→D | `CreateTab / CloseTab / SplitPane / ClosePane / MoveTab / FocusPane` | Daemon is the source of truth |
| C→D | `AttachPane { pane_id, cols, rows, pixel_*, palette_digest }` | Full snapshot on attach |
| D→C | `PaneSnapshot { pane_id, revision, frame }` | `frame` is the engine-neutral `VtSnapshot`/StyledLine rows |
| D→C | `PaneDelta { pane_id, base_revision, revision, damaged_rows }` | Only for attached panes |
| C→D | `PaneInput { pane_id, bytes }` | Ordered, no coalescing |
| C→D | `PaneResize { pane_id, cols, rows, pixel_* }` | Latest wins; echoed in the next revision |
| C→D | `DetachPane { pane_id }` | Stops byte/frame streaming, keeps the process |
| D→C | `SessionEvent { session_id, tab_id, agent_status / exit / title }` | Lightweight; for inactive sessions too |
| C→D | `FetchScrollbackPage { pane_id, block_id, page }` | Lazy, only when the user scrolls up |
| C→D | `Shutdown { mode: Detach \| KillAll }` | `Cmd+Q` vs explicit quit |

- The wire frame reuses the engine-neutral snapshot types from `nexus-vt-engine`; both engines can
  produce them (the alacritty adapter already exists). Add a versioned `FrameFormat` tag so the
  contract can evolve.
- Before the full snapshot contract is wired, `PaneSnapshot` may carry the existing
  `TerminalSurfaceFrame` rows; do not create a third frame type.
- Coalescing: output is latest-wins per pane while the client is behind; input is never coalesced.
  A revision number lets the client drop stale deltas.

### 4.3 Session client seam in `nexus-ui`

Add a `SessionClient` trait that the pane uses instead of `SessionIo`:

```rust
trait SessionClient {
    fn attach(&self, pane_id, geometry) -> Snapshot;
    fn input(&self, pane_id, bytes);
    fn resize(&self, pane_id, geometry);
    fn detach(&self, pane_id);
    fn subscribe(&self) -> Receiver<ClientEvent>;
}
```

- `InProcSessionClient` wraps today's `SessionIo` (no behaviour change).
- `IpcSessionClient` speaks `nexus-ipc`.
- The pane's frame source becomes `ClientEvent::Frame`, not `TerminalSurfaceHandle`. This is the
  largest refactor and must land before the daemon is enabled by default.
- Keep the server-side surface behind the daemon; the client renders `StyledLine`/`VtSnapshot` rows
  exactly as it does today.

### 4.4 Transports and security

| OS | Transport | Permission |
|---|---|---|
| macOS/Linux | Unix domain socket under the user runtime dir | `0600`, same-uid peer credentials |
| Windows | Named pipe `\\.\pipe\nexus-daemon-<sid>` | owner-only ACL; verify client pid/uid |

- No TCP in 156. No secrets in messages or logs.
- The daemon writes a small `daemon.json` (pid, socket, protocol, started_at) for the client to find
  it; a stale file is ignored and replaced after a liveness check.

### 4.5 Lifecycle rules

| Event | Behaviour |
|---|---|
| App launch | Connect to `daemon.json`; if absent/dead, spawn the daemon detached (`setsid`/`DETACHED_PROCESS`) and wait for the socket |
| App window close / `Cmd+Q` | Send `Detach`; daemon keeps sessions and all PTYs |
| `Quit & Kill Background Sessions` | Send `KillAll`; daemon exits after reaping |
| Last client disconnects, no live tabs | 15 s idle timer, then a clean shutdown (no orphan PTYs) |
| Last client disconnects, live tabs | Daemon stays; PTYs keep running |
| Daemon crash | Client reports it and offers a cold restore from topology (existing path); no silent data loss |
| App update | Version handshake; a mismatched daemon is kept alive if it has live sessions, with a notice; no forced kill |
| Two windows (future) | Winsize owner is the focused window; the daemon records the owner and ignores stale resizes |

## 5. Archive ownership

- The daemon owns `nexus-output-store` writes because it owns block completion. The GUI reads pages
  through `FetchScrollbackPage` (preferred) or a read-only SQLite connection (transition).
- Exactly one writer per database; enforce with a lock file and a clear error.
- On kill, the daemon flushes the current block as truncated; completed blocks are already durable.

## 6. Staged plan

### Stage 0 — Revalidate

- Confirm `SessionIo`/`TerminalSurfaceHandle` consumers (`pane.rs`), the archive write path and the
  process containment semantics on Windows.
- Freeze a frame snapshot of the current in-process latency as the baseline.

### Stage 1 — `SessionClient` seam (no IPC)

- Introduce the trait and `InProcSessionClient`; route pane attach/input/resize/frame through it.
- Gates and visual suites must be identical; no user-visible change.
- This stage is independently revertible and is the bulk of the risk.

### Stage 2 — `nexus-ipc` + daemon binary

- New crate `nexus-ipc` (framing, versioning, message types, tests with an in-memory duplex).
- New binary crate `nexus-daemon` owning `SessionManager`, SessionRecord state and the archive.
- A single-client `IpcSessionClient`; enable with `NEXUS_SESSION_BACKEND=daemon`.

### Stage 3 — Autostart, detach and reattach

- `daemon.json`, spawn/attach, `Detach` on quit, reattach on launch, idle timer, `KillAll`.
- Restore proof: kill the GUI, relaunch, assert the same screen and processes.

### Stage 4 — Performance and defaults

- Measure input echo RTT, frame delivery, CPU/RSS overhead, and reattach time.
- Flip the default only if the budgets below hold; keep `inproc` as the fallback.

### Stage 5 — Docs and packaging

- ADR 0048: process split, IPC contract, lifecycle, ownership.
- Packaging: ship the daemon binary next to the app; update the macOS bundle/Windows installer and
  sign both; document the socket path and diagnostics.

## 7. Budgets (go/no-go for the default flip)

| Metric | Budget |
|---|---|
| Input echo RTT (local, idle) | p95 ≤ 8 ms, p99 ≤ 16 ms |
| Frame delivery at 60 Hz, one pane | p95 ≤ 4 ms, no accumulation over 60 s |
| Attach/reattach first full frame | ≤ 50 ms for a 200k-line pane |
| Daemon idle CPU | ~0 %, no timer wakeups beyond the idle check |
| RSS overhead | daemon + one client ≤ 25 MB above the in-process build at the same pane count |
| Detach/attach correctness | screen digest identical; no duplicate keystrokes; no lost input |
| Orphans | zero PTYs after `KillAll`; zero daemon after idle timeout |

## 8. Acceptance checklist

- [ ] `SessionClient` seam lands with no behaviour change; all gates green.
- [ ] Daemon owns PTYs, sessions, splits and the archive; GUI holds no PTY.
- [ ] Kill the GUI → processes survive; relaunch → attach shows the live screen.
- [ ] `Cmd+Q` detaches; `Quit & Kill` reaps everything; idle timeout leaves no daemon.
- [ ] Version mismatch has a safe, user-visible path.
- [ ] Budgets in §7 met; `inproc` fallback still builds and passes.
- [ ] Unix socket is 0600/same-uid; Windows pipe is owner-only; no TCP.
- [ ] Docs, ADR, packaging and CHANGELOG updated.

## 9. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Frame contract over IPC becomes a bottleneck | Visible input lag | Delta rows, latest-wins, benchmark before flip |
| Two writers to SQLite | Corruption | Single daemon writer; client paging |
| Orphan PTYs | User processes leak | Explicit lifecycle matrix + tests |
| Daemon crash | User loses live sessions | Keep topology; cold restore; report the crash |
| Windows containment | Job Object must stay in the daemon | Move `nexus-process` with the session, not the UI |
| Big refactor in `pane.rs` | Regressions in focus/timeline | Stage 1 is behaviour-preserving and gated |
| Multi-window winsize fights | Resize storms | Focused-window owner; stale resizes ignored |

## 10. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# attach/detach
NEXUS_SESSION_BACKEND=daemon NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-156-attach --command 'sleep 30' --screenshot attached=5 --wait 4
# relaunch with the same HOME, assert the screen and process survive (harness mode from 152)
```

## 11. Open questions

- Question: client reads SQLite directly or pages through the daemon? → cautious option: page through
  the daemon when large; keep a read-only fallback during transition.
- Question: one daemon per user or per session group? → one per user in 156; per-endpoint in 157.
- Question: should the daemon own SSH ControlMaster? → yes for SSH leaves, but only after 152's
  per-leaf connection ids; not part of 156.
