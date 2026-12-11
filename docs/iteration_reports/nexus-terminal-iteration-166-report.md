# Iteration 166 report: Rex tab strip, vertical rail parity, one-axis tab drag, session selector, remote-host routing and the line-scroll row grid

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-166-working.md` · **ADRs:** ADR-0077, ADR-0078, ADR-0079

## Status

**PARTIAL**

All requested items are implemented, the local gate passes, and the new vertical rail and both
drag directions are captured on Windows. The status is PARTIAL because two UI-only verifications
are still limited: the full GUI proxy flow was not captured, and the OpenSSH advisory toast was
not forced to fire on this machine. The transport and parser paths behind those screens are
covered by tests.

## What was done

1. **Tab switching no longer shifts content — done.** Every horizontal tab carries a 1 px border.
   Inactive tabs use a transparent border; the selected tab uses `foreground` at 0.08. The content
   box is identical in both states, so the leading icon and close cross do not move. The vertical
   rail uses the same transparent/selected border pair. Evidence: `crates/nexus-ui/src/workspace.rs`,
   visual A/B in `tmp/visual-166-many15`.
2. **Custom colour moved from the outline to the icon — done.** `TabColor::strip()` is gone;
   `TabColor::tint()` and the pure helper `tab_icon_color(tab_color, is_ssh_host, connected)` drive
   the glyph. Defaults: local and disconnected SSH `Palette::faint()`, connected SSH
   `Palette::accent()`. A custom colour tints local icons and connected SSH icons; a disconnected
   SSH icon stays grey. Unit test `custom_tab_colours_tint_the_icon_not_the_outline` covers all
   seven colours.
3. **Vivid custom swatches — done.** The six RGB values were mixed for a 1 px outline and looked
   muddy as a glyph. They are now saturated blue, teal, violet, rose, amber and moss; Ocean is
   visibly blue at 14 pt (`tmp/visual-166-color2`).
4. **Grey close cross and draft pencil — done.** Both use `Palette::muted()`; the cross fades to
   `foreground` on group hover. The previous near-white cross is gone.
5. **Rex tab geometry — done.** Capsule pills on the bare titlebar, 34 pt tall with 3 pt vertical
   margins, an always-visible backing (`surface` selected, `foreground` at 0.035 inactive), no
   per-icon chip, no tray border. Preferred slot 192 pt, hard minimum 64 pt (the Rex measurement),
   maximum 244 pt; gutters 30/30 pt normally and 24/26 pt below 100 pt.
6. **One width budget — done.** `fixed_width` covers traffic lights, the session pill and its right
   margin, Hosts, palette, the 8 pt gap floor and the Windows caption buttons. `available_width` is
   the tab plane (pills + trailing `+`); `strip_max` subtracts the 38 pt `+` once. The previous
   double subtraction left a 38 pt hole between the `+` and the corner controls.
7. **Animated overflow scrolling — done.** The native scroll container is replaced by a
   `SpringValue` offset. `SpringValue::set_position` supports direct wheel manipulation;
   `scroll_active_tab_into_view` sets a target and the spring animates. `step` integrates the real
   frame gap in 1/60 s chunks, so sparse frames and the 600 ms visual harness reach the same
   position as a 120 Hz window. The wheel handler reads horizontal delta first, then vertical, and
   stops propagation so the terminal does not scroll. Decision: ADR-0078.
8. **Active tab always visible — done.** Opening a tab, activating a tab or inserting one in the
   middle animates the strip until the pill's right edge is inside the viewport and clamps to the
   content limit; the newest tab is never clipped. Evidence: `tmp/visual-166-many15`,
   `tmp/visual-166-middle`, `tmp/visual-166-wheel3`.
9. **Compact session selector — done.** The pill is `(chars * 8.2 + 64).clamp(96, 200)` pt, has no
   chevron, uses the new `workspace.svg` glyph, and has no backing until hover/open. The picker is
   268 pt with 36 pt rows and the workspace glyph in the rows, `This Mac` heading and New Session
   row. The picker and `Cmd+K` anchor to `traffic_light_inset + 14`, so the panel's left edge equals
   the pill's left edge. The dismiss overlay stops propagation, so a click on the pill while the
   picker is open closes it instead of reopening it.
10. **Rounder Settings and palette — done.** Settings cards use 16 pt corners, nav rows and value
    chips 12 pt, the search field and both segmented controls (Language, Running command) are
    capsules, and the theme cards are 16/12 pt. The `Cmd+P` panel uses 16 pt corners and its search
    row is an inset 12 pt rounded field on `Palette::background()`. The component theme raises
    `radius` from 6 to 10 pt and `radius_lg` from 8 to 14 pt, so every `gpui-component` input
    follows. Evidence: `tmp/visual-166-settings2`, `tmp/visual-166-palette3`.
11. **Remote hosts route through the active remote session — done.**
    `AppServices::remote_client_via` and `nexus_client::connect_endpoint_via` build
    `ssh -J <active session host>`, and `open_remote_session` passes the active remote session's
    inventory entry as the proxy (skipped when the target is that same host). Cache keys are
    `proxy>target`, so a proxied client is not reused for a direct connection and
    `invalidate_remote` drops proxied entries. The opt-in test
    `remote_pane_reaches_a_host_through_the_ssh_jump` connects to `ssh://root@127.0.0.2` through
    `ssh://root@95.182.114.99`; `127.0.0.2` is only reachable from the jump host's loopback, and the
    pane printed its marker. Decision: ADR-0077.
