# Iteration 154 report: Rex line scrolling, theme data and the Settings surface

**Project:** Nexus Terminal · **Date:** 2026-12-08 · **Working document:**
`docs/working/nexus-terminal-iteration-154-working.md`
**ADR:** `docs/adr/0047-rex-line-scrolling-theme-data-and-settings.md`

## Status

**SUCCESS**, with one accepted scope decision: Settings is the full-window fallback rather than a
separate OS window (deferred to **158-A**, planned in
`docs/working/nexus-terminal-iteration-158-working.md`). The wheel direction, row grid and tail
alignment are covered by the in-app `scroll:` harness input, the unit tests and the visual
evidence.

## What was done

1. **Line scrolling is the default — done.** `TerminalConfig::scroll_mode = Line`; the timeline
   consumes wheel events in a capture-phase listener, quantizes to whole rows, carries the
   remainder and treats a notched line as three rows. `smooth` remains available and is off by
   default; `NEXUS_SCROLL_MODE` is the support override.
2. **Wheel direction corrected — done.** `line_scroll_step` now returns `ListState::scroll_by`
   units by negating the wheel delta, matching GPUI's native `scroll_top - delta.y`. The previous
   pass forwarded the delta directly, so trackpads scrolled opposite to every other gpui list.
3. **Row-quantized viewport — done.** `timeline_row_viewport` measures the timeline and renders the
   list shorter than the card by less than one row. The remainder is the bottom inset; the first
   visible row starts at a fixed top position and no row is clipped at either edge.
4. **Tail and jump snapping — done.** `schedule_row_snap`/`maybe_snap_timeline_rows` convert the
   bottom sentinel to the first visible item after two paint passes; non-tail wheel steps use
   `snap_scroll_offset` for item-internal phases. `timeline_at_tail` tolerates the inset so
   new-output follow survives the first gesture.
5. **Themes are data — done.** `assets/themes/nexus-themes.json` contains 3 compatibility palettes
   and 41 Rex themes; `scripts/port-rex-themes.py` regenerates it. `nexus-domain::theme` parses the
   embedded file once and exposes the registry; no runtime palette table remains in Rust.
6. **Dark/light pair and System mode — done.** `appearance_mode`, `dark_theme`, `light_theme`;
   Merino is the default pair. Legacy keys migrate once; unknown legacy values keep the Legacy
   palette. Window appearance selects the slot in System mode.
7. **Settings redesign — done.** Full-window screen, slim titlebar, 12 white SVG icons on saturated
   Oklab gradients, grouped cards, animated toggles, three interface-mode cards with miniature
   windows, Light/Dark theme rails with live preview cards (default first, visible scrollbar) and a
   typography block with a live terminal preview.
8. **Pane chrome and headers — done.** Rounded cards, background gutter and a fixed 28 px header
   slot. The left title/cwd always renders and fades with the inactive content; the right-side
   controls appear only for the focused pane or the pane under the pointer, so hover never reflows
   the PTY. An inactive header keeps the normal terminal-background colour instead of a gray strip.
   A Blocks/Classic label reports the current mode. Closing a pane re-divides the remaining
   children of its axis equally: 3 → 2 panes is 50/50, not a stale 2/3 + 1/3. The close itself is
   a spring transition: `begin_close` keeps the leaf with a zero flex target, survivors flow to
   their equal shares, and the card fades while clipping a frozen pre-close content size until
   the springs settle. The closing axis uses the snappier critical `close_config` (≈200 ms), the
   session stays alive until the fade ends, and the two dividers touching the closing child
   collapse with it; otherwise the card lingered as an empty gray strip and its 17 px boundary
   disappeared in one frame. Unmaximizing seeds the same curve from the maximized ratios, so the
   exit shrinks the wide pane and grows its siblings without cross-fading one over another.
   `SpringValue::step` clamps a stale idle delta to one display frame, so a close always starts
   from the visible position instead of snapping when the window had been idle. Headers
   degrade by width with a strict cascade (path/git 460, Blocks 390, Duplicate 270, Maximize 240,
   splits 170): the left block shrinks and ellipsizes, the right block never shrinks, and the
   close button is pinned last at every width. Restored sessions are marked by a compact `R`
   badge immediately left of Blocks (tooltip keeps the previous CWD and command count); the old
   "Reopened" banner is gone from both timeline paths. Tabs close with the same motion: the
   removed pill keeps its title and shrinks/clips to zero while the surviving pills spring to
   their new widths, replacing the old 24 px ghost slot that lingered for 1-2 seconds. Tab labels
   are ellipsized against the settled width; the pill clips during motion, so the label string
   and its shaped runs do not churn on every animation frame. Per-child trailing margins replace
   the container gap, and the ghost's margin fades with it, so the `+` button does not jump one
   gap when the ghost is finally removed. Classic mode no longer renders the explanatory
   "Classic terminal · keyboard input is sent directly to the PTY" strip or its duplicate Blocks
   button; the pane header already reports the current state and owns the toggle.
