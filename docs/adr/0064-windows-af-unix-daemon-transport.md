# ADR 0064 — Windows local daemon transport uses AF_UNIX sockets

- **Status:** accepted (iteration 156G, shared with 156F)
- **Date:** 2026-12-10
- **Related:** ADR-0048 (local daemon owns PTYs), ADR-0051 (remote SSH socket forward),
  `crates/nexus-ipc/src/platform.rs`, `crates/nexus-ipc/src/paths.rs`,
  `docs/working/nexus-terminal-iteration-156G-working.md`

## Context

ADR-0048 left the Windows local transport as a compile-gated stub: the GUI fell back to in-process
sessions, so closing the window killed the PTYs and a relaunch started a new shell. 156G has to make
the Windows daemon real without changing the wire protocol or the daemon's polling accept loop.

The plan assumed a named pipe (`CreateNamedPipeW` / `CreateFileW`). Two constraints made that
expensive:

- the workspace sets `unsafe_code = "forbid"`; a named-pipe implementation needs a Win32 FFI module
  or a new audited crate;
- the daemon polls `accept` and expects `WouldBlock` so it can service idle/stop checks. Named-pipe
  overlapped accept with timeouts, per-client instances and clone/shutdown semantics is a large
  surface to get right.

Windows 10 1803+ supports AF_UNIX sockets. The `uds_windows` crate is already in the dependency
graph (through `zbus`), is safe to call, and exposes the same `bind`/`connect`/`accept`/
`set_nonblocking`/timeouts/`try_clone`/`shutdown` shape as `std::os::unix::net`.

## Decision

1. **Use AF_UNIX on Windows through `uds_windows`.** The Windows `nexus-ipc::platform` module mirrors
   the Unix module instead of hand-writing Win32 FFI. `LocalStream` is
   `uds_windows::UnixStream`; `LocalListener` owns `uds_windows::UnixListener`.
2. **Keep the endpoint a short path under the per-user temp directory.** `DaemonPaths::under`
   derives `%TEMP%\nexus-<account>-<fnv1a(data_dir)>\d.sock`, so isolated data directories get
   distinct endpoints and `sockaddr_un`'s 108-byte limit is respected. The record, log, lock and
   archive stay under the data directory.
3. **Do not add a named-pipe fallback.** A stale socket file is removed by the existing
   `remove_stale_endpoint`; a live endpoint is detected by connecting before bind. The daemon loop
   is unchanged: nonblocking `accept`, `WouldBlock`, 20 ms sleep, idle/shutdown checks.
4. **Peer identity stays `None` on Windows.** AF_UNIX on Windows has no portable peer uid. The
   endpoint lives in the account's private `%TEMP%`, so the directory ACL is the local boundary.
   The daemon's same-uid check remains Unix-only.
5. **`--socket` overrides keep working.** A caller-supplied path has no managed runtime directory
   and is treated as caller-owned, exactly like the Unix path.

## Consequences

- Windows and Unix now share one transport contract and one daemon loop; the client, CLI, layout
  broadcast and reattach paths need no platform branches.
- Windows 10 1803 or newer is required for the daemon. Older builds fall back to the existing
  in-process path with the same warning.
- Remote Windows clients cannot reuse the Unix `ssh -L` path automatically; a Windows client
  reaching a Linux daemon stays the 156F Stage 5 decision. This ADR does not claim remote parity.
- No TCP listener, no named-pipe ACL code and no new unsafe surface were added.
- The endpoint is a filesystem path, so diagnostics can print it directly; `nexus status` and the
  daemon record stay transport-agnostic.

## Alternatives considered

- **Hand-written named-pipe FFI in a new audited crate.** Closest to the original plan, but the
  overlapped accept/timeout/clone/shutdown surface is large and untestable on macOS. Rejected for
  156G.
- **A safe named-pipe crate (`interprocess`).** It is not in the current dependency graph, and its
  nonblocking accept/timeout semantics would still need a spike. AF_UNIX already provides the exact
  std-shaped contract.
- **TCP on localhost.** Needs authentication and port management; rejected by ADR-0048 and still
  rejected here.
- **Keep the InProc fallback only.** Would not satisfy the acceptance scenario: closing the window
  would still end the command.
