# Working document: iteration 156 — Local daemon: hot sessions behind a Unix socket / named pipe

> **Document status: IN PROGRESS (recon closed 2026-12-08).**
> Implements `tmp/rec145-4.md`, `tmp/rec145-5.md` Step 2, and the server/client split observed in
> Rex 1.0.1. Depends on 155 (`SessionRecord` + tab/session persistence) and 153 (VT engine seam).
> Scope was narrowed after Rex recon: this iteration proves **the process split, the wire contract
> and background reattach**; the CLI is split into 156A and remote transport stays in 157.

## 1. Objective

Move PTY ownership, the authoritative VT model and the durable archive writer into a local
background process (`nexus-daemon`). The GUI becomes a rendering client that attaches to the panes
it shows. Closing, crashing or restarting the GUI leaves every shell and TUI running.

User-visible contract for 156:

1. Close the window or kill `nexus-terminal`; the processes and their screens survive.
2. Reopen the app; panes reattach to the same live PTYs and show the current screen.
3. `Cmd+Q` / window close detaches; an explicit **Quit & Kill Background Sessions** command stops
   the daemon and every PTY.
4. In-process mode remains available (`NEXUS_SESSION_BACKEND=inproc`) and is used automatically
   when the daemon binary or socket is unavailable.
5. On macOS and Linux the endpoint is a `0600` Unix socket owned by the same uid. The Windows
   implementation is a named pipe behind the same `nexus-ipc` contract; it is compile-gated and
   must be exercised on a Windows host before the Windows build claims background sessions.

Out of scope, with an owner:

| Item | Owner |
|---|---|
| `nexus` CLI, JSON/exit-code contract, `send`/`capture`/`wait`/`events` | 156A (`nexus-terminal-iteration-156A-working.md`) |
| Remote daemon over SSH, installer, reconnect | 157 |
| Menu-bar/tray icon while the daemon is alive | 156B (deferred; the user allowed deferring it) |
| Frame deltas, compression and the §7 budgets as hard gates | 158 (156 measures and records a baseline) |
| Server-owned layout mutation from the CLI (`nexus split` without a GUI) | 156C (`nexus-terminal-iteration-156C-working.md`), after 156A; not 157/158 |

## 2. What Rex does (verified locally and in the docs)

Rex is not a terminal with a helper; it is a client/server multiplexer:

- **Server** owns sessions, windows, blocks, PTYs, the VT screen/scrollback and the saved
  state. On macOS the personal server is a detached process listening on
  `~/Library/Application Support/rex/server.sock`; files are `0600`, directories `0700`.
- **Clients** are Rex.app, Rex for iOS/Windows and the `rex` CLI. A client can connect to several
  servers. The app is a renderer; closing it does not stop the server.
- **Entity model**: `session` → `window` (tab) → `block` (pane). IDs never change; labels are
  mutable. The server exposes the model through a versioned control API
  (`session.list`, `session.view`, `session.attach`, `block.method`, `server.status`, …).
- **Attach**: the server sends a snapshot of the current screen, then live terminal data; old
  scrollback is paged lazily. There is no re-execution of the shell when a client reconnects.
- **Lifecycle**: the personal server autostarts with a client (`--autostart`) and exits after an
  idle timeout only when there are no live sessions and no clients. Explicit
  `rex server stop --discard` / kill semantics are separate from closing the app.
- **Output**: the protocol is framed binary (length + payload), with stable JSON on the CLI side.
  This is the property we copy: one typed contract for GUI and CLI, not two terminal parsers.

Recon evidence:

- `rex version --json` → `1.0.1`, `api_revision 31`.
- `rex server status --json` → Unix endpoint, pid, `session_count`, `exit_empty:false`.
- `rex api list --json` → `session.*`, `block.*`, `client.*`, `server.*` methods described above.
- `rex new nexus-probe --json` created a session/window/block; `rex split` added a block;
  `rex capture` returned the live screen after the client had disconnected; `rex kill` removed it.
- Docs: `docs/linux/server-modes.md`, `docs/linux/remote-access.md`,
  `docs/features/session-restore.md`, `docs/automate/cli.md`, `docs/reference/api.md`,
  `tmp/REX_CLI_RESEARCH.md`.

