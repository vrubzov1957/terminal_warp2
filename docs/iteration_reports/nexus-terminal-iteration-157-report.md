# Iteration 157 report: remote sessions over the user's SSH

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:** `docs/working/nexus-terminal-iteration-157-working.md`

## Status

**PARTIAL**

The remote transport, helper install, host inventory, remote CLI and the app's remote
session/add/restore/toast path are implemented and verified against a real Ubuntu host. A dropped
tunnel now retries three times and reattaches the same pane. A verified `aarch64` helper, remote
checksum enforcement, TLS, Windows server and the 50 ms RTT budget are not done; they are listed
below.

## What was done

1. **Research the Rex model and revise the transport** — **done**. Measured Rex 1.0.1 with
   `-v -v` and an Ubuntu 24.04 test host. The original `stdio-bridge` sketch was replaced with
   `ssh -L` to the remote Unix socket. Evidence: working doc §0, ADR-0051.
2. **Remote transport in `nexus-client`** — **done**. `SshEndpoint`, `SshTunnel`,
   `connect_remote`/`connect_endpoint`, host inventory and `check_hosts`; the tunnel process is
   owned by the client and killed on close. Evidence: `crates/nexus-client/src/remote.rs`,
   `crates/nexus-client/tests/remote_ssh.rs` (passed against `ssh://root@203.0.113.10`).
3. **Daemon support for remote clients** — **done**. `--print-endpoint` and
   `--print-endpoint-file`; `--idle-timeout 0` means never stop; an empty remote cwd starts in the
   daemon account's home. Evidence: `crates/nexus-daemon/src/main.rs`; `nexus -S nexus-remote status`
   reports `idle_timeout_secs: 0`.
4. **Static Linux helper build and install** — **done for x86_64**. `scripts/build-linux-helper.sh`
   uses `cargo zigbuild`/musl and writes `SHA256SUMS`; `nexus server install ssh://...` detects the
   arch, verifies the ELF machine, uploads the file, writes a `systemd --user` service and checks
   linger. Evidence: install JSON (`version 0.3.0`, `protocol 2`, `linger on`); 6.5 MB static ELF.
5. **Host inventory and CLI targeting** — **done**. `nexus hosts add|list|remove|check` and
   `--server`/`-S` accepting a label, `ssh://`, `unix://`, socket path or bare `user@host`.
   Evidence: `nexus hosts check` → `reachable`, `nexus 0.3.0`.
6. **Remote CLI operations** — **done**. `nexus -S nexus-remote status|ls|capture|send --submit|wait|
   events` works through the tunnel. Evidence: `send --submit 'echo remote-cli-ok'` followed by
   `capture` showed the command and output.
7. **GUI: remote host and sessions** — **done**. Session switcher shows `Remote` hosts and an
   inline add dialog (`ssh://me@host, user@host, or /sock`); selecting a host creates
   `SessionEndpoint::RemoteDaemon`, a remote pane and tab; splits inherit the backend; a dormant
   remote tab restores by `pane_key`; a closed remote tab reopens on its host instead of becoming a
   local shell. Evidence: visual runs `/tmp/nexus-visual-157d`, `-157e`, `-157f`, `-157g`, `-157j`.
8. **Failure toast with Retry** — **done**. Bottom-right rounded card, danger-tinted title,
   endpoint/detail, Retry and close; a failed remote attach never falls back to a local shell.
   Evidence: `/tmp/nexus-visual-157i`.
9. **Packaging and visual seed** — **done**. `package-macos.sh` copies
   `Resources/linux/<arch>/nexus-daemon`; `Makefile`/`Justfile` expose `linux-helper`;
   `visual_test.py --seed-remote-host` writes the isolated `hosts.json`.
10. **Automatic reconnect** — **done (bounded)**. A transport drop starts three attempts
    (immediate, 1 s, 3 s) on a worker thread. Each attempt validates/creates the host tunnel under
    a per-host connect lock, then reattaches the same `pane_key`; `session_epoch` prevents stale
    `ReaderClosed`/snapshot events from overwriting the new session. The UI shows one neutral
    bottom-right toast with `Attempt N of 3`, dismisses it on success and turns it danger-tinted
    with a pane-scoped `Retry` after the last failure. `ChildExited` never retries. ADR-0052.
11. **`aarch64` helper / remote checksum / TLS / Windows server** — **not done**. The build script
    accepts the target; the other items are deferred (working doc §3, ADR-0051).
