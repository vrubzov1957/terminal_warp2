# Working document: iteration 156K — remote parity, CLI contract and a green gate

> **Document status: IN PROGRESS — started 2026-12-10.**
> Branch: `feature/156k-remote-parity` (from `feature/156fg-cross-platform-daemon`).
> Parent: `docs/working/nexus-terminal-iteration-156F-working.md` and the 156FG report.
> This iteration closes the two items 156FG left open: a Windows client that can reach a Linux
> daemon over SSH, and a local `scripts/check.sh` gate that is actually green. It also audits the
> Nexus CLI against the Rex CLI contract so later features extend the same server/client/CLI
> architecture instead of adding parallel paths.

## 1. Goal

1. A Windows Nexus client can create, attach, read, send, wait and stop panes on a remote Linux
   `nexus-daemon` through the user's system `ssh`, with the same protocol and the same CLI as a
   local session.
2. `scripts/check.sh` runs from start to finish on macOS after `static-validate.py`.
3. The CLI stays a thin client with Rex-shaped contracts: immutable IDs, labels, `--json`, stable
   exit codes, `NEXUS_*` context, host inventory and `ssh://` endpoints.
4. The branch is merged into `main` after macOS and Windows pass.

## 2. Research: what Rex does

Sources: `tmp/REX_CLI_RESEARCH.md`; the Rex docs downloaded through the local SOCKS proxy
(`curl -x socks5h://127.0.0.1:2081 https://www.superlogical.com/rex/docs/llms-full.txt`).

- Rex Server owns sessions, windows, blocks, PTYs and snapshots. Rex.app and `rex` are both
  clients. The server survives a client detach and restores sessions.
- A local server listens on a Unix socket (Linux/macOS) or a named pipe (Windows). Remote clients
  use the user's system `ssh`, Tailscale, or an explicit HTTP/Tailnet listener.
- Rex's own docs state: "Unix sockets are not supported on a machine that runs Windows, whichever
  end of the forward it is. A Windows machine can still hold the TCP end." The Windows OpenSSH
  client source confirms the reason: `w32_bind`/`w32_listen` return `ENOTSUP` for AF_UNIX server
  sockets, while `w32_connect` can still connect to one.
- Therefore a Windows client must forward a remote Unix socket to a **local loopback TCP port**
  (`ssh -L 127.0.0.1:PORT:/remote/socket`), not to a local Unix socket. macOS/Linux can keep the
  private Unix-socket forward.
- The Rex CLI contract worth keeping: full immutable IDs plus labels; target resolution by ID,
  label, position or unique suffix; exit codes 0/1/2/3/4/130; `--json` on automation commands;
  NDJSON `events`; `NEXUS_BLOCK`/`NEXUS_SERVER`/`NEXUS_BIN_DIR` context; `--submit`; `wait`
  returning the child's exit code; `hosts` with `ssh://`; `server run/start/status/stop`.

## 3. Transport decision

| Host | Local side of `ssh -L` | Why |
|---|---|---|
| macOS / Linux | private Unix socket under the temp dir | no TCP port, peer-uid checks still apply |
| Windows | `127.0.0.1:<ephemeral>` | Windows OpenSSH cannot bind a local AF_UNIX listener |

`nexus-ipc::platform::LocalStream` is now an enum (`Unix` or `Tcp`) with the same `Read`, `Write`,
`try_clone`, timeout and shutdown contract. `DaemonClient::from_stream` accepts either variant, so
the protocol, the daemon and the CLI do not branch on the transport. The tunnel retries the
handshake until the remote daemon answers, because the local listener can exist before the remote
side is ready.

This preserves the 157 decision (one `ssh -L` tunnel per host, no TCP listener on the remote
server) and extends it to the one host that cannot bind a local Unix socket.

## 4. Work breakdown

### 4.1 Remote transport (code)

- [x] `LocalStream::{Unix,Tcp}` in `nexus-ipc`, plus `connect_tcp` and transport tests.
- [x] `SshTunnel` chooses the local forward per host; Windows uses loopback TCP.
- [x] `DaemonClient::from_stream` and handshake retry.
- [x] `remote_daemon_inspection` reuses `inspect_daemon(ssh://...)` so update/install work on
  Windows too.
