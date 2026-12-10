# Working document: iteration 156F — cross-platform daemon and multiplexer parity

> **Document status: IN PROGRESS — the local Windows/Linux slice is implemented on
> `feature/156fg-cross-platform-daemon`; see the 156G implementation log and ADR-0064.**
> Started: 2026-12-09 · Last updated: 2026-12-10
> Depends on 156C-2 (daemon-owned layout), 156E (desktop packaging) and 157 (remote transport).
> This document is the implementation plan and the handoff. It describes the target, the gaps,
> the work breakdown and the exact verification hosts. It does not change product code.

## 1. Goal

Make the local client/server model on Windows and Linux behave like the finished macOS path:

- one `nexus-daemon` owns PTYs, layout and output for one user/data directory;
- the GUI and the CLI are clients of the same daemon;
- several clients can attach concurrently, and layout changes are broadcast;
- the daemon survives the GUI closing, and a relaunch reattaches the same panes;
- `nexus new|run|split`, `ls`, `capture`, `send`, `stop`, `restart` and `whoami` work everywhere;
- the daemon has idle timeout, explicit control and update replacement;
- remote Linux daemons are reachable from a Windows client through the user's SSH, without a
  local TCP listener.

The macOS implementation stays the reference behaviour, not the reference implementation: Windows
uses AF_UNIX through `uds_windows` (ADR-0064) and Linux keeps the Unix socket. A named pipe was the
original plan and was rejected for the protocol shape; the observable behavior is the same.

## 2. Non-goals

- Windows as a remote daemon/server. A Windows client may connect to a Linux daemon; remote Windows
  hosts remain a later target.
- Changing layout semantics or protocol. 156F preserves `PROTOCOL_VERSION` unless a transport-only
  change requires a bump (it should not).
- TCP listeners, TLS or a public service.
- Reworking packaging. 156E's portable folders, verifier and release jobs are the baseline.
- Replacing the macOS launchd/`Nexus Server.app` lifecycle. macOS is the regression target.

## 3. Baseline (measured 2026-12-09)

| Area | State |
|---|---|
| macOS | `cargo test --workspace` 904 passed / 78 suites / 0 failed; package verifier 15 checks; daemon-backed GUI/CLI, relaunch/reattach and visual harness work. |
| Windows | `cargo test --workspace` 900 passed / 79 suites / 0 failed; package verifier 13 checks; visual harness 25 captures and two screenshots in interactive session 1. |
| Windows daemon | `nexus-ipc::platform` Windows module is a stub: `bind`, `connect`, `accept` return `Unsupported`. The GUI selects `backend=InProc`; the packaged `nexus-daemon.exe` cannot accept a client. |
| Windows tests | `crates/nexus-daemon/tests/daemon_client.rs` and `crates/nexus-cli/tests/cli_daemon.rs` are `#![cfg(unix)]`. |
| Linux | Package built and verified on WSL Ubuntu 22.04 (verifier 13 checks); packaged daemon+CLI completed `whoami`/`ls`; native GUI parity was not exercised. |
| Remote | 157 uses `ssh -L` to a local Unix socket. The client path calls `platform::connect`, so it cannot use a Windows named pipe, and Windows OpenSSH local-socket support is not yet proven. |
| CI | Full workspace tests run on macOS only. `cli-portable` checks/unit-tests the CLI on Ubuntu and Windows. `vt-ghostty` runs on all three. Windows GUI tests/visual runs are not in CI. |

Known 156E findings that 156F must not rediscover:

- Git Bash on Windows has `/usr/bin/link.exe`, which shadows MSVC `link.exe`. Builds need
  `VsDevCmd.bat` and an explicit
  `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=%VCToolsInstallDir%bin\HostX64\x64\link.exe`.
- An SSH shell is Windows session 0; GPUI reports `cannot open windows while headless`. Real GUI
  runs need the interactive session (PsExec `-i <session>` or a self-hosted interactive runner).
- The Windows harness reader must use `read1`, not `read`, or the startup marker waits for a full
  pipe buffer.
