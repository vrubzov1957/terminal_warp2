# ADR 0038 — Permission-free visual testing through in-app scene capture

**Status:** Accepted for iteration 145
**Date:** 2026-12-07
**Related:** `scripts/visual-test.sh`, `scripts/visual_test.py`, ADR 0036

## Context

The iteration needed a repeatable way for an agent to see what the application actually renders:
launch it, run commands, resize the window, take screenshots and record measurements. The obvious
macOS implementation — `screencapture -l <window-id>` or ScreenCaptureKit — requires the
developer to grant **Screen Recording** to the terminal or agent host. That permission applies to
the whole process, so it exposes every other window on the machine, and in the test environment it
was not granted at all (`could not create image from display`).

Two further constraints surfaced on the first real runs:

- A GUI process does not read its stdin. Writing to the PTY that launched the app does not reach
  the shell the app spawned, so "scripted typing" through that PTY never executes anything.
- The window id returned by CoreGraphics is only a handle; capturing the app's own scene is
  enough for visual regression and avoids compositor/window-server coupling.

## Decision

1. **Capture the application's own frame, not the screen.** `nexus-app` gains a
   `visual-test-capture` feature that enables GPUI's `test-support` and uses
   `Window::render_to_image()` (the renderer's offscreen path) to write RGBA frames as PNGs on a
   timer. Only the application scene is captured; no Screen Recording permission, no other
   windows, no Accessibility.
2. **Drive commands through the real submit path.** `WorkspaceView::run_programmatic_command`
   forwards to `PaneView::run_programmatic_command`, which calls the same `SessionHandle::submit`
   the composer uses. A newline-separated `NEXUS_VISUAL_TEST_COMMANDS` script is executed after a
   startup delay. This exercises engine, PTY, block lifecycle and timeline materialization without
   synthetic key events.
3. **Resize through the real window path.** `NEXUS_VISUAL_TEST_RESIZE=WxH@ms,…` calls
   `Window::resize`, so the PTY geometry, completed-output reflow and timeline anchoring are
   exercised exactly as a user drag would.
4. **The harness only observes.** `scripts/visual_test.py` runs the app under an isolated
   HOME/XDG tree, waits for the window, samples RSS, copies the frames created after each requested
   timestamp, and writes a manifest containing window bounds, commands, capture paths, memory and
   the log tail. CoreGraphics is used only to read window metadata.

## Consequences

- Visual runs are safe on a developer machine: no system permission is requested and no other
  application is captured. The normal release binary contains none of this code (feature-gated).
- The manifest and PNGs are stable agent inputs; the harness exits non-zero when no window or no
  frame appears.
- The harness does not "click": interactions are commands and programmatic resizes. A prototype that
  dispatched `MouseMove`/`MouseDown`/`MouseUp` through `Window::dispatch_event` produced correct
  hover state but fired click handlers only intermittently, because GPUI decides click eligibility
  from the hit test computed on the previous frame; it was removed rather than shipped flaky. True
  pointer regression tests need a deterministic in-app event source (or semantic action dispatch),
  which is a separate feature.
- `render_to_image` is gated behind GPUI's `test-support`; the visual build compiles that path and
  may take longer than a normal debug build. It is not part of the regular test or release gates.
- The first run immediately found a real defect (a completed durable block retaining its running
  in-memory tail), which validates the approach.