- [x] End-to-end CLI test from Windows to a Linux daemon over SSH.
- [x] Measure tunnel setup, first attach, capture and wait latency.

### 4.2 CLI contract audit

- [x] Confirm `--json`, exit codes 1/2/3/4, `NEXUS_PANE_KEY`/`NEXUS_SERVER`/`NEXUS_BIN_DIR`,
  `--submit`, `wait` child code and `events` NDJSON on all three hosts.
- [x] Confirm `hosts add/list/remove/check` and `-S label`/`ssh://` resolve consistently.
- [x] Record gaps against the Rex contract and fix only what blocks linear extension.

### 4.3 Gate repair

`scripts/check.sh` currently runs every point-in-time validator from iteration 58 through 127.
Most of them assert implementation details that later iterations intentionally changed (moved
legacy reports, renamed UI markers, replaced the composer card, changed the renderer). The result
is that the script has been red for many iterations even though CI only runs `static-validate.py`.

The repair must be honest: either update a validator to the current equivalent, or retire it as a
point-in-time record and replace it with a current contract. It must not replace checks with
unconditional passes. The final gate is:

1. `static-validate.py`;
2. a current contract validator for the invariants that still matter (daemon ownership, thin CLI,
   local/remote transport, theme and renderer boundaries);
3. `cargo fmt`, `check`, `clippy -D warnings`, workspace tests;
4. shell syntax checks.

### 4.4 Merge

- [x] macOS: full workspace tests, clippy, fmt, static validation, focused daemon/CLI/GUI checks.
- [x] Windows: workspace check, daemon/CLI e2e, GUI close/reattach, remote CLI to Linux.
- [x] Linux: the same suites under WSL.
- [x] Merge `feature/156k-remote-parity` into `main` and push.

## 5. Measurements

Fill in after the runs:

| Measurement | macOS | Windows | Linux |
|---|---:|---:|---:|
| Local daemon spawn → first attach | | | |
| Close window → relaunch reattach | | | |
| `nexus capture` on a live pane | | | |
| Remote SSH tunnel ready | | | |
| Remote first attach | | | |
| Remote capture / wait | | | |

## 6. Evidence and commands

To be filled with the exact commands and outputs.

## 7. Open questions

1. Windows OpenSSH may be absent on a minimal install. The client should fail with an actionable
   "install OpenSSH Client" message, not a generic spawn error.
2. A loopback TCP port is visible to other local processes for the lifetime of the tunnel. The
   port is ephemeral and bound to `127.0.0.1`; the remote socket still authenticates by the SSH
   login. Document this trade-off.
3. The historical validators need a policy: update, retire, or keep in an archive directory. The
   decision belongs in the 156K report and an ADR if it changes the gate.

## 8. Windows SSH pipe hang (found during the first remote run)

The first Windows-to-Linux attempts looked like a hang. A step-by-step trace narrowed it down:

1. `ssh wsl-nexus "echo ok"` from a normal command line works.
2. The same command in a batch file with `< nul > file 2> file` works.
3. The same command piped to `findstr` hangs after printing the endpoint.
4. `nexus.exe -S ssh://wsl-nexus status` stops after `endpoint parsed`, before it knows the
   remote socket.

Windows OpenSSH leaves the stdout pipe open after the remote command exits when the client is
spawned from a non-interactive session, so `Command::output()` waits for EOF that never arrives.
The upload had the same symptom at 100 KiB. The fix is `capture_command`: stdout/stderr go to temp
files, the child is polled with a deadline, and the files are read only after it exits. Endpoint
discovery, helper upload, the systemd unit writer and generic remote commands all use it.

This is a Windows client workaround, not a protocol change. On macOS/Linux the same helper is used
for deterministic timeouts.

## 9. Remote Windows → Linux: verified

The test host is the Windows bench (`D:\Xeon\dev\terminal_warp2`) with Ubuntu 22.04 under WSL2
(`172.24.244.10`, sshd on port 22). The Windows SSH config uses `wsl-nexus` as the host alias and
a dedicated key. The helper is the Linux x86_64 `nexus-daemon`, installed with
`nexus server install ssh://wsl-nexus`; the user service runs with `--idle-timeout 0`.

