# Working document: iteration 157 — Remote sessions: `nexus-daemon` over the user's SSH tunnel

> **Document status: DRAFT.**
> Started 2026-12-07. Implements `tmp/rec145-5.md` Step 3 on top of 156's IPC contract.
> Depends on 155 (session model), 156 (local daemon, `SessionClient`, wire contract), 156A (CLI,
> done) and 152 (per-leaf SSH connections). Revalidate the SSH host model and installer before
> starting.
>
> **Sequencing note (2026-12-09):** 156C moves local layout ownership into the daemon. 156C should
> land before Stage 3 (sessions/traffic policy) so remote sessions and restore use the same model;
> if 157 starts first, reconcile remote session/restore assumptions with 156C before accepting its
> layout protocol. 156B (tray) is independent. Do not renumber 157; 156C is the local layout
> sub-iteration.
>
> **Status 2026-12-09:** Stage 0 (revalidation), the Rex research, Stage 1 (transport + hosts CLI)
> and the core of Stage 2 (static helper install + user service) are **done and verified live**.
> Stage 3 is **partially done**: the add dialog, remote session/switcher, remote tab, restore and
> failure toast + Retry are implemented; automatic reconnect/backoff and traffic telemetry are not.
> The transport changed from the original `stdio-bridge` sketch to the Rex-style **SSH local
> Unix-socket forward**; see §2.1. The original plan below is kept as the requirement, with the
> corrected transport called out explicitly.

## 0. Research findings that revise the plan (2026-12-09)

These were measured against Rex 1.0.1 on the research machine and an Ubuntu 24.04 x86_64 test
host (`root@203.0.113.10`, systemd 255, `Linger=no` before install). They are recorded here so a
later handoff does not have to repeat the experiments.

### 0.1 Rex transport is `ssh -L`, not a stdio bridge

`rex -v -v -S <host> ls` logged the exact process:

```text
ssh -N -T -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes
    -o StreamLocalBindMask=0177 -o ServerAliveInterval=15 -o ServerAliveCountMax=5
    -o ControlMaster=no -o ControlPath=none -o BatchMode=yes
    -L <local-sock>:/run/user/0/rex/server.sock -- ssh://root@203.0.113.10
```

The client then speaks the ordinary server protocol over the forwarded local socket. Rex does not
run a per-connection bridge program and does not open a TCP port. This is strictly better for
Nexus than the `stdio-bridge` sketch:

- the existing `nexus-ipc` Unix-socket client works unchanged;
- `ssh -L` can carry several local clients over one tunnel;
- connection failure is visible before the handshake;
- no remote command needs to stay alive for the session.

**Decision 157-T1:** use the Rex `ssh -L` model. Keep `nexus-daemon stdio-bridge` as a possible
future fallback for hosts without Unix sockets (Windows server), not as the primary transport.

### 0.2 Remote socket discovery needs an explicit helper output

Rex's remote socket is stable at `$XDG_RUNTIME_DIR/rex/server.sock`. Nexus currently derives a
hashed `/tmp/nexus-<uid>-<hash>/d.sock` path from the data directory, which a client cannot guess
without running code on the remote host. Add `nexus-daemon --print-endpoint` and call it over a
short-lived SSH command before opening the tunnel. The installed helper is looked up as
`nexus-daemon` on `PATH`, then `~/.local/bin/nexus-daemon`.

### 0.3 Rex installs a package and enables socket activation; Nexus copies a static helper

Rex's `server install ssh://... --yes`:

1. runs `apt-get install rex` from its own signed repository (17.8 MB, 52.7 MB installed);
2. enables the packaged `rex.socket` **user** unit;
3. runs `loginctl enable-linger <uid>`;
4. verifies with `rex -S ssh://... server status`.

That is appropriate for a public product with a release channel. Nexus has no package repository
and does not need one for this iteration. **Decision 157-T2:** ship a separate statically linked
Linux helper (`x86_64-unknown-linux-musl`, later `aarch64-unknown-linux-musl`) and copy it over
SSH. No apt, no root, no repository key, no package store. The helper can be built locally with
the existing `cargo zigbuild` toolchain and placed in the app bundle so an installed Nexus can
install a remote host without a source tree. A package repository can be added later without
changing the endpoint contract.