12. **50 ms RTT budget** — **not measured**. The SSH tunnel adds latency and needs the 152/156
    measurement harness on a shaped link.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-client/src/remote.rs` | new | SSH tunnel, endpoint parser, host inventory, reachability checks. |
| `crates/nexus-client/src/lib.rs` | modified | Client can own an `Arc<SshTunnel>`; close kills the tunnel. |
| `crates/nexus-client/Cargo.toml` | modified | `uuid`; `tempfile` for tests. |
| `crates/nexus-client/tests/remote_ssh.rs` | new | Opt-in detach/reattach/capture e2e over SSH. |
| `crates/nexus-daemon/src/main.rs` | modified | `--print-endpoint`, marker file, `--idle-timeout 0`, remote home cwd. |
| `crates/nexus-cli/src/commands/hosts.rs` | new | Host list/add/remove/check. |
| `crates/nexus-cli/src/commands/server.rs` | modified | Remote install/uninstall, ELF/arch checks, systemd unit, linger. |
| `crates/nexus-cli/src/context.rs` | modified | `-S` label/endpoint resolution and remote connect errors. |
| `crates/nexus-cli/src/main.rs` | modified | `hosts` and `server install|uninstall`; `-S` short flag. |
| `crates/nexus-cli/src/commands/mod.rs` | modified | Hosts module registration. |
| `crates/nexus-ui/src/services.rs` | modified | `Remote { host_id, client }` backend, host store, per-host client cache/connect lock, `AppToast` channel. |
| `crates/nexus-ui/src/pane.rs` | modified | Per-pane backend, remote constructors, no local fallback, backend-aware splits, three-attempt reconnect, `session_epoch`. |
| `crates/nexus-ui/src/workspace.rs` | modified | Remote switcher/add form/connect/restore/reopen, keyed neutral/danger toasts and pane-scoped Retry. |
| `crates/nexus-ui/src/actions.rs` | modified | `open-session-switcher` dispatchable by the visual harness. |
| `scripts/build-linux-helper.sh` | new | Static musl helper per arch + SHA256SUMS. |
| `scripts/package-macos.sh` | modified | Bundles `Resources/linux/<arch>/nexus-daemon`. |
| `scripts/visual_test.py` | modified | `--seed-remote-host`. |
| `Makefile`, `Justfile` | modified | `linux-helper` target. |
| `CHANGELOG.md` | modified | 157 entry and deferred items. |
| `docs/adr/0051-remote-daemon-ssh-socket-forward.md` | new | Transport/install/scope decision. |
| `docs/adr/0052-remote-reconnect-and-toast-surface.md` | new | Bounded reconnect, epoch/reattach, workspace-owned alert. |
| `docs/working/nexus-terminal-iteration-157-working.md` | modified | Research findings, revised stages, implementation log, evidence. |
| `docs/working/nexus-terminal-roadmap-152-158.md` | modified | 157 is partial/in progress. |

## Key decisions

- **`ssh -L` to the remote Unix socket, not a custom stdio bridge** — ADR-0051. The existing
  `nexus-ipc` client works unchanged, several local clients can share the forward, and failures are
  visible before the handshake.
- **Copy a static musl helper, not an APT repository/socket activation** — ADR-0051. No root, no
  package key and no new repository; a user service with `--idle-timeout 0` is enough for Linux.
- **Host inventory is a shared file contract** — ADR-0051. `hosts.json` is used by both the CLI and
  the GUI, and `--server`/`-S` accepts labels and raw endpoints.
- **A remote failure is never a local fallback** — ADR-0051. Silent fallback would execute user
  commands on the wrong machine; the pane shows a toast with Retry instead.
- **Remote layout mutation stays 156C** — ADR-0050. 157 only creates one remote session/tab via the
  existing pane API; `nexus new/run/split` is still the daemon-owned-layout iteration.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/build-linux-helper.sh` (via `cargo zigbuild`) | passed | 6.5 MB static `x86_64-unknown-linux-musl` ELF. |
| `target/debug/nexus server install ssh://root@203.0.113.10 --label nexus-remote --json` | passed | Installed helper, service and linger; `protocol 2`, `version 0.3.0`. |
| `target/debug/nexus hosts check` | passed | `nexus-remote reachable`, `nexus 0.3.0`. |
| `target/debug/nexus -S nexus-remote status --json` | passed | `idle_timeout_secs: 0`, `protocol 2`. |
| `target/debug/nexus -S ssh://root@203.0.113.10 ls --json` | passed | Raw endpoint path works. |
| `target/debug/nexus -S nexus-remote send --submit ... && capture` | passed | `remote-cli-ok` echoed on the remote screen. |
| `NEXUS_REMOTE_TEST_ENDPOINT=ssh://root@203.0.113.10 cargo test -p nexus-client --test remote_ssh -- --nocapture` | passed | 1 test: detach, reconnect, `reused`, capture. |
| `cargo clippy -p nexus-client -p nexus-cli -p nexus-ui -p nexus-app --all-targets -- -D warnings` | passed | No warnings. |
| `cargo test -p nexus-client -p nexus-cli -p nexus-daemon` | passed | 29 tests across 6 binaries. |
| `cargo test --workspace` | passed | 849 tests / 76 suites, 0 failed. |
| `scripts/static-validate.py` | passed | Static contract checks. |
| `scripts/visual-test.sh ... --relaunch` | passed | Remote session/tab restored after relaunch; same remote pane reused (pane count grew by one for run 1 only). |
| `scripts/visual-test.sh ... 'offline=ssh://root@127.0.0.1:1'` | passed (expected failure) | Danger toast with Retry and close. |
| Kill the forward once after attach (`/tmp/nexus-visual-157p`) | passed | Neutral bottom-right `Reconnecting… Attempt 1 of 3`; fresh tunnel; third attach reuses the same remote session id; toast disappears. |
| Kill every forward for the retry window (`/tmp/nexus-visual-157q`) | passed (expected failure) | Three attempts exhausted; danger toast `Couldn't reconnect` with error, Retry and close. |
| 50 ms RTT remote budget | not run | Needs a shaped link and the 152/156 harness. |

