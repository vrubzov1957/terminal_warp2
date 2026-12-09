# Iteration 156FG report: multiplatform local daemon

**Project:** Nexus Terminal · **Date:** 2026-12-10 · **Working documents:**
`docs/working/nexus-terminal-iteration-156F-working.md`,
`docs/working/nexus-terminal-iteration-156G-working.md`

## Status

**PARTIAL**

The local client/server model now works on Windows as it does on macOS: one `nexus-daemon` owns the
PTYs, layout and output; the GUI and the CLI are clients of that daemon; closing the last window
leaves a running command alive; reopening the window reattaches the same pane with its scrollback.
The same daemon and CLI e2e suites run on macOS, Linux and Windows instead of being Unix-gated. The
remaining slice is the remote Windows client connecting to a Linux daemon over SSH (156F Stage 5),
which is deliberately deferred and is not claimed here.

## What was done

1. **Windows transport** — **done**. `crates/nexus-ipc/src/platform.rs` implements the same
   `LocalStream`/`LocalListener` contract on Windows using AF_UNIX through the safe `uds_windows`
   crate: nonblocking accept, read/write timeouts, `try_clone`, shutdown and endpoint removal.
   `WSAENETDOWN` (10050) on a missing or stale socket is normalized to `ConnectionRefused` so the
   client falls back or starts the daemon instead of treating it as a hard I/O error.
2. **Windows endpoint and identity** — **done**. The endpoint is
   `%TEMP%\nexus-<lowercase account>-<fnv1a(data_dir)>\d.sock`; isolated data directories get
   distinct endpoints, and the record/log/lock/archive stay in the data directory. The account
   token is lowercased because Task Scheduler and an SSH shell report `User` and `user` for the
   same account.
3. **Daemon spawn and update** — **done**. The GUI spawns `nexus-daemon.exe` detached and waits
   with a bounded retry. A release daemon is staged per build under
   `<data>/daemon/bin/<version>-<build-hash>/` with its sibling DLLs, so updating the portable
   package does not fight the file lock of a running daemon; older staged builds are pruned while
   the current one is kept. Debug builds keep using the direct `target/` path.
4. **Lifetime** — **done**. The daemon is a per-user on-demand process, not a Windows service: it
   exits after the idle timeout only when no client is attached and no pane is alive. The GUI uses
   `ReplaceOutdated` on startup; the CLI uses `IdleOnly`, so it never kills live panes implicitly.
   `nexus server stop` on macOS now also boots out the launchd job and removes its plist and
   record, closing a leak that left a loaded-but-stopped job behind.
5. **GUI close and reattach** — **done**. Closing the last window detaches the client and leaves
   the daemon and PTYs running. A relaunch attaches to the daemon-owned pane, reuses its output and
   keeps the layout. `PaneAttachment.reused` travels into the view so a reattached pane is treated
   as past bootstrap even when its snapshot is `Ready + InlinePassthrough` because a command is
   still running.
6. **Restore rendering** — **done**. A timeline list that is following the tail (or is empty) no
   longer captures a scroll anchor, which kept the restored pane pinned to the top and left a large
   empty area below the output. The restored pane is bottom-aligned, fills the viewport and shows
   the running-command composer chrome.
7. **Default theme** — **done**. New profiles default to the dark theme; the selector still offers
   system/light/dark and an existing saved choice is not overwritten.
8. **Tests** — **done**. `crates/nexus-daemon/tests/daemon_client.rs` and
   `crates/nexus-cli/tests/cli_daemon.rs` are no longer Unix-gated. They isolate
   `NEXUS_DATA_DIR`/`NEXUS_CONFIG_DIR`/`NEXUS_CACHE_DIR`, use `cmd.exe`/PowerShell where the shell
   differs, and cover status, layout, capture, events, wait and `server stop`. The CLI layout test
   now waits for the daemon socket before its first command, removing a Linux bind race.
9. **Acceptance harness** — **done**. `scripts/visual_test.py` gained
   `--close-window-after-ms`, which drives the app's normal window-close path and waits for the GUI
   to quit itself, so the Windows run proves the real lifecycle instead of killing the process.
   The harness fails when `--daemon` silently falls back to `InProc`.
