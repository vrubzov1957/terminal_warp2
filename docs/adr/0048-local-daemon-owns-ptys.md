# ADR 0048 — Local daemon owns PTYs; the GUI is an attach client

- **Status:** accepted (iteration 156)
- **Date:** 2026-12-08
- **Supersedes:** none
- **Related:** ADR 0045 (kind-aware splits and restore), ADR 0046 (Ghostty default),
  iteration 156 working document and report, iteration 156A (CLI, deferred)

## Context

Through iteration 155, `nexus-session` spawned the PTY, owned the authoritative VT model and wrote
the durable output archive inside the GUI process. Closing the window, crashing or force-quitting
the app therefore destroyed every shell and TUI, even though the topology archive could rebuild the
tab layout on the next launch.

Rex 1.0.1 solves this with a separate local server reviewed during recon: the GUI attaches to
sessions that already exist, and a fresh client can render the same screen after the previous one
disconnects. Iteration 156 had to prove the same process split without taking on the CLI, remote
transport, tray icon or server-owned layout mutation.

Two constraints shaped the design:

- the existing in-process path must stay a first-class fallback (debug builds, unsupported
  platforms, a missing daemon binary, a protocol mismatch);
- the wire contract must survive a future SSH `stdio-bridge` without a second protocol.

## Decision

### 1. One owner per concern

```text
nexus-terminal (GUI)                        nexus-daemon (no GPUI/AppKit)
  nexus-ui                                    nexus-domain
    PaneSurface::{Local,Remote}                nexus-session + nexus-process
    SessionHandle::{Local,Remote}              ├─ PTYs and authoritative VT model
    ResizeHandle::{Local,Remote}               ├─ projection snapshots and events
  nexus-client ── nexus-ipc ── socket ──►      ├─ nexus-output-store writer
  nexus-output-store (paging)                  └─ PaneMeta mirror
```

- `nexus-daemon` owns every PTY, the terminal model, projection snapshots and continuous archive
  writes. It contains no GUI dependency and can run headless.
- The GUI attaches by `pane_key`, receives immutable `TerminalSurfaceFrame` values and paints them.
  `RemoteSurfaceHandle` caches only the newest frame, so a slow renderer cannot block the PTY
  reader or the daemon's surface lock.
- `PaneSurface`, `SessionHandle` and `ResizeHandle` gained local/remote variants in
  `nexus-session`. `pane.rs` and `workspace.rs` did not grow a second render path.
- `nexus-client` speaks the protocol and implements the remote handle traits; `nexus-ipc` owns
  messages, framing and paths; `nexus-daemon` is the server binary.

The GUI still owns tabs, splits, the session switcher, topology persistence and layout for 156.
The daemon keeps a lightweight `PaneMeta` mirror (tab/session labels) only for listing, so a CLI
can list panes without render state. Server-owned layout mutation is a later iteration.

### 2. Protocol: CBOR, not postcard

`nexus-ipc` uses `ciborium` with `PROTOCOL_VERSION = 1` and a 32 MiB frame cap. Each frame is a
length prefix plus a CBOR payload.

Postcard was the first choice because it is compact and already used elsewhere in the workspace,
but it cannot deserialize `time::OffsetDateTime`: the type uses `deserialize_any`, which postcard
does not support. Rewriting every timestamp as an integer would spread a transport concern through
the domain model. CBOR round-trips the existing serde types unchanged and is still compact enough
for local frames; 158 can add delta/compression without changing the message shapes.

The protocol has a `Hello`/`Welcome` handshake, correlated requests, and one-way
`Input`/`Resize`/`Command` so typing never waits on a round trip. Frames, snapshots, pane events
and shutdown notifications are server events.

### 3. Stable `pane_key` and additive persistence

Every pane gets a UUID `pane_key`, persisted in `PersistedPaneState` and mirrored in
`PersistedTabState` (for single-pane dormant tabs, whose `panes` vector is cleared). The fields use
`#[serde(default, skip_serializing_if = "String::is_empty")]`; the schema stays 4 and an archive
written by an older build restores with a fresh key and a fresh PTY.

Restore passes the persisted key into `PaneView::new_restored_*`. `CreateOrAttachPane` is
idempotent: if the daemon still has that key alive it returns `reused = true` with the current
viewport and scrollback; otherwise it spawns a new pane. This is what makes "relaunch shows the
same screen" work without a separate reconnect protocol.

### 4. Lifecycle

