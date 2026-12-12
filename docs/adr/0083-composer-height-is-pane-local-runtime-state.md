# ADR-0083 — The composer's manual height is pane-local runtime state

- Status: accepted
- Date: 2026-12-12
- Iteration: 169

## Context

The composer grip stored its manual height in `AppConfig::appearance.composer_height`, and
`PaneView::apply_config` assigned that shared config to every pane. Two visible defects followed:

1. The minimum manual height was `COMPOSER_MIN_MANUAL_HEIGHT = 72` while the empty composer's
   natural height is `COMPOSER_CHROME_HEIGHT + COMPOSER_MIN_EDITOR_HEIGHT = 36`. A drag that started
   at the natural height therefore clamped to exactly twice the natural panel, and the panel could
   never be smaller. Users read this as "the composer doubles when I touch the grip".
2. One pane's manual height leaked into every other pane on the next `save_config` →
   `apply_config` cycle, including panes in other tabs, because the value lived in the shared
   config rather than in the view that the user resized.

## Decision

1. `PaneView` owns `composer_manual_height: Option<f32>` as runtime state, next to the rest of the
   per-pane geometry. `None` means Auto.
2. The manual minimum is the natural one-row height. A measured height within a 4 px band of the
   natural height returns `None`, so shrinking the panel back to one row is a real reset to Auto
   instead of a stuck manual value.
3. `AppConfig::appearance.composer_height` stays as the startup default and the persisted value.
   `save_config` still copies the active pane's height into it, but `apply_config` no longer
   changes live composer geometry: a config reload applies typography and colours, not this pane's
   gesture.
4. A double-click on the grip clears the manual height.

## Consequences

- The grip can only grow the panel and can always return it to one row; there is no hidden floor
  at twice the natural height.
- Resizing one pane, saving settings, or switching tabs leaves every other pane's composer alone.
- The persisted default is still restored on the next launch, because the config value remains the
  initial value for a newly created pane.
- Tests: `composer_drag_never_snaps_to_double_the_natural_height` pins the drag mapping; the
  harness runs `tmp/visual-169-height5` and `-height6` pin the visible geometry.
