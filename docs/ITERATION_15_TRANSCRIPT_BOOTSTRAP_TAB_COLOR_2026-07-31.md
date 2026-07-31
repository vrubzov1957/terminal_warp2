# Iteration 15 — transcript selection, local bootstrap and tab color application

## Baseline

The source of truth for this iteration is `archive_v14.zip`. The archive's compile-oriented GPUI import/gradient changes and updated dependency lock are retained. The changes remain confined to the pane/workspace presentation layer and do not alter the authoritative PTY or terminal-core state.

## Implemented behavior

### Exact cross-block transcript selection

- A pane builds one logical transcript from visible command records and retained output.
- Mouse selection stores UTF-8 byte offsets rather than only the first and last block identifiers.
- Pointer hit testing maps the block row and terminal column to a safe byte boundary, including wide Unicode characters and tabs.
- Dragging remains active while the pointer enters another block; every intersected command/output span is painted from the same range.
- Ctrl/Cmd+A selects the complete retained transcript. Ctrl/Cmd+C and `Copy selected text` write the exact same range to the clipboard.
- Virtualized older blocks remain part of Select All and clipboard extraction even when they are not materialized as GPUI children.

### Non-blank local session bootstrap

- A new local pane initially renders the native composer and keeps it visible while PTY attachment and shell prompt classification are pending.
- Transient local fallback/inline snapshots cannot replace the composer during the bounded bootstrap grace period.
- Local startup lines are not rendered as a temporary timeline card, removing the intermediate shell-output flash.
- After six seconds a snapshot is requested again. A shell without integration can then enter real classic fallback instead of waiting indefinitely.
- Enter during the pending state preserves the draft and does not write prematurely to the PTY. Alternate-screen capture remains authoritative.

### Tab titles and color menu

- Tab title source is the effective current directory, not the shell window title or Git branch.
- Long names retain the final 32 characters, align to the right, and disappear into the left edge fade instead of receiving an extra ellipsis character.
- Context menu state stores the stable `TabId`, avoiding accidental mutation of a different tab after list movement.
- The outside-click dismiss layer no longer captures clicks above the occluding menu. Color-option click handlers now run, update the runtime `Tab.color`, close the menu and repaint immediately.
- Reopening the menu reads `Tab.color`, showing the selected row tint and checkmark. `Standard` clears the custom tint. Duplicate and reopen-in-process paths retain the runtime color already modeled by the workspace.

## Architectural constraints

- `gpui-terminal`/`alacritty_terminal` remain the authoritative live terminal surface. Transcript selection is a presentation projection of `BlockRecord`.
- Startup gating does not fabricate prompt metadata. It only controls which already-existing UI surface is displayed while classification is uncertain.
- Tab colors remain runtime metadata. Persistent session/workspace serialization is intentionally not expanded in this iteration.

## Manual acceptance matrix

1. Create at least three completed blocks containing ASCII, Cyrillic, wide CJK characters and tabs. Start in the middle of a command/output line, drag through subsequent blocks and compare the highlighted span with the clipboard text.
2. Repeat with a collapsed block and enough output to trigger per-block/timeline materialization limits.
3. Validate Ctrl+A/Ctrl+C and Cmd+A/Cmd+C with focus on the composer, timeline and a child transcript line. Validate the right-click copy action.
4. Open new local tabs repeatedly. The composer must remain visible; no blank full-pane interval and no transient local startup card should appear.
5. Test a shell with integration disabled. After the bounded grace period, classic fallback must remain usable and display the real terminal prompt.
6. Open eight or more tabs in a narrow window. Check adaptive widths, horizontal scrolling, directory-only titles, right-tail alignment and left fade.
7. Right-click a tab, hover `Color`, choose each color, reopen the menu and verify the checkmark/tint. Choose `Standard`, duplicate the tab, close/reopen it and verify process-local color behavior.
8. Run the terminal compatibility smoke matrix: Vim/Neovim, less, htop/btop, sudo, REPL, SSH, tmux, resize and Ctrl+C.

## Validation boundary

The assembly environment has no Rust toolchain and no macOS AppKit/window server. Static repository checks can run here; Cargo and live GPUI/PTY acceptance remain mandatory on macOS before promotion.