## 3. Baseline in Nexus (before this iteration)

- `nexus-agent` links `nexus-ui` → `nexus-session`; `SessionManager::spawn` opens the PTY and starts
  reader, model, projection, resize, wait and lifecycle workers in the GUI process.
- `SessionIo` exposes `TerminalSurfaceHandle` (authoritative VT), `terminal_wakeups`, ordered
  `ProjectionSnapshot`s, `SessionEvent`s, `SessionHandle` and `ResizeHandle`.
- `nexus-output-store` is installed by the app; the session completion path writes blocks.
- Restore is cold: topology (schema 4) recreates tabs and spawns new shells.
- `pane.rs` reads the surface directly for frames; there is no `SessionClient` seam yet.

## 4. Decision for 156

### 4.1 Server owns the expensive state

The daemon owns the PTY, the VT model (`TerminalSurfaceHandle`), the projection worker, the
archive writer and the block/semantic snapshots. The GUI owns presentation (fonts, layout,
composer, tabs/sessions for now) and renders the frames it receives.

This is deliberately more than a byte proxy and less than a full server-owned layout:

- **More than a byte proxy:** the server runs the existing VT engine. The client does not parse
  PTY bytes, so a GUI restart does not need a fragile raw-byte replay to reconstruct a TUI. The
  server can answer a CLI `capture` without a GUI.
- **Less than Rex's full server layout (for now):** the GUI keeps its tab/split tree and the
  session switcher. The daemon stores a lightweight `PaneMeta` mirror (workspace session, tab,
  pane labels) so `nexus ls`/`inspect` can group panes in 156A. Moving layout ownership into the
  daemon is a later step; it does not change the wire contract or the PTY/VT ownership.

### 4.2 Stable pane keys

Every pane gets a persistent `pane_key` (UUID string), stored in the topology next to the leaf.
On restore the client asks the daemon for `CreateOrAttachPane { pane_key, … }`:

- live key → attach, return the current snapshot/frame (`reused: true`);
- unknown/dead key → spawn with that key (`reused: false`);
- a cold archive without keys gets fresh keys and spawns normally.

This is the one persistence change in 156. `PersistedPaneState::pane_key` is additive and
`#[serde(default)]`, so schema-4 archives remain readable; the schema constant is not bumped.

### 4.3 Frame transport

The daemon sends `TerminalSurfaceFrame` values (viewport and active-block) plus
`ProjectionSnapshot`s and lifecycle events. The client's `PaneSurface` is either
`Local(TerminalSurfaceHandle)` or `Remote(RemoteSurfaceHandle)`; `pane.rs` keeps its existing call
sites (`frame_for_viewport`, `try_frame_for_active_block`, `revision`, `grid_stats`, …).

Why frames instead of raw bytes:

- one VT authority, so the CLI and the GUI see the same screen;
- reattach does not replay megabytes of escape sequences;
- Rust keeps the ownership model simple: the daemon owns the surface, the client owns a cached
  immutable frame (`Arc<Vec<StyledLine>>`), so a slow paint cannot block the PTY reader;
- the future remote transport sends less data and can add damaged-row deltas without changing the
  rendering path.

Known cost: a full viewport frame is rebuilt from the surface on each coalesced wakeup. 156 records
the measured frame size and delivery time; 158 adds deltas/compression if the budget needs it.

### 4.4 Protocol

New crate `nexus-ipc`:

- `PROTOCOL_VERSION = 1`, `u32` little-endian length + CBOR (`ciborium`) payload, 32 MiB cap;
- `Hello`/`Welcome` handshake, request ids for replies, one-way `Input`/`Resize` so typing never
  waits on a round trip;
- message groups: server status, session/pane listing, create/attach/detach, pane commands,
  frames, snapshots, events, shutdown;
- the same crate is the SSH `stdio-bridge` contract in 157.

### 4.5 Processes and crates

