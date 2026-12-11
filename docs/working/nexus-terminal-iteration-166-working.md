# Working document: iteration 166 — Rex tab chrome, icon colours, session selector and remote-host routing

> Started 2026-12-12 after iteration 165 landed on `main` (`e9125bf`). Written in English per the
> project documentation rule; the user-facing reply stays in Russian.

## Goal

Bring the horizontal tab strip and the workspace-session selector closer to Rex, replace the
tab-outline colour with an icon tint that reflects connection state, remove the tab-switch pixel
shift, and close two remote-host gaps: hosts opened from a remote-daemon session should be reached
through that session's machine, and the app should tell the user when the system OpenSSH client is
missing or too old. A follow-up round also restores the iteration-154/165 whole-row contract in
line-scroll mode: rows must be uniformly one terminal row high and the viewport must not show a
partially clipped row. The final follow-up brings the vertical rail to the same quality as the
horizontal strip and replaces both drag ghosts with a one-axis gesture that keeps the real pill
inside its strip.

## Scope and state map

| # | Request | State before 166 | Result in 166 | Evidence |
|---|---|---|---|---|
| 1 | Switching tabs with no custom colour shifts the icon/close by a pixel | selected tab added a border, inactive had none | every tab has a 1 px border with a transparent inactive colour; only the selected colour changes, so the content box is identical | code + visual A/B |
| 2 | Custom colour should tint the tab icon, not the outline; defaults: local + disconnected SSH grey, connected SSH accent; custom colour: local always tinted, disconnected SSH grey, connected SSH tinted | `TabColor::strip()` painted a 1 px outline; `tab_kind_icon` hard-coded SSH accent | `tab_icon_color(tab_color, is_ssh, connected)` pure helper used by horizontal and vertical tabs; no outline colour | unit test `custom_tab_colours_tint_the_icon_not_the_outline` |
| 3 | Close cross is white; Rex is a theme grey | selected cross was near-white | `Palette::muted()` at rest, `foreground` on hover; draft pencil also `muted` | visual capture |
| 4 | Rex-like tabs: rounder corners, less vertical padding, more width, session selector larger with a workspace icon | bordered tray, 30 pt pills with 5 pt margins; 158–286 pt session pill with a terminal glyph | capsule pills on the bare titlebar, 34 pt with 3 pt margins, always-visible backing, no icon chip; compact session pill with a workspace glyph | visual captures |
| 5 | Tab minimum width 64 pt; 100 tabs must not shrink below it; overflow scrolls horizontally; trackpad/Magic Mouse scroll over the tabs; auto-scroll keeps the opened/active tab fully visible, including middle insertion | native scroll container, no wheel handler, slot width could shrink | preferred 192 pt, max 244 pt, hard min 64 pt; custom `SpringValue` offset with wheel handling and animated auto-scroll | visual captures, wheel run |
| 6 | In a remote-daemon session, hosts should connect from the remote machine, not the local one | `AppServices::remote_client` always ran `ssh` locally | `ssh -J <active remote session host>` when opening another daemon host; per-proxy cache key | opt-in e2e through a jump host |
| 7 | Check system OpenSSH, advise install/update in a corner alert on the hosts screen | capability probe existed but was only used when connecting | one async probe when the Hosts screen opens; error toast when missing, warning toast below 8.0 | unit test + host screen check |
| 8 | Session pill and switcher: no backing unless hovered/open, larger picker, workspace glyph, no chevron, compact width, aligned left edge, click toggles closed | pill always drew a backing and a chevron; the picker was anchored to the click point | pill is transparent at rest, compact `(chars*8.2+64).clamp(96,200)`, no chevron; picker is 268 pt with 36 pt rows, anchored to the pill's left edge; overlay stops propagation so a second click closes it | visual captures |
| 9 | Rounder corners: session selector, cmd+p panel, every input field, Settings cards and flat switches | switcher `rounded_xl`, palette `rounded_lg`, theme radius 6, segments 6 pt | switcher/palette/Settings cards `rounded_2xl` (16 pt), capsules for the Settings search and segmented controls, value chips/nav rows 12 pt, component theme radius 10 / large 14 | settings + palette captures |
| 10 | Custom tab icon colours look washed out | six swatches mixed for a 1 px outline | swatches re-mixed with glyph-level chroma; Ocean is visibly blue at 14 pt | `tmp/visual-166-color2` |
| 11 | Line-scroll rows must be one height and the bottom row must not be cut | items used `min_h` and the header split its padding into two snapped halves; the list viewport was fractional | every item is a whole-row multiple and the list viewport is quantized to whole rows; the remainder is blank air above the composer | unit test `iteration_166_line_mode_viewport_is_quantized_to_whole_rows`; visuals `tmp/visual-166-rows7`, `-rows8`, `-rows9` |
| 12 | The tab activity dot is squashed into an ellipse | the 6 pt dot could shrink in a tight tab gutter | the dot and its 16 pt icon box are `flex_shrink_0`, so the dot stays a circle | visual `tmp/visual-166-dots2` |
| 13 | The pane-header running dot is accent blue, should be activity green | the `● Running` chip used `Palette::accent()` | the chip uses `Palette::success()` and a `flex_shrink_0` dot; the tab running dot stays accent | visual `tmp/visual-166-dots2` |
| 14 | Vertical tabs must match the horizontal strip: capsule rounding, icon tint, active/hover states, close cross, activity dot, draft pencil | flat 28 pt rows with a faint outline only when selected; grey rail; no hover cross | 34 pt capsule rows, selected outline + `surface`, subtle inactive backing, icon tint, hover fill and cross, draft pencil, activity dot, `Spinner` while connecting | visuals `tmp/visual-166-vert1`, `-vert-hover`, `-vert-round` |
| 15 | Vertical add/close must animate with a spring | rows appeared/disappeared instantly; the close ghost used a 28 pt row | a new row grows `0 → 34 pt` and fades in through the shared `tab_opacity` presence spring; the close ghost collapses `34 → 0` with its gap | code + visual drag run |
| 16 | The vertical rail background must be the common black, not grey; the session selector must react to hover | rail used `Palette::surface_muted()`; the pill's hover was the same grey | rail uses `Palette::background()`; the pill has a subtle always-on backing and a brighter hover fill | visual `tmp/visual-166-vert-hover` |
| 17 | Drag must be one-axis: no free 2D ghost, no 45 px vertical stub, real icon/title/width, no tooltips during drag, visible insertion marker, neighbours slide, release glides into the slot | GPUI's sized preview followed the pointer in 2D; the vertical payload was 28 pt wide; horizontal preview used `>_`; tooltips stayed active; neighbours jumped; the pill vanished on release | GPUI preview is zero-sized; the real pill is drawn inside the strip at `pointer - grab`, clamped to X or Y; payload carries icon/title/colour/dot; tooltips are suppressed; a 2 px accent line is drawn above the pill; `tab_slot_positions` + `tab_slide` seed a one-pitch slide spring for neighbours; `TabDragSettle` glides the pill to the final slot after release | visuals `tmp/visual-166-vert-draghold4`, `tmp/visual-166-horiz-draghold2`, `tmp/visual-166-vert-slide`, `tmp/visual-166-vert-settle` |

