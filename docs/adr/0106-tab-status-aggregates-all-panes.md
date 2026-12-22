# ADR-0106: Tab activity aggregates all panes in the tab

**Status:** accepted
**Date:** 2026-12-21
**Iteration:** 179

## Context

The horizontal tab strip and the vertical rail read activity, agent state and the Git Review title
only from `tab.active_pane()`. Splitting a tab and moving focus to an idle pane hid the running
spinner or dot even while a sibling pane still ran a program.

## Decision

1. `Tab::activity_summary(cx)` visits every pane in the tab. It counts panes with a running job,
   keeps the focused pane's live agent state first (then any other pane's), and computes activity:
   running if any pane runs, else unread failure, else unread success, else idle.
2. Both tab strips use the summary for the spinner, the clickable status marker and the title
   gutter. Focus switching inside the tab no longer changes the status.
3. `tab_status_indicator` draws one dot per running pane for 1..3 running panes; later dots overlap
   to the right by 4 px and are slightly dimmer. While the spinner is visible the dots are hidden
   as before. The horizontal title gutter grows by the extra dot width so the name never sits
   under them.
4. While Git Review is open in the focused pane, the tab primary name is `Git`
   (`PaneView::git_review_tab_title`, resolved by `focused_pane_tab_title_with_review`). The dim
   path stays the pane working directory.

## Alternatives

- Read only `tab.group`: rejected; the tab already owns the pane list and the summary keeps the
  rule in one place.
- Draw arbitrary dot counts: rejected; three dots cover the common split layouts without growing
  the gutter without bound.

## Consequences

- Activity, spinner and unread markers stay visible across pane focus changes.
- `focused_pane_tab_title` keeps its old signature and delegates with `None` for the review title,
  so existing callers and tests stay valid.