- WSL is usable for a real Linux build/CLI/daemon run: root via `wsl -u root`, apt dependencies,
  Rust 1.99.1, Zig 0.17.1, target on ext4 (not `/mnt/d`), SOCKS proxy for slow downloads.
- WSLg exposes a Wayland display, but a native Linux desktop is the reliable GUI acceptance host.

## 4. Target architecture

```text
GUI (nexus-app) ── local client ──┐
CLI (nexus)     ── local client ──┼──► nexus-daemon ── PTY / layout / output
other clients   ── local client ──┘

Local transport:
  macOS/Linux  Unix domain socket, 0600 in a private 0700 short runtime directory
  Windows      named pipe \\.\pipe\nexus-daemon-<account>-<data-hash>

Remote transport:
  macOS/Linux  ssh -L local Unix socket : remote daemon Unix socket (157)
  Windows      TBD by Stage 0 spike: ssh -L + local AF_UNIX, or ssh stdio bridge
```

Parity definition:

| Behaviour | macOS reference | Windows target | Linux target |
|---|---|---|---|
| Daemon starts with the GUI | launchd job via `Nexus Server.app` | detached child, survives GUI exit | detached child via `setsid` |
| GUI connects at startup | daemon mode | daemon mode (release), explicit override for tests | daemon mode |
| Multiple clients | socket accepts clients | pipe instances accept clients | socket accepts clients |
| Daemon-owned layout | yes | yes | yes |
| CLI layout mutation | `new/run/split` | same | same |
| Relaunch reattach | same panes, same daemon PID | same panes, same daemon PID | same panes, same daemon PID |
| Idle timeout / stop / restart | control API | same | same |
| Remote daemon | `ssh -L` | Stage 5 decision | `ssh -L` |
| Visual evidence | PTY + CoreGraphics | app captures + interactive session | app captures + X11/Wayland or WSLg |

## 5. Gap analysis

| # | Gap | Where | Required change |
|---|---|---|---|
| G1 | Windows transport is a stub | `crates/nexus-ipc/src/platform.rs` `mod windows` | Real named-pipe `bind/connect/accept`, cloning, timeouts, shutdown, removal. |
| G2 | Windows pipe naming ignores the data directory | `crates/nexus-ipc/src/paths.rs` `DaemonPaths::under` | Include a data-dir hash in the pipe name so isolated tests/profiles do not collide. |
| G3 | Windows read/write timeouts are no-ops | `platform.rs` Windows functions | Overlapped I/O or a timeout-capable stream wrapper; the 10 s handshake timeout must work. |
| G4 | Windows `shutdown_stream` is a no-op | `platform.rs` | Define close/EOF semantics for clones and client shutdown; audit every call site. |
| G5 | Windows listener cannot be nonblocking | `platform.rs`, daemon accept loop | Keep the daemon's `WouldBlock`/idle loop: overlapped `ConnectNamedPipe` with a short timeout, one fresh instance per client. |
| G6 | Windows peer identity is `None` | `platform.rs`, `handle_client` | Rely on the pipe ACL; optionally compare the client token SID. Document that cross-uid checks are Unix-only. |
| G7 | Windows daemon tests are gated | `daemon_client.rs`, `cli_daemon.rs` | Remove `#![cfg(unix)]`, add platform endpoint/shell helpers, keep the macOS tests intact. |
| G8 | Windows GUI always falls back to InProc | `nexus-client/src/lib.rs` | Once the pipe works, keep InProc only for explicit `NEXUS_SESSION_BACKEND=inproc` or a real failure; release defaults to daemon. |
| G9 | Windows daemon survival/job objects unproven | `spawn_direct` in `nexus-client/src/lib.rs`, `nexus-process` | Verify daemon survives GUI termination; add `CREATE_BREAKAWAY_FROM_JOB` only if the parent job requires it. |
| G10 | Remote client cannot use a non-pipe local stream | `nexus-client/src/remote.rs`, `connect_to_as_with_tunnel` | Add a transport abstraction or `DaemonClient::from_stream`; choose AF_UNIX (`uds_windows`) or a stdio bridge. |
| G11 | Linux GUI parity not exercised | whole app | Full tests + daemon e2e on Linux; native desktop for visual parity, WSLg only best effort. |
| G12 | CI does not run full workspace on Windows/Linux | `.github/workflows/ci.yml` | Add full jobs, MSVC bootstrap and linker pin; keep the headless visual run out of hosted CI. |
| G13 | Visual harness cannot force/assert daemon mode | `scripts/visual_test.py` | Add a daemon-mode option/env, assert `daemon_pid` and `daemon_pid_reused` on relaunch. |
| G14 | Windows package README says in-process | `scripts/package-windows.sh` | Update after Windows daemon mode works. |
| G15 | `unsafe_code = "forbid"` blocks a Win32 FFI module | workspace lints, `nexus-ipc` | Use a safe wrapper or a dedicated audited Windows transport crate with an empty `[lints]` table; do not disable the lint for all of `nexus-ipc`. |