## Constraints

- No new library patch. All visual changes use existing GPUI/Taffy properties (`rounded_*`,
  spacing, background, text colour).
- Do not regress iteration 154/162/158 contracts: partial-row clipping, first-row anchoring,
  remote reattach by `pane_key`, Settings window identity by handle id.
- Line-scroll geometry is a whole-row contract: every timeline item must be a whole number of
  terminal rows and the list viewport must be a whole number of rows. Smooth mode keeps pixel
  geometry.
- Do not add a second palette or action registry. Tab colour remains the existing `TabColor`.
- Remote proxy routing is transport-only: the daemon protocol, pane identity and `pane_key`
  reattach semantics stay unchanged.
- The OpenSSH check is advisory and once per window/process; it must never block paint or the host
  screen.
- Colours come from `Palette`, not pixel-matched values, so every bundled theme (including the Rex
  import) keeps working.

## Decisions

- **Icon tint is a pure function.** `tab_icon_color(tab_color, is_ssh_host, connected)` keeps the
  colour rule testable and identical for horizontal and vertical tabs. `connected` is derived from
  the live pane status (`Starting`/`Ready`) and `is_dormant`, so remote-daemon tabs and classic SSH
  tabs use one rule.
- **The border is kept, not removed.** The earlier plan was to delete it, but a 1 px border on
  every tab with a transparent inactive colour gives the same content box *and* the faint active
  outline Rex shows. The border is never conditional, so switching tabs cannot move the icon or the
  close cross.
- **The strip container is gone.** Rex draws independent pills on the titlebar, not a bordered
  tray. The scroll wrapper keeps clipping and drag handling but has no background, border or
  padding.
