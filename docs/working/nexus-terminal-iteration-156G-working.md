# Working document: iteration 156G — Windows client/server and daemon lifecycle

> **Document status: IN PROGRESS — implementation started 2026-12-10.**
> Started: 2026-12-09 · Last updated: 2026-12-10
> Parent plan: `docs/working/nexus-terminal-iteration-156F-working.md` (cross-platform parity).
> This document narrows 156F to the Windows transport and lifecycle slice that iteration 159
> could not verify. 156F and 156G share one implementation branch and one verification matrix;
> the remote Windows-client-to-Linux-daemon slice stays a separate decision.
>
> Branch: `feature/156fg-cross-platform-daemon` (from `packaging/windows-linux`).

## 1. Why this iteration exists

Iteration 159 verified the client/server path on macOS: a command keeps running after the window
is closed, a relaunch reattaches the same PTY, and the CLI talks to the same daemon. The same
acceptance scenario was attempted on the Windows bench and cannot pass today:

| Check | macOS (159) | Windows (measured 2026-12-09) |
|---|---|---|
| GUI session backend | `daemon` | `InProc` |
| Close the last window while a command runs | command keeps running | the app quits and the child process tree is killed |
| Relaunch | reattaches the same pane and output | starts a new shell; the old command is gone |
| `nexus status` / `nexus ls` | works | no daemon endpoint to connect to |
| Layout owner | `nexus-daemon` | the GUI process |
| Named-pipe transport | n/a | `nexus-ipc::platform::windows` returns `Unsupported` |

This is not a regression introduced by 159. It is the deliberate 156E/156F boundary: 156E shipped
the Windows package, including `nexus-daemon.exe` and `nexus.exe`, but the Windows transport was
left as a stub under ADR-0048. 159 must not claim Windows daemon parity until this iteration lands.

## 2. Goal

Make the Windows local client/server model behave like the macOS reference:

- one `nexus-daemon` owns PTYs, layout and output for one user/data directory;
- the GUI and the CLI are clients of the same daemon;
- closing the last GUI window does not stop the daemon or its PTYs;
- relaunching the GUI reattaches the same panes, scrollback and layout;
- `nexus new|run|split|ls|capture|send|wait|status|stop|restart` work from a normal shell;
- several clients can attach concurrently and observe layout changes.

## 3. Non-goals

- Windows as a remote daemon/server. A Windows client connecting to a Linux daemon over SSH is a
  separate transport question (156F stage 0 spike); it is not required here.
- TCP listeners, TLS, or a public service.
- Replacing the macOS launchd/`Nexus Server.app` lifecycle.
- Reworking the portable package layout from 156E. This iteration extends it with daemon
  verification, not a new installer.
- Changing the protocol or layout schema. Transport-only work should keep `PROTOCOL_VERSION`.

## 4. Baseline facts (measured)

1. `crates/nexus-ipc/src/platform.rs`, `#[cfg(windows)] mod windows`: `bind`, `connect` and
   `accept` return `io::ErrorKind::Unsupported`; `shutdown_stream` and timeouts are no-ops.
2. `crates/nexus-app/src/main.rs` selects `SessionBackend::InProc` when the daemon is unavailable
   (`session backend selected backend=InProc daemon=false`).
3. `keeps_running_without_windows()` is `true` only for a macOS `.app` bundle. On Windows the last
   window close runs `client.close()` and `cx.quit()`, which ends in-process PTYs.
4. `crates/nexus-daemon/tests/daemon_client.rs` and `crates/nexus-cli/tests/cli_daemon.rs` are
   `#![cfg(unix)]`.
5. The visual harness supports `--daemon`, but on Windows it records `requested_backend=daemon`,
   `daemon_active=false`, prints the fallback warning, and exits 0. The relaunch then proves a new
   shell, not a reattached PTY. Measured at `113202b` in `tmp/win-daemon-g`: the first run owned
   PID `35272` / session `c251d198-90d4-4d75-b325-ea611fb17f31`, the relaunch spawned PID `39696`
   / session `7099a1fa-61e0-4aad-b40f-35054849a218`, and the restored block was
   `running · interrupted` with two stale replies.