## 6. Work plan

### Stage 0 — Spikes and decisions (1–2 days)

Do not write product code until these are answered and recorded in ADR form.

1. **Windows named-pipe API spike.**
   - Compare a safe crate (`interprocess`, `named-pipe`) with a dedicated audited FFI crate using
     `windows-sys`.
   - Prove: create/listen/connect, one instance per client, overlapped accept with a timeout,
     read/write timeout, `try_clone`, shutdown/EOF, close, stale name, large frame.
   - Decide how to satisfy the workspace `unsafe_code = "forbid"` policy.
2. **Windows lifecycle spike.**
   - Start `nexus-daemon.exe` with the current `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP |
     CREATE_NO_WINDOW` flags from the GUI, close the GUI, and prove the daemon and its pane
     survive.
   - Test inside a Windows Terminal/Job Object. If the parent job reaps it, evaluate
     `CREATE_BREAKAWAY_FROM_JOB` and record the failure mode.
3. **Windows remote transport spike.**
   - Try `ssh -L <local-windows-path>\d.sock:<remote-socket>` with the installed OpenSSH for
     Windows. If it binds, test `uds_windows`/AF_UNIX connect.
   - If it cannot, prototype `ssh <host> nexus-daemon --stdio` and decide whether to add a
     `DaemonClient::from_stream` path.
   - Record the decision: keep 157's `ssh -L` on Windows, or use the stdio bridge there.
4. **CI Windows spike.**
   - Add `ilammy/msvc-dev-cmd@v1`; pin the MSVC linker for Git Bash; prove a linked test binary
     builds on a hosted Windows runner.
5. **Linux spike.**
   - Full workspace tests on Ubuntu 22.04/24.04; decide whether the Linux job needs Zig/Ghostty
     or only the default features.

**Exit criteria:** five short notes in this document, and an ADR for the Windows local transport
(update ADR-0048 or add ADR-0056). No product code merged.

### Stage 1 — Windows local transport (2–4 days)

Files: `crates/nexus-ipc/src/platform.rs`, `crates/nexus-ipc/src/paths.rs`, a new audited
transport crate if Stage 0 chooses FFI, `crates/nexus-ipc/Cargo.toml`.

Tasks:

- Implement the platform API with the same signatures:
  `LocalListener`, `LocalStream`, `bind`, `connect`, `accept`, `try_clone`,
  `set_read_timeout`, `set_write_timeout`, `shutdown_stream`, `remove_endpoint`, `peer_uid`.
- Named pipe name: `\\.\pipe\nexus-daemon-<account>-<data-dir-hash>`; `PIPE_REJECT_REMOTE_CLIENTS`;
  bounded instances.
- Security: default security descriptor (creator/owner, SYSTEM, administrators); optionally verify
  the client token SID; document that `peer_uid` stays `None`.
- Listener: one fresh instance per accepted client; overlapped `ConnectNamedPipe` with a short
  timeout so the daemon loop still gets `WouldBlock` and can check idle/shutdown.
- Client connect: `CreateFileW`, retry `ERROR_PIPE_BUSY` with `WaitNamedPipeW`, clear error when
  no daemon is present.