- **One width budget, no double count.** `fixed_width` is traffic lights + session pill + its
  right margin + Hosts + palette + the 8 pt gap floor + caption buttons. `available_width` is the
  whole tab plane (tabs + trailing `+`); `strip_max` subtracts the 38 pt `+` once. The previous
  code subtracted it twice, which left a 38 pt hole between the `+` and the right icons.
- **The `+` trails the active tab, not the corner cluster.** Rex keeps it next to the pills; the
  tab plane simply runs close to the corner controls (8 pt floor).
- **Custom scroll is a spring, not a native scroller.** The offset is a `SpringValue`; the wheel
  handler calls `set_position` for direct manipulation, while `scroll_active_tab_into_view` sets a
  target. `step` integrates the real frame gap in 1/60 s chunks so a slow frame (or the visual
  harness sampling every 600 ms) reaches the same position as a 120 Hz window.
- **The workspace glyph is a local SVG asset.** `workspace.svg` matches the Rex session selector:
  a rounded screen with two short lines above it. It is used by the session pill, the local session
  rows, the `This Mac` heading and the vertical session launcher. Terminal tabs keep `session.svg`.
- **Proxy jump, not a daemon-side SSH service.** When the active session endpoint is
  `RemoteDaemon { host_id }`, opening a different daemon host builds the tunnel with
  `ssh -J <session-host>`, so the second hop originates on the remote machine. This keeps the
  protocol and helper untouched and reuses the system OpenSSH configuration.
- **One advisory OpenSSH probe.** `SshService::capabilities()` already discovers the executable
  and version off the UI thread. The Hosts screen triggers it once; a missing client is an error
  toast, a version below 8.0 is a warning toast. No modal, no retry loop, no new dependency.
- **The switcher is anchored to the pill, not the pointer.** Both the pill click and `Cmd+K` pass
  `traffic_light_inset + 14` as the anchor; the panel subtracts 14, so its left edge equals the
  pill's left edge. The full-window dismiss overlay stops propagation, otherwise the same press
  reached the pill after closing and reopened the picker.
- **Theme radius, not per-field overrides.** `gpui-component` inputs read `theme.radius`, so the
  product theme sets 10 pt (and 14 pt for large surfaces). Custom containers that wrap
  `appearance(false)` inputs use `rounded_xl` explicitly.
- **Segmented controls are capsules.** The Language and Running-command pickers were the only flat
  switches left after the input-radius change; both the tray and the selected segment are
  `rounded_full`, matching Rex. Settings cards use 16 pt, nav rows and value chips 12 pt, and the
  search field is a capsule.
- **Icon swatches carry chroma, not outline values.** The six `TabColor` RGB values were originally
  mixed for a hairline outline. At 14 pt the dark values read as muddy, so they were re-mixed to
  saturated blue, teal, violet, rose, amber and moss. They remain fixed RGB (there are no per-colour
  theme tokens), which is the same contract the outline used.
- **The tab strip offset is a spring, not a native scroller.** ADR-0078:
  `docs/adr/0078-animated-tab-strip-spring.md`. The spring owns wheel input
  (`set_position`), activation and middle insertion, and integrates the real frame gap so the
  harness and a 120 Hz window settle at the same offset.
- **Line scrolling quantizes the coordinate system, not the painted result.** ADR-0079:
  `docs/adr/0079-line-scroll-whole-row-grid.md`. Every timeline item is an explicit whole-row
  multiple and the list viewport is `floor(usable / row) * row`; the sub-row remainder becomes
  blank air above the composer. Hiding a measured partial row was rejected as fragile.
- **The lifted tab is drawn by the strip, not by GPUI.** `on_drag` still owns pointer capture and
  the drop target, but its preview is `0 × 0`. The strip renders a `tab_drag_pill` at
  `pointer - grab - origin`, clamped to the strip, and draws a 2 px accent insertion line at the
  target slot after the pill so the marker is never covered. This is the one-axis `DraggingTab`
  contract without a second pointer-capture path.
- **The drag grab point comes from GPUI's cursor offset.** The payload carries a
  `Rc<Cell<Option<Point<Pixels>>>>`; the `on_drag` closure fills it and `on_drag_move` uses it, so
  the pill stays exactly under the grab point from the first frame instead of jumping by the drag
  threshold.