6. Windows builds must go through `scripts/cargo-nexus.sh` from Git Bash. A plain `cargo build`
   misses the Windows-only patched `portable-pty` and fails on `set_managed_job_handle`
   (`crates/nexus-session/src/session.rs`).

## 5. Target architecture

```text
GUI (nexus-terminal.exe) ─┐
CLI (nexus.exe)           ─┼── named pipe ──► nexus-daemon.exe ── ConPTY / layout / output
other clients             ─┘
```

Endpoint:

```text
\\.\pipe\nexus-daemon-<account-sid-or-name>-<data-dir-hash>
```

- The pipe is created with the creating account's default ACL, so another local account cannot
  connect by default.
- The endpoint name is derived from the resolved Nexus data directory, not from the process
  working directory, so a shortcut launched from Explorer and a shell-launched CLI meet at the
  same daemon.
- A stale name is harmless: named pipes are kernel objects and disappear with the last handle.
  No endpoint file has to be deleted.
- The daemon writes its PID/version to the same status file the Unix daemon uses, so `nexus status`
  is transport-agnostic.

Client/daemon lifecycle:

1. GUI/CLI asks the client layer for the local daemon.
2. If the pipe connects, attach.
3. If it does not, the client spawns `nexus-daemon.exe` detached from the caller's console and
   waits for the pipe with a bounded timeout.
4. The daemon exits after the configured idle timeout with no clients and no running panes, or on
   explicit `nexus server stop`.
5. The GUI window is only a view. Closing it detaches the client; the daemon and PTYs stay.

## 6. Work breakdown

### Stage 0 — Reproduce and freeze the baseline (0.5 day)

- Keep the 159 evidence in `tmp/win-daemon-g` (manifest, both application logs, both screenshots).
- Add a Windows-only integration test that asserts the current fallback, so the future change has
  a red-to-green target instead of a deleted assertion.
- Record the exact Windows bench state (git tip, toolchain, session id, PowerShell version).

Exit: the failing scenario is reproducible with one scheduled-task command.

### Stage 1 — Named-pipe transport (1.5–2 days)

Implement in `crates/nexus-ipc/src/platform.rs` behind the existing API:

- `LocalStream` as an owned `File`/`OwnedHandle` over `CreateFileW`.
- `LocalListener` with `CreateNamedPipeW` (`PIPE_ACCESS_DUPLEX`, `PIPE_TYPE_BYTE`, `PIPE_WAIT`,
  `PIPE_REJECT_REMOTE_CLIENTS`) and the default security descriptor.
- `accept`: blocking `ConnectNamedPipe` on a worker or overlapped I/O with an event, returning
  `WouldBlock` when the daemon's poll loop asks for nonblocking accept. The daemon currently polls
  `accept` and must not stall.
- `set_read_timeout` / `set_write_timeout` using `SetCommTimeouts`-equivalent pipe timeouts or
  overlapped reads; `shutdown_stream` via `DisconnectNamedPipe`/`CancelIoEx` semantics.
- `try_clone` via `DuplicateHandle`.
- Tests: bind/connect round-trip, second client, peer disconnect, read timeout, write timeout,
  oversized frame, stale listener recreation, wrong-account ACL (manual).

Exit: a transport unit test passes on Windows and the Unix tests are untouched.

### Stage 2 — Daemon spawn and lifecycle (1–1.5 days)

- Spawn the daemon detached (`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`, no inherited console),
  with `NEXUS_DATA_DIR`/config env and a log file under the data directory.
- Keep the existing idle-timeout and explicit stop/restart semantics.
- Make `nexus server status` report the pipe endpoint and PID.
- Handle an elevated GUI: an elevated process must not silently attach to a non-elevated daemon
  with a different integrity level. Prefer an explicit error and a per-integrity endpoint, as the
  launch channel already does.
- Remove the InProc fallback for normal launches only after the daemon path is proven. Keep it
  behind an explicit debug flag (`NEXUS_SESSION_BACKEND=inproc`) for development and tests.

Exit: `nexus status` works from a normal PowerShell/cmd window; stopping the daemon ends panes;
starting the GUI starts the daemon once.

