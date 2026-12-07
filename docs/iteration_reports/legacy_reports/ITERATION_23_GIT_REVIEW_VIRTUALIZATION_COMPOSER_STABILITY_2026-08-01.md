# Iteration 23 — Git Review virtualization and prompt-layout stability

## Scope

This iteration addresses four runtime defects observed after iteration 22:

1. a 2,000-addition/400-deletion file made the entire GPUI window sluggish;
2. stale command-validity diagnostics could survive after the composer was cleared;
3. mascot faces and state labels changed the occupied horizontal geometry;
4. the normal composer was replaced by a visually unrelated running footer while a command executed.

## Git Review performance diagnosis

The slowdown was not caused by Git parsing or mascot animation. The viewer cloned the complete
`GitReviewSnapshot`, cloned the selected `GitFileDiff`, cloned up to 5,000 diff lines and rebuilt a
retained GPUI subtree for every one of those rows on every workspace render. Any unrelated repaint
(menu hover, mascot frame, window event) therefore repeated thousands of allocations, text layouts
and element constructions on the UI thread.

The corrected rendering contract is:

```text
bounded Git worker
    -> immutable Arc<GitReviewSnapshot>
    -> compact row index cache (hunk/line coordinates)
    -> GPUI uniform_list
    -> only the visible fixed-height rows are materialized
```

Important properties:

- the snapshot is shared through `Arc`; rendering no longer deep-clones file bodies;
- the row cache stores indices, not duplicate line strings;
- all hunk, line and truncation rows use one 22 px height;
- `uniform_list` receives a stable `UniformListScrollHandle` and lazily asks only for the visible
  range;
- word-level spans are expanded only for visible lines and are not cloned/sorted during paint;
- the full-pane review surface suppresses construction of the occluded terminal/timeline tree;
- changing the selected file rebuilds only the compact row index and resets its list handle;
- binary and empty-file cards remain non-list surfaces;
- the existing 100,000-line hard boundary remains in force.

This follows the GPUI 0.2.2 large-list primitive rather than manually nesting thousands of `div`s.
The relevant primary API documentation is `gpui::uniform_list` and
`gpui::UniformListScrollHandle` on docs.rs.

## Other large UI paths audited

- The terminal timeline already caps materialized blocks and uses bounded terminal snapshots.
- Completion/history overlays already render a small selected window rather than every result.
- SSH/workspace panels use scroll containers, but their inventories are metadata rows and were not
  implicated by the profiler-by-inspection path found in Git Review. A future iteration should move
  extremely large host/workspace inventories to the same virtual-list primitive if real datasets
  demonstrate pressure.
- Mascot uses one workspace clock and only calls `notify` when a frame actually changes. It is not
  allowed to own a per-pane timer.

## Empty command diagnostics

The UI now clears path and command decorations, hides ghost completion and empties Input diagnostics
as soon as the editor becomes blank or whitespace-only. Submission updates the editor snapshot after
clearing the Input, so a late render cannot reuse the previous command's `Missing` diagnostic.
`CompletionBroker` also treats whitespace-only drafts as empty.

## Stable mascot geometry

The state label was removed from the compact title-bar control. The face now lives inside a fixed
52 px slot and the complete control uses a fixed 66 px width. Frame glyph width and state-label
length can therefore no longer move the mascot or adjacent controls. State remains represented by
face, border/tint and the AI/activity panel opened by click. Idle breathing was slowed to a subtle
1.25 frames per second at the default 10 Hz clock (`frame_hold = 8`).

## Stable composer while a command runs

For local non-fullscreen `InlinePassthrough`, the same composer shell remains mounted:

- CWD, branch and `+−` Git badges stay in place;
- the input surface keeps identical dimensions;
- the actual `InputState` is not rendered or focusable;
- the field shows `Command is running…`;
- `Terminal input` and `Interrupt` are available in the existing top-row control zone;
- terminal fullscreen/alternate-screen modes retain full capture and do not show the composer.

This avoids a layout discontinuity without pretending that the locked field can accept another
command before the shell returns to a verified prompt.

## Reproducible performance fixture

```bash
python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force
cd /tmp/nexus-git-review-stress
```

The fixture verifies a `+2000 / -400` working-tree diff. Open that repository in Nexus, click `+−`
and test scrolling, menus, mascot animation and window interaction with Instruments in a release
build.

## Manual acceptance

1. Open the generated 2,408-line patch and scroll from top to bottom.
2. Open/close menus while the viewer is visible; unrelated controls must remain responsive.
3. Toggle mascot animation and Reduced Motion; Git Review responsiveness must not depend on either.
4. Clear an invalid command and verify that no command-not-found popup remains.
5. Submit a local command that waits before output: composer geometry and Git/CWD chips stay fixed,
   the field reads `Command is running…`, then normal input returns at the next verified prompt.
6. Run an alternate-screen program and verify that terminal capture still replaces the timeline.
7. Observe mascot state changes; the face and adjacent title-bar controls must not shift.