9. **Every block row is on the terminal grid — done.** The service band (`cwd · duration · exit`)
   is exactly **one** terminal row; its muted text is nudged to the lower part of that row (15% of
   the row, ≈2 px) so a couple of pixels of air sit above the divider. The command container gets
   half a row of padding above and below; the two halves sum to exactly one whole row, so the
   visible command/output gap is half a row instead of a too-tight zero or a too-airy full row.
   `timeline_row_span` keeps the diagnostics pill at one row, `timeline_chrome_height` rounds the
   footer/running reserve, and a plain completed block collapses its empty footer to 0. Hit-testing
   uses the same one-row status plus half-row command offset. At row 12 the only measured item
   heights are 0, 12 and 36, and a three-row wrapped command measures 60 — no virtual item is off
   the grid. This mirrors modern terminal cell-height/leading controls while keeping the row unit
   fixed for predictable scrolling.
10. **Partial edge rows are never painted — done.** The terminal glyphs are painted by a
    pane-level direct-scene overlay that is a sibling of the virtual list and only sees the outer
    timeline mask. The list lays out an item as soon as its top enters the viewport, so a scrollbar
    drag or keyboard page (both remain pixel-based) could leave the last item crossing the list
    edge: the list clipped its background, but the overlay painted the whole glyph row into the
    sub-row slack above the composer and the composer cut it in half. `terminal_scene_row_clip`
    now intersects each scene with the row-quantized list height and rounds its top/bottom clip to
    the scene's own row grid (`ceil`/`floor`). A row that does not fit entirely is dropped and the
    sub-row stays a blank inset until a whole row fits. Line mode only; smooth mode keeps pixel
    rows.
11. **Configured line height is normalized to the painted grid — done.** `font_size ×
    line_height` is often fractional (the real config uses 12 × 1.22 = 14.64), while GPUI snaps
    every laid-out length to a whole device pixel (14.5 at 2x). The raw product was used for the
    list viewport, chrome, scene rows and the overlay clip, so a full 14.5-high output row was
    considered "not one whole row" and was dropped: the command showed, the output stayed blank.
    `normalize_terminal_row_height` applies the same half-toward-zero rule as `Window::pixel_snap`,
    and `TimelineVirtualRenderState::row_height` carries that single value into the list viewport,
    block chrome, output rows, direct-scene overlay, PTY cell height and hit testing. Any in-range
    line-height now renders; the composer and Settings preview keep their own text metrics.
12. **Contracts — done.** `iteration_154_contracts()` guards the scroll mode, the theme file (41 Rex
    entries, 16 ANSI colors, UI tokens), the rails/mode cards/typography markers, the current-mode
    label, the 12 icons and the row-grid/chrome/overlay-clip/row-normalization markers.
13. **Running blocks are bounded and follow the tail — fixed.** The post-delivery `ping 8.8.8.8`
    report exposed two coupled defects. Ghostty reports damage in viewport rows, and a scroll or a
    full repaint marks every visible row dirty; folding that batch into the live block extent made
    the block start on the previous command (`❯ ls` plus its listing) and end on the blank rows
    below the cursor. The prompt/echo could also become output row zero when the trusted `C`
    boundary landed before the echo newline. Blocks now keep a submit-time floor (the row after the
    prompt), trust partial damage only when the write neither scrolled nor reported full damage,
    and otherwise bound the extent by the cursor. The same guard is applied to the alacritty
    surface. Separately, the virtual timeline never enabled GPUI `FollowMode::Tail`; after submit,
    the row-snap converted the tail sentinel to a concrete item top, so new rows stopped moving the
    viewport and PTY wakeups were gated off until the user scrolled. The list now owns follow mode:
    the sentinel is left alone at the tail, `timeline_at_tail` and the wakeup gate consult
    `is_following_tail()`, the latest-block jump re-engages follow, and only an older block's footer
    reveal pauses it.

## Verification