12. **Advisory OpenSSH check — done.** Opening the Hosts screen runs one
    `SshService::capabilities` probe off the UI thread. A missing client is an error toast; a
    version below 8.0 is a warning toast; a healthy client shows nothing. `ssh_toolchain_checked`
    makes it once per window.
13. **Line-scroll rows are uniform and never cut — done.** Every timeline item is a whole number
    of terminal rows: output and command rows use an explicit `h(row_height)` instead of `min_h`,
    the block header is one status row plus an explicit `(command_visual_rows + 1) * row_height`
    command band, the footer is 0/1/row-rounded, and direct scene chunks are
    `visual_row_count * row_height`. A prepaint canvas records the full virtual-list container
    height; line mode adds the sub-row remainder to the existing bottom air, so the list viewport
    is `floor(usable / row_height) * row_height` and the remainder is blank air above the composer.
    Smooth mode keeps pixel scrolling. Decision: ADR-0079. Regression test
    `iteration_166_line_mode_viewport_is_quantized_to_whole_rows`; visuals
    `tmp/visual-166-rows7`, `-rows8`, `-rows9`.
14. **Tab activity dot stays a circle — done.** The 6 pt dot could be squeezed horizontally when a
    tight tab gutter ran out of space, turning it into an ellipse. The dot and its 16 pt icon box
    are now `flex_shrink_0`, so the dot stays a circle at the 64 pt minimum. Evidence:
    `tmp/visual-166-dots2`.
