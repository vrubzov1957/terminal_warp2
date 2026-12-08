# Iteration 156 report: local daemon, background PTYs and reattach

**Project:** Nexus Terminal · **Date:** 2026-12-08 · **Working document:** `docs/working/nexus-terminal-iteration-156-working.md`
**ADR:** `docs/adr/0048-local-daemon-owns-ptys.md`
**Companions:** 156A CLI (done, `nexus-terminal-iteration-156A-working.md`), 156B tray (planned,
`nexus-terminal-iteration-156B-working.md`), 156C daemon-owned layout/CLI mutation (planned,
`nexus-terminal-iteration-156C-working.md`).

## Status

**DONE for the 156 core scope: the process split, the wire contract, background survival, reattach by
stable pane key, Quit & Kill, packaging and the visual proof. Deferred with owners: the `nexus`
CLI (156A), the menu-bar/tray indicator (156B), remote transport (157) and live Windows named-pipe
verification (platform follow-up).**

Closing the window or killing `nexus-terminal` no longer stops shells or TUIs. A relaunched GUI
attaches to the same live PTYs and renders the daemon's current screen. In-process sessions remain
the debug/fallback path.

## What was done

1. **`nexus-ipc` — one transport-neutral protocol.** `PROTOCOL_VERSION = 1`, a `u32` little-endian
   length prefix and CBOR (`ciborium`) payloads capped at 32 MiB. Messages cover the
   `Hello`/`Welcome` handshake, correlated requests, one-way input/resize/command, pane
   create/attach/detach, frames, projection snapshots, pane events and shutdown. `DaemonPaths`
   resolve the data directory, socket/pipe endpoint, record, log and lock. The Unix transport is a
   `0600` socket in a private `0700` runtime directory with a same-uid peer check; the Windows
   named-pipe module is compile-gated and currently returns `Unsupported`. The socket is
   `$TMPDIR/nexus-<uid>-<hash>/d.sock`, not inside Application Support, because macOS
   `sockaddr_un` is limited to about 104 bytes and the first visual run failed with
   `path must be shorter than SUN_LEN` under an isolated test `HOME`. The record/log/lock stay in
   Application Support.

2. **`nexus-session` — a remote surface seam, not a second renderer.** `SessionIo.terminal` became
   `PaneSurface::{Local, Remote}`, and `SessionHandle`/`ResizeHandle` gained local/remote variants.
   `RemoteSurfaceHandle` caches the newest immutable `TerminalSurfaceFrame`; a slow paint cannot
   block the PTY reader. `SessionEvent`, `TerminalSurfaceFrame` and `TerminalGridStats` gained serde
   support, and `TerminalSurfaceFrame::empty` gives the first paint a defined value.

3. **`nexus-daemon` — PTY, VT, projection and archive owner.** A headless binary with no
   GPUI/AppKit dependency. Each `PaneHost` owns a `SessionIo`, keeps the latest viewport/active-block
   frame, stats and snapshot, and broadcasts on coalesced wakeups only to subscribed clients. It
   serves status/session/pane listing, create/attach/detach, commands, Quit & Kill and a 15 s idle
   exit that only fires when there are no clients and no live panes. The daemon installs the global
   output store and is the only continuous archive writer.

4. **`nexus-client` — autostart, handshake, attach.** Connects to an existing socket or starts a
   detached daemon with a bounded log, performs the versioned handshake, correlates requests,
   fans frames/snapshots/events into the existing `SessionIo` channels, and exposes remote handle
   implementations. `close()` half-closes the socket without killing panes; `kill_all()` is the
   explicit destructive path.

5. **Stable pane identity and additive persistence.** Every pane has a UUID `pane_key`, persisted in
   `PersistedPaneState` and mirrored in `PersistedTabState` for single-pane dormant tabs. The fields
   are `#[serde(default, skip_serializing_if = "String::is_empty")]`; schema stays 4, and an old
   archive restores with a fresh key. Restore passes the key into `new_restored_*`;
   `CreateOrAttachPane` returns `reused = true` with the live viewport and scrollback when the key
   is alive, and spawns otherwise.

