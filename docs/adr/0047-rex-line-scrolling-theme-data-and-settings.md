# ADR 0047 — Rex-grade line scrolling, theme data and the Settings surface

- **Status:** accepted (iteration 154); the whole-row *viewport* and partial-row clip are
  superseded by ADR-0071 (iteration 163). Line-oriented scrolling, the theme registry and the
  Settings surface remain in force.
- **Date:** 2026-12-08
- **Supersedes:** none
- **Related:** ADR 0041 (theme registry), ADR 0042 (line-exact timeline), ADR 0044 (Rex chrome),
  iteration 154 working document and report

## Context

Iteration 154 had to close three product gaps against Rex:

1. terminal scrolling moved by pixels, so every rest position could show a clipped top or bottom
   row and a trackpad swipe felt opposite to the familiar terminal direction;
2. themes lived partly in Rust and there was no dark/light pair or default;
3. Settings did not read as a Rex screen: no theme rails, no interface-mode cards and no
   typography preview block.

The implementation keeps one scroll model (`ListState`, ADR 0042), one theme registry
(`nexus-domain::theme`, ADR 0041) and the full-window Settings fallback chosen for this iteration.

## Decision

### 1. Line scrolling is the default, pixel smoothness is opt-in

`TerminalConfig::scroll_mode` is `Line` by default. A capture-phase `window.on_mouse_event`
listener on the timeline consumes wheel events in line mode and returns `false` in `Smooth` mode,
where gpui's native pixel scroll stays untouched. `NEXUS_SCROLL_MODE=smooth|line` is a support
override.

`line_scroll_step` quantizes the pixel delta to whole visual rows and carries the sub-row
remainder between events, so momentum frames keep accumulating. A notched wheel reports lines and
is multiplied by three rows; a trackpad reports pixels and keeps its native momentum.

The step is returned in `ListState::scroll_by` units: **negative moves toward earlier history**.
GPUI's native list handler computes `new_scroll_top = scroll_top - delta.y`, so a wheel-up gesture
is a negative relative step. The first implementation forwarded the delta without the sign flip
and scrolled opposite to every other gpui list; iteration 154's closing pass fixes that.

### 2. The viewport is an integer number of rows

> Superseded by ADR-0071: the list now follows the live card height and the scene overlay clips to
> the list's real bottom. Row orientation is enforced only where it belongs — the scroll offset
> and the PTY `rows` calculation.

`timeline_row_viewport` stores the timeline height measured by the overlay canvas, rounded down to
a whole number of rows. The virtual list is rendered with that explicit height and `flex_none`;
the card keeps the sub-row remainder as a bottom inset instead of stretching the list into a
clipped row. Because the height is measured from the container, not from the list, shrinking the
list cannot feed the measurement back.

Consequences:

- a bottom-pinned tail starts on a row boundary and leaves the remainder below the last row;
- a row only appears when the height grows past the next row boundary, matching Rex;
- a short Blocks session is bottom-pinned: the empty space sits above the content. The classic/
  capture surface is a different render path and is untouched, so its own alignment is preserved.

### 3. The tail follows the newest block; only non-tail offsets snap

The list is a bottom-aligned `ListState`, but Warp's default is stronger than static bottom
alignment: it is `FollowsBottomOfMostRecentBlock`. The timeline therefore enables
`FollowMode::Tail`. Layout pins the bottom of the newest item to the viewport bottom on every
frame, so a running command grows upward from the bottom and new output never needs a manual
`scroll_to_end`.

Consequences:

- the tail sentinel must stay a sentinel. `schedule_row_snap` still snaps a concrete, non-tail
  sub-row offset with `snap_scroll_offset`, but `maybe_snap_timeline_rows` never converts the
  sentinel to `{first_visible, 0}`. That conversion (the first 154 implementation) silently
  stopped tail following after submit; the PTY wakeup gate then saw "not at tail" and dropped
  every redraw until the user scrolled.
- `timeline_at_tail` and the PTY wakeup gate treat `is_following_tail()` as authoritative, with
  `is_scrolled_to_end()` and the measured last item as fallbacks.
- submitting a command, the latest-block jump button and tab activation re-engage follow; an
  explicit wheel gesture stops following, and revealing an older block's footer pauses it so the
  next layout cannot snap the viewport back to the newest block.
