# ADR-0101: Git Review refreshes from the visible pane's Git context and HEAD signature

**Status:** accepted
**Date:** 2026-12-19
**Iteration:** 177

## Context

The Git Review split pane loaded a snapshot when it opened. The line counters and badge already
updated because `git_watch` polled the Git context every 1.5 s, but the review body stayed frozen
after a commit, reset or file edit. Three causes were found:

1. `request_git_refresh` only updated `controller.git_context`; it never re-requested the review
   snapshot.
2. `git_watch` polled only `tab_active` (the focused leaf), so a review pane beside a focused
   terminal pane in the same tab did not poll at all.
3. The initial implementation consumed the new HEAD signature before the review refresh actually
   ran; if a load was in flight the refresh was skipped and the next poll saw no change.

## Decision

1. **Visible tab is separate from active pane.** `PaneView` tracks `tab_visible` (any pane of the
   active tab, set by `WorkspaceView::sync_tab_activity`) and `tab_active` (focused leaf).
   `git_watch` polls when `tab_active || (tab_visible && git_review_open)`.
2. **Refresh on Git context or HEAD change.** After a Git context response, the pane compares the
   new context with the previous one and compares a cheap `.git/HEAD` + referenced ref signature
   (`git_watch_signature`). If either changed while the review is open, it silently re-requests
   the snapshot for the new repository root.
3. **Silent refresh preserves scroll and is idempotent.** A silent request sets
   `git_review_refresh_pending`, keeps the last good diff if it fails, applies a changed snapshot
   by rebuilding render rows while saving/restoring the vertical and horizontal offsets, and is a
   no-op when the new snapshot equals the displayed one. The HEAD signature accepted with a
   snapshot is the one captured when that request was sent, so a commit during the load triggers a
   second refresh on the next poll.
4. **Focus routing handles the open review.** `route_focus` gives keyboard focus to
   `git_review_focus` when the review is open, and the review overlay/wheel surface no longer use
   `.occlude()` (which inserted a `BlockMouse` hitbox in front of the pane card's capture listener
   and blocked click-to-focus). Wheel and mouse handlers in the wheel surface stop propagation so
   the scroll and click are not applied twice.

## Alternatives

- Poll Git Review on a fixed timer from the workspace: rejected. It would run Git diff work
  regardless of whether a Git context/HEAD changed and would not know which pane owns the review.
- Re-request on every Git poll: rejected. It would rebuild rows and trigger Git diff processes every
  1.5 s even when nothing changed; the comparison keeps idle reviews free.
- Rebuild the review surface (reset scroll) on refresh: rejected. Losing the user's scroll position
  after a commit makes the diff hard to continue reading.

## Consequences

- Easier: the diff stays current after commits, resets and working-tree edits, and clicking the
  review text focuses the pane like the header does.
- Harder or more costly: each 1.5 s poll does one small `.git/HEAD` + ref file read per visible pane
  and one Git context request; a review refresh only runs when the context or HEAD changed.
  The signature is best-effort for unusual Git layouts (for example packed refs without a loose ref
  file): the Git context comparison still catches working-tree changes in that case.
- What must be maintained or verified later: Git Review refresh preservation tests belong near the
  scroll/render-row tests; the visual stand should commit in a fixture repo after opening Git
  Review to confirm the diff clears without moving scroll.