| Event | Behaviour |
|---|---|
| Window close, `Cmd+Q`, Dock → Quit, last window closed | close the client socket; daemon detaches but keeps PTYs |
| Close a tab/pane/session (daemon-backed) | detach that pane; the PTY and scrollback stay in the daemon |
| Reopen a closed daemon tab | reattach by the captured `pane_key` |
| Close a tab/pane/session (in-process) | keep the destructive confirmation, then terminate the PTY |
| **Quit & Kill Background Sessions** | `Shutdown { KillAll }`, wait for the reply, remove the launchd job, then quit |
| Last client disconnects, no live panes | 15 s idle timer, then a clean daemon exit |
| Last client disconnects, live panes | daemon stays alive |
| Daemon unavailable / protocol mismatch | log, keep the old daemon untouched, fall back to inproc |
| Two clients attach | last attach owns resize; stale resizes are ignored |

Autostart is deliberately **"start when the application opens"**, not a login item, launch agent
or always-on service. `nexus-app` calls `initialize_global()` once before the first window, which
connects to an existing socket or starts a detached daemon. If no pane is ever attached, the idle
timer removes it again.

### 4.1 macOS: escape the app's process lifetime

A plain `setsid` child is not enough on macOS. When a GUI app quits (including Dock → Quit),
`loginwindow` sends `SIGTERM` to the app's process tree; the daemon received that signal about a
second after the last client disconnected and stopped, which is why every background PTY died with
the GUI. `spawn_daemon` therefore submits the daemon as a **transient launchd job** on macOS:
`/bin/launchctl submit -l dev.nexus.NexusTerminal.daemon.<hash> -- /usr/bin/env HOME=… <daemon> run
--data-dir … --log-file … --idle-timeout 15`. The job is owned by launchd, not by the GUI's
loginwindow session, so the app can quit without reaping it. `HOME`, `TMPDIR` and the XDG variables
are forwarded explicitly because launchd otherwise resets them to the login session; that keeps
isolated visual-test HOMEs and `--data-dir` runs independent. The job has no `KeepAlive`; a clean
idle exit stays stopped, while an abnormal exit is restarted by launchd with the same data directory
and socket. `Stop`/`Restart`/`Quit & Kill` remove the job after the daemon replies.

On Linux the `setsid` direct spawn is already outside the GUI's lifetime; on Windows the existing
`DETACHED_PROCESS` flag does the same. Both platforms share the same `spawn_direct` path and the
same idle/`KillAll` semantics, so only the macOS launcher is platform-specific.

The GUI calls `client.close()` on both the explicit Quit action and the last-window-closed path.
Dropping a `PaneView` does not terminate a remote session; only the explicit close-tab path calls
`terminate`.

### 4.1 In-app control without a tray

The tray indicator is deferred to 156B, so 156 ships the minimum management surface in the command
palette:

| Command | Effect |
|---|---|
| **Background Sessions: Status** | PID, endpoint, protocol, pane/client counts and idle timeout, or the unconnected record |
| **Background Sessions: Start** | Connect or spawn a daemon and switch new panes to it |
| **Background Sessions: Reconnect** | Replace a dead client; a healthy connection is left untouched |
| **Background Sessions: Restart (Ends Sessions)** | Two-step confirmation, then kill the old daemon, start a fresh one, switch new panes to it |
| **Background Sessions: Stop (Ends Sessions)** | Two-step confirmation, then kill the daemon and switch new panes to inproc |

`Stop` and `Restart` are destructive because the old daemon owns the PTYs; there is no live pane
handoff in 156. The labels say "Ends Sessions" and a second invocation within 15 seconds confirms.
Results are shown in a transient toast over every screen (the Settings-only notice is not visible
from the terminal). Existing panes receive `SessionEvent::ReaderClosed` and show `Disconnected`
instead of a frozen frame.

The global client is a resettable `Mutex<Option<DaemonClient>>`, and
`AppServices::session_backend` is an `Arc<RwLock<SessionBackend>>`. A backend change affects only
new panes; live panes keep the handles they attached with. This is what makes Start/Stop/Restart
possible without restarting the GUI.

### 5. Backend selection

`NEXUS_SESSION_BACKEND=inproc|daemon|auto` overrides the default. Debug builds default to inproc
(developer shells and the visual harness stay simple); release builds default to daemon.

- `daemon` attaches or spawns;
- `auto` attaches only if a daemon is already listening and never spawns;
- `inproc` never touches the daemon.