- Stream: `Read`/`Write` over the pipe; read/write timeouts must map to the existing 10 s handshake
  and long-lived data connection; cloning must be safe for reader/writer/control threads.
- Shutdown: define EOF/close for clones; ensure `DaemonClient::close()` and the daemon's client
  teardown do not hang.
- Remove endpoint: no-op; the pipe name disappears when all handles close. Keep record/lock
  cleanup.

Acceptance:

- `cargo test -p nexus-ipc` on Windows covers connect/accept, frame round-trip, large frame,
  timeout, concurrent clients, stale name and clone/shutdown.
- A second user cannot connect (manual ACL check; at minimum a low-privilege token test if the
  host supports one).
- No `unsafe` in `nexus-ipc`; the audited boundary is explicit.

### Stage 2 — Windows daemon lifecycle and client parity (2–3 days)

Files: `crates/nexus-daemon/src/main.rs`, `crates/nexus-client/src/lib.rs`,
`crates/nexus-app/src/main.rs`, `crates/nexus-cli/src/commands/*`.

Tasks:

- Make `connect_or_spawn_for_app()` succeed on Windows; remove the permanent InProc fallback.
  Release defaults to daemon; `NEXUS_SESSION_BACKEND=inproc` remains the explicit escape hatch.
- Verify `spawn_direct` passes the same `NEXUS_DATA_DIR`/`APPDATA`/`LOCALAPPDATA` environment as
  the GUI; the pipe name and record must match.
- Verify the daemon survives GUI exit, and a relaunch reattaches the same panes. Test a normal
  GUI exit, a hard GUI termination and a Windows Terminal Job Object.
- Implement/verify idle timeout, `Control` (`Status`, `Shutdown`, `ShutdownIfIdle`), stale daemon
  replacement and record/lock cleanup.
- Update `nexus server status/stop/restart` and `nexus whoami` for the Windows pipe; no Unix-only
  calls.
- Update the Windows README once daemon mode works.

Acceptance:

- `NEXUS_SESSION_BACKEND=daemon nexus-terminal.exe` logs `backend=Daemon daemon=true`.
- `nexus new`, `nexus run`, `nexus split`, `nexus ls`, `nexus capture`, `nexus send`,
  `nexus stop` and `nexus restart` work against the packaged daemon.
- Closing the GUI leaves the daemon and a running pane alive; reopening reattaches the same
  `pane_key` and daemon PID.
- Idle timeout stops an empty daemon; `nexus stop` and `nexus restart` behave.

### Stage 3 — Tests (2–3 days)

- Un-gate `crates/nexus-daemon/tests/daemon_client.rs` and
  `crates/nexus-cli/tests/cli_daemon.rs`.
- Add a platform test helper:
  - Unix: a temp `d.sock`.
  - Windows: a unique `\\.\pipe\nexus-test-<pid>-<counter>`.
  - Shell config: `/bin/sh` on Unix; `powershell.exe -NoLogo -NoProfile` on Windows; commands
    expressed per platform (`printf`/`Write-Output`, `sleep`/`Start-Sleep`).
- Keep the existing Windows PowerShell integration tests; they already cover native prompt,
  composer blocks and output.
- Add tests for:
  - one daemon + GUI + CLI concurrently;
  - layout broadcast to a second client;
  - daemon restart/update and layout restore;
  - a timed-out client that sends no handshake;
  - a client that disconnects mid-frame;
  - a stale record with a dead PID;
  - two isolated data dirs → two distinct pipes.
- macOS: the 904/78/0 gate must stay green; rerun the visual harness.

### Stage 4 — Linux and CI (2–3 days)

- Run the full workspace tests on a native Ubuntu host (preferred) or WSL2 Ubuntu 22.04/24.04.
- Run the daemon/CLI e2e from the **packaged** Linux folder, not only `target/release`.
- Exercise the GUI on a native Linux desktop (X11/Wayland) for visual/relayout parity. WSLg is a
  best-effort fallback; if it fails, record the gap and do not claim GUI parity.
