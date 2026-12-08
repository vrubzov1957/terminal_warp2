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
- Transport is the user's system `ssh`:

  ```text
  ssh -T -o ServerAliveInterval=15 -o ServerAliveCountMax=3 user@host \
      '~/.local/bin/nexus-daemon stdio-bridge'
  ```

  `stdio-bridge` connects stdin/stdout to the remote Unix socket, starting the daemon if needed.
- The user's `~/.ssh/config`, agent, `ProxyJump` and keys are used unchanged; Nexus never parses or
  stores credentials.
- No TCP listener on the remote host; the socket is `0600`, same uid.

## 3. Install / update / trust

| Step | Behaviour |
|---|---|
| Detect | `nexus-daemon --version` over SSH; compare `protocol`/`product` |
| Install | Upload the signed static binary for `uname -m`/OS over the existing SFTP service; `chmod +x`; atomic replace |
| Service | Linux: `systemd --user` unit + `loginctl enable-linger` check; macOS remote: `launchd` agent (optional, source build) |
| Linger | If `Linger=no`, try `loginctl enable-linger $USER`; on failure show a yellow warning with the exact command |
| Update | Version handshake; a daemon with live sessions is not killed silently; offer “keep old daemon, start new sessions with new binary” |
| Uninstall | Palette/host action; refuses while sessions are live unless confirmed |
| Verify | SHA256 of the uploaded artifact, version output, socket round-trip |

- Static Linux builds: `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`, one file, no
  runtime dependencies (same policy as 146's Ghostty staging: checksum first).
- The remote architecture/OS is read from `uname -sm`; unsupported targets get the classic SSH tab.

## 4. Reconnect and traffic policy

### 4.1 Reconnect

- The SSH process is only the transport. On loss:
  1. mark the remote endpoint `Reconnecting` (non-blocking banner in the pane header);
  2. retry with backoff `1 s → 2 s → 5 s → 10 s`, capped, while the user keeps the session open;
  3. on success, `Hello` → `AttachPane` for visible panes; the daemon returns a fresh snapshot;
  4. sessions, tabs and scrollback on the daemon are untouched.
- Local input while disconnected is refused with a visible state, not queued indefinitely; the user
  can keep typing into the local composer draft, which is sent after reattach.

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

### Stage 1 — `stdio-bridge` and remote attach (no installer)

- Add `nexus-daemon stdio-bridge`; connect a local test client over `ssh localhost`.
- Prove attach, input, resize, reconnect and detach against a manually installed daemon.
- No UI changes; opt-in via an environment/host flag.

### Stage 2 — Host UI and install flow

- Two host actions; version check; install/update dialog; SFTP upload; service/linger handling.
- “Open as classic SSH tab instead” always available.
- Progress and errors are actionable (`loginctl` hint, unsupported arch, checksum).

### Stage 3 — Reconnect, traffic policy and sessions

- Backoff/reconnect banner; snapshot on reattach; metadata-only inactive sessions.
- Remote sessions appear in the 155 switcher with endpoint icons; project workspaces can target a
  remote root (later, read-only first).
- Per-leaf SSH status from 152 is reused for remote endpoints.

### Stage 4 — Packaging and verification

- Publish static daemon binaries per arch; checksum manifest; version compatibility table.
- ADR 0049: remote transport, install/trust, linger, update policy, traffic budget.
- Cross-OS matrix: macOS client → Linux x86_64/aarch64 server; Windows client → Linux server.

## 7. Acceptance checklist

- [ ] A remote session survives a forced SSH drop and reattaches with the same screen.
- [ ] Install/update over SFTP works with checksum verification; unsupported hosts fall back cleanly.
- [ ] `loginctl enable-linger` is verified and warned about; no silent loss after logout.
- [ ] Inactive remote sessions receive metadata only; scrollback pages load lazily.
- [ ] Classic SSH tabs remain untouched and available.
- [ ] Version mismatch never kills a daemon with live sessions.
- [ ] No TCP listener, no stored secrets; socket is owner-only.
- [ ] Budgets from 156 hold over a 50 ms RTT link (input echo p95 ≤ 80 ms, frame p95 ≤ 50 ms).
- [ ] Docs, ADR and release notes updated.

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
# remote daemon staging (Linux server)
cargo build --release -p nexus-daemon --target aarch64-unknown-linux-musl
scp target/.../nexus-daemon host:~/.local/bin/nexus-daemon

# end-to-end over ssh (local test host)
NEXUS_SESSION_BACKEND=daemon NEXUS_REMOTE_ENDPOINT=ssh://localhost \
  NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-157-remote --command 'sleep 60' --screenshot attached=6 --wait 4

# drop the transport, reattach
# (harness step to be added in 152/156: kill the ssh child, assert the banner and the snapshot)
```

## 10. Open questions

- Question: should the client reuse one `ssh` ControlMaster for the tunnel and SFTP? → yes for install
  speed, but the tunnel process must stay independent from SFTP transfers.
- Question: remote project workspaces in 157? → no; terminal sessions first, workspace files later.
- Question: Windows server support? → local daemon first (156); remote Windows is a later target.