```text
nexus-terminal (GUI)                    nexus-daemon (no GPUI/AppKit)
  nexus-ui                                nexus-domain
    PaneSurface::{Local,Remote}            nexus-session + nexus-process
    SessionHandle::{Local,Remote}          ├─ PTYs, VT model, projection
    ResizeHandle::{Local,Remote}           ├─ nexus-output-store writer
  nexus-client ── nexus-ipc ── socket ──►  └─ PaneMeta mirror
  nexus-output-store (reader-only)         nexus-logging
```

- `nexus-session`: adds `PaneSurface` and remote-handle traits. Local construction is unchanged;
  the existing 811-test workspace suite remains the behaviour gate.
- `nexus-client`: connect/autostart, handshake, attach, request/response correlation, frame
  fan-out into `SessionIo`-shaped channels.
- `nexus-daemon`: binary, no GUI dependency; owns `PaneHost`s, broadcasts frames to subscribers,
  serves status/listing, handles shutdown and idle exit.

### 4.6 Lifecycle

| Event | Behaviour |
|---|---|
| App launch, daemon alive | connect, restore topology, attach by `pane_key` |
| App launch, no daemon | spawn detached `nexus-daemon`, wait for socket (≤5 s), attach |
| Autostart policy | start on application open only; no login item/launch agent; idle exit when unused |
| App launch, daemon unavailable | log and fall back to in-process sessions |
| Window close / `Cmd+Q` | client socket closes; daemon detaches but keeps PTYs |
| `Quit & Kill Background Sessions` | `Shutdown { KillAll }`, then quit |
| Last client disconnects, no live panes | 15 s idle timer, clean daemon exit |
| Last client disconnects, live panes | daemon stays |
| Daemon crash | client reports it; cold restore path remains; no silent kill of unrelated shells |
| Protocol mismatch | structured refusal; client falls back to inproc and keeps the old daemon alive |
| Daemon dies after launch | pane attach falls back to inproc, backend switches to inproc; Start/Reconnect repairs |
| In-app control (no tray) | palette: Status / Start / Reconnect / Restart (Ends Sessions) / Stop (Ends Sessions) |
| Destructive control | Restart/Stop require a second invocation within 15 s; result shown in a toast |
| Two clients attach | last attach owns resize; other clients may render; stale resizes are ignored |

### 4.7 Security and ports

- Unix: socket `0600` in a private `0700` runtime directory (`$TMPDIR/nexus-<uid>-<hash>/d.sock`,
  short enough for macOS `sockaddr_un`); same-uid peer credentials checked where the platform
  exposes them. Record/log/lock and the archive stay in the data directory. No TCP listener in
  156.
- Windows: named pipe `\\.\pipe\nexus-daemon-<account>` with the creating account's default ACL;
  no TCP. The code path is compile-gated; live verification is required on Windows.
- No secrets in messages or logs. Pane input and command text are never logged.

## 5. Archive ownership

- The daemon installs `nexus-output-store` and is the only writer.
- The GUI installs a **reader-only** store in daemon mode: it can page old blocks but cannot create
  a second writer for the same SQLite database.
- On kill, the daemon flushes the current block as truncated; completed blocks are already durable.
- When the daemon is unavailable and the app falls back to inproc, the app installs the normal
  writer again.

## 6. Staged plan

### Stage 0 — Revalidate and freeze the seam (this iteration)

- Confirm every `pane.rs` surface call site and every `SessionHandle` call site.
- Confirm topology fields and the output-store install path.
- Record the Rex reference behaviour above.

### Stage 1 — `nexus-ipc` and `PaneSurface`/remote handles

- Framing, versioning, message types and in-memory round-trip tests.
- `PaneSurface::{Local,Remote}` plus remote `SessionHandle`/`ResizeHandle` traits.
- `SessionIo.terminal` switches to `PaneSurface`; inproc behaviour is unchanged.

### Stage 2 — `nexus-daemon` and `nexus-client`

- Daemon owns pane hosts, broadcasts frames/snapshots/events, serves status/listing.
- Client autostarts the daemon, performs the handshake and returns a `SessionIo` for a key.
- Opt in with `NEXUS_SESSION_BACKEND=daemon`; inproc remains the debug default until the proof.

### Stage 3 — GUI integration and reattach