- Add CI jobs:
  - `rust-windows`: `ilammy/msvc-dev-cmd@v1`, pinned MSVC linker, `cargo test --workspace`,
    `cargo clippy ... -D warnings`, static validation.
  - `rust-linux`: apt dependencies, `cargo test --workspace`, clippy, static validation.
  - Keep `vt-ghostty` and `cli-portable`; extend them only if the full jobs do not cover them.
- Hosted Windows runners are headless; the visual harness stays a manual/self-hosted gate, not a
  `windows-latest` job.

### Stage 5 — Remote/multiplexer parity (2–4 days, decision-gated)

- Implement the Stage 0 decision for a Windows client:
  - **Option A:** keep `ssh -L`; add a Windows AF_UNIX stream (`uds_windows`) and a
    `DaemonClient::from_stream`/transport abstraction.
  - **Option B:** add `nexus-daemon --stdio` and a client that spawns
    `ssh <host> nexus-daemon --stdio`, wrapping the child's stdin/stdout.
- Test from Windows against a Linux daemon:
  - `nexus hosts check`;
  - attach from the GUI and the CLI;
  - `nexus new/run/split`, `ls`, `capture`, `send`;
  - close/reopen the GUI and reattach;
  - kill the tunnel and observe the existing three-attempt reconnect.
- Do not implement both options. If the spike shows the work is larger than Stage 5, defer
  Windows remote to 157F and keep 156F local-only; record the decision.

### Stage 6 — Visual harness, packaging and docs (1–2 days)

- Add a `--session-backend daemon` option (or set `NEXUS_SESSION_BACKEND=daemon`) to
  `scripts/visual_test.py`; assert `daemon_pid` is present and `daemon_pid_reused` after relaunch.
- Windows run: interactive session via PsExec; app captures and screenshots; daemon PID in the
  manifest.
- Linux run: native desktop preferred; WSLg best effort.
- Re-run `package-windows.sh`, `package-linux.sh`, `package-macos.sh` and the verifier; update the
  Windows README.
- Finish the 156F report, CHANGELOG and handoff.

## 7. Detailed design notes

### 7.1 Windows named pipe

| API | Unix behaviour | Windows plan |
|---|---|---|
| `bind(endpoint)` | `UnixListener::bind`, 0600, nonblocking | Validate/create the pipe name; hold a factory for per-client instances. |
| `accept(listener)` | nonblocking `accept`, returns stream + uid | Overlapped `ConnectNamedPipe` with a short timeout; return `WouldBlock` on timeout; create a fresh instance for the next client. |
| `connect(endpoint)` | `UnixStream::connect` | `CreateFileW`; retry `ERROR_PIPE_BUSY`; fail clearly when no daemon is listening. |
| `try_clone` | `UnixStream::try_clone` | `DuplicateHandle` or the wrapper's clone; keep timeouts/semantics. |
| `set_read_timeout` / `set_write_timeout` | socket timeouts | Overlapped I/O with event waits; cancel on timeout. |
| `shutdown_stream` | `shutdown(Both)` | `CancelIoEx`/`FlushFileBuffers`/close; audit clone lifetime. |
| `remove_endpoint` | remove socket file | No-op; pipe disappears with the last handle. |
| `peer_uid` | effective uid | `None`; default ACL + `PIPE_REJECT_REMOTE_CLIENTS`; optional SID check. |

Do not use `PIPE_NOWAIT` for the production listener unless the spike proves it behaves on all
supported Windows versions. Prefer overlapped I/O with a short timeout.

### 7.2 Unsafe-code policy

The workspace has `unsafe_code = "forbid"`. `nexus-process` and `nexus-cactus-runtime` opt out by
not inheriting `[lints] workspace = true`; they are audited FFI boundaries. 156F must do one of:

- use a safe crate for named pipes/AF_UNIX; or
- add a dedicated audited Windows transport crate with an empty `[lints]` table and a safety
  comment per unsafe operation.

Do not switch all of `nexus-ipc` to unaudited unsafe. Record the choice in the ADR.