### Stage 3 — GUI close/reopen and layout ownership (1 day)

- Closing the last window detaches the client and leaves the process/daemon alive as on macOS.
  Do not quit on Windows once the daemon path is active.
- Relaunch attaches to the same panes and restores the daemon layout; do not create replacement
  shells for tabs that the daemon still owns.
- A second GUI launch forwards activation through the existing launch channel; if no window
  exists, open one.
- Re-check the "restored" badge: a reattached pane is not a new shell, so it must not claim
  "previous process not restored".

Exit: the acceptance scenario passes without a CLI workaround.

### Stage 4 — Tests and CI (1 day)

- Remove `#![cfg(unix)]` from `crates/nexus-daemon/tests/daemon_client.rs` and
  `crates/nexus-cli/tests/cli_daemon.rs`; fix the Windows-specific assumptions.
- Add a Windows-only lifecycle test:
  1. start the daemon;
  2. `nexus run --json -- ping -n 30 127.0.0.1`;
  3. close the GUI window;
  4. assert the daemon PID is unchanged and the pane is alive;
  5. relaunch the GUI and assert the pane key and the ping sequence continue.
- Add the scenario to `scripts/visual_test.py` as a named profile so the evidence is one command.
- Run `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `fmt` and
  the package verifier on Windows.

Exit: the new tests fail on the old stub and pass on the implementation.

### Stage 5 — Packaging, docs and report (0.5 day)

- Verify `nexus-daemon.exe` and `nexus.exe` in the portable package and in the installed layout.
- Update the Windows README: daemon is supported, how to stop it, where the log lives.
- Update the roadmap: 156F remains the parent; mark the Windows transport slice delivered by 156G.
- Write `docs/iteration_reports/nexus-terminal-iteration-156G-report.md` with the measured
  before/after evidence and the exact commands.

## 7. Acceptance scenario (the user's test)

On the real Windows bench, in an interactive session:

1. Launch the packaged GUI.
2. Run `ping -n 60 127.0.0.1` in a tab.
3. Note the current `icmp_seq`.
4. Close the window with the normal close button.
5. Confirm in Task Manager / `nexus status` that `nexus-daemon.exe` is still running and the pane
   is alive.
6. Reopen the GUI.
7. The same tab is selected and `icmp_seq` continues from the previous value, not from 0.

Evidence to keep:

- `manifest.json` with `daemon_active=true`;
- `application.log` and `application-restored.log` with the same daemon PID and pane key;
- `run1.png` and `restored.png` showing consecutive `icmp_seq`;
- `nexus status` output before and after the window close.

## 8. Risks and decisions

| Risk | Mitigation |
|---|---|
| Named-pipe accept cannot be polled without blocking the daemon loop | Use overlapped `ConnectNamedPipe` + event, or a dedicated accept thread per listener; prove with a 100-connect loop test |
| ACLs differ between elevated and normal launches | Per-integrity endpoint or an explicit refusal; never silently attach across integrity levels |
| Antivirus flags a detached daemon | Sign the package when signing is available; document the log/PID; keep the daemon name stable |
| InProc removal breaks debug workflows | Keep an explicit opt-in InProc backend for debug/test only |
| Old layout files claim a live pane that the daemon lost | Keep the existing stale-pane normalization; reattach only when the daemon reports the pane alive |
| Windows CI is not interactive | Run transport/CLI tests in CI; run the GUI scenario on the self-hosted interactive bench |

## 9. Definition of done

- The acceptance scenario passes on the real Windows host with screenshots and logs.
- `nexus status`, `nexus ls`, `nexus run`, `nexus capture`, `nexus wait`, `nexus stop` work from
  cmd and PowerShell.
- The daemon survives GUI close and idle clients; explicit stop/restart still work.
- Windows workspace tests, clippy, fmt and package verifier are green.
- macOS daemon behavior is unchanged (regression run).
- 159's worklog and report point to this document instead of claiming Windows daemon parity.

## 10. Ordered schedule

| Checkpoint | Work | Exit evidence | Estimate |
|---|---|---|---|
| G0 | Freeze the 159 fallback evidence, add the red integration test | `tmp/win-daemon-g` manifest and both logs archived; the new test fails against the stub | 0.5 day |
| G1 | Named-pipe transport | transport round-trip, timeout and disconnect tests pass on Windows | 1.5–2 days |
| G2 | Daemon spawn, status, stop/restart | `nexus status` and `nexus ls` work from cmd/PowerShell | 1–1.5 days |
| G3 | GUI detach/reattach and layout ownership | the acceptance scenario passes manually with screenshots | 1 day |
| G4 | Remove the Unix test gates, add the lifecycle test, run the full Windows suite | `cargo test --workspace`, clippy, fmt, package verifier green | 1 day |
| G5 | Docs, roadmap, report | `docs/iteration_reports/nexus-terminal-iteration-156G-report.md` passes `check_report.py` | 0.5 day |

Total: roughly five to six working days on the existing bench, assuming no named-pipe API surprise.
The critical path is G1; G2–G4 can overlap once a single client can connect and run one command.
The interactive Windows session is required for G3 and the final visual evidence; the transport and
CLI tests run over the existing SSH bench.

## 11. Implementation log (2026-12-10)

### 11.1 Scope merge with 156F

156F and 156G are the same architectural slice: a real multiplatform local client/server. This
branch implements the local Windows and Linux path plus the shared test/CI surface; the Windows
client-to-Linux-daemon remote transport (156F Stage 5) is a separate decision and is not claimed
here.

### 11.2 Transport decision — AF_UNIX, not named pipes

The plan assumed `CreateNamedPipeW`. The workspace forbids unsafe code, and the daemon needs a
nonblocking `accept` that returns `WouldBlock` plus read/write timeouts, cloning and shutdown.
Windows 10 1803+ has AF_UNIX sockets, and `uds_windows` (already in the dependency graph) exposes
the same std-shaped API. The Windows `nexus-ipc::platform` module therefore mirrors the Unix module.
The full decision is ADR-0064; ADR-0048 was updated to point at it.

### 11.3 Done on the branch

- `crates/nexus-ipc`: Windows `LocalStream`/`LocalListener` over `uds_windows`; nonblocking accept,
  timeouts, `try_clone`, `shutdown`, endpoint removal.
- `crates/nexus-ipc/src/paths.rs`: Windows endpoint is
  `%TEMP%\nexus-<account>-<fnv1a(data_dir)>\d.sock`; `ensure_directory` creates the runtime
  directory; isolated data dirs get distinct endpoints.
- `crates/nexus-ipc/src/platform.rs`: transport round-trip, two-client, read-timeout and
  peer-shutdown tests that run on both Unix and Windows.
- `crates/nexus-daemon/tests/daemon_client.rs` and `crates/nexus-cli/tests/cli_daemon.rs`: removed
  `#![cfg(unix)]`, isolated `NEXUS_DATA_DIR`/`NEXUS_CONFIG_DIR`/`NEXUS_CACHE_DIR`, and added
  platform shell/command helpers (cmd.exe for the daemon echo pane, PowerShell for the CLI e2e).
