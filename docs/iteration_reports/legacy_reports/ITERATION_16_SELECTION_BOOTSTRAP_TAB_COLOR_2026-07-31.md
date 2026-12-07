# Iteration 16 — selection crash, local bootstrap and tab color routing

Date: 2026-07-31

## Source and incident

The iteration starts from the exact iteration 15 candidate that was run manually. `backtrace15.txt` is treated as the incident trace. It identifies an unsigned subtraction overflow in `render_transcript_line` while GPUI was laying out a line that did not intersect the global cross-block selection.

The failure was not in GPUI or the terminal core. The selection renderer used an eager conditional constructor: line-local subtraction was evaluated before the overlap condition could reject a disjoint range. A selection spanning multiple blocks therefore eventually visited a line outside the selected interval and panicked on the UI thread.

## Selection correction

- Global transcript selection remains pane-owned and UTF-8 byte based.
- A dedicated intersection helper now rejects disjoint ranges before any subtraction.
- Global offsets are converted with checked subtraction and validated against the line text length.
- UTF-8 boundaries are clamped before slicing.
- Rendering falls back to the unselected line if stale or inconsistent offsets are encountered instead of panicking.
- Unit coverage includes ranges before the line, after the line, and partial overlaps on both sides.

This preserves continuous selection and clipboard semantics from iteration 15 while removing the crash path documented by the backtrace.

## Local shell bootstrap correction

The blank interval was consistent with transient `InlinePassthrough` or `AlternateScreenCapture` states emitted during shell startup or prompt initialization. Iteration 15 explicitly allowed alternate screen to replace the provisional composer, which contradicted the no-blank startup contract.

The corrected policy is:

1. A new local tab paints the native composer immediately.
2. Before the first user command, transient inline and alternate-screen states do not replace it.
3. A verified `NativePrompt` completes bootstrap.
4. After the bounded grace period, a genuine `ClassicTerminalFallback` may replace the composer for shells without integration.
5. Alternate-screen startup noise does not complete bootstrap merely because the grace timer elapsed.
6. Once a user command has been accepted, bootstrap readiness is latched and the command's real inline or alternate-screen mode is authoritative.

This avoids both failure modes: a startup TUI transition cannot blank the pane, and a real Vim/htop/tmux command submitted after the prompt is not incorrectly hidden behind the composer.

## Tab color correction

The previous submenu was painted as an absolutely positioned child extending outside the main context-menu bounds. It could be visible while remaining outside the parent's effective pointer hitbox, allowing the full-window dismiss layer underneath to consume the click.

The submenu is now a separate root overlay sibling above the dismiss layer. Main menu and submenu each own their actual hitbox and use occlusion. Color selection is applied on left mouse-down with propagation stopped, then the menu closes and the workspace repaints. Reopening the menu reads the color from the stable `TabId` model and shows both the current swatch and selected checkmark.

Color remains process-local tab metadata. Persistence across application restart is still a separate session/workspace schema decision.

## Manual acceptance

1. Select from the middle of one completed block through several later blocks in both directions. The app must not panic and clipboard text must match the visible range.
2. Repeat with the selection ending before or starting after lines currently being rendered.
3. Open local tabs repeatedly with zsh/bash and prompt frameworks. The composer must remain visible until the real prompt or classic fallback; no empty full-pane frame is acceptable.
4. Immediately submit a command that enters Vim, htop, less or another alternate-screen program. The terminal capture must appear normally.
5. Open a tab context menu, hover or click Color, select every swatch, reopen the menu and verify the checkmark and swatch. Standard must restore the theme default.
