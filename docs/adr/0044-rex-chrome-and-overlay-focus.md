# ADR 0044 — Rex-style chrome, overlay focus ownership and compile-time Cactus

- **Status:** accepted (iteration 151)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0042 (line-exact timeline), ADR 0043 (Ghostty engine selection), iteration 148
  (minimal chrome, vertical tabs), iteration 151 report

## Context

Iteration 148 introduced the compact chrome, vertical tabs and Horizon themes. After using the build,
the maintainer reported a list of concrete visual failures: the tab strip still floats inside the
window padding, every custom tab colour fills the whole tab, the vertical rail disappears on the
Settings screen and traps the user, the macOS fullscreen layout still reserves traffic-light space,
the pane-header actions are text glyphs, Git Review replaces the pane instead of splitting it, the
command palette does not follow the theme, and a running TUI steals keyboard focus back from the
palette. Iteration 151 also had to finish the motion work deferred from 148 (tab add/close, split
completion jerk).

## Decision

### 1. The tab strip is full-bleed chrome, the tabs are one group

The window no longer pads the whole root. The title strip spans the window width and owns the
traffic-light inset; only the pane area is padded. Tabs render inside one rounded `surface_muted`
group with 2 px padding and 28–30 px pills. The active pill is a neutral raised surface with a thin
foreground border; inactive pills are transparent and hover to a faint foreground wash. Custom tab
colours are a 2 px strip at the bottom of the pill (`TabColor::strip`), never the tab body.

The tab slot uses a per-tab presence spring as `flex_grow`, so a new tab grows from zero while the
neighbours shrink continuously. A removed tab leaves a `ClosingTabGhost` in its slot and the ghost
shrinks before it is dropped. Ghosts are stepped in `WorkspaceView::render`, not in the horizontal
strip, so they also settle when the vertical rail is active.

### 2. Vertical tabs own the full height, on every screen

In vertical mode the compact top strip is deleted. The rail spans the full window height and its
first row hosts the session launcher, Hosts/SSH, command palette and new-tab actions. Terminal,
Settings and Hosts content all render to the right of the rail, so enabling vertical tabs can never
hide navigation. On macOS windowed mode the rail gets a top inset for the traffic lights; fullscreen
gets none. The horizontal strip uses the same rule on the left edge (`traffic_light_inset`).

### 3. Chrome overlays own keyboard focus explicitly

`PaneView` re-asserts focus for a foreground TUI so keystrokes cannot be lost. The command palette is
rendered beside the pane, so that guard stole focus back and every key went to the program. The pane
now carries `chrome_overlay_owns_focus`; the workspace syncs it from `command_palette_open` before the
pane paints, and the guard is skipped while it is set. The workspace root also captures `Esc` and
closes the palette before the TUI can see it.

### 4. Split geometry is flushed while the divider is still moving

The 148 follow-up was a visible jump at the end of a split animation: PTY/grid resize was deferred
while springs moved and applied only when every spring reported `settled`, so the reflow landed after
the motion stopped. The flush now runs when every spring is within 0.4 % of its target
(`SpringValue::near_target`), while the divider still has a few pixels to travel. The exact-settle
path remains the final authority; `reduce_motion` still snaps.

The remaining visible "completion flicker" had a different cause, found by recording frames and
instrumenting the layout: taffy (GPUI's layout engine) only distributes the whole free space when
the sum of a row's `flex_grow` factors is at least `1.0`. Two independent child springs converge to
`0.5 + 0.5`, which is repeatedly `0.99999994` in `f32`; that sum takes taffy's partial-fill branch,
which subtracts the row gaps a second time and leaves a gap-sized (12 px) hole at the end of the
row. The hole appears at the right edge of the right pane — the scrollbar edge — for a frame or two,
which reads as the pane "not deciding on a position". The render now normalizes the child factors to
`SPLIT_GROW_TOTAL = 2.0` (`split_grow_factors`), preserving the animated ratio while guaranteeing
the layout branch that fills the container. This applies to both axes; no raw spring position is
ever handed to `flex_grow`.

### 5. Theme is a product palette, including gpui-component widgets

The command palette painted `cx.theme().popover`, which stayed the library default near-black
regardless of the product theme. `nexus_ui::apply_component_theme` now maps the active `Palette` into
gpui-component's `ThemeColor`/`ThemeTokens` (popover, border, accent, list, selection, caret, tabs,
scrollbar) at startup and on every product theme switch. The palette element also receives the
product background/foreground/border directly so the first frame after a switch is already correct.

### 6. Git Review is a split, cwd is a file-manager link

Clicking the Git summary in the pane header splits the pane horizontally and opens the review in the
new right-hand pane via `PaneView::open_git_review_at(root)`, so a fresh pane does not have to finish
its own Git probe first. Diff rows are smaller by default (19 px row, 9.5 px text). Clicking the cwd
chip opens the folder in the platform file manager; SSH tabs do not attach the handler.

### 7. Cactus recommendations are opt-in at compile time

`nexus-ui`/`nexus-app` gain a `cactus` feature (off by default). `CACTUS_RECOMMENDATIONS` gates both
scheduling and the composer tip, so the default product build never asks the local model or its online
fallback for a command suggestion. The existing state machine stays compiled (it is inert), which
keeps the change reversible without a second composer shape.

## Consequences

- The pane header and tab chrome are now project-owned assets (`assets/icons/*.svg`), not font glyphs.
- The tab strip is content-sized; with many tabs it clips at the group edge exactly as before.
- Vertical tab rows open/close without the horizontal width trip; they still share the presence map,
  but the rail does not animate individual rows in this iteration.
- The palette must be re-synced on any future theme source that bypasses `apply_product_theme`.
- The active/inactive pill still reserves the close-button hit box, so titles never slide under `×`.
- Any animated flex layout in the workspace must go through `split_grow_factors` (or an equivalent
  normalization): raw spring positions can sum to just below `1.0` and make taffy leave a gap-sized
  hole at the end of the row. Tab presence springs are not flex-grow inside a gapped row, so they
  keep using raw positions.
- Scrollbars stay pane-owned overlays: a pane's `Scrollbar` never participates in layout and no
  ancestor may reserve a global gutter, otherwise the same class of width jump returns.
