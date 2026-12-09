# ADR 0048 — Local daemon owns PTYs; the GUI is an attach client

- **Status:** accepted (iteration 156)
- **Date:** 2026-12-08
- **Supersedes:** none
- **Related:** ADR 0045 (kind-aware splits and restore), ADR 0046 (Ghostty default),
  iteration 156 working document and report, iteration 156A (CLI, done), ADR 0049, ADR 0050

> **Update 2026-12-09:** 156A shipped the CLI and mirrors workspace sessions. The menu-bar/tray
> control is 156B; the layout-ownership migration and `nexus new|run|split` are **156C** per
> ADR-0050. References to 157/158 below for layout are historical; 157 remains remote transport and
> 158 remains cleanup.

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
| Red traffic light / last window closed in the packaged macOS app | close the window, stay resident in the Dock, keep the client and PTYs attached |
| Dock icon click with no window | open a new window and attach to the live panes |
| `Cmd+Q`, Dock → Quit, Quit menu | close the client socket; daemon detaches but keeps PTYs |
| Close a tab/pane/session (daemon-backed) | detach that pane; the PTY and scrollback stay in the daemon |
| Reopen a closed daemon tab | reattach by the captured `pane_key` |
| Close a tab/pane/session (in-process) | keep the destructive confirmation, then terminate the PTY |
| **Quit & Kill Background Sessions** | `Shutdown { KillAll }`, wait for the reply, boot out the daemon job, then quit |
| Last client disconnects, no live panes | 15 s idle timer, then a clean daemon exit |
| Last client disconnects, live panes | daemon stays alive |
| Daemon unavailable / protocol mismatch | log, keep the old daemon untouched, fall back to inproc |
| Two clients attach | last attach owns resize; stale resizes are ignored |

Window close is deliberately not application quit: like Rex, the packaged app keeps its Dock icon
after the red traffic light, and clicking the icon reopens the window through `on_reopen` attached
to the same daemon panes. A development binary (not inside `.app/Contents/MacOS`) still exits on the
last window close so the shell that launched it gets its prompt back.

Autostart is deliberately **"start when the application opens"**, not a login item or always-on
service. `nexus-app` calls `initialize_global()` once before the first window, which connects to an
existing socket or starts the daemon (on macOS through the transient job described below). The job
plist lives in the data directory, is bootstrapped on demand and is booted out on `Stop`/`Restart`/
`Quit & Kill`; it is never installed under `~/Library/LaunchAgents`, so it does not start at login.
If no pane is ever attached, the idle timer removes the daemon again.

### 4.1 macOS: escape the app's process lifetime

MacOS 26/27 background-task policy is keyed by the **app that submits the work**. A `setsid` child,
a disclaimed process (`responsibility_spawnattrs_setdisclaim`), a `launchctl submit` helper and a
`launchctl bootstrap` request all failed in the same way: the GUI's background activity was denied
once (the translucent Dock dot / “Allow in the Background” consent), and launchd tore down the
daemon job when the GUI quit with `SIGTERM` from `launchd` (sender pid 1). The same code with a
fresh bundle identifier survived, which proved the policy is per app identity, not a spawn bug.

Packaged builds therefore ship a second, separate app: `Nexus Server.app` inside
`Nexus Terminal.app/Contents/Resources`. It is an `LSUIElement` bundle with its own identifier
(`dev.nexus.NexusTerminal.Server`). `nexus-client` writes the LaunchAgent plist, then opens the
helper with

```
open -n -a "<app>/Contents/Resources/Nexus Server.app" --args bootstrap-job \
  --domain gui/<uid> --label dev.nexus.NexusTerminal.daemon.<hash> --plist <plist>
```

The helper (the same daemon binary in a `bootstrap-job` mode) calls `launchctl bootstrap` and
exits. The job belongs to **Nexus Server**, not to the GUI, so quitting Nexus Terminal — window
close, `Cmd+Q`, Dock Quit with the icon disappearing — leaves the daemon and its PTYs running.
This is the same architecture as Rex's `Rex Server.app`; the tray is unrelated to the lifetime.
The job has `RunAtLoad`, `KeepAlive/SuccessfulExit=false` (crashes restart, clean idle exit does
not), `ProcessType Interactive`, `AbandonProcessGroup`, and forwards `HOME`/`TMPDIR`/XDG in
`EnvironmentVariables` for isolated runs. The plist is not in `~/Library/LaunchAgents`, so it is
not a login item and does not survive a reboot.

If macOS asks whether **Nexus Server** may run in the background, allow it. Denying it is the one
user choice that prevents sessions from outliving the GUI. Development builds without the embedded
helper fall back to `nexus_process::spawn_detached_disclaimed` (a disclaimed `setsid` child), which
is sufficient when the developer app has not been denied background activity.

`Stop`/`Restart`/`Quit & Kill` boot the job out (`launchctl bootout`) and delete the plist, so the
daemon and its PTYs end intentionally. The CLI's `nexus server stop` goes through the same
`nexus_client::stop_daemon` cleanup, so a scripted stop cannot leave a loaded job or a stale plist
behind. A daemon that exits on its own idle timer leaves the job loaded but stopped (launchd does
not restart it because the exit was clean); the next start bootstraps the job again.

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
- Windows has the same local-socket contract behind the same `nexus-ipc::platform` functions. 156G
  implemented it with AF_UNIX sockets through `uds_windows` (Windows 10 1803+), not named pipes;
  the decision and its consequences are recorded in ADR-0064. The endpoint is a short per-user temp
  path derived from the data-directory hash.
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
  mutation API and the CLI in one iteration. Deferred to 156C (ADR-0050).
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
