# ADR-0067: Forward a remote daemon over a Unix socket, or loopback TCP on Windows

**Status:** accepted
**Date:** 2026-12-10
**Iteration:** 156K
**Working document:** `docs/working/nexus-terminal-iteration-156K-working.md`

## Context

A desktop client reaches a remote Linux `nexus-daemon` through the user's system `ssh`:
`ssh -L <local>:<remote-socket>` exposes the daemon's Unix socket to the local process. On macOS
and Linux the local end can be another Unix socket, which keeps the endpoint private and lets the
existing peer checks apply.

Windows OpenSSH cannot create a local `AF_UNIX` listener: its bind/listen path returns `ENOTSUP`
for `AF_UNIX`. It can still connect to a Unix socket, and it can forward a remote Unix socket to a
local TCP port. Rex documents the same constraint ("a Windows machine can still hold the TCP end")
and solves it the same way.

The local daemon transport is already `AF_UNIX` on Windows (ADR-0064), so the client code cannot
simply assume a Unix path. The remote path and the local daemon path must not grow separate
protocol implementations.

## Decision

1. `nexus-ipc::platform::LocalStream` is an enum with `Unix` and `Tcp` variants. Both implement the
   same `Read`, `Write`, `try_clone`, read/write timeout and shutdown contract.
2. `DaemonClient::from_stream` accepts either variant, so the handshake, framing and daemon do not
   branch on the transport.
3. The SSH tunnel chooses its local end by host OS:
   - macOS and Linux: a private Unix socket under the temp directory;
   - Windows: `127.0.0.1:<ephemeral>` because OpenSSH cannot bind a local `AF_UNIX` listener.
4. The tunnel retries the handshake until the remote daemon answers. The local listener can exist
   before the remote side is ready.
5. The TCP port is ephemeral, bound to loopback only, and lives for the tunnel's lifetime. The
   remote socket still authenticates by the SSH login; the local port is not an authorization
   boundary.

## Alternatives

- **Use a named pipe on Windows for the remote forward.** Rejected: OpenSSH's `-L` cannot target a
  named pipe, and adding a second local transport would duplicate the daemon protocol.
- **Run a TCP listener on the remote server.** Rejected: it widens the remote attack surface and
  requires firewall/authentication work that the SSH login already provides.
- **Require WSL for Windows clients.** Rejected: the client is a native Windows process and must
  work from cmd/PowerShell.

## Consequences

- Remote sessions behave the same on macOS, Linux and Windows; only the local tunnel end differs.
- A local process can see the ephemeral loopback port while the tunnel is open. It still needs the
  SSH-authenticated forward to reach the remote socket, and the port closes with the tunnel.
- `tcp://` endpoints are accepted explicitly, which also makes the transport testable without
  OpenSSH.