- every virtual item is a whole number of rows, so the row-quantized list height already gives a
  row-aligned viewport at the tail. The status band (`cwd · duration · exit`) is exactly one row,
  the command container gets half a row of padding above and below, `timeline_row_span` keeps the
  diagnostics pill at one row, and a plain completed block collapses its footer to 0.

### 3-live. A running block owns only the rows its command wrote

Warp's blocks own their content model. The authoritative terminal surface has to derive the live
extent from a grid instead, and that requires discipline around damage. Ghostty reports damage in
viewport rows; a screen scroll or a full repaint marks every visible row dirty even though only the
cursor row was written. Folding that batch into the block made a running `ping` own the previous
`ls` command and its listing, grow to the blank rows below the cursor, duplicate the command in its
output, and push the real divider off screen.

The invariant is: a block's output starts at or below the row after the prompt/command row and ends
at or above the cursor. Concretely:

- `BlockAnchor` keeps `floor_absolute_line` from submit; trusted `C`/resize re-anchoring is clamped
  to it, so the prompt and the PTY echo can never become output row zero.
- a partial, non-scrolling write may grow the extent from its damaged rows (cursor-addressed
  redraws still work);
- a scroll or `VtDirty::Full` bounds the extent by the cursor only; blank screen rows and content
  that merely shifted upward are not output;
- the alacritty surface applies the same `scrolled`/`damage_full` guard to its parser damage.

This keeps the running block equal to the command's own rows, so the divider between command and
output is stable and the next command cannot steal the previous transcript.

### 3-normalized. One row height, normalized to the layout grid

The user-facing line-height is a ratio (`font_size × line_height`), but GPUI snaps every
laid-out length to a whole device pixel. The real config `font_size = 12`, `line_height = 1.22`
therefore paints 14.5 CSS px per row at 2x while the raw product is 14.64. Using the raw product
for the list viewport, chrome or row clipping made the geometry disagree with the painted items:
a full 14.5 px output row failed the "one whole row" test and was dropped, so a command showed
while its output was blank.

`normalize_terminal_row_height` applies GPUI's half-toward-zero device-pixel rule to the product
and the pane stores it once per render. `TimelineVirtualRenderState::row_height` carries that
value to the virtual list viewport, block chrome, output rows, direct-scene overlay, PTY cell
height and hit testing. The composer and Settings preview keep their own text metrics. At 2x the
1.22 config normalizes to 14.5; at 1x to 15.0. Any in-range line-height therefore renders without
a sub-pixel mismatch.

### 3a. The direct scene overlay clips to whole rows at the list edge

Quantizing the list is not enough on its own. Terminal glyphs are painted by a pane-level canvas
(`render_terminal_viewport_scene_overlay`) that is a sibling of the virtual list, so the list's own
content mask does not apply to it. GPUI lays out an item as soon as its top enters the list
viewport; when a scrollbar drag or keyboard page leaves `offset_in_item` off the row grid, the last
item crosses the list edge, the list clips only its background, and the overlay paints the whole
glyph row into the sub-row slack above the composer. The composer then cuts the row in half.

`terminal_scene_row_clip` intersects each scene with `floor(available / row) * row` and rounds the
clip to the scene's own row grid: `ceil` for the top edge and `floor` for the bottom edge, with a
small epsilon so exact `f32` row boundaries stay exact. A row that does not fit entirely is
dropped, and the untouched surface remains as the inset. This is enabled only in line mode; smooth
mode deliberately keeps partially visible pixel rows.

Consequences: even a mid-drag viewport (which still does not snap) never paints a cut glyph row at
either edge, and the blank sub-row is the accepted placeholder until the next whole row fits.

### 4. Themes are data, with a dark/light pair and a system mode

`assets/themes/nexus-themes.json` (`nexus-terminal-themes/1`) is the only runtime source: the three
historical palettes followed by the 41 Rex themes, each with UI tokens, terminal tokens and 16 ANSI
colors. `scripts/port-rex-themes.py` regenerates it deterministically from the Rex export and keeps
edited legacy entries.