10. **Docs and decisions** — **done**. ADR-0064 records the AF_UNIX transport, ADR-0065 the
    versioned Windows staging, and ADR-0048 was updated to point at ADR-0064. The Windows README
    describes the daemon-backed package and CLI usage.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ipc/src/platform.rs` | modified | Windows AF_UNIX transport, 10050 normalization, transport tests. |
| `crates/nexus-ipc/src/paths.rs` | modified | Windows endpoint, lowercase account token, stale-record overwrite. |
| `crates/nexus-ipc/Cargo.toml` | modified | Windows `uds_windows` dependency and `tempfile` dev-dependency. |
| `crates/nexus-client/src/lib.rs` | modified | Daemon spawn, versioned Windows staging, prune, launchd cleanup on stop. |
| `crates/nexus-client/src/remote.rs` | modified | Absolute Windows drive/UNC paths are recognized as local endpoints. |
| `crates/nexus-daemon/tests/daemon_client.rs` | modified | Cross-platform daemon e2e, isolated env, Windows shells. |
| `crates/nexus-cli/tests/cli_daemon.rs` | modified | Cross-platform CLI e2e, `server stop`, socket-readiness wait. |
| `crates/nexus-ui/src/pane.rs` | modified | Reattach bootstrap phase, reused flag, tail scroll anchor, restore rendering. |
| `crates/nexus-domain/src/config.rs` | modified | Dark default for new profiles. |
| `scripts/visual_test.py` | modified | Close-window hook, relaunch profile, daemon fallback check, debug targets. |
| `scripts/package-windows.sh` | modified | Accurate daemon-backed Windows README. |
| `scripts/static-validate.py` | modified | The CLI daemon e2e contract now requires a cross-platform test, not a Unix gate. |
| `Cargo.lock` | modified | `tempfile` recorded for `nexus-ipc`. |
| `docs/adr/0064-windows-af-unix-daemon-transport.md` | new | Transport decision and rejected alternatives. |
| `docs/adr/0065-versioned-windows-daemon-staging.md` | new | Per-build daemon staging for portable updates. |
| `docs/adr/0048-local-daemon-owns-ptys.md` | modified | Points at the Windows transport decision. |
| `docs/working/nexus-terminal-iteration-156G-working.md` | modified | Implementation log, acceptance evidence, restore fixes. |
| `docs/working/nexus-terminal-iteration-156F-working.md` | modified | Parent plan status. |
| `CHANGELOG.md` | modified | 156FG release entry. |
| `docs/iteration_reports/nexus-terminal-156FG-report.md` | new | This report. |

## Key decisions

- **AF_UNIX on Windows, not named pipes** (ADR-0064). The daemon needs cloned reader/control/writer
  handles plus read/write timeouts and a pollable nonblocking accept. `uds_windows` preserves the
  std contract without unsafe FFI; a named-pipe crate would require a different protocol shape.
  AF_UNIX is supported on Windows 10 1803+ and the socket lives in the account's private `%TEMP%`.
  The observable Rex behavior is the same; the transport name is not.
- **Per-build daemon staging on Windows** (ADR-0065). A running `.exe` cannot be replaced, so the
  portable package stages each daemon build under its own directory and keeps the old one until it
  exits. This mirrors Rex's `RexServer/Versions/<build>`.
- **Keep the on-demand per-user daemon**, not a Windows service. It is simpler for one or two
  maintainers, matches macOS, and still keeps live panes alive; only an idle daemon with no clients
  and no panes exits.
- **CLI stop is idle-only.** `nexus server stop` must not silently kill a user's live panes; the
  GUI's explicit restart path may replace an outdated daemon.
- **Reattached panes are past bootstrap.** The previous client consumed the prompt marker, so a
  reused pane must not wait for a second one; otherwise a running command leaves the composer in
  "Starting shell…" forever.

## Verification

- macOS focused regression: `scripts/cargo-nexus.sh test -p nexus-ipc` passed 12/12;
  `nexus-client` passed 16 library + 4 lifecycle + 1 remote-SSH tests; `nexus-daemon --test
  daemon_client` passed 7/7; `nexus-cli --test cli_daemon` passed 5/5; `nexus-ui bootstrap` passed
  6/6.
- Windows: `nexus-ipc` passed 14/14 (including the two Windows path tests);
  `nexus-daemon --test daemon_client` passed 7/7; `nexus-cli --test cli_daemon` passed 5/5.
- Windows GUI acceptance: `daemon_active=true`, `daemon_pid=23388`,
  `restored.daemon_pid_reused=true`, `restored.matches_run1=true`. `run1.png` shows
  `icmp_seq=15`; `restored.png` shows `icmp_seq=58`, proving the PTY kept running while the window
  was closed and the relaunch attached to the same daemon. The restored screenshot is dark,
  bottom-aligned and shows the running-command composer.
- Linux (Ubuntu 22.04 under WSL): `nexus-ipc`, `nexus-client`, `nexus-domain`,
  `nexus-daemon --test daemon_client` (7/7), `nexus-cli --test cli_daemon` (5/5) and
  `nexus-ui bootstrap` (6/6) all passed.
- `python3 scripts/static-validate.py` passed (191944 files at the time of the run).
- `python3 ~/.config/opencode/skills/iterative-development/scripts/check_report.py
  docs/iteration_reports/nexus-terminal-156FG-report.md` passed for this report.
- The full `scripts/check.sh` is not a usable gate on this branch: after static validation it stops
  at the historical iteration validators, which are stale relative to the moved legacy reports and
  later UI refactors. That breakage predates 156FG and is not caused by these changes.

## Commands

```sh
# macOS focused regression
scripts/cargo-nexus.sh test -p nexus-ipc
scripts/cargo-nexus.sh test -p nexus-client
scripts/cargo-nexus.sh test -p nexus-daemon --test daemon_client
scripts/cargo-nexus.sh test -p nexus-cli --test cli_daemon
scripts/cargo-nexus.sh test -p nexus-ui bootstrap
python3 scripts/static-validate.py