### 7.3 Pipe naming and isolation

`DaemonPaths::under(data_dir)` currently uses `USERNAME` only on Windows, so two isolated data
dirs (tests, portable profiles) share one pipe. Add a stable hash of the data dir, for example:

```text
\\.\pipe\nexus-daemon-<sanitized-account>-<fnv1a(data_dir)>
```

Keep the record, log and lock per data dir. The client and daemon already pass `--data-dir`; the
pipe name must be derived from the same value.

### 7.4 Daemon accept loop and idle timeout

The daemon loop expects `accept` to return `WouldBlock` so it can check shutdown and idle time.
The Windows listener must preserve that contract, not block forever. A 20–50 ms overlapped accept
timeout is enough. The same loop must not spin at 100% when no client is present.

### 7.5 Client/backend selection

`backend_mode()` defaults to InProc in debug builds and Daemon in release builds. That is useful
for developers but hides the transport in debug tests. 156F should:

- keep the release default Daemon;
- keep `NEXUS_SESSION_BACKEND=inproc` as an explicit escape hatch;
- force `NEXUS_SESSION_BACKEND=daemon` in the Windows/Linux integration and visual tests;
- log a clear warning when the daemon is unavailable, with the endpoint and the fallback.

### 7.6 Remote stream abstraction

`connect_to_as_with_tunnel` calls `platform::connect(endpoint)`, so a remote forward path is
treated as a local named pipe on Windows. Introduce one of:

- `DaemonClient::from_stream(stream, tunnel)` where `stream: Read + Write + Send + 'static`;
- a `ClientTransport` enum/`LocalForward` trait that returns a stream.

Options for the Windows local forward:

1. **AF_UNIX + `ssh -L` (preferred if OpenSSH supports it).** Use `uds_windows` or a safe
   wrapper; keep the 157 tunnel and option set.
2. **stdio bridge.** `ssh <host> nexus-daemon --stdio`; the client owns the child and wraps
   stdin/stdout. This is the fallback for hosts/clients without usable local Unix sockets.
3. **TCP localhost** is rejected: it needs authentication/port management and conflicts with the
   no-TCP design.

The Stage 0 spike decides; the implementation must not guess.

### 7.7 Windows lifecycle and Job Objects

`spawn_direct` sets `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`. If the GUI is
inside a Job Object that kills children on close (Windows Terminal, some installers), the daemon
may die with the GUI. Test:

- launch from Explorer/PowerShell;
- launch from Windows Terminal;
- launch from the visual harness PsExec session;
- close the GUI normally and forcibly.

If the daemon dies with the parent job, evaluate `CREATE_BREAKAWAY_FROM_JOB`; if the job does not
allow breakaway, document the limitation and use a separate launcher. Do not silently claim
survival.

## 8. Test matrix

| Layer | Windows | Linux | macOS |
|---|---|---|---|
| IPC unit (pipe/socket, frames, timeouts, clone) | required | required | required |
| `nexus-daemon` integration (`daemon_client`) | required, un-gated | required | required |
| CLI e2e (`cli_daemon`) | required, un-gated | required | required |
| GUI daemon mode + relaunch/reattach | required, interactive | required, native desktop | required |
| Multi-client (GUI + CLI) and layout broadcast | required | required | required |
| Idle/stop/restart/update | required | required | required |
| Remote client to a Linux daemon | required (Stage 5) | required | required |
| Package verifier | required | required | required |
| Visual screenshots | required, interactive session | required, native desktop (WSLg best effort) | required |

Commands (run from the repository root; the Windows commands need the MSVC environment):

```sh
cargo fmt --all -- --check
scripts/cargo-nexus.sh check --workspace --all-targets
scripts/cargo-nexus.sh test --workspace
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
scripts/package-macos.sh
scripts/package-windows.sh
scripts/package-linux.sh
```

## 9. Verification hosts and setup

### Windows (mandatory)

- Windows 11 x64 with Visual Studio 2022/MSVC, Git for Windows, Python 3 and Rust 1.99.1.
- Run builds in a developer environment:
  `VsDevCmd.bat -arch=x64 -host_arch=x64`, then set
  `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` to the MSVC `link.exe`.