Verified from the Windows CLI:

- `nexus -S ssh://wsl-nexus status --json` → remote PID, endpoint
  `/home/user/.local/state/nexus-daemon.sock`, protocol 4;
- `nexus -S ssh://wsl-nexus new --json remote-e2e -- ping -c 20 127.0.0.1` → remote session and
  pane;
- the first client exits, then a second CLI invocation captures the same pane: `icmp_seq` goes
  from 1–3 to 1–8, so the remote PTY and scrollback survived the detach;
- `nexus -S ssh://wsl-nexus wait --json <pane>` → `{"alive":false,"exit_code":0,...}`;
- `nexus -S ssh://wsl-nexus run --json -p <pane> -- ping -c 3 127.0.0.1` → new remote tab;
- `nexus -S ssh://wsl-nexus split --json -p <pane> -- ping -c 3 127.0.0.1` → remote split.

Measured with `Measure-Command` on the Windows client (each CLI invocation opens a new tunnel):

| Operation | Time |
|---|---:|
| `status` (tunnel + handshake + status) | 830 ms |
| `ls` | 879 ms |
| `new` | 858 ms |
| `capture` | 845 ms |

The GUI keeps one tunnel per host, so interactive panes do not pay this cost per frame; the CLI
pays it once per process, which is the expected trade-off for a stateless command.

The remote layout uses `SessionEndpoint::RemoteDaemon` and the remote daemon's own shell and home.
`new` with no `--cwd` sends an empty path, which the daemon interprets as its home; a local Windows
path is never sent to Linux. `run` and `split` reuse the remote layout revision and retry on a
conflict exactly like local commands.

## 10. Gate decision

The 156K gate no longer runs the iteration-58..127 validators. They were point-in-time checks and
most of them assert markers that later iterations deliberately replaced; the gate had been red
since iteration 58. `scripts/validate-current.py` now checks the invariants that still define the
product, and the historical scripts remain in `scripts/` for evidence. ADR-0066 records the
decision. This is a gate repair, not a reduction of the product contract: `static-validate.py`
still holds the architecture and the Rust checks still hold the code.

## 11. Versioning

The product version is centralized in `Cargo.toml` (`[workspace.package].version = "0.1.159"`).
Every crate uses `version.workspace = true`; the daemon, CLI and GUI report the same value through
`nexus_ipc::paths::product_version()`.

The scheme follows Rex's split: a semver product version plus a separate protocol revision. Nexus
uses `0.1.<iteration>` (pre-1.0, the patch is the highest delivered iteration) and keeps
`PROTOCOL_VERSION` as the wire revision (currently 4). 156K is a follow-up slice of 156 and does
not advance the product iteration, so the version stays `0.1.159`.

macOS `Info.plist` files no longer contain a second copy: they use `__NEXUS_VERSION__` and
`__NEXUS_BUILD__`, and `scripts/stamp-bundle-version.py` fills them from `Cargo.toml` and the git
commit count in both the dev bundle and the package. `scripts/verify-package.py` compares the
stamped `CFBundleShortVersionString` to `Cargo.toml` and rejects a mismatch. `validate-current.py`
rejects a crate that hardcodes its version or a plist that loses the placeholders.

## 12. macOS client → real Linux server

A second remote target was verified: the macOS client to `root@95.182.114.99` (Ubuntu 24.04,
systemd user session). The static x86_64 musl helper was installed with
`nexus server install ssh://root@95.182.114.99 --daemon-binary dist/linux-helper/x86_64/nexus-daemon`.

- `nexus -S prod-linux status --json` → `0.1.159`, protocol 4, remote endpoint
  `/root/.local/state/nexus-daemon.sock`;
- `nexus -S prod-linux new --json v159 -- /tmp/nexus-tick.sh` → remote pane, capture shows the
  running ticks, `wait` returns 0;
- a 30-tick pane was captured at ticks 6–8, the client exited, and a second client captured ticks
  17–20 from the same pane: the remote PTY survived the detach on the real server.

The first `ping` attempt exited 1 because `ping` is not installed on that minimal server; the
tick script confirmed the transport and the pane, not a Nexus defect.