15. **Pane-header running dot is activity green — done.** The `● Running / Interrupt` chip used
    the accent blue. It now uses `Palette::success()` (the theme's activity green) and a
    `flex_shrink_0` dot; the tab's running dot remains accent blue. Evidence:
    `tmp/visual-166-dots2`.
16. **Vertical rail matches the horizontal strip — done.** Vertical rows are 34 pt
    `rounded_full` capsules with the same 1 px selected outline, subtle inactive backing, icon
    tint, hover fill, close cross, draft pencil, activity dot and connecting spinner as the
    horizontal pills. The rail background is `Palette::background()` (the common black), not the
    grey `surface_muted()`, and the session pill has a subtle always-on backing plus a brighter
    hover fill. Evidence: `tmp/visual-166-vert1`, `tmp/visual-166-vert-hover`,
    `tmp/visual-166-vert-round`, `tmp/visual-166-win2-vert`.
17. **Vertical add and close animate on the shared spring — done.** A new row grows
    `0 → 34 pt` and fades in through the same `tab_opacity` presence spring as the horizontal
    strip; its gap grows with it. A removed row is a `ClosingTabGhost` that collapses
    `34 → 0` and pulls the rows below up smoothly. Evidence: code plus the drag captures.
18. **Tab drag is one-axis in both strips — done.** GPUI's own drag preview is now zero-sized.
    The strip draws the lifted pill itself at `pointer - grab - origin`, clamped to the strip, so
    a horizontal gesture moves only on X and a vertical gesture only on Y. The pill keeps the real
    icon, tint, title, activity dot and close cross; the old `>_` icon, the 45 pt vertical stub and
    the free 2D ghost are gone. The grab point comes from GPUI's cursor offset, so the pill stays
    under the pointer from the first frame. A neighbour whose slot index changes starts one pitch
    away and springs back, so the rows/pills slide into place instead of teleporting. On release
    the lifted pill glides to the final slot over the same short spring before the real tab takes
    over. Evidence: `tmp/visual-166-horiz-draghold2`, `tmp/visual-166-vert-draghold4`,
    `tmp/visual-166-vert-slide`, `tmp/visual-166-vert-settle`, `tmp/visual-166-win2-horiz`,
    `tmp/visual-166-win2-vert`.
19. **Drag affordances are explicit — done.** Tab tooltips are suppressed while any tab drag is
    active, and a 2 px accent insertion line is drawn above the lifted pill at the target slot in
    both orientations. The visual harness gained `draghold:` and `release:` inputs so a screenshot
    can catch the gesture mid-flight.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | modified | Tab pill chrome, width budget, spring scroll, icon tint, session pill/picker, settings rounding, OpenSSH probe, pane-header running dot colour, unsquashed tab activity dot, vertical capsule rows, vertical presence spring, one-axis drag pill and insertion marker |
| `crates/nexus-app/src/main.rs` | modified | Visual-harness `draghold:` / `release:` inputs for mid-gesture captures |
| `scripts/visual_test.py` | modified | Documents the new inputs and enables the `nexus::tab_drag` debug filter |
| `crates/nexus-ui/src/pane.rs` | modified | Whole-row timeline items, header command band, quantized list viewport, `transcript_line_visual_rows` helper and the quantization test |
| `crates/nexus-ui/src/motion.rs` | modified | `SpringValue::set_position` and frame-gap-aware `step` for the tab strip |
| `crates/nexus-ui/src/theme.rs` | modified | Component radius raised to 10 pt / large 14 pt |
| `crates/nexus-ui/src/services.rs` | modified | `remote_client_via`, `proxy>target` cache keys and proxy-aware invalidation |
| `crates/nexus-ui/assets/icons/workspace.svg` | new | Rex session-selector workspace glyph |
| `crates/nexus-client/src/remote.rs` | modified | `connect_remote_via` / `connect_endpoint_via`, `ssh -J`, `proxy_jump_destination` |
| `crates/nexus-client/src/lib.rs` | modified | Re-export the proxy-aware connect entry points |
| `crates/nexus-client/tests/remote_ssh.rs` | modified | Opt-in jump-host e2e (`remote_pane_reaches_a_host_through_the_ssh_jump`) |
| `scripts/static-validate.py` | modified | Iteration-151/165 markers updated to the new tint helpers |
| `CHANGELOG.md` | modified | Iteration 166 entry, including the row grid and status dots |
| `docs/adr/0077-remote-host-through-active-session.md` | new | `ssh -J` proxy routing through the active remote session |
| `docs/adr/0078-animated-tab-strip-spring.md` | new | Spring-owned horizontal tab offset |
| `docs/adr/0079-line-scroll-whole-row-grid.md` | new | Whole-row timeline items and viewport |
| `docs/working/nexus-terminal-iteration-166-working.md` | new | Working document and verification log |
| `docs/iteration_reports/nexus-terminal-iteration-166-report.md` | new | This report |

## Key decisions

- **Icon tint is a pure function.** `tab_icon_color(tab_color, is_ssh_host, connected)` keeps the
  colour rule testable and identical for horizontal and vertical tabs.
- **The border is kept on every tab.** A 1 px border with a transparent inactive colour gives the
  same content box *and* the faint active outline Rex shows; the border is never conditional.
- **The tab strip offset is a spring.** ADR-0078:
  `docs/adr/0078-animated-tab-strip-spring.md`.
- **The `+` trails the active tab.** The tab plane runs to within 8 pt of the corner controls; the
  38 pt `+` is subtracted once from the strip budget.
- **Remote proxy is a transport option, not a new endpoint kind.** ADR-0077:
  `docs/adr/0077-remote-host-through-active-session.md`. `ssh -J` leaves the daemon protocol,
  helper discovery and `pane_key` reattach semantics unchanged.
- **Line scrolling quantizes the coordinate system, not the painted result.** ADR-0079:
  `docs/adr/0079-line-scroll-whole-row-grid.md`. Hiding a measured partial row was rejected as
  fragile; whole-row items plus a whole-row viewport remove the possibility of a cut row.
- **One advisory OpenSSH probe.** `SshService::capabilities()` already discovers the executable and
  version off the UI thread; the Hosts screen triggers it once, with no modal and no retry loop.
- **The lifted tab is drawn by the strip, not by GPUI.** `on_drag` keeps pointer capture and the
  drop target, but its preview is `0 × 0`. The strip renders `tab_drag_pill` at a clamped
  `pointer - grab - origin` and draws the insertion line last, so the marker stays visible over
  the pill. This is the one-axis `DraggingTab` contract without a second pointer-capture path.
- **Vertical presence reuses the horizontal spring.** `tab_opacity` drives both the horizontal
  width/presence and the vertical row height/opacity, so add/close motion has one source of truth
  and one set of timing constants.
- **Vertical rows are capsules, not 8 pt rectangles.** `rounded_full` at 34 pt matches the
  horizontal pill language; the earlier `rounded_lg` read as a flat list row.
- **Neighbour motion is a paint-time slide spring.** `tab_slot_positions` records each tab's last
  slot; an index change seeds `tab_slide` by `(old - new) * pitch` and targets zero. The offset is
  applied with `left`/`top`, so it never feeds back into Taffy's layout and cannot fight the
  width/height springs.
- **Release has a settle frame.** `TabDragSettle` keeps the source hidden for one short spring
  (`from → to` at the target slot) after the pointer is up. Without it the pill vanished at the
  release point and the real tab appeared up to half a slot away.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 309 tests, 0 failures; includes the tint matrix, tab-width tests, the line-mode viewport quantization test and the one-axis drag geometry tests |
| `cargo test -p nexus-client --lib` | passed | 20 tests, 0 failures; proxy destination parsing included |
| `NEXUS_REMOTE_PROXY_TEST_ENDPOINT=ssh://root@95.182.114.99 NEXUS_REMOTE_PROXY_TEST_TARGET=ssh://root@127.0.0.2 cargo test -p nexus-client --test remote_ssh remote_pane_reaches_a_host_through_the_ssh_jump` | passed | `127.0.0.2` is only reachable from the jump host's loopback; the pane opened through `ssh -J` and printed its marker |
| `python3 scripts/static-validate.py` | passed | 197418 files; workspace manifest `c1878e754050` |
| `cargo clippy -p nexus-ui --lib --features lua-config -- -D warnings` | passed | `tmp/clippy-166-settle.log` |
| `scripts/check.sh` | passed | `tmp/check-166-settle.log` |
| `./scripts/package-macos.sh` | passed | `tmp/package-166-settle-macos.log`; `dist/Nexus Terminal.app` |
| Windows debug visual build (`visual-test-capture,vt-ghostty`) | passed | `tmp/win-build-visual4.log`; checkout `9356e97` |
| Windows vertical visual `tmp/visual-166-win2-vert` | passed | Black rail, capsule rows, selected outline and close cross; mid-drag capture shows the full-width lifted row and the 2 px accent insertion line |
| Windows horizontal visual `tmp/visual-166-win2-horiz` | passed | Full-size lifted pill, X-only motion, real icon/title/close and the accent insertion line over the pill |
| `just package-windows` on `192.168.3.60` | passed | `tmp/package-166-settle-windows.log`; checkout `9356e97`; `verify-package` 16 checks, `Nexus-Terminal-windows-portable.zip` |
| visual `tmp/visual-166-many15` | passed | 12 tabs at the 64 pt minimum, active tab fully visible, `+` next to the right icons |
| visual `tmp/visual-166-wheel3` | passed | Horizontal wheel scrolls to the start and back to the active tab |
| visual `tmp/visual-166-middle` | passed | A tab inserted after an early tab is scrolled fully into view |
| visual `tmp/visual-166-pill` | passed | Compact pill, no chevron, picker closes on the second pill click |
| visual `tmp/visual-166-palette3` | passed | Rounded inset search field |
| visual `tmp/visual-166-polish` / `tmp/visual-166-settings2` | passed | Rounded Settings fields, segments and cards |
| visual `tmp/visual-166-color2` | passed | Vivid Ocean tab icon |
| visual `tmp/visual-166-rows7` | passed | 40 output rows + a running tail: one row pitch, the last row complete, the sub-row remainder is blank air |
| visual `tmp/visual-166-rows8` / `-rows9` | passed | Scrolled by whole-row wheel steps; block header, command line, Cyrillic and emoji rows are complete; top and bottom rows complete |
| visual `tmp/visual-166-dots2` | passed | Tab activity dot is a circle; pane-header running dot is activity green |
| visual `tmp/visual-166-vert1` / `-vert-round` | passed | Black rail, 34 pt capsule rows, selected outline and close cross, inactive subtle backing |
| visual `tmp/visual-166-vert-hover` | passed | Hovered rail row brightens, reveals its close cross and shows the working-directory tooltip |
| visual `tmp/visual-166-vert-draghold4` | passed | Full-width lifted row on the Y axis, real icon/title, 2 px accent insertion line, source slot hidden |
| visual `tmp/visual-166-vert-slide` | passed | Reorder moves the placeholder and neighbours spring to their new slots without a layout jump |
| visual `tmp/visual-166-vert-settle` | passed | 50 ms captures: held drag shows the lifted row and marker; the next frame after release shows the real row in its final slot |
| visual `tmp/visual-166-horiz-draghold2` | passed | Full-size lifted pill on the X axis, real icon/title/close, shadow, source slot hidden |

**Pre-existing errors** (existed before the iteration, verified on the base commit):
- None introduced by this iteration. The gate on `e9125bf` was green. Two gate runs during the
  iteration failed on this iteration's own output: a rustfmt diff in the new timeline code, and the
  iteration-165 static marker that asserted the old pane-header dot colour. Both were fixed before
  the final gate.

**Fixed errors and their regression tests** (test failed before the fix):
- Fractional line-scroll viewport and growing timeline items — test
  `iteration_166_line_mode_viewport_is_quantized_to_whole_rows`: `crates/nexus-ui/src/pane.rs`.
- Squashed tab activity dot — covered by the `flex_shrink_0` geometry and visual
  `tmp/visual-166-dots2` (no headless layout assertion for a 6 pt dot).
- Pane-header dot colour — visual `tmp/visual-166-dots2`.
- One-axis drag geometry — tests `tab_drag_leading_stays_inside_the_strip` and
  `tab_drag_target_index_crosses_slot_boundaries_and_clamps`: the lifted pill cannot leave the
  strip and the target slot stays inside the visible range.

## Commands

```bash
# build
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests
cargo test -p nexus-ui --lib --features lua-config
cargo test -p nexus-client --lib
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --all-features -- -D warnings

# gate and packaging
./scripts/check.sh
./scripts/package-macos.sh

# run (visual harness)
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-166-rows9 --wait 31 --input-startup-ms 13000 \
  --input 'type:bash tmp/rowtest_short.sh' --input 'key:enter'

# mid-drag capture (press and glide, then release on a later input)
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-166-win2-horiz --wait 12 \
  --action new-tab --action new-tab \
  --input draghold:200,20,400,20 --input release:400,20
```

**Manual verification:**
1. Run a command with more output than the pane height (for example the backup script), stay at
   the tail: the last row is complete and a small blank air strip sits above the composer.
2. Scroll up with the wheel by whole-row steps: block headers, command lines, Cyrillic and emoji
   rows stay one pitch and the top row is complete.
3. Run `sleep 20`: the tab activity dot is a blue circle and the pane-header `● Running` dot is the
   activity green.
4. Switch to Smooth scroll mode: pixel scrolling still works and the bottom row may be fractional,
   as designed.
5. Toggle vertical tabs: the rail is black, rows are capsules with the same selected outline and
   close cross as the horizontal pills, and hovering a row brightens it and reveals the cross.
6. Drag a horizontal tab and a vertical row: the real pill follows only along its strip, the source
   slot stays empty, a 2 px accent line marks the target, and no tab tooltip appears mid-drag.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Full GUI proxy flow visual capture | `--seed-remote-host` shows the `jump`/`loop` rows, but the timed click sequence did not open the second host; the client e2e already proves the transport. | `tmp/visual-166-proxyui4`; opt-in e2e |
| OpenSSH advisory toast forced visually | This Mac has a current OpenSSH client; the version parser and both toast branches are unit-tested and the probe runs on every Hosts open. | `crates/nexus-ui/src/workspace.rs` tests |

## Notes for the next iteration

- Keep every timeline item a whole number of `row_height`; a new item with arbitrary vertical
  padding will reintroduce the row drift. The block header command band must use
  `transcript_line_visual_rows`, not `min_h`.
- Do not replace the quantized line-mode viewport with a paint mask; the padding calculation is
  parent-driven and does not feed back.
- The GUI proxy capture needs a deterministic host-open path (an action or a longer harness delay),
  not another click coordinate.
- The OpenSSH toast can be forced with a fake `ssh` shim on `PATH` if a visual proof is required.