| Command / check | Result |
|---|---|
| `cargo fmt --all -- --check` (1.99.1) | passed |
| `cargo check --workspace --all-targets` | passed |
| `cargo test --workspace` | 803 passed, 0 failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed |
| `python3 scripts/static-validate.py` | passed, including `iteration_154_contracts()` |
| Unit: `iteration_154_line_scroll_quantizes_and_carries_remainder` | passed; sign, remainder, notched ×3 and item-phase snap |
| Visual: Appearance mode cards | `/tmp/nexus-visual-154j/appearance.png` |
| Visual: sorted light rail, Merino Light active | `/tmp/nexus-visual-154k/themes-light.png` |
| Visual: sorted dark rail, Merino Dark active | `/tmp/nexus-visual-154l/themes-dark.png` |
| Visual: light-slot switch | `/tmp/nexus-visual-154m/theme-switch.png` |
| Visual: Abyssal Trench live switch | `/tmp/nexus-visual-154n/theme-abyssal.png` |
| Visual: active + hovered pane headers | `/tmp/nexus-visual-154o/pane-hover.png` |
| Visual: inactive split header | `/tmp/nexus-visual-154bm/split.png`; dimmed title/cwd, no right-side controls, same header colour `(13, 17, 23)` |
| Visual: 3 panes → close one | `/tmp/nexus-visual-154bn/after.png`; two equal cards after the close, inactive title visible |
| Visual: four/six narrow panes | `/tmp/nexus-visual-154bo/four.png`, `/tmp/nexus-visual-154bq/six.png`; active header degrades to the split icons (four) or title + × only (six), × stays pinned |
| Visual: close springs | `/tmp/nexus-visual-154br/app-captures/`; three equal panes → close → two equal cards, no overlay |
| Visual: unmaximize springs | `/tmp/nexus-visual-154bs/app-captures/app-0080.png`, `restored.png`; siblings grow from the maximized pane with no ghost |
| Unit: 3 → 2 and 4 → 3 close shares | passed; remaining panes are equal (50/50, 1/3 each) |
| Unit: header width cascade | passed; `pane_header_fit` hides path/git → Blocks → Duplicate → Maximize → splits in order, close always rendered |
| Unit: animation timing | passed; `close_spring_reaches_the_target_without_a_long_tail` and `idle_gap_does_not_snap_a_retargeted_spring` |
| Unit: divider collapse | passed; only the two boundaries touching the closing child use the close progress |
| Visual: close keeps content | `/tmp/nexus-visual-154bu/app-captures/app-0067…0069.png`; terminal text remains visible and clipped while the card shrinks |
| Visual: restored-session layout | timeline no longer pins to the previous row-quantized height during `layout_animating`; row snap runs once on the settled frame |
| Visual: restored badge | `/tmp/nexus-visual-154bz/restored.png`; `R` chip left of Blocks, no "Reopened" banner |
| Visual: tab close | `/tmp/nexus-visual-154cb/app-captures/app-0049…0053.png`; titled ghost shrinks to zero, survivors expand, no empty slot |
| Visual: classic mode | `/tmp/nexus-visual-154ce/classic.png`; `Classic` in the header, capture starts directly under it, no banner |
| Visual: row-aligned 20 000-line tail | `/tmp/nexus-visual-154z/tail.png` |
| Visual: seven short outputs, low service text | `/tmp/nexus-visual-154av/short.png` |
| Visual: mid-output scroll, no clipped edge row | `/tmp/nexus-visual-154au/scroll.png` |
| Visual: wrapped command header (5 rows) | `/tmp/nexus-visual-154aw/wrap.png` |
| Measured prepaint item heights (row 12) | only 0, 12 and 36 px; no non-row multiple |
| Pixel rhythm (2x BMP, `scripts/measure-timeline-bands.py`) | command/output bands 36 px apart (1.5 rows), output rows exactly 24 px apart |
| Unit: chrome bands round up to whole rows | passed (252 nexus-ui tests) |
| Unit: status/gap/diagnostics are exact row spans | passed at 8–20 px rows |
| Unit: partial rows are clipped from the scene overlay | passed; aligned rows unchanged, cut top/bottom rows dropped, slack never painted |
| Unit: row height normalizes to the device-pixel grid | passed; 12×1.22 → 14.5 at 2x / 15.0 at 1x, 12×1.20 → 14.5 / 14.0, floor and invalid scales handled |
| Visual: real `line_height = 1.22` before | `/tmp/nexus-visual-154bi/short.png`; command visible, output blank (`h=14.500`, `row=14.640`) |
| Visual: real `line_height = 1.22` after | `/tmp/nexus-visual-154bj/short.png`; `alpha/beta/gamma` visible (`h=14.500`, `row=14.500`, clip 14.5) |
| Visual: partial row with the real 14.5 px row | `/tmp/nexus-visual-154bk/shot.png`; bands 29 device px apart, last full band `1048..1067`, divider `1106`, blank inset |
| Visual: scrollbar click reproduction | before `/tmp/nexus-visual-154bb/shot.png` (`302` cut); after `/tmp/nexus-visual-154bc/shot.png` (`301` whole, blank inset) |
| Visual: tail and wheel regression | `/tmp/nexus-visual-154bd/tail.png`, `/tmp/nexus-visual-154be/wheel.png`; last band ≈15 device px above the divider, rows 24 px apart |
| Session extent tests (alacritty) | 73 passed; scroll/full-damage batches no longer extend the anchor |
| Session extent tests (vt-ghostty) | 84 passed, including `scrolling_output_never_steals_rows_above_the_command` and `confirmed_boundary_cannot_move_above_the_submit_floor` |
| Visual: live ping tail | `/tmp/nexus-visual-154ping5/app-captures/app-0006…0014.png`; `icmp_seq=2 → 9 → 12` at the 300 ms capture cadence, block grows upward from the bottom |
| Visual: completed ping separation | `/tmp/nexus-visual-154ping5/initial.png`; independent `ls`/`ping` dividers, ping starts at the `PING` line, no repeated command |
| Output store: ping block | `/tmp/nexus-visual-154ping7/home/.../output.sqlite3`; rows start at `PING 8.8.8.8`, contain five replies + stats, no `❯`, no `ls` listing |
| Visual: wheel-up during ping | `/tmp/nexus-visual-154ping6/app-captures/app-0006…0010.png`; one 120 px event moves to earlier history without a jump |
| Pixel measurement after the fix | last output band `1073..1088`, divider `1104`; no band crosses the edge; top row `264` whole |
| Visual: auto-follow after the tail snap | `/tmp/nexus-visual-154ac/follow.png` (`TAIL-MARKER` visible) |
| In-app synthetic wheel (`scroll:` input) | one 120 px event moved exactly 10 rows from item `19963`; an 8-event run moved 80 rows |
| In-app synthetic wheel frame cost | 0.05–1.0 ms average depending on the sample window; max 8–12 ms during startup, sub-0.15 ms in the steady sample |
| Live trackpad stream during the run | moved the view to `18852` and back; rows stayed aligned at both edges |

