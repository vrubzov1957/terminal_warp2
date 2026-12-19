# ADR-0100: Removing a remote host from the session list is local forgetting

**Status:** accepted
**Date:** 2026-12-19
**Iteration:** 177

## Context

The session switcher lists remote hosts from the local inventory (`hosts.json`, shared with
`nexus hosts`), with remote-daemon sessions grouped under each host row. There was no way to
remove a host row from this list: the host row had no context menu and the remote session menu
only had session actions. Closing a session also kept the host entry and its cached tunnel.

A remote daemon belongs to the server and the protocol does not have a client-facing
"uninstall" RPC; the CLI `nexus server uninstall` is the explicit lifecycle tool, and a daemon can
serve other clients and machines at the same time.

## Decision

Removing a remote host from the session list is a local forget operation:

1. The entry is removed from `hosts.json` through `RemoteHostStore::remove`.
2. Cached client tunnels for that host (and tunnels that used it as a jump host) are dropped
   through `AppServices::invalidate_remote`.
3. Tabs and sessions whose endpoint is `RemoteDaemon { host_id }` for that host are closed in the
   window. If no session remains, a fresh local session is created so the workspace stays usable.
4. The remote daemon is not stopped or uninstalled. The confirmation dialog and the resulting
   toast say this and point to `nexus server uninstall` on the server.

The action is available from the right-click menu on a remote host row and from the right-click
menu on a remote session row (`Remove Remote Host…`). Both open the same confirmation dialog.

## Alternatives

- Stop or uninstall the remote daemon from the client: rejected. The daemon is shared and there is
  no safe client RPC; a failed or timed-out uninstall would leave the server in an unknown state,
  and a user may want to keep the host entry for another machine while removing it here.
- Hide the host row in the UI only: rejected. The host would reappear on the next switcher open or
  CLI operation because `hosts.json` would still contain it.

## Consequences

- Easier: a stale or unwanted host can be removed in one confirmed action; local sessions,
  settings and the workspace stay valid.
- Harder or more costly: another client still connected to the remote daemon is unaffected, and
  the user must run `nexus server uninstall` on the server when they want to remove the daemon.
  Re-adding the host later creates a new host id and fresh sessions.
- What must be maintained or verified later: any new session endpoint field that references a host
  id must be included in the removal filter; the remote-host inventory tests in
  `nexus-client` cover `RemoteHostStore::remove`.