- **Vertical presence uses the horizontal presence spring.** `tab_opacity` is the shared 0 → 1
  spring; the vertical row height is `row_height * presence` and its gap is `gap * presence`.
  A removed tab is a `ClosingTabGhost` with the same row height, so neighbours close the gap
  smoothly in both strips.
- **Vertical capsules match horizontal capsules.** Vertical rows are `rounded_full` at 34 pt, not
  the earlier 8 pt `rounded_lg`; the rail reads as the same pill language rotated 90°.
- **Neighbour motion is a paint-time slide spring.** `tab_slot_positions` records each tab's last
  slot; an index change seeds `tab_slide` by `(old - new) * pitch` and targets zero. The offset is
  applied with `left`/`top`, so it never feeds back into Taffy's layout and cannot fight the
  width/height springs.
- **Release has a settle frame.** `TabDragSettle` keeps the source hidden for one short spring
  (`from → to` at the target slot) after the pointer is up. Without it the pill vanished at the
  release point and the real tab appeared up to half a slot away.

## Implementation log

| Step | Files | Result |
|---|---|---|
| Working document | `docs/working/nexus-terminal-iteration-166-working.md` | updated with the final decisions |
| Icon colour + no-shift tabs | `crates/nexus-ui/src/workspace.rs` | done |
| Session selector glyph, compact pill, alignment, toggle | `crates/nexus-ui/assets/icons/workspace.svg`, `workspace.rs` | done |
| Tab width budget and animated scroll | `workspace.rs`, `crates/nexus-ui/src/motion.rs` | done |
| Rounder panels and inputs | `workspace.rs`, `crates/nexus-ui/src/theme.rs` | done |
| Remote proxy jump | `crates/nexus-client/src/remote.rs`, `lib.rs`, `crates/nexus-ui/src/services.rs`, `workspace.rs` | done |
| OpenSSH advisory | `crates/nexus-ui/src/workspace.rs` | done |
| Static contracts | `scripts/static-validate.py` | 151 `fn strip` → `fn tint`; 165 outline comment → `fn tab_icon_color`; the pane-header dot marker now asserts the activity green and keeps the tab running accent |
| Line-scroll row grid | `crates/nexus-ui/src/pane.rs` | output/command rows use `h(row)`; header command band is an explicit row multiple; the list viewport is quantized from the measured container height; ADR-0079 |
| Animated tab strip ADR | `docs/adr/0078-animated-tab-strip-spring.md` | ADR-0078 records the spring decision |
| Vertical capsule rows | `crates/nexus-ui/src/workspace.rs` | 34 pt `rounded_full` rows, icon tint, activity dot, hover cross, draft pencil, spinner, selected outline, black rail |
| Vertical add/close spring | `crates/nexus-ui/src/workspace.rs` | shared `tab_opacity` presence drives row height and opacity; `closing_tab_row` collapses 34 → 0 |
| One-axis drag | `crates/nexus-ui/src/workspace.rs` | zero-size GPUI preview; in-strip pill at clamped X/Y; real icon/title/colour; insertion line; tooltips suppressed |
| Drag grab point | `crates/nexus-ui/src/workspace.rs` | payload cursor offset keeps the pill under the pointer |
| Neighbour slide springs | `crates/nexus-ui/src/workspace.rs` | `tab_slot_positions` + `tab_slide` seed a one-pitch offset on index changes; `left`/`top` keeps it out of layout |
| Visual harness drag hold | `crates/nexus-app/src/main.rs`, `scripts/visual_test.py` | `draghold` and `release` inputs; `nexus::tab_drag` debug filter |
| Verification | `scripts/check.sh`, visual harness, package scripts | in progress |

## Verification log