`nexus-domain::theme` embeds the file with `include_str!`, parses it once into a `OnceLock`, and
exposes `theme_list`, `theme_by_key` and `set_active_theme_key`. Parsed key/name strings are leaked
once (bounded, 88 short strings) so `Theme` stays `Copy` and accessors remain allocation-free.

`AppearanceConfig` gains `appearance_mode` (`system|light|dark`), `dark_theme` and `light_theme`.
The default pair is `merino-dark`/`merino-light`. The old `theme`/`sync_with_os` keys are read once,
mapped into the matching slot and cleared; an unknown legacy value keeps the Legacy palette. In
System mode the window appearance selects the slot; choosing a theme never forces the mode.

### 5. Settings follows Rex

The Settings tab is gone; Settings is a full-window screen with a slim titlebar and the Settings
section removed from the tab strip. The sidebar uses 12 white SVG icons on saturated gradient tiles
interpolated with `gpui::ColorSpace::Oklab`. The Appearance section uses three large interface-mode
cards with miniature window previews, an accent ring and a caption (System/Light/Dark), replacing the
segmented pill row.

Themes are two horizontal rails (Light Mode, Dark Mode) with large live preview cards (`Aa`, a
terminal thumbnail, ten ANSI dots), a visible horizontal scrollbar and an accent ring on the active
card. The default theme sorts first, Rex themes follow alphabetically and the three compatibility
palettes sit last.

The Terminal section has a Rex typography block: a searchable font chooser, Font style / Font size /
Weight / Line height columns and a live terminal preview in the configured face and active theme.

Pane chrome is rounded to 10 px with a background gutter and an invisible divider. The pane header
is a fixed 28 px slot. The left title/cwd always renders and fades with the inactive content; the
right-side controls render only for the focused pane or the pane under the pointer, so hovering
never reflows the PTY. Both states keep the normal terminal-background header colour; an inactive
pane no longer swaps in a gray surface strip. Closing a pane re-balances the remaining children of
its axis to equal shares, so closing one of three equal panes leaves a 50/50 split rather than
2/3 + 1/3. The close is animated in place: the leaf keeps a zero flex target, the closing axis is
retuned to the critical `close_config` (≈200 ms) and its two touching dividers collapse with the
slot, while the whole card (border, background, header and frozen content) fades over the still
live session. The leaf is removed only after the fade, so no overlay or empty frame can paint over
a neighbour. Unmaximizing seeds the same curve from the maximized ratios. Spring steps integrate at
most one display frame, so an idle window cannot collapse a whole close into its first frame, and
the timeline follows the live card height during the animation while row-snap waits for the
settled frame. Restored panes are marked by a compact `R` badge left of Blocks instead of a
centered banner; the badge tooltip keeps the previous CWD and command count. Tabs use the same
close idea: the removed pill keeps its title and width, fades and clips to zero on `close_config`,
and the surviving pills spring to their new slot widths. A minimum ghost width is forbidden
because it leaves a visible empty slot long after the title has gone. The header uses a width cascade: the left
block shrinks and ellipsizes, while path/git, Blocks, Duplicate, Maximize and the split icons drop
out in that order; the right block never shrinks and the close button is pinned last. The
Blocks/Classic label shows the **current** mode.

### 6. Sessions are tab groups bound to an endpoint

Rex's session is not a tab: it is a named workspace that owns a tab strip and lives on a specific
host. Iteration 155 introduces that model without moving PTYs out of the process yet.

- `SessionRecord` (in `nexus-domain`) carries `id`, `label`, `endpoint`, `root_cwd`, optional
  project-workspace id, the tab ids and the active tab. `SessionEndpoint` is `Local` now and
  `RemoteDaemon { host_id }` in 157; the endpoint lives on the record, so the daemon can reuse it
  without `nexus-ui`.
- The live UI keeps one flat `tabs: Vec<Tab>` and puts the ownership edge on `Tab.session_id`. The
  render path filters by the active session, and `rebuild_session_links()` derives the record's tab
  list after create/close/drag/restore. Keeping one storage vector avoids duplicating every tab
  operation while still making session membership a first-class invariant.
- Topology schema 4 adds `sessions` and `active_session`, and `PersistedTabState::session_id`.
  `load()` migrates every older archive into one `Main` session; a tab with a corrupt owner is
  re-homed on a real record instead of creating an unreachable one.
