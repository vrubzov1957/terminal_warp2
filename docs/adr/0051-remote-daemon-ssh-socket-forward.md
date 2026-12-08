# ADR-0051: Remote daemon uses the user's `ssh -L` socket forward and a copied static helper

**Status:** accepted
**Date:** 2026-12-09
**Iteration:** 157
**Working document:** `docs/working/nexus-terminal-iteration-157-working.md`
**Research:** `tmp/REX_CLI_RESEARCH.md`, Rex 1.0.1 experiments (2026-12-09)

## Context

157 must let a Nexus session run on a remote machine, survive a dropped client, and be reachable
from the same CLI and GUI as a local session. The first draft proposed a custom
`nexus-daemon stdio-bridge` and an SFTP upload of a signed binary. Research on Rex 1.0.1 showed a
simpler and more robust transport, and the user asked for the Rex architecture rather than a
bespoke one.

Measured Rex behaviour (`rex -v -v -S <host> ls`):

```text
ssh -N -T -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes
    -o StreamLocalBindMask=0177 -o ServerAliveInterval=15 -o ServerAliveCountMax=5
    -o ControlMaster=no -o ControlPath=none -o BatchMode=yes
    -L <local-sock>:/run/user/<uid>/rex/server.sock -- ssh://user@host
```

The client then speaks the ordinary protocol over the forwarded local Unix socket. Rex installs an
APT package, enables a systemd **user socket** unit and `loginctl enable-linger`, and verifies the
tunnel with `server status`.

Nexus has no package repository, no TLS listener, and no Windows server in this iteration. It also
has a hashed data-directory socket path that a client cannot guess.

## Decision

1. **Transport.** Use the system `ssh` with local Unix-socket forwarding
   (`ssh -N -T ... -L <local>:<remote> -- destination`). Keep `nexus-ipc` unchanged: the same
   protocol runs over the local socket. `stdio-bridge` remains a possible later fallback for a
   Windows server, not the primary path.
2. **Socket discovery.** Add `nexus-daemon --print-endpoint`. The installer records the unit's
   stable socket in `~/.config/nexus/remote-endpoint`; the helper prints it. The tunnel code never
   guesses a hashed path.
3. **Install.** Build one statically linked Linux helper per architecture with
   `cargo zigbuild` (`x86_64-unknown-linux-musl`, then `aarch64`). `nexus server install ssh://...`
   copies that file over the user's SSH connection, writes a `systemd --user` service
   (`--idle-timeout 0`), enables/restarts it and checks linger. No apt, no root, no package key.
   The app bundle carries `Resources/linux/<arch>/nexus-daemon` so an installed GUI needs no source
   tree; `--daemon-binary` and `NEXUS_DAEMON_BINARY` override the lookup.
4. **Address book.** A file-backed `hosts.json` is shared by the CLI and GUI:
   `nexus hosts add|list|remove|check`, and `--server`/`-S` accepts a label, `ssh://`, `unix://`
   or a local socket path. Bare `user@host` is accepted by both the CLI and the add dialog.
5. **Identity.** A remote session uses the existing
   `SessionEndpoint::RemoteDaemon { host_id }`; panes use the normal `pane_key` identity so a
   relaunch reattaches the same remote PTY. The daemon, not the GUI, owns the remote process.
6. **Scope.** 157 is local-to-remote terminal sessions over SSH. `https://` is parsed and rejected
   with an actionable message (no TLS listener yet). Remote layout mutation stays 156C; remote
   transport policy (Tailscale, multi-hop, Windows server) is later.

## Alternatives

- **Custom `stdio-bridge` per connection.** Rejected: it adds a remote process that must stay
  alive, cannot be shared by several local clients, and gives worse failure reporting than
  `ssh -L`. It also needs a new transport abstraction in `nexus-ipc`.
- **SFTP upload via the existing `nexus-ssh` service.** Rejected for 157: the requirement is that
  the CLI can install a host with no GUI; reusing the system `ssh` keeps one credential path and
  the same `~/.ssh/config`. SFTP can still be used for files later.
- **APT repository and system socket activation like Rex.** Rejected for now: it requires a
  signed repository, package maintenance and socket-activation plumbing in the daemon. A copied
  static binary plus a user service is sufficient for a Linux host and is easier to verify.
- **TLS/TCP listener (`https://host`).** Deferred: needs certificates, authentication and a
  listener policy. The add dialog recognises it and refuses with a clear message.

## Consequences

- Easier: the existing `nexus-ipc` client works remotely with no protocol change; `nexus -S host`
  works for `ls`, `capture`, `send`, `wait`, `events` today. A GUI remote tab is the same
  `SessionBackend` shape as a local daemon tab.
- Harder: the installer must handle remote arch detection, auth failures, linger and a stale
  remote service. The host inventory becomes a user-visible contract shared by CLI and GUI.
- Must be verified: pane survives detach and reattaches by `pane_key`; install/update leaves live
  sessions alone; a missing helper produces the install hint, not a local fallback; no TCP port is
  opened on the remote host.
- Temporary limitations: no automatic reconnect/backoff yet (Retry toast is explicit); aarch64
  helper is an optional build; `https://`, Windows server and remote layout are deferred.