6. **GUI backend selection and lifecycle.** `AppServices::session_backend` starts from
   `nexus-app`'s one-time choice (`NEXUS_SESSION_BACKEND=inproc|daemon|auto`); debug defaults to
   inproc, release to daemon. `daemon` spawns or attaches, `auto` attaches only and never spawns,
   `inproc` never touches the daemon. A failed start falls back to inproc. The backend is
   resettable at runtime for new panes. `pane.rs` builds
   the same `SessionCommand` as before and maps it to `PaneSpawnSpec` only at the daemon boundary.
   Window close/`Cmd+Q` detach; a new **Quit & Kill Background Sessions** menu item sends
   `Shutdown { KillAll }` before quitting.

7. **Lifecycle is controllable without a tray.** The command palette gained
   **Background Sessions: Status**, **Start**, **Reconnect**, **Restart (Ends Sessions)** and
   **Stop (Ends Sessions)**. Status reports PID/socket/protocol/panes/clients or an unconnected
   record. Restart and Stop require a second invocation within 15 seconds, because the old daemon
   owns the PTYs and there is no live handoff in 156. Results appear in a transient toast over the
   terminal. The global client is resettable and `AppServices::session_backend` is mutable; a
   change affects only new panes, and existing panes show `Disconnected` when their client closes.
   A failed attach after launch falls back that pane to inproc and switches the backend to inproc,
   so later tabs do not repeat the failure; Start/Reconnect repairs the daemon for new panes.

8. **Packaging and harness.** `package-macos.sh` builds and signs `nexus-daemon` and ships it in
   `Contents/MacOS` next to `nexus-terminal`. `visual-test.sh` builds the daemon; the Python harness
   stops the isolated daemon (SIGTERM, then SIGKILL) before deleting its isolated `HOME`.