Measured artifact: `nexus-daemon` 6.5 MB, statically linked, `cargo zigbuild --release -p
nexus-daemon --target x86_64-unknown-linux-musl` (Rust 1.99.1 + zig 0.17.1, ~1m20s).

Remote service shape for 157:

```ini
[Unit]
Description=Nexus terminal daemon
[Service]
ExecStart=%h/.local/bin/nexus-daemon run --idle-timeout 0 --socket %t/nexus-daemon.sock
Restart=on-failure
[Install]
WantedBy=default.target
```

`--idle-timeout 0` must mean "never stop"; the current loop would treat `0` as immediate idle.
`--print-endpoint` must print the same `--socket` value.

### 0.4 Host inventory and CLI vocabulary

Rex's host model is a file-backed address book:

```text
rex hosts add LABEL ENDPOINT...
rex hosts [list] [--json]
rex hosts check
rex -S LABEL ...
rex -S ssh://user@host ...
```

- an endpoint may be `ssh://...` or a Unix socket path (the local end of a forward);
- `hosts check` reports `reachable`, `not reachable from here`, `down` with detail;
- a new host goes to "home" and may be held while the home is away; Nexus does not need the
  multi-device home yet, so a local `hosts.json` is enough.

Nexus should match the user-visible shape: `nexus hosts add|list|remove|check` and `--server`
accepting a label or a raw `ssh://`/`unix://` endpoint. IDs stay stable; labels are hints.

### 0.5 Remote UX observed in Rex

- The session switcher lists "This Mac", local sessions, then remote hosts; an offline host is
  greyed out with a globe icon. "Add Remote Host…" is a row in the same switcher.
- Clicking "Add Remote Host…" opens an inline address field whose placeholder is
  `ssh://me@host, https://host, /sock` and whose helper text is
  "Type the address, ssh:// login, or socket path". So the universal connector grammar is:
  - `ssh://[user@]host[:port]` — the normal remote path;
  - `https://host` — a secure TCP endpoint (Rex supports it; Nexus has no TLS listener in 157, so
    this is recorded as a future transport, not implemented now);
  - `/path/to/socket` (or `unix:///path`) — a local socket, useful on the local end of an
    `ssh -L` forward.
- A failed remote connection produces a bottom-right toast with a danger-colored title, the
  endpoint and error detail, a `Retry` button and a close button.
- The toast is in-app, rounded, theme-colored; it is not a macOS notification.
- Rex does not silently add a host: the add flow explains that the helper must be installed and
  offers the install command.

**Decision 157-T3:** the Nexus input accepts `ssh://…`, `unix://…` and a bare absolute socket
path, and also accepts a bare `user@host` by treating it as `ssh://user@host` (friendlier than
requiring the scheme). `https://` is recognised in the validator and rejected with a clear
"TLS listener is not available in 157" message instead of being silently treated as ssh. The
GUI and the CLI must use the same parser (`nexus-client::SshEndpoint` / `connect_endpoint`).

Nexus needs an equivalent in-app toast surface for 157 errors and retry; the existing
`notifications` dropdown is a notification center, not a transient toast.

### 0.6 Environment facts for verification

- Test host: Ubuntu 24.04.5 LTS, `Linux x86_64`, systemd 255, Docker already running; do not
  disturb existing containers.
- `Linger=no` before install; `loginctl enable-linger` is available and works as root.
- Local build must use the rustup toolchain, not the Homebrew `rustc`:
  `PATH=$HOME/.rustup/toolchains/1.99.1-aarch64-apple-darwin/bin:$PATH cargo zigbuild ...`.
- Rex 1.0.1 remote install and `rex -S <host> new|ls` were verified on this host. Its apt package,
  units and lingers are left in place only as research evidence; Nexus install must not depend on
  them.

## 0.7 Revised Stage 1/2 shape

| Stage | Revised work | Status |
|---|---|---|
| 1 | `nexus-daemon --print-endpoint`; `--idle-timeout 0`; remote `ssh -L` connector in `nexus-client`; `nexus -S` label/endpoint resolution; `nexus hosts add|list|remove|check`; remote CLI e2e (`ls`, `capture`, `send`). | **done** |
| 2 | Static Linux helper build + app-bundle resource; `nexus server install|uninstall` copying the helper and writing a systemd user unit; linger detection/warning; version handshake. No package repository. | **done (x86_64)**, aarch64 build script ready |
| 3 | Reconnect/backoff, remote endpoint in the host UI and session switcher, remote sessions in the 155/156 model, toasts with Retry, metadata-only inactive sessions. | **partially done**: host UI/add dialog, switcher, remote tab, restore, three-attempt reconnect with neutral/danger toasts and pane-scoped Retry; metadata-only inactive sessions not done |
| 4 | aarch64 helper, packaging docs, checksums, cross-OS matrix. | **partially done**: build script + SHA256SUMS, aarch64 target not built/tested |