# Linux (Ubuntu 22.04 under WSL)
scripts/cargo-nexus.sh test -p nexus-ipc
scripts/cargo-nexus.sh test -p nexus-client
scripts/cargo-nexus.sh test -p nexus-domain
scripts/cargo-nexus.sh test -p nexus-daemon --test daemon_client
scripts/cargo-nexus.sh test -p nexus-cli --test cli_daemon
scripts/cargo-nexus.sh test -p nexus-ui bootstrap

# Windows (Git Bash, not WSL)
"C:\Program Files\Git\bin\bash.exe" -lc "cd /d/Xeon/dev/terminal_warp2 && scripts/cargo-nexus.sh test -p nexus-ipc"
"C:\Program Files\Git\bin\bash.exe" -lc "cd /d/Xeon/dev/terminal_warp2 && scripts/cargo-nexus.sh test -p nexus-daemon --test daemon_client"
"C:\Program Files\Git\bin\bash.exe" -lc "cd /d/Xeon/dev/terminal_warp2 && scripts/cargo-nexus.sh test -p nexus-cli --test cli_daemon"

# Windows GUI acceptance through the real close/relaunch path
python scripts/visual_test.py --out tmp/win-daemon-156g \
  --binary target/debug/nexus-terminal.exe --daemon \
  --command-startup-ms 6000 --command "ping -n 60 127.0.0.1" \
  --wait 1 --screenshot run1=15 --close-window-after-ms 20000 \
  --relaunch --relaunch-wait 15 --keep-home
```

## Not done and limitations

- **Remote Windows client to Linux daemon** (156F Stage 5) is not implemented. Only the local
  Windows and Linux daemon paths are delivered here.
- **The transport is AF_UNIX, not a named pipe.** It is an intentional decision (ADR-0064), not a
  partial named-pipe implementation; do not describe the Windows port as named-pipe parity.
- **The release packages were not rebuilt after the final source changes.** Verification used
  debug binaries on the bench, including the staged daemon under `<data>/daemon/bin/`.
- **Elevated and non-elevated attachment was not exercised.** The socket lives in the user's
  `%TEMP%`; an explicit integrity-level test is still missing.
- **macOS GUI visual acceptance was not rerun end to end** in this iteration. The macOS focused
  suites and static validation passed, and the restore behavior was verified on Windows.
- **The full `scripts/check.sh` gate remains red** because of pre-existing stale historical
  validators; only the static validator and the focused suites above are meaningful evidence here.

## Notes for the next iteration

1. Implement 156F Stage 5: a Windows client that reaches a Linux daemon over SSH, reusing the
   existing remote helper and reconnect policy. Keep it separate from the local AF_UNIX path.
2. Rebuild and verify the macOS and Windows release packages from the final branch, then repeat the
   close/relaunch acceptance on the packaged binaries.
3. Add a non-interactive Windows CI job for `nexus-ipc`, `nexus-daemon` and `nexus-cli`; keep the
   GUI scenario on the interactive bench.
4. Decide whether to repair or retire the historical iteration validators so `scripts/check.sh`
   becomes a trustworthy gate again.
5. Exercise an elevated GUI against a non-elevated daemon and either reject the attach explicitly
   or give the elevated process its own endpoint.