The remote helper and the user service are removed after the test so the server is left clean;
`nexus server install ssh://root@95.182.114.99` recreates them when needed.

## 13. Packaging: optional payloads follow the compiled features

`skills`, `mascot` and `cactus` are opt-in app features. The packagers used to copy
`assets/skills`, `assets/mascot` and the prepared Cactus/Needle payloads unconditionally, so the
portable folder could advertise a catalog, mascot or model that the binary did not compile in.

The shared `scripts/lib/package.sh` now exposes `bundle_feature_enabled`, and the macOS, Windows and
Linux packagers:

- build `nexus-app` with `vt-ghostty` plus the optional features named in
  `NEXUS_BUNDLE_EXTRA_FEATURES` (comma or space separated);
- stage `assets/skills` / `assets/mascot` only when the matching feature is enabled;
- run `prepare-cactus-needle.sh` and stage `Resources/models` / `Resources/cactus` only when the
  `cactus` feature is enabled;
- pass the same feature list to `verify-package.py`, which requires the payload when the feature is
  on and rejects it when the feature is off. The verifier is therefore the anti-drift gate between
  the cargo feature set, the staged folder and the archive.

The default product package (`NEXUS_BUNDLE_EXTRA_FEATURES` unset) contains themes,
shell-integration, licenses, the Linux helper and the runtime binaries only. The macOS bundle and
zip were rebuilt and list no `skills`, `mascot`, `models` or `cactus` directory.

## 14. Self-provisioning Linux helper build

`package-windows.sh` stopped with `cargo-zigbuild is required: cargo install ...` on a clean bench.
The helper build now provisions its one-time tools instead of asking the developer to do it:

- `cargo-zigbuild` is installed with `cargo install cargo-zigbuild --locked` when missing;
- Zig is installed with `pip install ziglang` into `target/zig-tool`, a repo-local venv, and the
  wheel's real compiler directory (`site-packages/ziglang`) is put on `PATH`;
- the musl target is added to the pinned rustup toolchain;
- the Python probe accepts `python` or `python3` and rejects the Windows Store alias, which exists
  but cannot create a venv.

The helper is still reused when `dist/linux-helper` or `NEXUS_LINUX_HELPER_DIR` already contains a
staged artifact, so release jobs that download the helper do not pay the build cost.

## 15. Final verification (2026-12-10)

- **macOS gate.** `scripts/check.sh` passed end to end: static validation, `validate-current.py`,
  the intent-training evaluators, `cargo fmt`, `cargo check --workspace --all-targets
  --all-features`, `cargo clippy ... -D warnings`, `cargo test --workspace --all-features` and the
  shell syntax checks. `check.sh` now exports `NEXUS_LIBGHOSTTY_VT=1` so the optional FFI spike is
  staged instead of failing its build script.
- **macOS package.** `scripts/package-macos.sh` built and signed the bundle, stamped
  `0.1.159 (297)`, and `verify-package.py` passed 16 checks plus the archive. The default package
  contains no `skills`, `mascot`, `models` or `cactus` directory. The packaged app launched with
  `visual_test.py` against an isolated HOME (`daemon_active=true`, window present) and exited.
- **Windows app and package.** `windows-check.sh --mode app` built the 0.1.159 app. A clean helper
  build provisioned `cargo-zigbuild` and Zig on demand and produced the static x86_64 ELF.
  `windows-check.sh --mode package` then passed `verify-package.py` with 13 checks; the folder
  contains only `linux`, `shell-integration` and `themes` under `Resources`, and both
  `nexus.exe version --json` and `nexus-daemon.exe --version` report `0.1.159`.
- **Windows launch and GUI acceptance.** The packaged GUI started its own daemon
  (`nexus_version=0.1.159`, `clients=1`) and stopped cleanly. The interactive Task Scheduler run of
  `visual_test.py` closed the window and relaunched on the same HOME:
  `daemon_active=true`, `daemon_pid=4452`, `restored.daemon_pid_reused=true`,
  `restored.matches_run1=true`, `run1.png` and `restored.png` at 1920x1200.
- **Windows suites.** `nexus-ipc`, `nexus-client`, `nexus-daemon --test daemon_client` (7/7) and
  `nexus-cli --test cli_daemon` (5/5) passed on the Windows bench.