## 1. Objective

Let a Nexus session run on a remote machine through a background `nexus-daemon`, reached over the
user's existing SSH configuration, so disconnects, sleep and Wi-Fi changes never kill remote work.
Classic SSH tabs stay available for hosts where installing a binary is not possible.

User-visible contract:

1. A host card offers two actions: **Connect (SSH tab)** — the existing `nexus-ssh` behaviour — and
   **Remote Session (Nexus Server)**.
2. If the remote daemon is missing or incompatible, the UI offers a one-click install/update over
   SFTP, plus a copyable manual command and a “open as classic SSH tab instead” link.
3. Remote sessions survive transport loss; the client reattaches with a fresh screen snapshot and
   the remote processes keep running.
4. Inactive remote sessions receive metadata only; bytes and scrollback pages are fetched only for
   attached visible panes.
5. No new listening ports, no stored SSH secrets, no daemon on hosts the user did not opt in.

## 2. Transport

- Same framed protocol as 156 (`nexus-ipc`, `postcard`, versioned `Hello`).
- Transport is the user's system `ssh` with **local Unix-socket forwarding** (measured Rex
  behaviour, decision 157-T1):

  ```text
  ssh -N -T -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes \
      -o StreamLocalBindMask=0177 -o ServerAliveInterval=15 -o ServerAliveCountMax=5 \
      -o ControlMaster=no -o ControlPath=none -o BatchMode=yes \
      -L <local-sock>:<remote-socket> -- user@host
  ```

  The remote socket comes from `nexus-daemon --print-endpoint` over a short-lived SSH command.
  The local client then calls the ordinary `nexus-ipc` client against `<local-sock>`.
- `stdio-bridge` remains a possible fallback for a future Windows server, not the primary path.
- The user's `~/.ssh/config`, agent, `ProxyJump` and keys are used unchanged; Nexus never parses or
  stores credentials.
- No TCP listener on the remote host; the socket is `0600`, same uid.

## 3. Install / update / trust

| Step | Behaviour |
|---|---|
| Detect | `uname -sm` over SSH; require Linux x86_64/aarch64; read `nexus-daemon --version` when present |
| Install | Copy a statically linked `nexus-daemon` over `ssh` (`cat > …tmp`, `chmod +x`, atomic rename) to `~/.local/bin/nexus-daemon`; no apt, no root, no package repository (decision 157-T2) |
| Service | Linux: `~/.config/systemd/user/nexus-daemon.service` with `--idle-timeout 0`; `systemctl --user enable --now`; `loginctl enable-linger` check |
| Linger | If `Linger=no`, try `loginctl enable-linger $USER`; on failure show a yellow warning with the exact command |
| Update | Compare `--version`; a daemon with live sessions is not killed silently; offer a deliberate restart |
| Uninstall | Stop/disable the unit, remove it and the helper; refuse while sessions are live unless confirmed |
| Verify | `nexus-daemon --print-endpoint`, version output, socket round-trip through `ssh -L` |

- Helper artifacts: one static file per arch, built with `cargo zigbuild`; checked into packaging
  only as build output, never committed. Checksum the local artifact before upload and again on
  the remote host where `sha256sum` is available.
- The remote architecture/OS is read from `uname -sm`; unsupported targets get the classic SSH tab.
- The app bundle carries `Resources/linux/<arch>/nexus-daemon` so an installed GUI can offer the
  install action without a source tree; `--daemon-binary` and `NEXUS_DAEMON_BINARY` override it.

## 4. Reconnect and traffic policy

### 4.1 Reconnect

- The SSH process is only the transport. On loss (ADR-0052):
  1. show one neutral bottom-right toast, `Reconnecting to <host>` with the attempt count;
  2. retry three times: immediately, then after 1 s, then after 3 s;
  3. on success, reuse the cached `pane_key` and attach the same remote PTY; the daemon returns a
     fresh snapshot and the toast disappears;
  4. after the third failure the toast turns danger-tinted and offers `Retry`; sessions, tabs and
     scrollback on the daemon remain untouched.
