# ADR-0096: Git Review is one virtualized single-line list with a search row

**Status:** accepted
**Date:** 2026-12-15
**Iteration:** 175
**Working document:** `docs/working/nexus-terminal-175-working.md`

## Context

Git Review rendered Unified mode as a plain flex column of every diff row for the selected file,
so scrolling tens of thousands of lines laid out every line each frame (reported 5–10 fps) while
Split mode used a `uniform_list` and stayed fast. The pane also carried a title bar, mode buttons,
Unified/Split buttons, refresh and close buttons, a left file list and a per-file detail header.
The user asked for a single list across all files, a minimal pane with no internal chrome, a top
search/navigation field over added, removed and context lines, and virtualization for large diffs.

## Decision

1. **One virtualized list for all files.** `git_review_render_rows` flattens the snapshot in file
   order into `FileHeader`, `HunkHeader`, `Line`, `Notice` and `TruncationNotice` rows. A single
   `uniform_list("git-review-virtual-diff", ...)` renders fixed-height `GIT_DIFF_ROW_HEIGHT` rows.
   Every file header carries the file name and its parent path.
2. **No internal chrome.** The overlay has only a 34 px search row and the list. The old title,
   summary, refresh, Esc button, mode/layout switches, file sidebar and per-file detail header are
   removed. Closing relies on the hosting split pane; the Escape key still closes the overlay.
3. **Single-line standardized diff rows.** Each row has fixed columns for old line, new line,
   an addition/removal marker and clipped nowrap text; long lines are reachable through the
   horizontal scroll container without wrapping. Intra-line diff spans remain highlighted.
4. **Search and navigation.** The top `InputState` filters across file paths, hunk headers and
   diff line text (context, additions and removals). Matches are stored as row indices, highlighted
   inside the row text, and the active match gets an accent border. Enter/Shift+Enter and the
   up/down buttons move through matches and scroll the virtual list to the selected row.
5. **Bounds and work.** Row construction caps at `MAX_VIRTUALIZED_GIT_DIFF_ROWS` and reports a
   truncation notice; search matching is allocation-free for ASCII queries and only scans the
   flattened row metadata, never layout or paint.

## Consequences

- Scrolling cost is bounded by the visible rows instead of the total diff size.
- Mode and Unified/Split controls are no longer exposed in the pane; Git Review always shows the
  unified all-files view. The `AllLocal` mode is the request default.
- The iteration-175 static contract guards the virtual list and rejects the old chrome paths.