The decision is taken in `nexus-app` before the first window, remembered in
`AppServices::session_backend`, and shared by every new pane. The palette's **Start** command can
start a daemon later even under `inproc`/`auto`.

`nexus-client::connect_or_spawn()` connects to the socket or starts a detached daemon with a log
file. A failed start is remembered for the process lifetime; new panes do not retry a broken
autostart. If an attach fails after launch (daemon crashed, socket vanished), that pane falls back
to in-process execution and the backend is switched to inproc so later panes do not repeat the
failure. The palette's **Reconnect** or **Start** repairs it for subsequent panes.

### 6. Archive ownership and cold restore

The daemon installs the global `nexus-output-store` and is the only continuous writer. The GUI also
installs the store so it can page old blocks and migrate archived JSON output during restore; those
are occasional writes, and both connections use WAL with a busy timeout. The invariant that
matters is that the GUI never drives block writes from a remote session: the daemon owns the PTY
stream, so `nexus-session`'s local writer never runs in the GUI in daemon mode.

The daemon also owns **cold history restore**. When `CreateOrAttachPane` has no live PTY for a key,
the daemon opens the session-topology archive under its `--data-dir`, finds the pane by `pane_key`,
marks the old running block `Interrupted` and merges that history into the first snapshot it
broadcasts. The GUI no longer seeds archived blocks in daemon mode (it only restores the draft);
the first paint comes from the daemon. An `interrupted` status therefore means exactly one thing:
the daemon was force-killed and the shell had to be recreated. A graceful GUI close never produces
it. The yellow "application closed before this command completed" diagnostic was removed; the
block's service band already reports `interrupted` next to the duration and exit code.

A dedicated read-only connection was considered. It would make the one-time migration fail
silently and requires a split between "database exists" and "writer available" throughout the
store, so 156 keeps one store API and records the narrower guarantee above.

### 7. Packaging

`scripts/package-macos.sh` builds and signs `nexus-daemon` and copies it to
`Nexus Terminal.app/Contents/MacOS/nexus-daemon`, next to `nexus-terminal`. The client looks for
the daemon beside its own executable, then on `PATH`, and `NEXUS_DAEMON_BIN` overrides both.

The visual harness owns an isolated `HOME`; it now stops the isolated daemon (SIGTERM, then
SIGKILL) before deleting the tree, because a daemon with live panes intentionally outlives its
client.

### 8. Platform posture

- macOS and Linux share the Unix-socket transport (`0600` socket in a private `0700` directory)
  and the same-uid peer check. The socket lives in a short runtime directory derived from the data
  directory hash (`$TMPDIR/nexus-<uid>-<hash>/d.sock`), because `sockaddr_un` is limited to about
  104 bytes on macOS and the Application Support path is already close to that for long user names
  or an isolated test `HOME`. The record, log, lock and archive stay in Application Support.
- Windows has a named-pipe API behind the same `nexus-ipc::platform` functions. It is compile-gated
  and currently returns `Unsupported`, so the GUI falls back to inproc. Live Windows verification
  is deferred; the report records this explicitly.
- No TCP listener exists in 156. The same framed protocol is the planned SSH `stdio-bridge`
  contract in 157.

## Alternatives considered

- **Keep PTYs in the GUI and checkpoint the VT model.** A checkpoint cannot keep a running TUI,
  a dev server or an SSH ControlMaster alive. Rejected.
- **One server process per pane.** More failure domains, no shared listing or shutdown, and every
  pane pays a process. Rejected.
- **Postcard with integer timestamps.** Cheapest frame, but leaks transport concerns into
  `nexus-domain` and would spread across every snapshot type. Rejected for 156; 158 can add a
  compact delta encoding above the current contract.
- **Server-owned layout immediately.** Correct long-term, but it would require the whole tab/split
  mutation API and the CLI in one iteration. Deferred to 157/158.
- **TCP on localhost.** Needs authentication and port management with no benefit over a
  filesystem-permission socket. Rejected.

## Consequences

- Closing the app is no longer destructive; the next launch reattaches by key.
- The GUI no longer parses PTY bytes in daemon mode; rendering cost is bounded by frame size,
  which 156 measures and 158 can reduce with deltas.
- A daemon crash is a visible failure, not a silent kill: the client reports the closed connection
  and the existing cold-restore path remains.
- The Windows build must ship a real named pipe and pass a host test before it claims background
  sessions.
- Debug builds exercise inproc by default; daemon behaviour must be tested explicitly
  (`NEXUS_SESSION_BACKEND=daemon` or a release build).