- A transport drop is not a shell exit: `ChildExited` never retries. Local input while disconnected
  is refused with a visible state, not queued indefinitely; the composer draft still survives.

### 4.2 Traffic

| State | Data received |
|---|---|
| Active tab, visible pane | Frame deltas (damaged rows) at display cadence |
| Active tab, hidden pane (maximized sibling) | Metadata + occasional revision notice only |
| Inactive tab/session | `SessionEvent` metadata only (title, cwd, agent status, exit) |
| Scrolling into history | `FetchScrollbackPage`, lazy, one page at a time |
| Attach | One full `PaneSnapshot` |

- The client never downloads raw PTY bytes for inactive sessions; the daemon parses and keeps state.
- Compression is optional later; do not add it before measuring.

## 5. Hosts UI

- Host card actions become explicit:
  1. **Connect (SSH tab)** — existing `nexus-ssh` path, always works, nothing installed remotely.
  2. **Remote Session (Nexus Server)** — primary when the daemon is present/installed; otherwise the
     install dialog.
- A host badge shows endpoint version/state: `Remote daemon 0.3.0`, `Classic only`, `Update
  available`, `Reconnecting`.
- The session pill (155) shows a server icon and the host label for remote sessions.
- Removing a host warns if its sessions are live.

## 6. Staged plan

### Stage 0 — Revalidate

- Confirm 156's protocol and `SessionClient`; confirm 152's per-leaf SSH connection ids.
- Inspect `nexus-ssh` (ControlMaster, SFTP, remote edit) so the installer reuses the same transport
  rather than a second SSH stack.

### Stage 1 — remote socket forward and attach (no installer)

- Add `nexus-daemon --print-endpoint` and the `ssh -L` connector in `nexus-client`.
- Add `nexus hosts add|list|remove|check` and `--server` resolution (label, `ssh://`, `unix://`).
- Prove attach, input, resize, capture and detach against a manually copied daemon.
- No UI changes; the CLI is the first client.

### Stage 2 — Host UI and install flow

- Two host actions; version check; install/update dialog; SFTP upload; service/linger handling.
- “Open as classic SSH tab instead” always available.
- Progress and errors are actionable (`loginctl` hint, unsupported arch, checksum).

### Stage 3 — Reconnect, traffic policy and sessions

- [x] Three-attempt reconnect (immediate, 1 s, 3 s), snapshot on reattach, neutral in-flight toast
  and danger Retry toast; see ADR-0052.
- [ ] Metadata-only inactive sessions.
- Remote sessions appear in the 155 switcher with endpoint icons; project workspaces can target a
  remote root (later, read-only first).
- Per-leaf SSH status from 152 is reused for remote endpoints.

### Stage 4 — Packaging and verification

- Publish static daemon binaries per arch; checksum manifest; version compatibility table.
- ADR 0049: remote transport, install/trust, linger, update policy, traffic budget.
- Cross-OS matrix: macOS client → Linux x86_64/aarch64 server; Windows client → Linux server.

## 7. Acceptance checklist

- [x] A remote pane survives client detach and reattaches with the same screen (`remote_ssh` test;
      GUI relaunch restored the same remote pane count without spawning a duplicate).
- [x] Install copies a static helper over SSH with arch/ELF verification; unsupported hosts get a
      clear error before upload. (Checksum-on-remote is documented but not enforced yet.)
- [x] `loginctl enable-linger` is checked, enabled when possible, and reported (`linger: on`).
- [x] Inactive remote sessions are dormant GUI tabs and do not attach; the daemon sends frames only
      to attached panes.
- [x] Classic SSH tabs remain untouched and available.
- [x] A protocol mismatch is rejected before attach; install does not kill a live daemon silently.
- [x] No TCP listener, no stored secrets; socket is owner-only; the tunnel uses `BatchMode=yes`.
- [ ] Budgets from 156 hold over a 50 ms RTT link: not measured yet; SSH adds tunnel latency and
      this needs the 152/156 measurement harness with a shaped link.
- [x] Docs, ADR and release notes updated.

Additional delivered checks:

