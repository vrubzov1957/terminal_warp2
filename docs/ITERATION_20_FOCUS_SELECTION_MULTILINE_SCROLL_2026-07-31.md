# Iteration 20 — focus-scoped selection, bounded multiline input and panel overflow

Date: 2026-07-31

## Scope

This iteration addresses four interaction defects without changing the terminal, SSH, Project Workspace or Remote Edit ownership boundaries:

1. the unified SSH/Workspaces side panel could exceed the window without a reliable vertical scroll owner;
2. pane-level Select All intercepted Cmd/Ctrl+A even while the native composer was focused;
3. whole-block focus remained visually latched after the user moved to another control;
4. multiline history commands were flattened and the composer viewport did not consistently represent recalled lines.

## Side-panel overflow

Each section now owns one full-height `overflow_y_scrollbar` surface. Search, forms, notices, SFTP browser state, transfer state and inventory rows participate in the same natural-height content flow. This avoids the previous nested flex/list arrangement in which the nominally scrollable child could receive an unconstrained height and therefore never overflow.

SFTP drop handling is unchanged. Only the visible SSH remote-directory target accepts operating-system file drops; the Project Workspace section remains navigation/configuration only.

## Selection ownership

The composer remains the sole owner of draft text. When it is focused, the combined `NexusPrompt && Input` and `NexusOverlay && Input` bindings dispatch the input component's native `SelectAll` action. Pane transcript handlers explicitly decline Select All and Copy while composer focus is active.

A left click in the timeline moves interaction scope away from the composer. Cmd/Ctrl+A then creates the existing full-transcript selection and the existing transcript copy path remains available. This is a focus/interaction routing change; the transcript byte-range model is unchanged.

## Transient block focus

Whole-block focus is a navigation affordance, not persistent application selection. Composer focus, timeline background interaction and any left-click elsewhere in the workspace clear the current block highlight. A block-header handler runs after capture and can set the clicked block again, preserving normal direct selection.

Transcript text selection is intentionally independent and is not discarded merely because whole-block focus is cleared.

## Multiline composer state

History draft and history-list display now use separate projections:

- draft insertion normalizes CRLF/CR to LF and trims only outer record separators;
- internal newlines, indentation, backslashes and blank lines remain editor content;
- list rows use a compact one-line preview with `↵` separators.

Both the lightweight startup textarea and enhanced Bash/Zsh code editor are configured for three rows. Rendered height follows explicit line count from one through three rows. A command with more than three lines keeps a three-row viewport and relies on the input component's internal scroll state and caret tracking.

## Validation status

Static contracts cover the two side-panel scroll surfaces, Input-owned Select All bindings, focus state, block-focus clearing, multiline preservation and the three-row cap. Native compilation and macOS GPUI behavior still require target-machine validation.
