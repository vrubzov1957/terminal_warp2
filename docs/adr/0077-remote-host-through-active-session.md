# ADR-0077: Reach a remote host through the active remote session with `ssh -J`

**Status:** accepted
**Date:** 2026-12-12
**Iteration:** 166
**Working document:** `docs/working/nexus-terminal-iteration-166-working.md`

## Context

A Nexus session can live on a remote daemon: the desktop client opens
`ssh -L <local-socket>:<remote-daemon-socket>` to the host and speaks the ordinary protocol over
the forward (ADR-0051, ADR-0067). The Hosts screen can then add another daemon host. Until 166 that
second connection was always made by the local machine, even when the active session already ran on
a remote daemon. The user asked for the second hop to originate on the remote-session machine.

The transport must stay the user's system OpenSSH. Nexus does not run an SSH service on the daemon
host, does not copy private keys, and does not change the daemon protocol or `pane_key` semantics.

## Decision

1. **The active remote session is the jump host.** When the active session endpoint is
   `RemoteDaemon { host_id }` and the user opens a different remote host, the client builds the
   tunnel with `ssh -J <session-host> <target>`. `ssh -J` opens a `direct-tcpip` channel on the
   session machine and runs the second SSH handshake through it, so the target connection
   originates there.
2. **The proxy is a transport option, not a new endpoint kind.** `connect_endpoint_via` and
   `connect_remote_via` take an optional proxy string; `ssh_command_via` appends
   `-J [user@]host[:port]` and leaves the local socket forward, daemon protocol and helper
   discovery unchanged.
3. **The cache key includes the proxy.** `AppServices` keys tunnels as `proxy>target`; a direct
   connection and a proxied connection to the same host are different clients with different ssh
   children. `invalidate_remote` drops the host's direct entry and every entry where it is either
   the target or the proxy.
4. **The same-host case skips the jump.** Reconnecting to the host that already owns the active
   session uses a direct tunnel; jumping to itself adds a hop without changing the origin.
5. **The target is still verified locally.** Host-key checking, `BatchMode=yes`, `ConnectTimeout`
   and the rest of the system OpenSSH configuration apply as before. A target whose key is not in
   the local `known_hosts` fails exactly as a normal first connection would.

## Alternatives

- **Run an SSH service on the remote daemon host and let the daemon dial from there.** This adds a
  second network listener, a credential path and a daemon-side protocol; it is more surface than
  the problem needs.
- **Use the daemon's helper process to run `ssh` for each new host.** The helper has no session
  context, no key forwarding story and no local socket to expose the new daemon through; the
  client would still need a transport back.
- **Keep the local connection and document the difference.** This contradicts the requirement: a
  host that is only reachable from the session machine would stay unreachable.

## Consequences

- Easier: a remote-daemon session behaves like a workstation on that machine for every host in the
  inventory; no keys or services are added.
- Harder or more costly: one extra SSH hop and one extra host-key check per proxied host; a proxy
  that is down fails the new host even if the target is up.
- What must be maintained or verified later: the `proxy>target` cache key and both-direction
  invalidation; the opt-in e2e
  `remote_pane_reaches_a_host_through_the_ssh_jump` in `crates/nexus-client/tests/remote_ssh.rs`;
  and the `-J` destination formatting (`[user@]host[:port]`, not `ssh://`).