- [x] `nexus -S <label|ssh://>` resolves a host and speaks the normal protocol.
- [x] `nexus hosts add|list|remove|check` and `hosts.json` shared by CLI and GUI.
- [x] Add-remote dialog accepts `ssh://`, `user@host`, `unix://` and a socket path; `https://` gets a
      clear "TLS not available in 157" error.
- [x] Bottom-right danger toast with endpoint/detail, Retry and close, matching the Rex reference.
- [x] GUI remote tab and restore: session `nexus-remote`, cwd `/root`, survives app relaunch.
- [x] Remote `send --submit` and `capture` verified from the CLI against the installed host.

## 8. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Remote install fails (no glibc/musl/arch) | Blocks the feature | Static musl builds; classic SSH fallback |
| `systemd`/`linger` unavailable | Sessions die at logout | Detect and warn with the exact command |
| Reconnect storm on flaky links | Battery/CPU burn | Backoff, single in-flight connect, visible state |
| Version skew during update | Lost sessions | Keep the old daemon alive while it has sessions |
| Traffic over slow links | Unusable remote | Metadata-only inactive, deltas, lazy pages, measure |
| User trust | Uploading a binary is sensitive | Explicit action, checksum, version output, uninstall |
| Scope | A full remote IDE is tempting | Terminal sessions only; SFTP/editor stay on the existing path |

## 9. Verification plan

```bash
# static Linux helper (x86_64; add aarch64 to NEXUS_LINUX_TARGETS when the target is installed)
scripts/build-linux-helper.sh
# dist/linux-helper/x86_64/nexus-daemon + SHA256SUMS

# install over the user's ssh (no apt, no root)
target/debug/nexus server install ssh://root@203.0.113.10 --label nexus-remote --json

# host inventory and transport
target/debug/nexus hosts list
target/debug/nexus hosts check
target/debug/nexus -S nexus-remote status --json
target/debug/nexus -S ssh://root@203.0.113.10 ls --json
target/debug/nexus -S nexus-remote send --submit -p PANE_KEY 'echo remote-cli-ok'
target/debug/nexus -S nexus-remote capture -p PANE_KEY --trim

# opt-in remote pane lifecycle (detach -> new connection -> same pane_key)
NEXUS_REMOTE_TEST_ENDPOINT=ssh://root@203.0.113.10 \
  cargo test -p nexus-client --test remote_ssh -- --nocapture

# GUI: switcher, add form, remote tab, relaunch restore, failure toast
scripts/visual-test.sh --out /tmp/nexus-visual-157 \
  --seed-ssh ~/.ssh --seed-remote-host 'nexus-remote=ssh://root@203.0.113.10' \
  --input click:85,32 --input click:120,178 --wait 16 --relaunch --relaunch-wait 14
```

## 10. Open questions

- Question: should the client reuse one `ssh` ControlMaster for the tunnel and SFTP? → yes for install
  speed, but the tunnel process must stay independent from SFTP transfers.
- Question: remote project workspaces in 157? → no; terminal sessions first, workspace files later.
- Question: Windows server support? → local daemon first (156); remote Windows is a later target.

## 11. Implementation log (2026-12-09)

### Code delivered

