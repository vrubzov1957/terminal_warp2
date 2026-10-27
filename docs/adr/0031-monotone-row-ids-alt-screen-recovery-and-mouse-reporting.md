# ADR 0031 — Monotone row ids, alternate-screen recovery, and SGR 1006 mouse reporting

**Status:** Accepted for iteration 139
**Date:** 2026-10-27

## Context

Two defects were reported from the live application. They look unrelated and share a cause:
Nexus treated *derived* terminal state as if it were an identity.

### 1. A running block collapsed to one mutating line

The block window is materialised from `BlockAnchor`, whose absolute row ids were computed as
`absolute = grid.history_size() + grid_row`. That formula is only correct while the scrollback is
still growing. `alacritty_terminal`'s `Grid` is a fixed-capacity ring: once the scrollback is
saturated, `history_size()` is pinned at the cap while the ring keeps rotating, so every absolute
id silently starts pointing at different content. The anchor still names "line N", but line N is
now a different row, and the block window collapses to whatever single row the cursor happens to
occupy. Because the collapse is silent (no error, no truncation flag), the UI showed one line of
the command and one line of output that kept changing.

Three user-visible consequences, all reproduced deterministically:

* A tab that has been open long enough for its scrollback to fill shows one row per running block
  (probe `J`: `live_lines=1` for a 20-line and for a 1000-line scrollback).
* A TUI that is force-killed (`SIGKILL`) while owning the alternate screen never emits
  `\x1b[?1049l`. The pane stays in the alternate buffer forever, and the alternate grid has
  `history_size() == 0`, so every *later* block inherits a one-row window (probe `K`). Opening a
  new tab works, which is exactly what the reporter observed — a new tab has an empty scrollback.
* A resize while the alternate screen is active advances `geometry_epoch` without the anchor being
  re-resolved, and the stale-epoch path clamped the window to the cursor row (probe `H`).

### 2. Mouse input never reached a TUI

`crates/nexus-domain`'s `TerminalModes` carried a single `mouse_reporting: bool` that nothing
populated, and no surface in `crates/nexus-ui` ever encoded a mouse event. `opencode` (a
bubbletea TUI) enables `DECSET 1000` + `1006` and expects SGR reports; it received nothing, so
clicks did nothing and the wheel never moved its list.

## Decisions

1. **Absolute row ids become monotone and independent of ring capacity.** `TerminalSurfaceState`
   gains `scroll_total`, the number of rows that have *ever* left the top of the screen. Every
   absolute id is `scroll_total + grid_row`. While the scrollback is not saturated
   `scroll_total == history_size()`, so existing behaviour and existing tests are unchanged; the
   two diverge exactly where the old formula was wrong.

2. **The scroll is measured from the chunk, not from a counter the grid does not have.** Scrolling
   marks `TermDamage::Full`, so damage rows cannot report it. `advance()` therefore takes the
   larger of two estimates: the growth of `history_size()` and the number of rows the chunk must
   have pushed off the screen (`cursor_line_before + line_feeds − (screen_rows − 1)`). The second
   estimate is exact for a saturated grid, which is the case that was broken. It is computed only
   while a block is active, so the steady-state path pays nothing.

3. **A chunk that touches the alternate screen never moves the primary id space.** The alternate
   grid has its own (empty) history, so `history_size()` jumps to zero on entry and back on exit.
   Folding that jump would shift every primary id by a whole scrollback, so such chunks contribute
   zero scroll and `alt_entry_absolute` is reconstructed from the pre-chunk cursor position.

4. **A dead alternate screen is left before the next block starts.** `begin_block` calls
   `leave_dead_alternate_screen`, which swaps back to the primary grid and resets damage when the
   program never sent `\x1b[?1049l`. It reports that it did so; `session.rs::reconcile_surface_block`
   replays the same transition into the *projection* (never into the PTY) so the two models stay
   coherent. This is what a real terminal does on the next command, and it is what
   `frame_for_completed_block`'s own documentation already promised.

5. **A stale geometry epoch resolves to the visible screen, not to the cursor row.** The old
   fallback returned `start == end == cursor_row`, which is the one-row symptom. It now returns the
   whole visible screen with `output_boundary_confirmed = true`; the clamp to the block's own range
   still applies, so a stale epoch can over-report but never under-report. A stale epoch is a
   *known* imprecision after a resize; silently hiding output is the worse failure.

6. **The authoritative surface publishes the real mouse granularity.** `TerminalModes` gains
   `mouse_tracking: MouseTracking` (`Off`/`Click`/`Drag`/`Motion`, from `DECSET 1000`/`1002`/`1003`)
   and `mouse_sgr: bool` (from `DECSET 1006`). `terminal_surface::terminal_modes` fills them from
   `alacritty_terminal::TermMode`, and the semantic projection fills them from the same private-mode
   sequences, so both models agree. `mouse_reporting` stays as the derived "the program wants mouse
   input at all" flag for existing consumers.

7. **Only the capture surface forwards mouse input, and only on request.** `render_capture` — the
   single surface an alternate-screen TUI is painted on — gains `on_any_mouse_down`, per-button
   `on_mouse_up`, `on_mouse_move` and `on_scroll_wheel`. Each handler is gated twice: on
   `foreground_input_active()` *and* on a mode the program itself negotiated. Encoding reuses
   `gpui_terminal::mouse` (`mouse_button_report`, `scroll_report`, `pixel_to_cell`,
   `pixels_to_scroll_lines`) so the wire format has one implementation; motion (which that crate
   does not encode) is built locally with bit 5 set. Motion is reported once per cell.

8. **An unclaimed wheel keeps its Nexus meaning.** `scroll_report` returns `None` on the primary
   screen without mouse reporting, so the timeline keeps scrolling history; in the alternate screen
   without mouse reporting it degrades to arrow keys, which is what a pager expects. When the TUI
   exits, the modes go back to `Off` and Nexus input returns by itself — there is no sticky state.

## Consequences

* The block window is correct in the three states that used to collapse it: saturated scrollback,
  a force-killed TUI, and a resize during the alternate screen. Regression tests for all three fail
  on the base commit.
* `scroll_total` is per surface and monotone, so ids are stable for the lifetime of a pane. It is
  not persisted: a restored session starts a new id space, which is already true of block anchors.
* Force-leaving the alternate screen on block completion cannot fight a live program, because a
  block completes only after its `OSC 133;D` marker, i.e. after the program exited.
* Mouse forwarding is deliberately limited to the capture surface. A TUI that stays on the primary
  screen (no `DECSET 1049`) is rendered in the timeline, where the pointer still means block
  selection; forwarding there would need per-block grid geometry and is left out of scope.
* `MouseTracking`/`mouse_sgr` are `serde(default)`, so persisted snapshots from earlier builds
  deserialize as "no mouse mode" rather than failing.