## Measurements

The handler is cheap: the steady-state scroll sample shows 0.038–0.052 ms average and ≈0.1 ms max
render; the 1 ms average in one sample includes startup. The row counters prove the handler consumed
every event and moved whole rows. No dropped frames or stalls were recorded.

## Deviations and known limitations

- Settings is the accepted full-window fallback. The separate OS window is 158-A; its plan,
  phases, acceptance criteria and risks are in
  `docs/working/nexus-terminal-iteration-158-working.md`.
- Drag scrolling and keyboard paging remain pixel-based and do not snap at rest. Only wheel
  gestures snap; this is deliberate for this iteration. They can no longer show a cut glyph row:
  the direct-scene overlay drops any row that does not fit entirely and leaves the sub-row as a
  blank inset, so the visible guarantee holds even mid-drag.
- The classic/capture surface keeps its own alignment and scrolling; the row grid is a Blocks
  (timeline) property.
- A plain completed block has a zero-height footer row; a block with details keeps one row and a
  running block keeps the rounded reserve. Output rows always stay one full row. The effective
  row is normalized to the device-pixel grid, so any in-range `line_height` is safe; the raw
  `font_size × line_height` is no longer used for timeline geometry.
- A short session is bottom-pinned: the empty space sits above the content, not below. The
  classic surface was not re-aligned in this pass; only the timeline viewport is quantized.

## Follow-ups

- Iteration 155 (sessions), 156 (local daemon), 157 (remote daemon) keep their shifted numbering;
  158 is the cleanup/perf pass with the separate Settings window as its single carried-over feature
  (158-A), planned in `docs/working/nexus-terminal-iteration-158-working.md`.
- A manual trackpad run on a visible Space is still worth doing once for the momentum feel; the
  code path and direction are already covered.