- Use the interactive console session for GUI/visual work. An SSH shell is session 0 and is
  headless. The harness can be started with PsExec `-i <session>`, as in 156E.
- Keep `NEXUS_DATA_DIR`, `NEXUS_CONFIG_DIR` and `NEXUS_CACHE_DIR` isolated for tests.
- The Windows host is also the WSL host for Linux checks.

### Linux (mandatory for parity; native preferred)

- Native Ubuntu 22.04/24.04 with X11 or Wayland for the GUI visual gate.
- If only WSL2 is available:
  - `wsl -d Ubuntu -u root` for apt; the default user for the build;
  - apt: `build-essential pkg-config libfontconfig1-dev libfreetype6-dev libwayland-dev
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev
    libxcb-xfixes0-dev libxcb-randr0-dev libxcb-sync-dev libxcb-xkb-dev libx11-dev
    libxrandr-dev libxi-dev libxcursor-dev libxinerama-dev libgl1-mesa-dev libegl1-mesa-dev
    libasound2-dev python3 curl git unzip xz-utils`;
  - Rust 1.99.1 via rustup as the default user; Zig 0.17.1 for the Ghostty packaging;
  - build the target on ext4, not `/mnt/d` (bind-mount a directory under `/var/lib` and mount it
    over `<repo>/target`);
  - if direct downloads stall, use the site SOCKS proxy from the environment
    (`ALL_PROXY`/`CARGO_HTTP_PROXY`); 2081 worked for large downloads in 156E, 2085/2089 timed out.
  - WSLg may show a window; treat it as best effort. A native desktop is the acceptance host for
    the visual/reattach gate.
- Run the packaged folder, not only the target directory, for the final e2e.

### macOS (regression)

- The existing 904/78/0 gate, the 15-check package verifier, the code signature and the visual
  harness must stay green.

### CI

- `rust-windows`: `ilammy/msvc-dev-cmd@v1`, pin the linker, full workspace tests/clippy/static.
- `rust-linux`: apt dependencies, full workspace tests/clippy/static.
- Keep `vt-ghostty` and `cli-portable`.
- Do not put GUI visual tests on hosted Windows runners; they are headless.

## 10. Acceptance criteria

156F is done when all of the following are true:

- Windows release GUI starts `nexus-daemon.exe`, connects over the named pipe and reports
  `backend=Daemon daemon=true`.
- `nexus new|run|split|ls|capture|send|stop|restart|whoami` work on Windows against the same
  daemon; a second client sees layout changes.
- Closing the GUI leaves the daemon and a live pane; relaunch reattaches the same `pane_key` and
  daemon PID; the visual manifest contains the daemon PID.
- Idle timeout, control shutdown and stale-daemon replacement work on Windows.
- `cargo test --workspace` passes on Windows and Linux; the daemon/CLI e2e are no longer Unix-gated.
- The Windows and Linux package verifiers still pass; the Windows README no longer claims
  in-process mode.
- The macOS 904/78/0 gate, package verifier and visual harness remain green.
- CI runs full workspace tests on Windows and Linux (or the documented self-hosted equivalent).
- A Windows client can reach a Linux daemon over SSH, or the Stage 5 decision explicitly defers
  Windows remote with a recorded reason.
- An ADR records the Windows transport choice and the unsafe-code boundary.

