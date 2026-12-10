# ADR-0073: Terminal geometry follows the settled split target, and the UI thread never waits for the daemon

**Status:** accepted
**Date:** 2026-12-11
**Iteration:** 163

## Context

ADR-0070 removed the post-settle divider step but deliberately kept the PTY on a debounced path
during a close. A live recording of build 332 showed the remaining cost: the daemon log contained
`columns=60`, `128`, `59`, `85`, `69` within 18 seconds of one split/close, and every value
reflowed the complete history of a 202-block pane. Rex does the opposite: it reflows the left pane
to its final width on the first visible frame and lets the divider slide over already-final text.

The same recording contained a two-minute window freeze. Samples showed the GPUI main thread idle
in the AppKit event wait and the daemon client reader idle in `recvfrom`, so this was not a mutex
deadlock. The audit found two architectural ways for the UI to wait on something else:

- `layout_sync_tick` issued blocking `GetLayout` / `MutateLayoutBatch` requests with 5 s timeouts
  directly on the GPUI thread.
- The daemon per-client read loop ran `CreateOrAttachPane` inline (2.2 s with a real
  Powerlevel10k profile) and polled `WaitPane` in the same thread, so every later resize, input or
  close on that socket queued behind the shell spawn.

## Decision

1. **The split tree is the PTY target during motion.** Before the first spring frame, compute every
   leaf's settled content width from the final flexes, the fixed 17 px divider spans and the 2 px
   card border. Publish it to the panes. While the split/close animation runs, that width is the
   only geometry: `sync_pty_dimensions` bypasses the animating viewport, the debounce and the
   pending slot, keeps the row count stable, and emits one resize. The card clips the already-final
   wrap; the divider spring and the pane fade are the only visible motion.
2. **A horizontal close computes survivor widths from a post-removal clone.** `begin_close` still
   drives the spring, but the target comes from cloning the tree, calling `remove`, and walking the
   result. The closing leaf gets no target and keeps its frozen content. A vertical close publishes
   no width target and keeps the live debounced row path until a height target exists.
3. **No layout RPC runs on the GPUI thread.** `layout_sync_tick` issues the request on the
   background executor with one request in flight. While it is in flight, the tick only keeps the
   fast cadence and leaves revision events queued; the reply is applied with `update_in`. The
   daemon stays authoritative and conflict handling is unchanged.
4. **The daemon client loop stays a read loop.** `CreateOrAttachPane` and `WaitPane` are queued to
   an eight-thread worker pool; responses carry the request id so replies may be out of order.
   `WaitPane` waits on a pane exit condvar instead of polling. Pane spawning is serialized per key
   so two windows cannot leak a duplicate shell.
5. **Background remote work is bounded.** Helper ssh uses `BatchMode`, `RequestTTY=no`,
   `ConnectTimeout=10` and server-alive probes, with a 20 s per-command cap and a 60 s per-pass
   start budget. Each host logs its duration.
6. **The next freeze is observable.** A frame heartbeat plus watchdog logs `ui_stall` after 750 ms
   without paint, above the idle cursor-blink cadence. A later incident showed the perceived freeze
   was window recording by system `screencapture`, while the app kept painting; the App Nap activity
   assertion first tried for this was removed as unproven.

## Alternatives

- **Keep the per-frame debounce and shorten it:** rejected. Even at 120 Hz the PTY would still
  follow a rectangle that will not survive the animation, and each intermediate size reflows the
  completed history.
- **Compute the target from the animating `pane_bounds` after the first frame:** rejected because
  it reintroduces a frame-order dependency and a one-frame wrong wrap on slow first frames.
- **Keep the layout mirror synchronous but move it to a low-priority thread with a mutex:** rejected
  because a lock still lets the UI inherit the daemon latency; ownership by the background task is
  simpler.
- **Handle `WaitPane` by spawning one thread per request:** rejected as unbounded. A fixed pool plus
  a condvar gives a hard thread budget.

## Consequences

- Easier: one split/close = one `columns` value per pane at `t = 0`; no history reflow per spring
  frame, and the visual contract matches Rex without an overlay.
- Easier: the UI can no longer be blocked by a busy daemon or a slow shell bootstrap on the hot
  path.
- Harder or more costly: the width target depends on renderer constants (divider span, card
  border). A debug line reports the target versus settled viewport delta so the constant can be
  corrected from a real run. Vertical height targets remain future work.
- Must be maintained: `split_axis_child_widths` is pinned by
  `split_axis_child_widths_match_the_renderer_flex_contract` and
  `split_axis_child_widths_use_the_post_removal_equal_share`; the daemon lifecycle tests exercise
  the worker pool. ADR-0070's "several debounced resizes" consequence is superseded for the
  horizontal axis by this decision.