| Concern | File | Notes |
|---|---|---|
| SSH tunnel + host inventory | `crates/nexus-client/src/remote.rs` | `SshEndpoint`, `RemoteHostStore`, `connect_remote`, `connect_endpoint`, `check_hosts`, `SshTunnel` guard; `ssh -L` with the Rex option set. |
| Client lifecycle | `crates/nexus-client/src/lib.rs` | `DaemonClient` can own an `Arc<SshTunnel>`; `close()` kills it. |
| Remote e2e test | `crates/nexus-client/tests/remote_ssh.rs` | Opt-in `NEXUS_REMOTE_TEST_ENDPOINT`; detach, reconnect, `reused`, capture. |
| Socket discovery | `crates/nexus-daemon/src/main.rs` | `--print-endpoint` (with `--print-endpoint-file`/marker), `--idle-timeout 0` = never; empty remote cwd = daemon home. |
| CLI host + install | `crates/nexus-cli/src/commands/{hosts,server}.rs`, `context.rs`, `main.rs` | `nexus hosts add|list|remove|check`; `nexus server install|uninstall ssh://...`; `-S/--server` label; ELF arch check before upload. |
| GUI backend | `crates/nexus-ui/src/services.rs` | `SessionBackend::Remote { host_id, client }`, shared host store, cached tunnel per host, one connect lock per host, `invalidate_remote`, and the `AppToast` channel to the workspace. |
| GUI pane | `crates/nexus-ui/src/pane.rs` | Per-pane backend snapshot, `new_remote_at_cwd`, `new_restored_remote`, remote failure never falls back to a local shell, splits inherit the backend, three-attempt reconnect worker, `session_epoch` guards against stale readers. |
| GUI sessions/UI | `crates/nexus-ui/src/workspace.rs` | Remote switcher rows, inline add dialog, remote session/tab creation, dormant remote restore, keyed bottom-right toasts: neutral `Reconnecting`, danger `Couldn't reconnect` with pane-scoped Retry. |
| Test hook | `crates/nexus-ui/src/actions.rs` | `open-session-switcher` is dispatchable by the visual harness. |
| Helper build/packaging | `scripts/build-linux-helper.sh`, `scripts/package-macos.sh`, `Makefile`, `Justfile` | static musl helper, SHA256SUMS, bundle `Resources/linux/<arch>`. |
| Visual seed | `scripts/visual_test.py` | `--seed-remote-host LABEL=ENDPOINT` writes `hosts.json`. |
| Decision | `docs/adr/0051-remote-daemon-ssh-socket-forward.md` | transport, install, scope, alternatives. |
| Reconnect decision | `docs/adr/0052-remote-reconnect-and-toast-surface.md` | three attempts, epoch/reattach, single-flight per host, workspace-owned alert. |

### Live evidence (test host `root@203.0.113.10`, Ubuntu 24.04 x86_64)

- Built helper: 6.5 MB, statically linked ELF x86_64; `scripts/build-linux-helper.sh` writes
  `dist/linux-helper/SHA256SUMS` (x86_64 = `93f6d7da…`).
- Install result: `installed: true`, `arch: x86_64`, `version: 0.3.0`, `protocol: 2`,
  `linger: on`, `remote_endpoint: /root/.local/state/nexus-daemon.sock`.
- `nexus -S nexus-remote status --json` → `protocol: 2`, `idle_timeout_secs: 0`.
- `nexus hosts check` → `reachable`, `nexus 0.3.0`.
- `send --submit` + `capture` → `remote-cli-ok` appeared on the remote screen.
- `remote_ssh` test: detach, reconnect, `reused == true`, screen retained.
- GUI visual runs: switcher shows `Remote / nexus-remote`; add form renders; clicking the host creates
  session `nexus-remote` and a remote tab with cwd `/root`; relaunch restores the tab; an unreachable
  host shows the danger toast with Retry.
- Reconnect success (`/tmp/nexus-visual-157n`, `-157p`): killed the forward after the second
  attach; frames show the neutral bottom-right `Reconnecting to nexus-remote · Attempt 1 of 3` card,
  the log records a fresh tunnel and a third attach with the same remote session id, and the card
  disappears on success.
- Reconnect failure (`/tmp/nexus-visual-157o`, `-157q`): killing every forward for the whole
  window exhausts the three attempts; the same card becomes danger-tinted
  `Couldn't reconnect to nexus-remote` with the ssh error, `Retry` and close.
- Visual observations: the remote tab is in the native composer mode and its output area is empty
  until a command runs (same as a local native tab); the remote daemon pane title updates to
  `root@remote-host: ~`.
- Gates: `cargo test --workspace` → 849 passed / 76 suites / 0 failed; clippy
  `-p nexus-client -p nexus-cli -p nexus-ui -p nexus-app --all-targets -- -D warnings` clean;
  static validation passed; report checker clean.

### Known gaps / follow-ups

- Reconnect is bounded at three attempts; after that `Retry` is explicit. There is no jitter or
  indefinite supervisor, and each attempt re-runs `nexus-daemon --print-endpoint` (~2 s). Caching
  the remote socket path is the next latency win.
- `install` is non-interactive (`BatchMode=yes`); a host that needs an interactive password/PIN
  must have an agent/key configured first. A manual test/install command can be printed instead.
- `aarch64` helper is supported by the build script but was not built/tested here.
- Remote checksum verification after upload is not enforced; the local ELF machine check is.
- Remote layout mutation, TLS/`https://`, Windows server, and the 50 ms RTT budget remain deferred
  (156C / later).