- Windows `nexus-ipc` test run: 8/8 passed, including both Windows path tests.
- macOS `nexus-daemon --test daemon_client` 7/7 and `nexus-cli --test cli_daemon` 4/4 still pass.

### 11.4 Next

1. Run the un-gated daemon and CLI tests on Windows; fix platform assumptions.
2. Prove the GUI daemon path: `NEXUS_SESSION_BACKEND=daemon`, close the window, reopen, same pane.
3. Add the acceptance profile to `scripts/visual_test.py` and capture the evidence.
4. Run the Windows workspace gates and the package verifier; then re-run the macOS regression.
5. Update the Windows README, 156F status, report and CHANGELOG.

### 11.5 Acceptance harness

`scripts/visual_test.py` already had `--daemon` and `--relaunch`. It gained
`--close-window-after-ms`, which calls the app's normal `window.remove_window()` path instead of
killing the process, so the Windows run proves the actual acceptance scenario:

```sh
python scripts/visual_test.py --out tmp/win-daemon-156g \
  --binary target/debug/nexus-terminal.exe --daemon \
  --command-startup-ms 6000 --command "ping -n 60 127.0.0.1" \
  --wait 1 --screenshot run1=15 \
  --close-window-after-ms 20000 \
  --relaunch --relaunch-wait 15 --keep-home
```