**Pre-existing errors:** none found in the tested crates on the base commit.

**Fixed errors and their regression tests:**
- A bare `user@host` was rejected by `SshEndpoint::parse` — test
  `remote::tests::ssh_endpoint_accepts_bare_host_and_user_like_the_add_dialog`.
- A remote attach failure could have fallen back to a local shell — the code now returns an error
  for `SessionBackend::Remote`; covered by the GUI remote flow and the opt-in remote e2e.
- A closed remote tab would have reopened as a local tab — `ClosedTabKind::Remote` reattaches on the
  host; verified by code review and the restore path, not yet by a dedicated UI test.

## Commands

```bash
# build the Linux helper
scripts/build-linux-helper.sh

# install over ssh
target/debug/nexus server install ssh://root@203.0.113.10 --label nexus-remote --json

# host inventory and remote CLI
target/debug/nexus hosts list
target/debug/nexus hosts check
target/debug/nexus -S nexus-remote status --json
target/debug/nexus -S nexus-remote capture -p PANE_KEY --trim

# remote pane lifecycle test
NEXUS_REMOTE_TEST_ENDPOINT=ssh://root@203.0.113.10 \
  cargo test -p nexus-client --test remote_ssh -- --nocapture

# GUI visual run
scripts/visual-test.sh --out /tmp/nexus-visual-157 \
  --seed-ssh ~/.ssh --seed-remote-host 'nexus-remote=ssh://root@203.0.113.10' \
  --input click:85,32 --input click:120,178 --wait 16 --relaunch --relaunch-wait 14
```

**Manual verification:**
1. Run `nexus server install ssh://user@host --label studio`.
2. Run `nexus -S studio status` and `nexus -S studio capture`; both should answer without the GUI.
3. Open the app, click the session pill, click the remote host row.
4. A session named after the host should open a tab whose shell runs on the remote machine
   (`hostname` should print the remote host).
5. Quit and relaunch the app; the remote tab should restore and reattach the same pane.
6. Point a host at an unreachable endpoint; the app should show the danger toast with Retry, not a
   local shell.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Indefinite reconnect/jitter | Bounded at three attempts; Retry is explicit | ADR-0052, working doc §11 |
| `aarch64` helper verification | Target not installed/built here | `scripts/build-linux-helper.sh` accepts it; not run |
| Remote checksum after upload | Not enforced; local ELF/machine check only | `commands/server.rs` `is_linux_elf` |
| TLS/`https://` | No listener/certificate policy in 157 | ADR-0051, add-dialog error |
| Windows server | Deferred platform follow-up | working doc §3 |
| 50 ms RTT budget | Needs a shaped-link harness | working doc §9 |
| Remote layout (`new/run/split` on a remote host) | Owned by 156C | ADR-0050 |
| GUI automated test for closing/reopening a remote tab | No dedicated harness action yet | manual/code path only |

## Notes for the next iteration

- Cache the remote endpoint path (`nexus-daemon --print-endpoint`) per host so a retry skips the
  extra ssh probe; reconnect currently spends ~2 s rediscovering a path that rarely changes.
- Consider jitter if the policy ever becomes longer-lived; today the bounded three attempts keep
  the risk negligible.
- Measure remote input/frame latency on a shaped 50 ms link before adding compression or batching.
  The 156 protocol already sends frames only to attached panes.
- Decide whether the host inventory should move to the 156C daemon-owned state or stay a
  client-side address book. For now it is a small file shared by CLI and GUI.
- When 156C lands, remote sessions should use the same daemon-owned layout model; do not add a
  second layout writer for remote tabs.
- Consider a remote `nexus-daemon --print-endpoint` compatibility fallback for older helpers
  (currently a missing flag is reported as a missing/unsupported helper).