## 11. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Named-pipe accept/timeout semantics differ from sockets | daemon loop blocks or spins; idle timeout never fires | Overlapped accept with a short timeout; unit-test `WouldBlock` and idle exit. |
| `unsafe_code = "forbid"` | implementation blocked or lint weakened | Safe wrapper or a dedicated audited crate; ADR. |
| Pipe ACL grants other users | local privilege boundary | Default security descriptor, `PIPE_REJECT_REMOTE_CLIENTS`, SID check, ACL test. |
| Daemon dies with the GUI job | no background reattach | Test Job Objects; `CREATE_BREAKAWAY_FROM_JOB` or a separate launcher. |
| Remote Windows local socket unsupported | no Windows remote | Stage 0 spike; stdio bridge fallback; defer if too large. |
| CI Windows linker shadowing | red CI on every link | `ilammy/msvc-dev-cmd` + explicit linker; test one linked binary first. |
| GitHub Windows runners are headless | no GUI visual evidence | Self-hosted interactive runner or manual PsExec gate. |
| Linux GUI/WSLg gaps | cannot claim Linux GUI parity | Native desktop preferred; record WSLg as best effort only. |
| WSL `/mnt/d` I/O | very slow builds | ext4 target bind mount; document it. |
| Existing tests assume `/bin/sh` | false failures | Platform shell helper; PowerShell commands. |
| `peer_uid` absent on Windows | weaker peer check | ACL + optional SID; document Unix-only uid checks. |

## 12. Open questions and decisions

1. **Safe wrapper vs audited FFI** for Windows pipes. Prefer a safe crate if it supports
   timeouts/clone/accept; otherwise a dedicated audited crate.
2. **Windows remote transport:** `ssh -L` + AF_UNIX (`uds_windows`) or stdio bridge. Decide in
   Stage 0; do not implement both.
3. **Windows daemon survival under Job Objects:** does the current `DETACHED_PROCESS` suffice on
   the target host? Test before Stage 2.
4. **Linux GUI acceptance host:** native desktop or WSLg? Native is preferred; WSLg is best effort.
5. **CI triggers:** the current CI is `workflow_dispatch` only. Decide whether the new Windows/Linux
   jobs run on push/PR or remain manual.
6. **ADR:** update ADR-0048 with the Windows transport and unsafe boundary, or add ADR-0056.
7. **Branch base:** 156F must branch from the 156E branch (`packaging/windows-linux`) until 156E is
   merged into `main`; it needs 156E's Windows build/packaging fixes.

## 13. Repository preparation checklist

- [x] Add this working document.
- [x] Link it from the 152–158 roadmap and from the 156E handoff.
- [ ] Start the implementation branch only after 156E is merged or explicitly branched from.
- [ ] Record the Stage 0 decisions in an ADR.
- [ ] Add the CI jobs and the visual daemon mode as part of implementation, not this plan.
- [ ] Keep `main` untouched until the review/merge decision.

## 14. First three tasks

1. Run the Stage 0 named-pipe spike on Windows and record the safe-wrapper/FFI decision.
2. Prove the daemon survives GUI exit (normal and Job Object) with the current spawn flags.
3. Test whether OpenSSH for Windows can carry `ssh -L` to a local AF_UNIX socket; if not, prototype
   the stdio bridge and decide the remote path.

## 15. References

- `docs/adr/0048-local-daemon-owns-ptys.md` — daemon ownership, Unix socket/Windows pipe posture.
- `docs/adr/0050-daemon-owned-layout.md` — layout ownership and CLI mutation.
- `docs/adr/0051-remote-daemon-ssh-socket-forward.md` — remote `ssh -L` transport.
- `docs/adr/0052-remote-reconnect-and-toast-surface.md` — reconnect policy.
- `docs/adr/0055-daemon-lifecycle-and-update.md` — control API, restart/update.
- `docs/iteration_reports/nexus-terminal-iteration-156E-report.md` — packaging and Windows/Linux evidence.
- `docs/working/nexus-terminal-iteration-156E-working.md` — Windows named-pipe handoff.
- `docs/working/nexus-terminal-iteration-157-working.md` — remote tunnel and helper details.
- `crates/nexus-ipc/src/platform.rs`, `crates/nexus-ipc/src/paths.rs`.
- `crates/nexus-client/src/lib.rs`, `crates/nexus-client/src/remote.rs`.
- `crates/nexus-daemon/src/main.rs`, `crates/nexus-daemon/tests/daemon_client.rs`.
- `crates/nexus-cli/tests/cli_daemon.rs`, `scripts/visual_test.py`.
- `.github/workflows/ci.yml`, `.github/workflows/release.yml`.