The manifest must show `daemon_active=true`, `daemon_pid`, and
`restored.daemon_pid_reused=true`; the restored capture must show a later `icmp_seq`.

### 11.6 Windows verification (2026-12-10)

- `nexus-ipc` on Windows: 8/8, including the new AF_UNIX round-trip, two-client, timeout and
  shutdown tests.
- `nexus-daemon --test daemon_client` on Windows: 7/7. The echo pane uses `cmd.exe /Q /K` and the
  test submits `\r\n`; the reattach test proves the same `pane_key` and scrollback survive a client
  close.
- `nexus-cli --test cli_daemon` on Windows: 5/5 after `looks_like_endpoint` learned absolute
  Windows paths. `status`, `ls`, `new`, `run`, `split`, `send`, `capture`, `wait`, `events`,
  `whoami` and `server stop` all ran against the real daemon.
- The daemon and CLI are no longer Unix-gated; the same tests pass on macOS (7/7 and 5/5).

### 11.7 Update model

The protocol/version handshake and `StalePolicy::ReplaceOutdated` were already sound. The missing
Windows piece was the file lock on a running `.exe`: extracting a portable update over the old
folder fails while the daemon is alive. The daemon is now staged per build under
`<data>/daemon/bin/<version>-<build-hash>/` with its runtime DLLs, and the old daemon keeps its own
file. This mirrors Rex's `RexServer/Versions/<build>` layout. ADR-0065 records the decision.

### 11.8 Transport review

Rex uses a named pipe on Windows. Nexus keeps AF_UNIX (ADR-0064) because the protocol relies on
cloned reader/control/writer handles and read/write timeouts; `uds_windows` preserves the std
contract, while a named-pipe crate such as `interprocess` exposes split halves but no clone or
timeouts. AF_UNIX is an official Windows 10 1803+ feature, the socket lives in the account's
private `%TEMP%`, and the daemon already has no peer-uid check on Windows. The observable behavior
(close window, command continues, reopen attaches) is identical to the Rex model.

### 11.9 Acceptance harness notes

- `--close-window-after-ms` only proves the real lifecycle path if the harness waits for the GUI to
  quit itself; `Session.stop` now does that instead of terminating the process early.
- The Windows bench needs several gigabytes free on the build drive. `link.exe` reports
  `LNK1318: Unexpected PDB error; FILE_SYSTEM` when the `.pdb` cannot be written; that is a full
  disk, not a source defect.
- `tmp/win-daemon-156g.bat` closes the window at 20 s, relaunches on the same isolated HOME and
  keeps the counter visible, so `restored.png` must show a higher `icmp_seq=` than `run1.png`.

### 11.10 macOS launchd job: verified, and a CLI stop leak fixed

Nexus already uses the Rex-style lifetime on macOS: `nexus-client` writes a transient LaunchAgent
plist and asks the embedded `Nexus Server.app` to `launchctl bootstrap` it, so the job belongs to
the helper bundle rather than to the GUI. The job is:

- `RunAtLoad`, `KeepAlive` with `SuccessfulExit=false` (a crash restarts, a clean exit does not),
  `ThrottleInterval=10`, `ProcessType=Interactive`, `AbandonProcessGroup`;
- labelled `dev.nexus.NexusTerminal.daemon.<fnv1a(endpoint)>` and stored under the daemon data
  directory, not in `~/Library/LaunchAgents`, so it is not a login item.

Measured on the bench with an isolated data directory:

- `nexus new` → launchd job running, daemon pid visible in `nexus status`;
- `kill -9 <pid>` → launchd restarted the daemon after the throttle window (`runs = 2`, new pid);
  the PTYs are gone, which is expected for a crash, and the GUI restores the archive;
- `nexus server stop` → before this iteration the daemon exited but the job stayed **loaded** and
  the plist stayed on disk. `stop_daemon` now calls the same `remove_daemon_job` cleanup as
  `Stop`/`Restart`/`Quit & Kill`; a re-run shows the job gone, the plist gone and the record gone.

