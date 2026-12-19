# ADR-0103: macOS titlebar drag is app-owned and explicit

**Status:** accepted
**Date:** 2026-12-19
**Iteration:** 178

## Context

On macOS the Nexus window could not be moved by dragging the top bar. The header sits in a
transparent native titlebar. Iteration 90 stopped tab drags from moving the window by toggling
`NSWindow.isMovable` through `native_window::set_titlebar_window_movable(false/true)` on hover and
mouse down. That toggle also blocked normal native window dragging from the header.

Setting `app_owns_titlebar_drag: true` removes AppKit's own titlebar dragging, so every blank
header region must opt in explicitly. In vertical-tab mode the horizontal top bar is not rendered
at all; the window edge above the vertical rail is the only header, and it has no controls.

## Decision

1. Both the main window and the Settings window set `WindowOptions.app_owns_titlebar_drag: true`.
   GPUI then claims the titlebar hit region, so AppKit does not start a drag by itself.
2. Blank header regions start the drag explicitly with `window.start_window_move()` (AppKit
   `performWindowDragWithEvent:`), synchronously from their mouse-down handler:
   - horizontal top bar: the traffic-light inset drag area and a single click on the tab-list gap
     (double-click still creates a tab);
   - vertical tabs: the traffic-light band above the rail (`vertical-tabs-drag-band`) and the blank
     middle of the rail header row (`vertical-tabs-drag-spacer`);
   - Settings screen titlebar: the drag strip and the blank middle of the titlebar (also used by
     the separate Settings window).
3. Tabs, session pill, rail buttons and tab drag surfaces do not call `start_window_move()`, so
   clicks and tab drags stay UI-owned. `crates/nexus-ui/src/native_window.rs` and the movable
   toggles are removed.

## Alternatives

- Keeping `set_titlebar_window_movable` and adding more hover exceptions: rejected — fragile timing
  between AppKit mouse-down and GPUI hover events caused the bug.
- A custom CSS-like drag region only on Windows-style `window_control_area`: rejected — on macOS
  with app-owned titlebar drag it does not call `performWindowDragWithEvent:`.
- Tracking the pointer in GPUI and moving the native window by `setFrameOrigin` on every mouse
  move: rejected — it needs root mouse-move handlers per window (the Settings window root does not
  share them), stalls when the pointer leaves the window, and duplicates what AppKit already does
  with `performWindowDragWithEvent:`.

## Consequences

- Easier: the horizontal header, vertical-tab rail header and Settings titlebar drag the window
  without changing visuals, and tab drag and double-click keep their behaviour.
- Harder or more costly: every new blank header region must call `start_window_move()` explicitly
  to be draggable on macOS; a header layout that has no blank area (or a mode that renders no top
  bar) leaves the window unmovable on macOS.
- What must be maintained or verified later: verify drag on a real macOS window after header layout
  changes, in both horizontal and vertical tab modes; the old iteration-90 validator is historical
  and not part of `scripts/check.sh`.
