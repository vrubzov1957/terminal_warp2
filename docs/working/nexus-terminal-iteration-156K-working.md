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
- [ ] End-to-end CLI test from Windows to a Linux daemon over SSH.
- [ ] Measure tunnel setup, first attach, capture and wait latency.

### 4.2 CLI contract audit

- [ ] Confirm `--json`, exit codes 1/2/3/4, `NEXUS_PANE_KEY`/`NEXUS_SERVER`/`NEXUS_BIN_DIR`,
  `--submit`, `wait` child code and `events` NDJSON on all three hosts.
- [ ] Confirm `hosts add/list/remove/check` and `-S label`/`ssh://` resolve consistently.
- [ ] Record gaps against the Rex contract and fix only what blocks linear extension.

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

- [ ] macOS: full workspace tests, clippy, fmt, static validation, focused daemon/CLI/GUI checks.
- [ ] Windows: workspace check, daemon/CLI e2e, GUI close/reattach, remote CLI to Linux.
- [ ] Linux: the same suites under WSL.
- [ ] Merge `feature/156k-remote-parity` into `main` and push.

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