- `pane_key` persistence and restoration.
- Pane spawn path chooses daemon/inproc and records the backend in diagnostics.
- Quit & Kill command; idle timer; daemon record/socket cleanup.
- Visual proof: run a long command, terminate the GUI, relaunch, see the same screen and process.

### Stage 4 — Packaging, docs, evidence

- Bundle `nexus-daemon` next to `nexus-terminal`; sign the bundle.
- Update `scripts/visual-test.py`/`visual-test.sh` to clean up the isolated daemon.
- ADR-0048, CHANGELOG, report, static contracts.

## 7. Acceptance checklist

- [x] `nexus-ipc` frames round-trip, reject truncation/oversize and carry a protocol version.
- [x] Inproc mode is behaviour-identical; all workspace tests pass.
- [x] Daemon mode owns the PTY and VT; the client renders server frames only.
- [x] Kill the GUI → the shell/TUI survives; relaunch attaches to the same screen.
- [x] `Cmd+Q`/window close detaches; **Quit & Kill Background Sessions** reaps every pane.
- [x] Unknown/dead `pane_key` spawns; live key reuses; cold archives spawn.
- [x] Idle shutdown leaves no daemon when there are no clients and no live panes.
- [x] Unix socket is `0600`/same-uid; no TCP. Windows path is compile-gated and documented.
- [x] Daemon and client log enough to diagnose a failed attach.
- [x] Packaging, ADR, CHANGELOG, working doc, report and visual evidence updated.
- [x] `scripts/static-validate.py` has `iteration_156_contracts()`.

## 8. Verification plan

```bash
scripts/cargo-nexus.sh fmt --all --check
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# daemon protocol and lifecycle tests
NEXUS_SESSION_BACKEND=daemon NEXUS_VISUAL_TEST_SKIP_BUILD=1 \
  scripts/visual-test.sh --out /tmp/nexus-visual-156-attach \
  --command 'sleep 30' --wait 4 --screenshot attached=5
# relaunch on the same isolated HOME; assert the live screen and the original process
NEXUS_SESSION_BACKEND=daemon NEXUS_VISUAL_TEST_SKIP_BUILD=1 \
  scripts/visual-test.sh --out /tmp/nexus-visual-156-relaunch \
  --command 'printf ATTACH-156; sleep 30' --relaunch --relaunch-wait 5
```

Manual checks: close the window while `vim`/`htop` runs, reopen; check `ps` for the same child;
invoke Quit & Kill and confirm no daemon/PTY remains; run with the daemon binary renamed away and
confirm the inproc fallback.

## 9. Metrics (record, do not gate 156 on 158's budgets)

| Metric | 156 target | 158 gate |
|---|---|---|
| Attach first frame | visible within 250 ms on a local machine | ≤ 50 ms |
| Input echo RTT p95 | record | ≤ 8 ms |
| Frame delivery p95 | record | ≤ 4 ms |
| Daemon idle CPU | record | ~0 % |
| RSS overhead | record | ≤ 25 MB |

## 10. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Full-frame cost | visible lag on large panes | coalesced wakeups, bounded frames, record; deltas in 158 |
| Two SQLite writers | corruption | daemon writer, GUI reader-only |
| Stale socket / daemon | attach fails after a crash | liveness handshake, stale-file cleanup, inproc fallback |
| Protocol drift | old daemon vs new app | versioned Hello, structured refusal, keep old sessions alive |
| Windows named pipe | untested platform | compile-gated, inproc fallback; report requires live Windows test |
| Pane key drift | duplicate shells after restore | key persisted with the leaf; unknown key spawns with a warning |
| Layout stays client-owned | CLI cannot split without a GUI | documented boundary; 156A reads/sends, layout mutation follows |

## 11. Open questions (resolved for 156)

- Client reads SQLite directly or pages through the daemon? → GUI opens a reader-only store; CLI
  uses the daemon's `capture`/format API in 156A.
- One daemon per user or per session group? → one per user in 156; per-endpoint in 157.
- Does the daemon own SSH ControlMaster? → no; SSH panes are external PTY commands in 156. 157
  decides whether the remote daemon owns the connection.

## 12. Execution ledger (live; update after every step)

