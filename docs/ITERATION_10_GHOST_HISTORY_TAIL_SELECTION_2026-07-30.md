# Iteration 10 — ghost text, history routing, tail-follow and timeline selection

## Scope

This corrective pass addresses the runtime state shown in `current-16.png` without changing the PTY, terminal-core or SSH architecture.

## Implemented behavior

- Autosuggestion is rendered as a paint-only continuation at the end of the native draft rather than as an input suffix/accessory. It is constrained to one line, clipped with a visual ellipsis and excluded from layout sizing.
- Suggestion state accepts only an exact full-buffer continuation with no control characters. The visual ellipsis is never part of the accepted value. Tab accepts the current suggestion; Right Arrow accepts it only when the caret is already at the physical end of the draft.
- Prompt Up/Down bindings apply throughout the Nexus input context. The pane captures empty-prompt history and open-picker navigation before the generic AutoGrow input actions; multiline drafts retain native vertical caret movement.
- The block list owns a GPUI `ScrollHandle`. Submit requests a bottom scroll for the next prepaint, and a live tail continues to follow only while the viewport was already near the bottom. A user who scrolls upward is not forcibly returned during later output.
- Cross-block mouse selection is represented by a pane-owned block range. Crossing a block boundary highlights the selected range and copies the selected command/output transcript as one value. `Ctrl+A` and `Cmd+A` select all retained visible terminal blocks; `Cmd+C`, `Ctrl+Shift+C` and the block context menu copy the selection. Escape clears it.

## Architectural constraints

1. `InputState` remains the sole owner of the draft. Ghost text never mutates or duplicates the editor buffer.
2. The terminal list remains chronological, oldest to newest. Bottom anchoring is implemented by scroll state, not by reversing domain order.
3. Native character selection remains available inside one completed `TextView`. Once a drag crosses into another block, Nexus uses a semantic block-range selection because independent `TextView` instances do not share one native selection range in the pinned component version.
4. No production dependency was added.

## Native acceptance checklist

1. Type a prefix with a long history suggestion. The continuation stays on one line, does not alter composer height and is clipped at the right edge.
2. Accept the same suggestion with Tab and with Right Arrow at the end. Move the caret left and verify Right Arrow only moves the caret.
3. Verify accepted text contains no unexpected newline, carriage return or visual ellipsis.
4. From an empty prompt, press Up repeatedly and Down back to the original draft. Open Ctrl+R and verify Up/Down moves its selected row.
5. Submit commands with enough output to scroll. The newest block remains visible after submit and while output grows. Scroll upward manually and verify later output does not force the viewport down.
6. Drag from a completed block into another block. Verify the range highlight extends across blocks, then copy with Cmd+C and from the context menu.
7. Press Ctrl+A and Cmd+A in block mode, then copy. Verify the transcript contains all retained non-hidden blocks in chronological order.