| Time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | 308 passed | includes the tint matrix, tab-width tests and the line-mode viewport quantization test |
| 2026-12-12 | `cargo test -p nexus-client --lib` | 20 passed | proxy destination parsing included |
| 2026-12-12 | `NEXUS_REMOTE_PROXY_TEST_ENDPOINT=ssh://root@95.182.114.99 NEXUS_REMOTE_PROXY_TEST_TARGET=ssh://root@127.0.0.2 cargo test -p nexus-client --test remote_ssh remote_pane_reaches_a_host_through_the_ssh_jump` | passed | `127.0.0.2` is only reachable from the jump host's loopback; the pane opened through `ssh -J` and printed its marker |
| 2026-12-12 | `scripts/static-validate.py` | passed | 197418 files; manifest `c1878e754050` |
| 2026-12-12 | `cargo clippy -p nexus-ui --lib --features lua-config -- -D warnings` | passed | `tmp/clippy-166-settle.log` |
| 2026-12-12 | `scripts/check.sh` | passed | `tmp/check-166-settle.log` |
| 2026-12-12 | `./scripts/package-macos.sh` | passed | `tmp/package-166-settle-macos.log`; `dist/Nexus-Terminal-macos-unsigned.zip` |
| 2026-12-12 | `just package-windows` on `192.168.3.60` | passed | checkout `9356e97`; `tmp/package-166-settle-windows.log`; `verify-package` 16 checks |
| 2026-12-12 | visual `tmp/visual-166-many15` | pass | 12 tabs, active tab fully visible, `+` next to the right icons |
| 2026-12-12 | visual `tmp/visual-166-wheel3` | pass | `+500` scrolls to the start, `-500` returns to the end with the active tab visible |
| 2026-12-12 | visual `tmp/visual-166-middle` | pass | middle insertion after clicking an early tab scrolls the new active tab fully into view |
| 2026-12-12 | visual `tmp/visual-166-pill` | pass | compact pill without chevron, switcher toggles closed on a second pill click, rounded 16 pt panel |
| 2026-12-12 | visual `tmp/visual-166-palette3` | pass | rounded inset search field in the command palette |
| 2026-12-12 | visual `tmp/visual-166-polish` | pass | settings search and value fields are visibly rounder |
| 2026-12-12 | visual `tmp/visual-166-settings2` | pass | Settings search capsule, capsule segmented controls, 16 pt cards and 12 pt nav rows |
| 2026-12-12 | visual `tmp/visual-166-color2` | pass | Ocean tab icon is a saturated blue at 14 pt |
| 2026-12-12 | visual `tmp/visual-166-rows7` | pass | 40 output rows + a running tail; every row is one pitch, the last row is complete, the sub-row remainder is blank air |
| 2026-12-12 | visual `tmp/visual-166-rows8` | pass | scrolled up by whole-row wheel steps; block header, command line and emoji line are complete rows; bottom row complete |
| 2026-12-12 | visual `tmp/visual-166-rows9` | pass | header at the viewport top, emoji and Cyrillic rows at one pitch, bottom row complete |
| 2026-12-12 | visual `tmp/visual-166-dots2` | pass | tab activity dot is a blue circle; pane-header `● Running` dot is the activity green |
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | 309 passed | adds `tab_drag_leading_stays_inside_the_strip` and `tab_drag_target_index_crosses_slot_boundaries_and_clamps` |
| 2026-12-12 | `cargo clippy -p nexus-ui --lib --features lua-config -- -D warnings` | passed | after the vertical rail and one-axis drag changes |
| 2026-12-12 | visual `tmp/visual-166-vert1` | pass | black rail, capsule rows, selected outline, close cross |
| 2026-12-12 | visual `tmp/visual-166-vert-hover` | pass | hover fill, close cross and working-directory tooltip |
| 2026-12-12 | visual `tmp/visual-166-vert-round` | pass | 34 pt `rounded_full` rows match the horizontal capsule language |
| 2026-12-12 | visual `tmp/visual-166-vert-draghold4` | pass | full-width lifted row, Y-only, accent insertion line, source slot hidden |
| 2026-12-12 | visual `tmp/visual-166-horiz-draghold2` | pass | full-size lifted pill, X-only, real icon/title/close, shadow |
| 2026-12-12 | visual `tmp/visual-166-vert-slide` | pass | reorder moves the placeholder; neighbour slide springs settle into the new slots |
| 2026-12-12 | visual `tmp/visual-166-vert-settle` | pass | 50 ms captures: held drag shows the lifted row and marker; the frame after release shows the real row in its final slot |
| 2026-12-12 | Windows debug visual build `visual-test-capture,vt-ghostty` | pass | `tmp/win-build-visual4.log`; checkout `9356e97` |
| 2026-12-12 | Windows visual `tmp/visual-166-win2-vert` | pass | black rail, capsule rows, selected outline and close cross; mid-drag shows the full-width lifted row and the accent insertion line |
| 2026-12-12 | Windows visual `tmp/visual-166-win2-horiz` | pass | full-size lifted pill, X-only, accent insertion line over the pill |

## Open questions

- None that block implementation. The exact grey for the close cross follows `Palette::muted()` so
  it tracks every bundled theme instead of a hard-coded value.