### 12.1 Decisions locked for this run

| Decision | Value |
|---|---|
| Scope | daemon + GUI attach + background reattach + packaging; no CLI/remote/tray |
| CLI placement | separate 156A working doc; not implemented here |
| Server ownership | PTY, VT model, projection, archive; client renders frames |
| Client ownership | tabs/splits/session switcher; daemon keeps `PaneMeta` mirror for listing |
| Window transport | `u32` LE length + CBOR (`ciborium`), `PROTOCOL_VERSION = 1`, 32 MiB cap |
| Stable pane identity | UUID `pane_key` persisted per leaf, additive `pane_key` field |
| Default backend | debug → inproc; release → daemon; `auto` attaches only, never spawns |
| Shutdown | last client + no live panes → 15 s idle; explicit `KillAll` for Quit & Kill |
| Tray | deferred to 156B (user approved); palette commands are the 156 control surface |
| Autostart | connect/spawn on application open, not a login item; idle-exit when unused |
| Remote/SSH | deferred to 157; protocol is transport-independent |

### 12.2 Files created/changed

| Path | State | Note |
|---|---|---|
| `Cargo.toml`, `Cargo.lock` | changed | workspace members `nexus-ipc`, `nexus-client`, `nexus-daemon`; `ciborium` |
| `crates/nexus-ipc/` | new | CBOR protocol, paths, Unix socket + Windows named-pipe stub, round-trip tests |
| `crates/nexus-client/` | new | autostart, handshake, pane attach/sinks, remote handles, resettable global, Start/Stop/Restart/Reconnect |
| `crates/nexus-daemon/` | new | PTY/VT/archive owner, frame/snapshot/event broadcast, lifecycle, integration test |
| `crates/nexus-session/` | changed | `PaneSurface`, remote handle traits, serde frames/events, environment-aware spawn |
| `crates/nexus-process/` | changed | `unix_peer_uid`, `current_uid`, detached-daemon command |
| `crates/nexus-ui/src/pane.rs` | changed | daemon vs inproc spawn, `pane_key`, attach fallback, guard lifetime |
| `crates/nexus-ui/src/workspace.rs` | changed | persistence of `pane_key`, restore threading, palette lifecycle commands, toast |
| `crates/nexus-ui/src/services.rs` | changed | mutable session backend |
| `crates/nexus-activity/src/lib.rs` | changed | additive `pane_key` on pane/tab state |
| `crates/nexus-app/src/main.rs` | changed | backend selection on app open, Quit & Kill, detach on close |
| `crates/nexus-logging/src/lib.rs` | changed | `nexus_client`/`nexus_daemon` targets in the default filter |
| `scripts/package-macos.sh` | changed | build/sign/ship `nexus-daemon` |
| `scripts/visual-test.sh` | changed | build the daemon for visual runs |
| `scripts/visual_test.py` | changed | daemon PID proof, isolated daemon cleanup |
| `scripts/static-validate.py` | changed | `iteration_156_contracts()` |
| `docs/adr/0048-local-daemon-owns-ptys.md` | new | decision record |
| `docs/iteration_reports/nexus-terminal-iteration-156-report.md` | new | iteration report |

### 12.3 Completion order (all done for 156)

1. Protocol, paths, Unix transport and in-memory tests.
2. `PaneSurface`, remote handles, serde frames.
3. Client/daemon crates and the end-to-end integration test.
4. `pane_key` persistence and restore.
5. GUI spawn path, runtime backend switching, palette lifecycle controls, Quit & Kill.
6. Packaging, harness cleanup and daemon PID proof.
7. Gates, static contracts, ADR, CHANGELOG, report, visual evidence, reinstall.

### 12.4 Commands used for every gate

```bash
scripts/cargo-nexus.sh fmt --all
NEXUS_REAL_CARGO="$(rustup which cargo --toolchain 1.99.1)" scripts/cargo-nexus.sh test --workspace
NEXUS_REAL_CARGO="$(rustup which cargo --toolchain 1.99.1)" scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
```

### 12.4.1 Lifecycle hardening discovered by the delivered build

