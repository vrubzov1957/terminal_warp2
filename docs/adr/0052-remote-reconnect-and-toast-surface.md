# ADR-0052: Remote reconnect policy and the workspace-owned alert surface

**Status:** accepted · **Date:** 2026-12-09 · **Iteration:** 157

## Context

157 opened remote sessions over `ssh -L`. A dropped forward produced
`SessionEvent::ReaderClosed`; the pane then showed `Disconnected` and the old client stayed
cached until the user did something. That is wrong for a remote terminal: the remote
`nexus-daemon` still owns the PTY, so a transport drop is recoverable and must not look like a
closed shell.

The Rex app shows a `Reconnecting (attempt N)` state and keeps sessions open; its public docs do
not specify a retry count or schedule. The binary exposes an attempt counter and a manual retry
cover but no documented budget. Nexus therefore picks a small, explicit budget instead of an
unbounded loop.

The app also already had a bottom-right toast for a failed connection. The first implementation
of reconnect put a second banner at the top of the pane, which duplicated the alert vocabulary
and looked unlike the existing failure card.

## Decision

**Three attempts, then manual Retry.**

- `ReconnectPolicy` in `nexus-client` owns the numbers: attempt 1 starts immediately (the drop is
  the trigger), attempt 2 waits 1 s, attempt 3 waits 3 s. After attempt 3 the pane stays
  disconnected until the user presses `Retry`.
- Only a transport `ReaderClosed` starts a reconnect. `ChildExited` is a real shell exit and never
  retries.
- The reconnect worker runs off the UI thread because ssh setup is blocking. It calls
  `AppServices::remote_client`, which validates the cached client and opens one tunnel per host.
  A per-host connect lock serialises panes that saw the same drop, so a split session cannot start
  two tunnels.
- On success the pane replaces its backend with the fresh client and calls
  `attach_or_create` with the existing `pane_key`. The daemon returns the same PTY and a full
  snapshot; the pane keeps its previous blocks until that snapshot arrives.
- `PaneView` carries a `session_epoch`. Every attach increments it, and the snapshot/event tasks
  drop messages from an older epoch. A queued `ReaderClosed` or snapshot from the dead tunnel
  therefore cannot overwrite the reattached session.
- The alert is **workspace-owned**. Panes emit `AppToast::{Reconnecting, GaveUp, Restored}` on a
  small `AppServices` channel; the workspace upserts one keyed toast per host:
  - while retrying: bottom-right card in the ordinary theme colour (`Progress`: normal
    foreground, theme border, `↻`) with `Reconnecting to <host>` and `Attempt N of 3`;
  - on success: the card disappears;
  - after the budget: the same card becomes danger-tinted with the ssh error, `Retry` and close.
    `Retry` targets the pane (by `pane_key`), invalidates the cached host client and restarts the
    same three-attempt flow.

The `RetryRemote` action that opens a host from the session switcher stays for initial-connect
failures. A pane that no longer exists falls back to it.

## Consequences

- A short network blip no longer tears down a remote session, and the retry is visible in the same
  place as every other app alert.
- Recovery is bounded: a host that is down for minutes needs a human `Retry`. This is deliberate;
  an always-on reconnect loop would keep ssh and the battery busy and can hide a misconfiguration.
- The remote socket is re-discovered on every attempt by `nexus-daemon --print-endpoint`, which
  adds roughly two ssh round trips to a retry. Caching the endpoint is a future optimisation, not
  a correctness requirement.
- The toast bus currently has one sender: the process opens one workspace window. A future
  multi-window app should either keep the alert in the window that owns the pane or multicast with
  a window id.
- No jitter is applied. With three attempts the thundering-herd risk is negligible; revisit if the
  policy becomes persistent.
- Automatic reconnect remains independent of remote layout mutation (156C). A CLI-created remote
  pane must use the same `pane_key` reattach path when 156C lands.