The installed daemon (two live panes, no GUI) is alive by design, not by a restart loop: its job
reports `runs = 1`, `last exit code = (never exited)`, and the idle timer only fires when no pane
is alive.

### 11.11 Windows GUI acceptance and the two visual restore fixes

The Task Scheduler run closes the window at 20 s, relaunches on the same isolated HOME and
screenshots both runs. Final evidence (`tmp/win-daemon-156g/manifest.json`):

- `daemon_active=true`, `daemon_pid=23388`, `restored.daemon_pid_reused=true`,
  `restored.matches_run1=true`;
- `run1.png` shows `icmp_seq=15`, `restored.png` shows `icmp_seq=58`: the PTY kept running while
  the window was closed and the relaunch attached to the same daemon;
- the log names the staged binary
  `<data>/daemon/bin/0.3.0-<build-hash>/nexus-daemon.exe`; a planted `0.0.0-deadbeef` directory is
  pruned on the next start while the current one remains;
- the first Windows attempt exposed `WSAENETDOWN` on a missing AF_UNIX path; the client treated it
  as a hard I/O error and silently stayed in-process. `platform::connect` now normalizes 10050 to
  `ConnectionRefused`, with tests for both a missing and a stale socket;
- the GUI launched by Task Scheduler and the CLI launched over SSH saw `USERNAME` as `User` and
  `user`, which produced two different endpoints. The account token is now lowercased.

Two restore defects were fixed after looking at the screenshots:

1. **Large empty area below the output.** On the first frame of a hot reattach the timeline list
   reported item 0 while the model already held the daemon block, so the scroll anchor was
   captured as "the user is reading the block header" and the view pinned to the top. A list that
   is following the tail (or is empty) no longer yields an anchor.
2. **Pane stuck in "Starting shell…".** A reattached pane's snapshot is `Ready +
   InlinePassthrough` while its command runs. The new client waited for a prompt marker the
   previous client had already consumed, kept the full composer height and the empty area.
   `PaneAttachment.reused` now travels into the view, and a reused Ready pane is treated as past
   bootstrap. `restored.png` is bottom-aligned, fills the pane and shows the running-command
   composer chrome.

New profiles now default to the dark theme; the selector still offers system/light/dark and an
existing saved choice is not overwritten. The visual harness enables `nexus::scroll` and
`nexus::bootstrap` debug targets so a future restore regression is diagnosable from the log.

### 11.12 Final verification and the report

The branch was re-run on all three hosts after the last restore and test fixes:

- macOS focused: `nexus-ipc` 12/12, `nexus-client` 16 + 4 + 1, `nexus-daemon --test
  daemon_client` 7/7, `nexus-cli --test cli_daemon` 5/5, `nexus-ui bootstrap` 6/6, static
  validation passed.
- Windows: `nexus-ipc` 14/14 (including the two Windows path tests), `nexus-daemon --test
  daemon_client` 7/7, `nexus-cli --test cli_daemon` 5/5. The GUI acceptance still reports
  `daemon_pid_reused=true` and `matches_run1=true`.
- Linux (Ubuntu 22.04 under WSL): `nexus-ipc`, `nexus-client`, `nexus-domain`, `nexus-daemon
  --test daemon_client` 7/7, `nexus-cli --test cli_daemon` 5/5 and `nexus-ui bootstrap` 6/6 all
  passed. The first Linux run exposed a bind race in the CLI layout test (the test ran `nexus new`
  immediately after spawning the daemon); the test now waits for the socket through
  `connect_with_retry`, matching the other tests.

`scripts/check.sh` is not a usable gate on this branch. Static validation passes, then the script
stops at the historical iteration validators, which still point at reports moved to
`docs/iteration_reports/legacy_reports/` and at UI markers that later refactors renamed. The
breakage predates 156FG; only the focused suites and `static-validate.py` are used as evidence.

The iteration report is `docs/iteration_reports/nexus-terminal-iteration-156FG-report.md` (PARTIAL while the
remote Windows-to-Linux stage is open).