9. **Reattached panes prefer the daemon's live block.** Restoring an archive marks the block that
   was running when the previous GUI closed as `Interrupted` ("The application closed before this
   command completed"). If that same block is still running in the daemon, blindly appending the
   archive after the live snapshot hides the live `Running` record behind the archived copy.
   `merge_live_and_restored_blocks` now feeds the live blocks to `dedup_by_key` first, so the
   daemon's authoritative record wins for the same block id while restored history and mini-app
   blocks stay in place. A unit test
   (`live_block_replaces_the_archived_copy_after_reattach`) pins the behaviour.

10. **Tests and contracts.** A new end-to-end integration test spawns a real daemon against an
   isolated `HOME`, proves output/input over the socket, closes the client, reconnects and asserts
   `reused = true` with the original scrollback before `KillAll`. `scripts/static-validate.py` gained
   `iteration_156_contracts()` for the protocol, client/daemon markers, pane identity, lifecycle
   menu, packaging and harness cleanup. The default logging directive list now includes
   `nexus_client` and `nexus_daemon`; without those targets the daemon's own lifecycle messages were
   filtered out by the global `warn` floor, which made a failed attach look silent.

## Lifecycle hardening (same iteration)

The first delivered build still lost background panes when the app was quit from the Dock. The
daemon was a `setsid` child, but macOS `loginwindow` sent it `SIGTERM` about a second after the
last client disconnected, so the PTY died and the next launch fell back to the archived
`Interrupted` block. The audit found and fixed every component's lifetime:

1. **macOS background work belongs to a separate server app.** MacOS 26/27 background-task
   permission is keyed by the submitting app. The Nexus GUI had been denied background activity
   (the translucent Dock dot consent), and launchd killed its daemon job with `SIGTERM` (sender pid
   1) on quit. `setsid`, disclaimed responsibility, `launchctl submit` and a direct `launchctl
   bootstrap` all failed; the same build under a fresh bundle identifier survived. Packaged builds
   now ship `Nexus Server.app` (`LSUIElement`, `dev.nexus.NexusTerminal.Server`) inside
   `Contents/Resources`. The GUI opens it with `open -n -a … --args bootstrap-job …`; it runs
   `launchctl bootstrap` and exits. The job is owned by Nexus Server, not by the GUI, so window
   close, `Cmd+Q` and Dock Quit leave the daemon and PTYs alive — the same model as Rex's
   `Rex Server.app`. `Stop`, `Restart` and `Quit & Kill` boot the job out. Linux and Windows keep
   their `setsid`/`DETACHED_PROCESS` direct spawn.
2. **The daemon is the only cold-restore path.** On a missing live `pane_key`, the daemon reads the
   session topology from its `--data-dir`, marks the old running block `Interrupted` and merges
   that history into the first snapshot it broadcasts. The GUI no longer seeds archived blocks in
   daemon mode, so the first paint is server-authored. `interrupted` now means only "the daemon
   was force-killed"; a graceful close never produces it.
3. **The yellow diagnostic sentence is gone.** The block's service band already shows
   `interrupted` beside the duration/exit code.
4. **Close means detach for daemon-backed panes.** Tab/pane/session close and window close no
   longer show the destructive confirmation for a remote pane: the GUI sends `DetachPane` and the
   daemon keeps the PTY. In-process panes keep the confirmation because closing them really kills
   the process. `ClosedTab` captures the `pane_key`, so reopening a closed daemon tab attaches to
   the same live shell instead of spawning a new one.
5. **Idle semantics stay conservative.** A daemon exits only after 15 seconds with no clients and
   no live pane; a detached shell or a running command keeps it alive. A clean idle exit is not
   restarted by launchd. An empty daemon therefore does not linger forever.
6. **The red traffic light closes the window, not the app.** In the packaged macOS app the last
   window close leaves the process alive with its daemon client still connected, so the icon stays
   in the Dock like Rex. Clicking the icon delivers `application.on_reopen`, which opens a new
   window and attaches the same live panes — no reconnect handshake and no new PTY. A development
   binary (outside `.app/Contents/MacOS`) still exits on the last window close so a shell that ran
   `just dev` regains its prompt.

## Key decisions

- **The daemon owns the PTY, VT model, projection and continuous archive; the GUI only renders.**
  A checkpoint cannot keep a running `vim`, dev server or SSH master alive; process ownership is the
  only thing that makes background sessions real.
- **CBOR instead of postcard.** Postcard cannot deserialize `time::OffsetDateTime` (it uses
  `deserialize_any`), and rewriting every timestamp would leak transport concerns into the domain.
  CBOR round-trips the existing serde types unchanged.
- **`pane_key` is the attach identity, persisted additively.** Schema 4 stays; old archives spawn a
  fresh PTY, live keys reattach.
- **Tabs/splits stay client-owned in 156.** The daemon keeps `PaneMeta` for listing only. Moving
  layout mutation to the server needs the CLI and belongs to 156C (`nexus-terminal-iteration-156C-working.md`).
- **Quit is detach; Quit & Kill is explicit.** Dropping a remote `PaneView` never terminates a
  session. Without a tray, the palette owns management, and destructive controls are confirmed
  twice.
- **Autostart means "on application open", not a login item or a service.** `nexus-app` connects or
  spawns once before the first window; an app that never attaches a pane lets the idle timer stop
  it again.
- **The GUI store is a pager in practice.** The daemon is the only continuous writer; the GUI opens
  the same WAL database for old-block paging and one-time archive migration. A strictly read-only
  connection would make that migration fail silently and needs a store API split, so it is deferred.

## Verification

### Gates (pinned 1.99.1 via rustup)

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all -- --check` | pass |
| `scripts/cargo-nexus.sh test --workspace` | 829 passed / 0 failed (73 suites) |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | pass |
| `python3 scripts/static-validate.py` | pass (`iteration_156_contracts()`) |
| `cargo test -p nexus-daemon --test daemon_client` | 2 passed (reattach + idle exit) |
| `cargo test -p nexus-ipc` | 5 passed (including the `sockaddr_un` length guard) |
| `cargo test -p nexus-activity` | 14 passed |

### Integration evidence

`crates/nexus-daemon/tests/daemon_client.rs` starts `nexus-daemon` with an isolated `HOME`, attaches
`/bin/sh` through `nexus-client`, observes `nexus-daemon-test` and `nexus-input-test` in daemon
frames, verifies the pane is listed alive at 80×24, closes the client, reconnects, and asserts the
same pane is reused with its scrollback. It then invokes `KillAll` and waits for the daemon process
to exit. A second test starts a daemon with a 1 s idle timeout, connects, closes, and asserts the
process exits with no clients and no panes. Together they prove reattach, explicit kill and idle
shutdown without a GUI.

### Visual evidence

Two harness runs share the same isolated `HOME` and `NEXUS_SESSION_BACKEND=daemon`:

- `/tmp/nexus-visual-156-final2` proves kill/relaunch: harness exit 0, command
  `printf 'ATTACH-156-LIVE\n'; sleep 60`, `--relaunch`. Run 1 (`attached.png`) shows the live
  `Running` block; run 2 (`restored.png`) attaches to the same daemon (PID `61567`,
  `daemon_pid_reused: true`) and shows the same block still `Running` with `Interrupt`, never the
  archived "application closed" copy. `matches_run1: true`, `differences: []`; both topology files
  report one `Main` session, one `terminal_warp2` tab and one live local pane.
- `/tmp/nexus-visual-156-helper2` is the final proof and exercises the shipped path. The debug
  bundle contains `Contents/Resources/Nexus Server.app`; the app log records
  `queued daemon bootstrap app … server_app=…/Nexus Server.app`, and the written plist has
  `<string>…/Nexus Server.app/Contents/MacOS/nexus-daemon</string>` as `ProgramArguments[0]` with
  the isolated `HOME`. `--quit-after-ms 14000` leaves through AppKit's terminate path (Dock → Quit)
  while `ping -i 1 127.0.0.1` runs. The daemon log shows `client connected` id 1,
  `client disconnected` at quit, `client connected` id 2 for the relaunch, and no termination
  signal until the harness's deliberate `launchctl bootout` after run 2 (`signo=15 sender=1`).
  Run 2 attaches to the same daemon PID `11005` (`daemon_pid_reused: true`,
  `matches_run1: true`, `differences: []`); `restored.png` shows the same `Running` block with
  `icmp_seq` up to 19 versus 4 in `initial.png`, so the PTY kept producing output while the GUI was
  gone. The yellow "application closed" sentence is absent; only the service band's `interrupted`
  hint remains. Exit 0.
- `/tmp/nexus-visual-156-final3` is the earlier quit proof (same behavior, daemon PID `81561`); it
  used the disclaimed direct spawn and is retained as the regression baseline.

- **Window close vs app quit.** In the same debug bundle, `NEXUS_VISUAL_TEST_CLOSE_WINDOW_AFTER_MS`
  removed the window through the close path while the app stayed resident. The log recorded
  `last window closed; staying resident with background sessions attached`; the GUI (`16562`) and
  daemon (`16405`) kept running, and CGWindowList showed no on-screen app window. `open -a` then
  reopened a 960×601 window on the same GUI process; the pane log shows the same
  `session_id=181b0890-…` attached before and after, so the reopened window reused the live pane
  instead of spawning one.

The packaged build was then installed and checked end to end: `scripts/package-macos.sh` produced
`/Applications/Nexus Terminal.app` with the nested `Nexus Server.app` and
`codesign --verify --deep --strict` passed. Launching it started daemon PID `13974` from
`…/Nexus Server.app/Contents/MacOS/nexus-daemon` under job
`dev.nexus.NexusTerminal.daemon.2bc2d21ca4f4075e`; `osascript … quit` left that daemon and the job
alive with only `client disconnected` in its log. Relaunching created a second GUI process
(`14134`) while the daemon stayed `13974`; the log shows `client connected` id 2 for the same
session `664d98a2-…`, i.e. the relaunched GUI reattached to the live pane.

## Not done and limitations

- **`nexus` CLI** is not implemented here; its contract and MVP commands live in
  `nexus-terminal-iteration-156A-working.md`.
- **Menu-bar/tray indicator** is deferred to 156B (user approved).
- **Windows named pipe** is a compile-gated `Unsupported` stub. The GUI falls back to inproc on
  Windows. A Windows host must implement and test the pipe before the platform claims background
  sessions.
- **Server-owned layout** is not available: a CLI cannot split or close a pane without a GUI until
  156C (ADR-0050).
- **`PaneMeta` was minimal at 156 close.** The GUI filled tab/pane labels but left the workspace
  session id empty, so daemon `ListSessions` grouped by process session. 156A now mirrors the
  workspace session and `ls` groups by it; this line records the 156 state.
- **Frame cost is a full viewport per coalesced wakeup.** 156 records delivery; 158 adds deltas and
  compression against the budgets.
- **The GUI opens a writable store connection** for paging/migration; see the ADR decision above.

## Risks and follow-ups

| Risk | Handling |
|---|---|
| Stale socket/record after a daemon crash | liveness check, stale-file removal, structured refusal |
| Protocol drift | versioned handshake; old daemon is never killed or shadowed |
| Pane key collision/duplication | UUID per pane; unknown key spawns with a warning |
| Full-frame latency on large panes | coalesced wakeups and bounded frames; measure, then 158 |
| Windows transport untested | compile-gated fallback; explicit platform follow-up |
| Layout still client-owned | documented boundary; 156A reads/sends, 156C mutates |