The first installed build still lost panes on Dock → Quit. Root cause: `loginwindow` sent
`SIGTERM` to the daemon (a `setsid` child of the GUI) about a second after the last client
disconnected. The fix is architectural, not a signal ignore:

- macOS: background permission is keyed by the submitting app. The GUI had been denied background
  activity, so launchd killed every job it bootstrapped (`setsid`, disclaim, `launchctl submit` and
  direct bootstrap all failed; a fresh bundle id survived). Packaged builds ship a separate
  `Nexus Server.app` (`LSUIElement`, own bundle id) inside `Contents/Resources`; the GUI opens it
  with `bootstrap-job`, it runs `launchctl bootstrap`, and the daemon job is owned by Nexus Server.
  This survives window close, `Cmd+Q`, Dock Quit and icon disappearance, exactly like Rex's
  `Rex Server.app`. User must allow Nexus Server in the background if macOS asks. Dev builds fall
  back to a disclaimed direct child. Stop/Restart/Quit & Kill boot the job out.
- Linux/other Unix: the existing `setsid` direct spawn already outlives the GUI.
- Windows: `DETACHED_PROCESS` direct spawn; the named-pipe transport remains compile-gated.
- The daemon, not the GUI, restores cold history: it reads the topology under `--data-dir`, marks
  the old running block `interrupted`, and merges it into its first snapshot. In daemon mode the
  GUI skips archived-block seeding.
- Close = detach for daemon-backed panes (tab/pane/session/window), no destructive popup; a closed
  tab records `pane_key` and reopens by reattaching. In-process panes keep the popup.
- The packaged macOS app treats the red traffic light as window close, not app quit: the process and
  its daemon client stay alive with no window, the Dock icon remains, and clicking it reopens the
  window attached to the same panes. Dev binaries still exit on the last window close.
- The yellow "application closed before this command completed" diagnostic was removed; the block
  service band reports `interrupted` only after a force-killed daemon.

### 12.5 Compression-safe resume point

Iteration 156 is complete; the ledger above is the historical build order. The end-to-end evidence
is in §12.6 and in `docs/iteration_reports/nexus-terminal-iteration-156-report.md`. Do not commit
`.intent-data/sources/`.

### 12.6 Final evidence

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| workspace clippy `-D warnings` | pass |
| `cargo test --workspace` | 829 passed / 0 failed (73 suites) |
| `nexus-daemon --test daemon_client` | 2 passed (reattach + idle exit) |
| `nexus-ipc` | 5 passed (round-trip, truncation, version, theme frame, `sockaddr_un` length) |
| `static-validate.py` | pass (`iteration_156_contracts()`) |
| visual proof `/tmp/nexus-visual-156-final2` | exit 0; daemon PID `61567` reused; `matches_run1: true`; `differences: []` |
| app-quit proof `/tmp/nexus-visual-156-final3` | exit 0; Dock-style quit (`NEXUS_VISUAL_TEST_QUIT_AFTER_MS`); same daemon PID; live ping block |
| helper-app proof `/tmp/nexus-visual-156-helper2` | exit 0; plist `ProgramArguments` points at `Nexus Server.app/Contents/MacOS/nexus-daemon`; app log `queued daemon bootstrap app`; same daemon PID `11005` after AppKit quit; `matches_run1: true`; `differences: []`; `ping` reached `icmp_seq=19` in `restored.png` |
| installed release `/Applications/Nexus Terminal.app` | package/codesign pass; daemon `13974` launched from nested `Nexus Server.app`; quit left daemon+job alive; relaunch kept `13974` and attached client id 2 to session `664d98a2-…` |
| window-close proof `/tmp/nexus-close-test3` | red-light-equivalent close logged `staying resident`; GUI `16562` and daemon `16405` alive with no on-screen window; Dock reopen kept both and attached the same `session_id=181b0890-…` |

The visual proof's run 1 and run 2 both show the live `Running` block for
`printf 'ATTACH-156-LIVE\n'; sleep 60`. Run 2 renders the daemon's record rather than the archive's
`Interrupted` copy. The UUID pane key persisted in the isolated topology; the harness stopped the
daemon and removed its HOME afterwards.