- **Windows remote CLI at 0.1.159.** `status`, `new`, `capture`, `wait`, `run` and `split` against
  the WSL daemon all returned the expected remote endpoint and pane results; `split` with an
  explicit target created a second remote leaf and `wait` returned 0.
- **WSL/Linux suites.** `nexus-ipc`, `nexus-client`, `nexus-domain`, `nexus-daemon --test
  daemon_client` (7/7), `nexus-cli --test cli_daemon` (5/5) and `nexus-ui bootstrap` (6/6) passed
  at the same commit.
- **Remote measurements.** On the Windows client each stateless CLI invocation opens a tunnel:
  `status` 830 ms, `ls` 879 ms, `new` 858 ms, `capture` 845 ms. The GUI keeps one tunnel per host.
- **Cleanup.** The helper and user service were removed from the temporary real Linux server and
  the `prod-linux` host entry was deleted. The WSL helper remains installed for the bench tests.

## 16. Windows composer and block polish

Four Windows reports were reproduced or traced after the first merge:

1. **Trailing backslash false positive.** `PreparedCommand` treated the final `\` of a Windows
   path (`cd terminal_warp2\`) as a line continuation. The advisory is now emitted only on
   non-Windows hosts; the shell remains authoritative. The message was shortened to
   `trailing backslash`.
2. **Yellow diagnostics band.** Block diagnostics (unclosed quote, unbalanced brace, and the
   trailing backslash above) were rendered as a separate warning row under the command. That row
   shifted the terminal grid and made the first output row appear to flicker. Diagnostics now
   append compactly to the one-line status header (`cwd · duration · exit · ⚠ …`), and the
   separate row and its layout constant are gone.
3. **`cd ` turned red after the space.** PowerShell and cmd.exe had an empty builtin list, so a
   live prefix (`cd`) was green while typing and became `Missing` once a space followed. Both
   shells now expose their builtins and aliases (`cd`, `dir`, `echo`, `set`, …); the Windows
   regression test keeps `cd ` classified as `KnownBuiltin`.
4. **Empty console windows on host checks.** The GUI's remote transport spawned `ssh.exe` with a
   plain `Command`, which allocates a console window on Windows 11. The client and CLI now use
   `nexus_process::silent_command("ssh")`, matching the other background probes.
5. **Settings toggles flipped on navigation.** The toggle knob used `with_animation` keyed by the
   element id; remounting a settings page restarted the 160 ms slide from the off position even
   when the value was already on. The knob now renders at its final position immediately, so page
   navigation cannot animate a value change.

Verified on the Windows bench with the 0.1.159 build: the composer screenshot shows `cd ` green,
the block header carries no separate yellow row, the settings page renders with static toggles, and
the close/relaunch acceptance still reports `daemon_pid_reused=true` and `matches_run1=true`.

## 17. Packaging over a busy Windows stage

A release rerun on the Windows bench failed with `rm: cannot remove ... dist/Nexus Terminal:
Device or resource busy`. Two independent causes were found:

- the previously packaged `nexus-daemon.exe` was still running from `dist/Nexus Terminal`, and a
  running executable keeps its folder open;
- a terminal pane had `dist/Nexus Terminal` as its working directory, and Windows refuses to
  delete or rename a directory that is a process cwd.

`scripts/package-windows.sh` now stops only package-owned processes first: `stop_stage_processes`
enumerates `Win32_Process` through PowerShell, matches executables whose path starts with the stage
root, prints `[package] stopping <path> (<pid>)` and stops them. A daemon installed under
`%LOCALAPPDATA%\nexus\NexusTerminal` is outside the stage and is deliberately not touched.

`reset_stage` in `scripts/lib/package.sh` then tries three strategies in order: delete the folder,
rename it aside (and remove the old tree once the handle closes), or, when the folder itself is a
shell cwd, empty its children in place and reuse it. The last case logs
`[package] previous stage is a working directory; cleared it in place`.

Verified on the Windows bench: with a staged `nexus-daemon.exe` running, `windows-check.sh --mode
package` printed `[package] stopping ...dist/Nexus Terminal/nexus-daemon.exe` and replaced the
stage; `verify-package.py` reported 13 checks and the portable archive was created.