- The session selector is the leftmost pill in the tab strip. Its dropdown follows the Rex shape:
  anchored under the pill, `Filter or create…`, a `This Mac` group, checked active row, `⌘1…⌘8`,
  New Session `⌘N`, Add Remote Host. The row context menu owns New Tab in Session, Rename, Move Up,
  Move Down and Close.
- New Session generates an `adjective-noun` label from a local 64 × 64 word table with collision
  checking. Typing into the filter creates a named session when nothing matches.
- Closing a session with live foreground work asks first and names the affected panes; only that
  session's panes are terminated. Inactive sessions remain metadata-only until activated.
- Project Workspace activation maps one workspace to one session: an existing binding is focused,
  a missing one is created, and tabs restored without an owner are adopted instead of duplicated.

Because `Cmd+Shift+N` already belongs to the Hosts/session launcher (iteration 18), Rex's Cmd+N is
given to New Session and New Tab moves to `Cmd+Alt+N`. `Cmd+K` opens the switcher; Clear Terminal
moves to `Cmd+Shift+K`.

## Measurements

The scroll sample below comes from the real visual harness on a 20 000-line `seq` session. The
harness gained an in-app `scroll:X,Y,DX,DY[,lines]` input that dispatches a real `ScrollWheelEvent`
without OS Accessibility permissions.

| Metric | Value |
|---|---|
| A single 120 px event at the tail | 10 rows (row height 12), no anchor jump |
| Eight 120 px events | 80 rows |
| `render_average_ms` (steady scroll sample) | 0.038–0.052 |
| `render_max_ms` (steady scroll sample) | ≈0.1 |
| Live trackpad stream during the run | `19963` → `18852` → later events; rows aligned |

Direction is verified twice: `line_scroll_step` pins the sign against GPUI's `scroll_top - delta.y`
convention, and the in-app wheel input moves the viewport toward earlier history for a positive
delta. A live trackpad stream during the same run reproduced the same direction and kept every row
aligned.

Visual evidence: `/tmp/nexus-visual-154z/tail.png` shows `19963` fully visible at the top and
`20000` fully visible at the bottom of a 20 000-line session.

## Consequences

- Trackpads and notched wheels now scroll in the same direction as every other gpui list and as
  conventional terminals.
- Line mode never paints a clipped glyph row at the top or bottom of the viewport, including
  while a scrollbar drag or keyboard page is in progress. A row that does not fit entirely is
  dropped and the sub-row is a blank inset. The only content allowed in the bottom inset is a
  short block footer, which is chrome rather than output.
- The configured line-height is a suggestion, not a layout unit: the effective terminal row is
  normalized to the device-pixel grid and used consistently, so a value such as 1.22 cannot make
  the row quantizer and the painted items disagree.
- Resizing changes the row count only when the viewport crosses a row boundary.
- Smooth mode still exists, but inside the row-quantized viewport; switching back to line mode
  snaps on the next wheel event.
- Drag scrolling and keyboard paging remain pixel-based and do not snap the scroll offset at
  rest. That is a known limitation, not a regression, but it can no longer show a partial row:
  the overlay row clip enforces whole-row painting at both edges.
- The classic/capture surface keeps its own alignment and scrolling; the row grid is a timeline
  (Blocks) property.
- A separate Settings window remains deferred to **158-A**. Iteration 154 ships the full-window
  fallback: `Cmd+,` swaps `WorkspaceScreen::Settings` into the main window, the tab is gone, and
  Done/Esc returns to the terminal. 158-A extracts `SettingsView`, opens a real second window,
  moves config to a shared store and adds a harness window selector; the current screen stays as
  the headless fallback. The plan and acceptance criteria live in
  `docs/working/nexus-terminal-iteration-158-working.md`.

## Rollback

1. Set `NEXUS_SCROLL_MODE=smooth` for a single session; no rebuild.
2. Revert `timeline_row_viewport`/`schedule_row_snap` to the plain `scroll_to_end` path if the
   viewport inset is undesirable; the theme work is independent.
3. Theme data can be regenerated with `scripts/port-rex-themes.py`; the registry tolerates missing
   entries by falling back to the Legacy palette.
