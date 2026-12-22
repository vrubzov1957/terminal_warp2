# ADR-0105: Git Review text selection, context menu and file-header links

**Status:** accepted
**Date:** 2026-12-21
**Iteration:** 179

## Context

The Git Review diff is a virtualized list of non-selectable rows. An absolute transparent surface
owns wheel and mouse events so a gesture scrolls one axis and does not double-apply ticks. That
surface also blocked row-level click handlers.

Users needed text selection/copy over the visible diff, a right-click Copy menu while the review
is focused, and a way to open a changed file or its folder from the file header, matching the
clickable path in the pane header.

## Decision

1. **Selection model in the pane.** `GitReviewSelection` stores anchor and focus as
   `(row, byte)` points. `git_review_row_plain_text` maps each row to its copyable text: line rows
   copy the diff line content without line numbers, hunk rows copy the `@@` header, file rows copy
   the rendered `name parent` order. `git_review_selected_text` joins covered row slices with
   newlines and snaps to UTF-8 boundaries.
2. **Hit-testing.** A prepaint canvas records the diff body bounds. Pointer positions become row
   and column using the scroll offsets, the fixed 19 px row height and the fixed text offsets of
   each row kind. This is approximate for the file header but exact for diff lines.
3. **Input.** The wheel surface owns left mouse down/move/up for dragging selection, right mouse
   down for the context menu, Cmd/Ctrl+C for copy, Cmd/Ctrl+A for select all, and the existing
   Escape close. The context menu has `Copy` and `Select all`; Copy is a no-op for an empty
   selection. Selection and menu are cleared when the review closes or a new snapshot replaces the
   rows.
4. **Header links.** On a file header row, releasing a plain click without dragging opens the file
   from the file name and the containing folder from the parent path. Cmd/Ctrl+click does the same
   (name: file, path: folder); Alt/Option+click opens the containing folder from either part. File
   open uses `open_local_target`; folder open uses `reveal_local_target` on the containing
   directory, the same cross-platform mechanism used elsewhere. A drag that starts on a header
   still selects text instead of activating the link. The pointer shows a pointing-hand cursor
   while it is over a link.

## Alternatives

- Real GPUI selectable text elements per row: heavy for a virtualized list with search and word
  highlight segments.
- Row click handlers on the list: the absolute wheel surface occludes them; handling the gesture
  in the wheel surface avoids changing the scroll lock.
- Opening the file on mouse-down for plain clicks: rejected; it would make header text impossible
  to select and could open two files on a drag.

## Consequences

- The whole visible diff can be selected and copied as one canvas.
- Column hit-testing uses a fixed monospace character width (5.7 px), which is accurate enough
  for dragging; a font with different metrics may place the drag caret a few characters off.
- Syntax highlighting stays out of scope; no ready multi-language highlighter exists in the
  workspace.
