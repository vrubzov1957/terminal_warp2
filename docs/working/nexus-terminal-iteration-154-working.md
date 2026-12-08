# Working document: iteration 154 — Rex feel: line scrolling, Rex settings and themes

> **Document status: CLOSED (commit `05c98c5`).** Started 2026-12-08 after 153 was closed.
> Last implementation update: 2026-12-08, Stage 2/3 (settings shell, Themes rails, typography,
> pane chrome, line-scroll handler, row grid and wheel direction). See section 13 for the state
> table and verification log.
> Input: the shipped Rex app (Superlogical, libghostty core), its docs, the local settings
> screenshots in `tmp/rex_settings/`, the color reference `tmp/rex-color-themes.md` +
> `tmp/rex-color-themes.json`, and the current tree (`WorkspaceScreen::Settings`,
> `nexus_domain::theme`, the gpui `ListState` timeline).
>
> This iteration is inserted before sessions. The old 154–157 are now **155–158**; their working
> documents were renamed and their internal references shifted. Do not reuse the old numbers.

## 1. Objective

Bring the product's interaction and visual baseline to the Rex bar on our own stack:

1. **Line-based terminal scrolling** with native momentum — the default — and an optional
   pixel-smooth mode behind a setting.
2. A **settings screen rebuilt in the Rex visual language**: colored memoized icons, grouped cards,
   popover selectors instead of click-to-cycle, animated toggles, unified tab chrome, rounded and
   "buttery" transitions.
3. **All Rex themes** (41: 27 dark, 14 light) with separate Dark and Light selection plus a System
   mode, defaulting to **Merino**.
4. **Rex chrome pass** (added by the user during Stage 0):
   - the pane header keeps its left title/cwd on every pane; the split/duplicate/state controls
     are visible only on the focused pane and on the pane under the pointer, and the header
     colour does not change between active and inactive;
   - the Blocks/Classic switch in the pane header must name the **current** mode, not the mode it
     would switch to (today `force_classic ? "Blocks" : "Classic"` is inverted);
   - panes become rounded cards with a gutter, the tab strip becomes Rex pills, and the settings
     screen follows `tmp/rex_settings/` — rounded corners, cards, soft hairlines, the "expensive,
     buttery" feel from `tmp/rex.png`, `tmp/rex-panel.png`, `tmp/rex2.png`, `tmp/rex3.png`.

This is a feel/quality iteration, not an architecture rewrite. The engine default from 153 stays;
the alacritty fallback stays; sessions/daemon keep their own iterations.

## 2. What Rex actually does (evidence)

- Settings live in a **separate window**: left sidebar with colored gradient icons, search, a
  back/forward header, grouped cards, popover selectors (`Stable`, font style, line height) and
  toggles (`tmp/rex_settings/1.png`, `5.png`).
- Scrolling is **line-based by default**. Settings → Terminal → Scrolling has one row, *Smooth
  scrolling*: "Move through terminal history by pixels instead of whole lines" (off by default).
  The binary carries `momentumPhase`, `swallowsMomentum`, `smoothScrollSettleTick`,
  `lastSmoothScrollPosition`; programs with mouse reporting and Find stay line-based.
- Animations are Snappy / Natural / Off, and Off under Reduce Motion.
- Themes: 41 IDs in `themes.json`, each `dark` or `light`; the user picks one of each and Rex
  switches with the system appearance. Defaults are `merino-dark` / `merino-light`.
- Theme data: `source` (background, foreground, cursor, cursorText, selection pair, ANSI 0–15,
  Display P3 variants), 73 semantic UI tokens, and a 256-color palette.

### Stage 0 recon (2026-12-08)

| Task | State | Evidence |
|---|---|---|
| Line scrolling | not implemented | `pane.rs` feeds wheel deltas into the gpui list; no `line`/`smooth` switch, no row quantisation, no settle |
| Theme registry | partially | `crates/nexus-domain/src/theme.rs` has only Legacy/Horizon/Horizon Bright (3 entries); `AppearanceConfig.theme` is a single string; `sync_with_os` is stored but never read |
| Rex theme data | ready | `tmp/rex-color-themes.json` carries all 41 themes with `source` (background/foreground/cursor/cursorText/selection pair/16 ANSI) and a derived `ui` block (background/sidebar/raised/pane/border/text/textSecondary/accent/selection/danger/success/warning/info) |
| Settings shell | partially | Settings is a custom tab with its own close button; sidebar is 274 px, text-only, 11 entries; rows are flat; `toggle_row` has no animation |
| Pane header visibility | wrong for the request | `render_pane_header` always renders; only button opacity changes with `active` (`0.78` vs `0.18`) |
| Blocks/Classic label | inverted for the request | `workspace.rs` ~10788 renders `if force_classic { "Blocks" } else { "Classic" }`, i.e. the target mode |
| Pane/tab chrome | not Rex-shaped | panes are square strips separated by borders; tabs are a flat strip, not pills |
| Settings window | decision | Extracting the 17k-line settings view into a second entity/window is more than the Stage 2 budget. **Fallback gate taken:** Settings becomes a full-window screen in the main window, with the tab removed (no ×, no Settings pill) and a Rex header/back control. The OS window is deferred to **158-A**, planned in `docs/working/nexus-terminal-iteration-158-working.md`. |

## 3. Scope A — line scrolling (default) and smooth mode (opt-in)

### Model

- Config: `terminal.scroll_mode = "line" | "smooth"` (default `line`); env override
  `NEXUS_SCROLL_MODE` for the harness/support. `smooth` is off by default, matching Rex.
- In `line` mode the visible terminal offset is always a whole number of visual rows; the
  trackpad's momentum is preserved and settled with a short spring/ease.
- In `smooth` mode the offset follows pixels (today's behaviour), with no row snapping.
- Exceptions that always behave line-wise: foreground programs with mouse reporting, and Find while
  it is open (the PTY wheel path already rounds to lines via `pixels_to_scroll_lines`).

### Stack facts

- `gpui::ScrollWheelEvent` gives `position`, `delta` (`ScrollDelta::Pixels|Lines`), `modifiers`,
  `touch_phase` (`Started|Moved|Ended|Cancelled`). The macOS backend maps only `NSEventPhase`;
  `momentumPhase` is **not exposed**, so momentum arrives as ordinary `Moved` events.
- `ListState::scroll_by(Pixels)` and `logical_scroll_top()` are public; `scroll_by` stops
  follow-tail on negative distance. `set_scroll_handler` allows observation.
- The terminal timeline is a variable-height `list` of scene chunks; each chunk paints rows at
  `line_height * row` (`visual_row_count`). Chrome between chunks has its own height, so snapping
  is meaningful **within a terminal chunk**; crossing a block boundary may move by its chrome.

### Behaviour to implement

1. Intercept the wheel in the terminal view, stop propagation when not forwarding to a foreground
   program, accumulate pixel/line deltas into a target, and drive `ListState::scroll_by`.
2. Keep the rendered offset row-aligned in `line` mode: snap the delta to `line_height`, carry the
   remainder, and re-align on resize/font change.
3. Velocity model: integrate deltas, cap per event, and on `Ended` (or ~80 ms of quiet) settle to
   the nearest row with a 120–180 ms spring. Respect `AppearanceConfig.reduced_motion` (no spring,
   immediate row step).
4. Classic wheel (`ScrollDelta::Lines`): one notch = the configured `mouse-scroll-multiplier`-like
   step (3 rows), not one row per event.
5. Follow-tail: scrolling up stops following; returning to the bottom resumes it. New output while
   scrolled up must not move the viewport.
6. Selection, copy, Find, mouse reporting and alt-screen keep their current semantics.
7. Instrument `scroll_events`, `scroll_rows`, `settle_frames`, `scroll_frame_ns` in the existing
   `pane performance sample` so the measurement run is reproducible.

### Spike before implementation (0.5–1 day)

- Prove that a view-driven wheel handler can own the offset without a gpui patch, how momentum
  events look in practice, and whether chunk-boundary snapping is visually stable.
- If momentum must be distinguished from active dragging, decide whether to add a small
  `gpui-pre-macos` patch (last resort) or accept the velocity model above.

### Acceptance

- Line mode is the default; `smooth` is a single off-by-default setting.
- Momentum is preserved; no sub-row offset at rest in line mode; no jump at `Cmd+Home/End`.
- No regression in selection, Find, mouse reporting, alt-screen or follow-tail.
- Frame p95 and CPU during a 2-second scroll stay within the 153 app budgets, recorded in the report.

## 4. Scope B — Rex-like settings

### Current state (code)

- `WorkspaceScreen::{Terminal, Hosts, Settings}`; `settings_tab_open` and `open_settings()` in
  `crates/nexus-ui/src/workspace.rs` (~3039, ~6199).
- Settings is rendered as a **custom tab** (horizontal ~9525–9570, vertical ~9985) with its own
  close button; it does not use the shared `tab_slot`, which is why the × sits lower than other
  tabs.
- `SettingsSection` has 11 text-only entries; `render_settings()` (~12076) is a 274 px sidebar with
  a search box and flat rows; there are no icons, cards or popovers.
- `toggle_row()` (~15763) is a static 42×22 knob: the thumb jumps, there is no animation.
- Available primitives: `gpui-component 0.7.3` ships `setting::{page, group, item}`, `Select`,
  `Popover`, `DropdownMenu`; gpui ships `with_animation`/`Animation` and `linear_gradient`.

### Decision: separate window, with a fallback gate

Rex's settings window is the target: it keeps the terminal layout intact, removes the broken
settings-tab chrome, and matches macOS conventions. The sketch extracts the settings view into its
own entity and opens it with `cx.open_window`, sharing a host seam (a `WeakEntity<Workspace>` in the
first sketch; 158-A evaluates a shared config store instead). If multi-window state sharing or
harness capture proves more than a week of work, the gate falls back to a **full-window screen
inside the main window** (no tab, no ×) and the OS window is deferred to **158-A**
(`docs/working/nexus-terminal-iteration-158-working.md`), where the extraction, window lifecycle,
shared config store and harness selector are planned. Either way, the settings entries must stop
being a regular tab: the × misalignment disappears.

### Visual target

- Sidebar 240–260 px: search field, sections with **colored gradient icons** (28×28, radius 8),
  selected pill, generous vertical rhythm.
- Content column max ~720 px: section title + subtitle, grouped cards (radius 12–14, 1 px
  `strokeSubtle`), rows with title/description on the left and a control on the right.
- Theme choice is the Rex vertical pair of **horizontal rails** (Light Mode / Dark Mode) with large
  live preview cards and a visible horizontal scrollbar; typography choice is a **Choose…** button
  that opens the existing searchable font picker. No click-to-cycle rows remain.
- Toggles animate the thumb (160 ms spring/ease). Hover, press, focus ring and scroll fade are
  consistent. Reduce Motion disables the spring.
- Typography and spacing come from the theme tokens, not ad-hoc constants.

### Icons without per-frame cost

- Draw each section icon as a rounded gradient tile + a white glyph. Compute the tile/gradient once
  per `(theme, size)` at startup or first use and cache it in a `OnceLock<HashMap<...>>`; a frame
  only paints the cached texture/element. No gradient recomputation in `render`.
- Glyphs stay SVG (`include_bytes!`) tinted by the theme; tiles use the theme's accent/status hues.

### Migration of the existing controls

All 11 sections move into the new shell; `SETTINGS_SEARCH_ENTRIES` gains the new rows (scroll mode,
appearance mode, dark/light theme). Keyboard focus and the existing `Cmd+,` binding stay.

## 5. Scope C — Rex themes

### Current state (code)

- `crates/nexus-domain/src/theme.rs`: a 3-value `ThemeId` enum (Legacy, Horizon, HorizonBright),
  static `Theme`/`UiPalette` tables, `active_theme()` as an atomic index, `set_active_theme_by_name`.
- `AppearanceConfig` (`crates/nexus-domain/src/config.rs`): `theme: String` (default `"horizon"`),
  `sync_with_os` (present but not consumed), opacity/blur/fonts/zoom/reduced-motion/tabs fields.
- `crates/nexus-app/src/main.rs` applies the theme once at startup; no OS appearance listener.
- ANSI reaches both engines through `active_theme().ansi` (`nexus-vt-ghostty/src/lib.rs`,
  `style.rs`), so a registry change recolors the terminal and the chrome together.
- `assets/themes/nexus-eva-dim.toml` is a legacy artifact; no runtime loader reads it.

### Target model

- Runtime registry: the embedded JSON is parsed once into a `Vec<Theme>` behind `OnceLock`; each
  `Theme` keeps `&'static str` key/name (the parsed strings are leaked once, bounded at 88 short
  strings). The active key is an atomic index. `ThemeId` remains only as a compatibility alias for
  the three old names. Runtime color values live only in the JSON, not in Rust.
- `Theme` gains `appearance: Dark | Light` and the Rex core tokens:
  terminal background/foreground/cursor/cursor-text/selection pair + 16 ANSI, plus UI canvas,
  surface, surface-subtle, surface-raised, stroke, stroke-subtle, content, content-secondary,
  content-tertiary, accent (+ solid/on-solid/container), selection, and the danger/success/warning/
  info families actually used by the chrome. Unused tokens from the 73-token reference are not
  stored.
- Config:
  - `appearance.mode: "system" | "light" | "dark"` (default `system`; `sync_with_os` migrates to it),
  - `appearance.dark_theme` / `appearance.light_theme` (defaults `merino-dark` / `merino-light`),
  - migration from the old `theme` string: a known id selects the matching slot (or both), an
    unknown/empty value keeps the legacy palette.
- OS integration: `Window::appearance()` + `observe_window_appearance`; when `mode = system`, the
  active theme follows the OS and the window appearance is set accordingly.
- Port script: `scripts/port-rex-themes.py` reads `tmp/rex-color-themes.json` and emits the checked-in
  `assets/themes/nexus-themes.json` in the product schema (the 3 historical palettes followed by
  the 41 Rex themes). It is deterministic; the source JSON and the 3 MB palette stay out of the
  runtime. The product file is embedded with `include_str!` and parsed once into the registry.
- Extended 256-color palette and Display P3 are **out of scope** for 154: use the sRGB `source` hex
  and the standard xterm cube. Note them for a later pass.
- Contrast helpers (`Improve text contrast`, `Force theme palette`) are recorded as candidates for
  **158-B**; 154 ships the tokens and the theme picker, not the perceptual rewrite.

### Theme picker

- Appearance: System / Light / Dark; Dark theme and Light theme each open a searchable popover with
  a live preview swatch (background, foreground, accent, 4 ANSI dots) and the theme name.
- Default: Merino pair. The first run on a fresh config selects `merino-dark`/`merino-light`.

## 6. Code map (what changes)

- `crates/nexus-ui/src/pane.rs` — wheel ownership, line snapping, settle animation, scroll counters.
- `crates/nexus-domain/src/config.rs` — `scroll_mode`, `appearance.mode`, `dark_theme`,
  `light_theme`, migrations and validation.
- `crates/nexus-domain/src/theme.rs` — registry, `Theme`/`UiPalette` expansion, compatibility aliases.
- `crates/nexus-domain/src/theme_rex.rs` — generated data (new).
- `scripts/port-rex-themes.py` — generator (new).
- `crates/nexus-app/src/main.rs` — registry init, OS appearance subscription.
- `crates/nexus-ui/src/workspace.rs` — settings view extraction (or window), section/sidebar/icon
  rendering, popovers, animated toggles, search entries, settings tab removal.
- `crates/nexus-ui/src/theme.rs` — Palette accessors for the new tokens.
- `scripts/static-validate.py` — `iteration_154_contracts()` (scroll config, theme count, settings
  markers).
- Tests: config migration, theme registry/count/contrast, scroll snapping/settle, settings search.

## 7. Stage plan

1. **Stage 0 — recon and spike (1–2 days).** Confirm the wheel ownership and momentum behaviour on
   the current engine; capture one baseline scroll trace and one Rex comparison recording. Decide
   the 154 fallback is the full-window screen; the real OS window is 158-A.
2. **Stage 1 — theme registry (3–4 days).** Generator, 41 themes, dark/light/system selection,
   migration, startup/OS appearance, tests. Settings picker can land before the full redesign.
3. **Stage 2 — settings shell (4–5 days).** Extract the view, Rex layout, icons (memoized),
   popovers, animated toggles, unified chrome; remove the settings tab/×.
4. **Stage 3 — line scrolling (4–5 days).** Implement the wheel model and settle, add the setting,
   wire counters, verify exceptions (mouse reporting, Find, selection, follow-tail).
5. **Stage 4 — polish and evidence (2 days).** Visual harness screenshots (light/dark/Merino,
   settings + terminal), scroll measurements, docs, report, ADR.

If the iteration exceeds the budget, split: **154A** = themes + scrolling, **154B** = settings
shell + animation.

## 8. Decisions

- Default scroll mode is `line`; `smooth` is opt-in and off by default, matching Rex.
- Default theme pair is Merino; System mode is the default appearance mode.
- Settings leave the tab strip. Target is a separate window; the fallback is a full-window screen.
- Themes are loaded once into a static registry; no JSON or per-frame gradient work.
- No renderer rewrite: the A2 visible-row canvas stays conditional at 158 (see its working doc).

## 9. Risks

| Risk | Mitigation |
|---|---|
| gpui does not expose momentum phase | Velocity/settle model on top of `Moved` events; a gpui patch only if the spike proves it necessary |
| Chunk boundaries make row snapping ambiguous | Snap within terminal chunks; move chrome by its own height; verify with a block-heavy history |
| Settings window sharing state | `WeakEntity<Workspace>` seam; 154 uses the in-window screen; 158-A plans a shared config store + `SettingsView` |
| Theme migration recolors existing users | Known ids map to the same slot; unknown/empty keeps Legacy; migration test |
| 41 themes bloat the binary | Data-only static table; measure the binary delta in the report |
| Icon gradients cost frames | Procedural tiles cached by `(theme, size)`; no per-frame allocation |
| Toggle animation hurts perceived latency | 120–180 ms spring, Reduce Motion honoured, no layout shift |

## 10. Verification

- `cargo fmt --check`, workspace clippy `-D warnings`, full test suite, static validation.
- Theme tests: 41 entries, unique ids, 16 ANSI, required UI tokens, Merino default, migration from
  `horizon`/`nexus-eva-dim`, system mode switches on appearance change.
- Scroll tests: line quantization, remainder carry, wheel lines vs pixels, settle undershoot,
  follow-tail stop/resume, Reduce Motion path.
- Visual harness: settings in light/dark, theme picker open, toggle mid-animation, line vs smooth
  terminal scroll frames.
- Measurements: 2-second scroll on 10k/100k/200k history at 60/120 Hz; frame p50/p95/max, dropped
  frames, CPU/GPU, RSS; compare with the 153 app budgets.

## 11. Report / ADR needs

- **ADR 0047** (Rex feel): line-scroll model, default vs smooth, settings location decision, theme
  registry and migration, memoized icon policy.
- Report: status + the measurement table + the screenshot list + the migration matrix.
- CHANGELOG: default line scrolling, `smooth` setting, Rex themes with Merino default, settings
  redesign, animated toggles, unified chrome.


## 13. Implementation log (in progress)

### 13.1 State after the first implementation pass

| Task | State | Evidence |
|---|---|---|
| Theme data out of Rust | done | `assets/themes/nexus-themes.json` (3 historical + 41 Rex, 16 ANSI + UI tokens per entry); `scripts/port-rex-themes.py` regenerates it from `tmp/rex-color-themes.json` and preserves edited legacy entries |
| Theme registry | done | `crates/nexus-domain/src/theme.rs` embeds the JSON with `include_str!`, parses it once, exposes `theme_list`/`theme_by_key`/`set_active_theme_key`; `ThemeAppearance` and `ThemeId` compatibility kept |
| Config migration | done | `appearance_mode` + `dark_theme`/`light_theme`, legacy `theme`/`sync_with_os` read once then cleared; `horizon`/`horizon-bright`/`nexus-eva-dim` map to the matching slot; unknown values keep Legacy; `NEXUS_SCROLL_MODE` override |
| System appearance | done | `Window::appearance()` in the window closure + `observe_window_appearance` in `WorkspaceView`; `apply_system_appearance` only acts in System mode |
| Settings shell | done (fallback gate) | Settings tab removed; full-window screen with a slim settings titlebar (back + Done + drag), Rex sidebar with 24 px gradient tiles, grouped card rows, animated toggles, content max width 720 |
| Themes page | done | `SettingsSection::Themes` with Light Mode / Dark Mode horizontal rails, live preview cards (Aa, terminal thumbnail, 10 ANSI dots), default first, legacy last, accent ring and visible horizontal scrollbar |
| Terminal typography | done | `render_terminal_typography`: font chooser, Font style / Font size / Weight / Line height columns, live terminal preview in the configured face and active theme, reset line height |
| Pane header visibility | done | the left title/cwd always render and fade with the inactive content; the right-side controls render only for the focused pane or the pane under the pointer. The header keeps the normal terminal-background colour in both states (no gray empty strip) and the same 28 px slot, so hovering never reflows the PTY |
| Adaptive pane header | done | the left block is `flex_1 + min_w_0 + overflow_hidden`; the right block never shrinks and the close button is pinned last. Path/git hide below 460 px, Blocks/Running below 390, Duplicate below 270, Maximize below 240, the split icons below 170; the title ellipsizes and the prompt icon hides below 110. The same width cascade runs for active, hovered and inactive headers, and every icon has a tooltip |
| Blocks/Classic label | done | label now shows the current mode: `force_classic ? "Classic" : "Blocks"` |
| Pane chrome | done | 10 px rounded cards, background gutter with an invisible drag divider, terminal-background header without a bottom border, dimmer inactive text/actions |
| Split close re-divides by count | done | removing a leaf from a multi-child axis re-balances the remaining panes to equal shares. Closing one of three equal panes now leaves 50/50 instead of keeping a stale 2/3 + 1/3 split; the same rule gives 1/3 each after closing one of four. `flexes_after_removal` and three unit tests cover 3→2 and 4→3 |
| Split close animation | done | `SplitTree::begin_close` keeps the leaf with a zero flex target and equalizes the survivors. The close axis is retuned to `close_config` (critical, ≈200 ms) so it lands without the soft split spring's long tail; the session is not terminated until the fade ends, the whole card (border, background, header and frozen content) fades, and the two dividers touching the closing child collapse with it. Without the delayed teardown the card appeared as an empty gray strip; without the divider collapse its 17 px boundary vanished in one frame at the end. No absolute overlay is painted over the neighbours |
| Classic terminal chrome | done | removed the "Classic terminal · keyboard input is sent directly to the PTY" strip and its duplicate Blocks button under the pane header. The pane header already shows the current Blocks/Classic state and owns the toggle, so the capture view now starts directly under the header and gives the row back to terminal content |
| Maximize restore animation | done | unmaximizing seeds the split springs from the maximized ratios (1.0 on the focused branch, ~0 elsewhere) using `close_config`, then clears `maximized`; the tree springs back to the real flexes while each card clips its own content. Entering maximize stays instant; the exit no longer cross-fades live panes over each other |
| Split animation frame timing | done | `SpringValue::step` clamps its integrated delta to one 60 Hz frame. A spring that sat idle kept a stale `last_step`, so the first close frame integrated seconds and snapped to the target — the same click looked instant or slow depending on how long the window had been idle. The timeline also stops pinning itself to the row-quantized height while `layout_animating` is set: the list follows the live card height every frame and row-snap is deferred to the settled frame, so a short bottom-anchored timeline moves with the divider instead of jumping a row at a time |
| Build warning cleanup | done | removed the unused `strip-ansi-escapes` workspace dependency and the unused `authors`/`repository` workspace fields; the three deliberately non-inheriting FFI crates now declare an empty `[lints]` table so `cargo::missing_lints_inheritance` stays quiet without changing their `unsafe` policy |
| Running block extent | fixed | Ghostty reports damage in viewport rows, and a scroll or a full repaint marks every visible row dirty. Folding that batch into the live extent made a running command own every command still on screen: the stored `ping 8.8.8.8` block began with `❯ ls` and the complete `ls` listing, and the live block reserved every blank row below the cursor, so its short output looked top-aligned and the stream appeared to stall. Blocks now keep a submit-time `floor_absolute_line` (the row after the prompt/command), trust partial damage only when the write did not scroll and was not a full damage report, and otherwise bound the extent by the cursor. The prompt and the PTY echo can no longer become output row zero. The alacritty surface uses the same `scrolled`/`damage_full` guard for its extent |
| Running block divider | fixed | while a block runs the service band reads `cwd · running` (or `cwd · running · metadata unconfirmed`); the completed block still reads `cwd · duration · exit`. The duplicate `running · running` came from reusing the duration placeholder as the status text |
| Running block follow | fixed | the virtual timeline used `ListAlignment::Bottom` but never enabled GPUI follow mode, and the post-submit row snap converted the tail sentinel to a concrete item top. The list now uses `FollowMode::Tail`: layout pins the bottom of the newest item to the viewport every frame while the block grows. `timeline_at_tail` and the PTY wakeup gate consult `is_following_tail()`, the latest-block jump re-engages follow, and only revealing an older block's footer pauses it. A wheel gesture at the tail converts the sentinel for that relative step only |
| Restored-session badge | done | the "Reopened … as a new session" banner is removed from the legacy and virtual timelines (and from the virtual model) because it could not track a split spring smoothly. A restored pane now carries a compact accent `R` badge immediately left of Blocks, with a tooltip that keeps the previous CWD and command count. The badge follows the header width cascade and disappears below 240 px |
| Tab close animation | done | tabs get per-tab width springs; closing a tab removes it from the list but leaves a ghost pill with the same title and width. The ghost fades and clips to zero while the surviving pills spring to their new slot widths on the same `close_config` curve, so the strip never snaps. The old ghost had `min_w(24px)` and the focus spring, which left an empty 24-30 px slot for 1-2 s; both are gone. The vertical rail renders the equivalent shrinking row. Tab labels ellipsize against the settled slot width, not the spring position: the pill clips its overflow while it moves, so the string and its shaped text runs stay constant instead of being recomputed on every animation frame. The strip uses per-child trailing margins instead of a container gap, and the ghost's own margin fades with its width, so the `+` button stops where it ends instead of jumping by one gap when the ghost is removed |
| Line scrolling | done (manual confirmation pending) | capture-phase window listener on the virtual timeline owns the wheel in `line` mode; `line_scroll_step` quantises to rows and carries the remainder; classic wheel = 3 rows; tail sentinel converted before an upward step; smooth mode leaves the native list untouched |
| Scroll counters | done | `scroll_events` / `scroll_rows` added to `pane performance sample` |
| Vivid settings icons | done | 12 white SVG icons in `crates/nexus-ui/assets/icons/settings-*.svg`, drawn on saturated gradients interpolated in Oklab (`ColorSpace::Oklab`) |
| Static validation | done | iteration-22/47/119 palette check now also reads the theme JSON; iteration-153 markers restored; iteration-154 contract still to add |
| Toolchain lint debt | done (drive-by) | clippy 1.99.1 flagged pre-existing `map_unwrap_or` sites in `nexus-workspace-search`/`nexus-ui`; fixed mechanically so the `-D warnings` gate can run |

### 13.2 Verification log (this pass)

| Command | Result | Notes |
|---|---|---|
| `scripts/cargo-nexus.sh test -p nexus-domain` | passed | 77 tests, including 41-theme registry, Merino pair, legacy values, config migration |
| `scripts/cargo-nexus.sh test -p nexus-ui` | passed | 248 tests, including `iteration_154_line_scroll_quantizes_and_carries_remainder` |
| `NEXUS_REAL_CARGO=$(rustup which cargo --toolchain 1.99.1) scripts/cargo-nexus.sh clippy -p nexus-domain -p nexus-ui -p nexus-app --all-targets -- -D warnings` | passed | after the mechanical lint fixes |
| `python3 scripts/static-validate.py` | passed | 92 255 files |
| `scripts/visual-test.sh --action open-settings ...` | passed | settings first frame |
| click Appearance / Themes / Terminal | passed | screenshots in `/tmp/nexus-visual-154d`, `-154h`, `-154i` |
| terminal with `seq 1 40` + `split-right` | passed | `/tmp/nexus-visual-154g/terminal.png`; active header, inactive header, rounded cards |
| split inactive header | passed | `/tmp/nexus-visual-154bm/split.png`: left pane active with controls; right pane inactive shows the dimmed title and cwd with no right-side controls. Both header backgrounds sample the same terminal colour `(13, 17, 23)`; the old gray `surface` strip is gone |
| split close, 3 → 2 panes | passed | `/tmp/nexus-visual-154bn/after.png`: two `cmd-d` splits create three equal panes; `close-pane` then leaves two equal cards (divider at the center) and the inactive title stays visible. Before the fix the survivors kept 1/3 and 2/3 |
| four narrow panes | passed | `/tmp/nexus-visual-154bo/four.png`: four `cmd-d` panes at 960 pt; only the active header shows the split icons and the pinned ×, path/git/Blocks are hidden, and the inactive headers show the dimmed title |
| six narrower panes, clicked first | passed | `/tmp/nexus-visual-154bq/six.png`: six panes at 960 pt (≈150 pt each); the clicked first pane shows `>_`, the ellipsized title and the pinned × only. No control leaves the card and no × is pushed offscreen |
| close spring frames | passed | `/tmp/nexus-visual-154br/app-captures/app-0058…0062.png`: three equal panes, close, then two equal cards; the close leaves no overlay and the survivors re-divide 50/50 |
| close content stays visible | passed | `/tmp/nexus-visual-154bu/app-captures/app-0067…0069.png`: closing the left pane keeps its prompt/output visible and clipped while the card shrinks; no empty frame, no ghost over the middle pane |
| close with divider collapse | passed | `/tmp/nexus-visual-154bw/app-captures/app-0065…0067.png`: focus moves left, the card fades with its content, and the surviving divider lands at the new centre without the old 17 px boundary |
| restored-session badge, no banner | passed | `/tmp/nexus-visual-154bz/restored.png`: relaunched tab shows the `R` badge left of Blocks; no "Reopened" text in either pane |
| tab close animation | passed | `/tmp/nexus-visual-154cb/app-captures/app-0049…0053.png`: the closed pill keeps its title, shrinks from full width to a sliver and disappears while the two survivors expand; no 24-30 px empty slot remains |
| classic terminal, no banner | passed | `/tmp/nexus-visual-154ce/classic.png`: the header says `Classic`; the PTY output starts directly below it with no explanatory strip or duplicate Blocks button |
| maximize restore frames | passed | `/tmp/nexus-visual-154bs/app-captures/app-0080.png`: the maximized pane is still wide while the two siblings grow from a sliver; `restored.png` shows three equal panes with no ghost text from the exit |
| line scrolling on real hardware | verified | the harness now supports `scroll:X,Y,DX,DY[,lines]` and dispatches a real `ScrollWheelEvent` inside the app; one 120 px event at the tail moved exactly 10 rows from item `19963`, and a live trackpad stream continued to `18852` with rows aligned at both edges |

### 13.3 Visual evidence collected

- `/tmp/nexus-visual-154d/appearance.png` — Appearance page with the System/Light/Dark pills.
- `/tmp/nexus-visual-154h/themes.png` — Themes page with Light/Dark rails, preview cards and the
  active ring (Merino is first after the sort change; the screenshot predates that last change).
- `/tmp/nexus-visual-154i/terminal-settings.png` — Typography card and live terminal preview.
- `/tmp/nexus-visual-154g/terminal.png` — terminal split cards, active header only, `Blocks` label.

### 13.4 Closing pass (theme picker removal, mode cards, wheel direction, row grid, spacing)

> Deferred out of 154: the separate Settings OS window (158-A), contrast helpers (158-B), P3/256
> tokens (unscheduled). See `docs/working/nexus-terminal-iteration-158-working.md` for the ledger
> and the entry criteria.

| Task | State | Evidence |
|---|---|---|
| Theme-picker popover removed | done | the duplicate Appearance rows, `theme_picker_*` fields, search input, list overlay, Escape branch and `theme_display_name`/`theme_swatch` helpers are gone; Settings now exposes themes only through the two rails |
| Interface mode cards | done | `appearance_mode_card`/`appearance_mode_preview` render three Rex-style miniature windows (System split, Light, Dark) with a 2 px accent ring and a caption; the old pill row is gone |
| Wheel direction | fixed | `line_scroll_step` now returns `ListState::scroll_by` units (`-delta`), matching gpui's native handler (`scroll_top - delta.y`). Before the fix a two-finger swipe moved the viewport the opposite way from every other gpui list |
| Whole-row viewport | done | `timeline_row_viewport` stores the timeline height rounded down to whole rows; the list is shorter than the card by less than one row, so the remainder becomes the bottom inset instead of a clipped line |
| Tail row snap | superseded by follow mode | `schedule_row_snap`/`maybe_snap_timeline_rows` still snap a non-tail sub-row offset, but they no longer convert the bottom sentinel. That conversion was the root cause of the iteration-154 ping report: it silently left `FollowMode::Tail`, after which PTY wakeups were gated off and a running command froze until the user scrolled. A two-pass countdown still lets a pending tail scroll paint first |
| Item-phase snap | done | `snap_scroll_offset` rounds the offset inside an item down to the row grid for non-tail wheel steps. Now that every virtual item is a whole number of rows it is a safety net for measured heights that lag, not the only correction |
| Short-content alignment | unchanged | the timeline still bottom-pins a short session; the classic/capture surface is untouched. Only the timeline viewport is quantized |
| Service band is one row | done | the block status band (`cwd · duration · exit`) is exactly **one** terminal row (`TIMELINE_BLOCK_HEADER_STATUS_ROWS`). The muted service text is nudged to the lower part of its row (`15%` of the row, ≈2 px at the default 12 px row) so a couple of pixels of air sit above the divider; the status dot, compact funnel, syntax control and `⋮` menu stay centred in the same one-row band. The band height and the grid are unchanged |
| Command breathing room is a whole row | done | the command container gets half a row of padding above and below (`row / 2 + row / 2 == row`), so the visible gap is half a row instead of the too-tight zero or the too-airy full row. The header item grows by exactly one whole row and stays on the grid. `TIMELINE_BLOCK_COMMAND_GAP_ROWS` remains `0` as an explicit no-op knob. The diagnostics pill is one row with a one-row bottom margin. This follows how modern terminals expose cell-height/leading with vertically centred glyphs (Ghostty `adjust-cell-height`, kitty `modify_font cell_height`) but keeps the row unit fixed and predictable for scrolling |
| Footer/running reserve stay on the grid | done | a plain completed block has no footer content and its footer row collapses to **0**; a block with details keeps one row and a running block keeps the rounded reserve. `timeline_chrome_height` keeps those bands on whole rows, so neither the collapsed footer nor the running placeholder can shift the next block |
| Configured line height is normalized to the painted grid | done | `normalize_terminal_row_height` snaps `font_size × line_height` to the device-pixel grid GPUI lays out on (half-toward-zero, the same rule as `Window::pixel_snap`) and `TimelineVirtualRenderState::row_height` carries that one value into the list viewport, block chrome, output rows, direct-scene overlay, PTY cell height and hit testing. Reproduced with the real config `font_size = 12`, `line_height = 1.22`: the raw product is 14.64 while the painted row is 14.5, so the row clip rejected every 14.5-high output scene and `ls` text vanished although its space was reserved. At 2x the normalized row is 14.5; at 1x it is 15.0. Any in-range line-height now renders without a sub-pixel mismatch. The composer and Settings preview keep their own text metrics |
| Partial edge rows are never painted | done | `terminal_scene_row_clip` clips the pane-level direct terminal scene to the row-quantized list height and to the scene's own row grid (`ceil` at the top, `floor` at the bottom). A row that does not fit entirely is dropped and the sub-row stays a blank inset. This covers scrollbar drags and keyboard paging, which still leave `offset_in_item` off the grid: the list's own clip does not apply to the sibling overlay, so without this the last item painted its glyph row into the slack above the composer and the composer cut it in half. Line mode only; smooth mode keeps pixel rows |
| Static contract | done | `iteration_154_contracts` guards config, the theme JSON (41 Rex + 3 compatibility), the rails, the mode cards, the current-mode label, the 12 icons, and the line-scroll/row-grid/overlay-clip markers |

### 13.5 Verification log (closing pass)

| Command | Result | Notes |
|---|---|---|
| `cargo fmt --all -- --check` | passed | pinned 1.99.1 toolchain |
| `cargo check --workspace --all-targets` | passed | all members |
| `cargo test -p nexus-domain` | passed | 77 tests |
| `cargo test -p nexus-ui` | passed | 252 tests, including the sign/snap/chrome-row/partial-row/row-normalization cases |
| `cargo test --workspace` | passed | 795 passed, 0 failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed | one pre-existing `map_unwrap_or` in `nexus-session` fixed mechanically |
| `python3 scripts/static-validate.py` | passed | iteration-154 contract included |
| visual harness, `seq 1 20000` | passed | `/tmp/nexus-visual-154z/tail.png`: first visible row `19963` is fully visible, last row `20000` is fully visible, no clipped row at either edge |
| visual harness, in-app wheel input | passed | `/tmp/nexus-visual-154ae/wheel-up.png`, `/tmp/nexus-visual-154af/one-scroll.png`: 8 events moved 80 rows; a single event moved 10 rows; scrolled view `18852`…`18890` is row-aligned |
| visual harness, delayed output after the snap | passed | `/tmp/nexus-visual-154ac/follow.png`: `TAIL-MARKER` printed 3 s after `seq` is visible, so the tail snap keeps follow-tail |
| visual harness, many short outputs | passed | `/tmp/nexus-visual-154av/short.png`: seven short commands (`true`, `echo hi`, `pwd`, `uname`, `date`, `printf`, `echo done`) render with the service text low in its row, half-row breathing around each command and no clipped row |
| visual harness, measured prepaint bounds | passed | `NEXUS_TIMELINE_DEBUG_BOUNDS=1` logs each item's prepainted `y`/`h`. At row 12 the only heights are **0** (collapsed plain footer), **12** (output / details footer) and **36** (status 12 + command 12 + split padding 12); not one item has a non-row-multiple height |
| pixel measurement, command/output rhythm | passed | `scripts/measure-timeline-bands.py` (sips BMP + stdlib, no Pillow): **1 row = 24 device px**. The command and output text bands repeat at **36 device px** (1.5 rows, half a row each side) while consecutive output rows repeat at exactly **24 device px**; the status ink sits **4 device px** lower than before the bottom nudge |
| long-output edge check | passed | `/tmp/nexus-visual-154au/scroll.png` after a wheel step: every `x` output band is the full **12 device px** high (first and last included) and starts every **24 device px**; no clipped row at either viewport edge |
| visual harness, wrapped command | passed | `/tmp/nexus-visual-154aw/wrap.png`: a 300-character command wraps to three rows and the header item measures **60** (1 status row + 3 command rows + 1 row of split padding = 5 rows); output and footer stay at 12 |
| unit, `iteration_154_chrome_bands_round_up_to_whole_rows` | passed | 250 nexus-ui tests; footer/reserve 12→12, 32→36, 40→48, 80→84 at row 12 and 40→40 at row 20 |
| unit, `iteration_154_chrome_rows_and_gaps_are_exact_row_multiples` | passed | status/diagnostics are one row and the explicit gap is zero at 8–20 px rows; the two half-row padding halves sum to exactly one row |
| wheel telemetry (in-app synthetic) | passed | `scroll:480,300,0,120` dispatches a real `ScrollWheelEvent`; the handler logged `before_item=19963`, `step=-120`, row 12 (10 rows) with no anchor jump. An 8-event run moved 80 rows. A live trackpad stream during the same run confirmed the direction and row alignment |
| unit, `iteration_154_partial_rows_are_clipped_from_the_scene_overlay` | passed | aligned rows unchanged; a single row cut at the bottom or top is dropped; a two-row scene keeps only the whole row; the quantized-list slack is never painted; a zero row is a no-op |
| visual harness, scrollbar click (reproduction) | passed | `/tmp/nexus-visual-154bb/shot.png` before the fix: the last item crossed the list edge and `302` was painted with its bottom cut by the composer. `/tmp/nexus-visual-154bc/shot.png` after: `301` is the last full row, the partial row is gone and the sub-row above the divider is a blank inset |
| pixel measurement, partial-row inset | passed | `scripts/measure-timeline-bands.py` on `154bc`: output bands stay 24 device px apart, the last band is `1073..1088`, the divider is at `1104`; no band crosses it. The top row `264` is whole with a blank sub-row above it |
| visual harness, tail and wheel regression | passed | `/tmp/nexus-visual-154bd/tail.png` and `/tmp/nexus-visual-154be/wheel.png`: the last output band ends `≈15` device px above the divider, every output row is 24 device px apart, no clipped edge row |
| unit, `iteration_154_row_height_normalizes_to_the_device_pixel_grid` | passed | 12×1.22 → 14.5 at 2x / 15.0 at 1x; 12×1.20 → 14.5 / 14.0; 12×1.15 → 14.0 at 2x; exact 15 stays 15; the 8 px floor and invalid scales are handled |
| visual harness, real config `line_height = 1.22` before | passed (reproduction) | `/tmp/nexus-visual-154bi/short.png`: the command is visible but `alpha/beta/gamma` are missing. The debug scene log showed `h=14.500` while `row=14.640`, so every scene was rejected as "not one whole row" |
| visual harness, real config after normalization | passed | `/tmp/nexus-visual-154bj/short.png`: `alpha`, `beta`, `gamma` render; the scene log now reports `h=14.500 row=14.500 clip=Some(14.5)` |
| visual harness, partial row with the real row | passed | `/tmp/nexus-visual-154bk/shot.png`, scrollbar click after `seq 1 600`: output bands are 29 device px apart, the last band is `1048..1067`, the divider is at `1106`, no band crosses it; the top row is whole with a sub-row inset |

### 13.7 Ping / running-block fix pass

The report after the first 154 delivery combined four symptoms: a running `ping 8.8.8.8` sometimes jumped upward, live replies arrived only after a wheel gesture, a block could contain the previous command and its output, and the block divider (the `cwd · duration · exit` band) seemed to disappear. All four share two causes, both reproduced against the shipping Ghostty surface and the in-app `ping` harness.

1. **Ghostty damage is viewport-relative.** A screen scroll or a full repaint marks every visible row dirty. `update_extent` folded that batch into both bounds of the active block, so the block start collapsed onto the top of the visible screen (`❯ ls` and the `ls` listing) and the end grew to the bottom blank rows. The result was a block that "contained" previous commands, duplicated the command in its header and output, and pushed the real divider far above the viewport. Alacritty had the same shape for `damage_full`, so both surfaces now skip damage folding when the write scrolled or reported full damage.
2. **Tail following was never enabled.** GPUI's `ListState` has `FollowMode::Tail`, but the pane only used `ListAlignment::Bottom`. After submit, `maybe_snap_timeline_rows` converted the tail sentinel to a concrete first-visible item; from that moment new rows no longer moved the viewport and the PTY wakeup gate (which only repainted when `timeline_at_tail()` was true) dropped every update. The list now owns follow explicitly.

Implementation:
- `BlockAnchor` keeps `floor_absolute_line` = the row after the prompt at submit. Re-anchoring on the trusted `C` boundary or a resize is clamped to the floor, so the PTY echo can never become output.
- Ghostty `write_tracked` returns the number of rows scrolled by the batch; `advance` passes it with the `VtDirty::Full` flag into `update_extent`.
- On a scroll or full damage, `min`/`max` are the cursor only; on a partial in-place write they may grow from the damaged rows. `min` is bounded below by the floor and above by the anchor; `max` never needs blank screen rows because the cursor covers the rows the write produced.
- The alacritty surface applies the same rules to `reached_absolute` and `reached_min_absolute` from its parser damage.
- `PaneView` enables `FollowMode::Tail`, leaves the sentinel untouched in `maybe_snap_timeline_rows`, returns `is_following_tail()` from `timeline_at_tail`, re-engages follow on the latest-block jump and submission scroll, and pauses it only for an older block's footer reveal.

Verification:
- `cargo test -p nexus-session --lib`: **73 passed**; `--features vt-ghostty`: **84 passed**, including `scrolling_output_never_steals_rows_above_the_command` and `confirmed_boundary_cannot_move_above_the_submit_floor`.
- `/tmp/nexus-visual-154ping5/app-captures/app-0006…0014.png`: live ping frames at 300 ms cadence show `icmp_seq=2 → 9 → 12`; the block grows upward from the bottom and never freezes.
- `/tmp/nexus-visual-154ping5/initial.png`: completed `ls` and `ping` blocks have independent dividers; the ping output starts at `PING 8.8.8.8`, with no repeated command and no earlier listing.
- `output.sqlite3` from `/tmp/nexus-visual-154ping7/home`: the completed ping block rows are `PING…`, five replies, a blank line and the statistics; none of them is `❯`, `ls` or the directory listing.
- `/tmp/nexus-visual-154ping6/app-captures/app-0006…0010.png`: one 120 px wheel event during ping moves to earlier history without a jump, while the command keeps running.
- The same runs use the real `font_size = 12`, `line_height = 1.22`; all glyph rows remain visible with the normalized 14.5 px row, so the reported "text disappeared" symptom is not reproducible on this path.

### 13.6 Visual evidence (final set)

- `/tmp/nexus-visual-154j/appearance.png` — Appearance page with the three mode cards (System selected).
- `/tmp/nexus-visual-154k/themes-light.png` — Merino Light active, default-first light and dark rails.
- `/tmp/nexus-visual-154l/themes-dark.png` — Merino Dark active and first in the dark rail.
- `/tmp/nexus-visual-154av/short.png` — seven short outputs, low service text, half-row command breathing.
- `/tmp/nexus-visual-154au/scroll.png` — mid-output wheel scroll; every first/last row is complete.
- `/tmp/nexus-visual-154aw/wrap.png` — wrapped command: header is 5 whole rows, output rows stay 1 row.
- `/tmp/nexus-visual-154bb/shot.png` — reproduction before the overlay clip: `302` is cut by the composer.
- `/tmp/nexus-visual-154bc/shot.png` — after the overlay clip: `301` is whole, the partial row is a blank inset.
- `/tmp/nexus-visual-154bd/tail.png`, `/tmp/nexus-visual-154be/wheel.png` — tail and wheel views keep whole first/last rows.
- `/tmp/nexus-visual-154bi/short.png` — real `line_height = 1.22` before normalization: command visible, output missing.
- `/tmp/nexus-visual-154bj/short.png` — after normalization: output visible with the 14.5 px painted row.
- `/tmp/nexus-visual-154bk/shot.png` — 14.5 px row with a scrollbar click: last full row then a blank sub-row inset.
- `/tmp/nexus-visual-154ping5/app-captures/` — live `ping` tail: replies advance at the capture cadence, bottom-anchored, no blank tail.
- `/tmp/nexus-visual-154ping5/initial.png` — completed ping directly after `ls`: separate dividers, correct start row.
- `/tmp/nexus-visual-154ping6/app-captures/` — wheel-up during ping without a jump.
- `/tmp/nexus-visual-154ping7/home/.../output.sqlite3` — stored ping block proves the command echo and earlier commands are excluded.
- `/tmp/nexus-visual-154bm/split.png` — split: active pane header with controls; inactive pane keeps the dimmed title/cwd, no right-side controls, and the normal header colour.
- `/tmp/nexus-visual-154bn/after.png` — 3 panes → close one → two equal panes (50/50), inactive header still titled.
- `/tmp/nexus-visual-154bo/four.png` — four narrow panes; active header degrades to split icons + ×.
- `/tmp/nexus-visual-154bq/six.png` — six 150 pt panes; active header keeps only the title and pinned ×.
- `/tmp/nexus-visual-154br/app-captures/` — close frames from three equal panes to two equal cards.
- `/tmp/nexus-visual-154bs/app-captures/` — unmaximize frames; siblings spring out from the maximized pane without a ghost.
- `/tmp/nexus-visual-154m/theme-switch.png` — Alpine Milk selected in the light slot; the saved notice.
- `/tmp/nexus-visual-154n/theme-abyssal.png` — Abyssal Trench selected; chrome accent changes live.
- `/tmp/nexus-visual-154o/pane-hover.png` — active header plus the hovered inactive header, empty slot otherwise.
- `/tmp/nexus-visual-154z/tail.png` — row-aligned tail on a 20 000-line session.
- `/tmp/nexus-visual-154d`, `-154h`, `-154i`, `-154g` — earlier Appearance/Terminal/Typography/split evidence.

## 12. Numbering note

Old 154 (sessions) → 155, old 155 (local daemon) → 156, old 156 (remote daemon) → 157, old 157
(cleanup/perf) → 158. The roadmap and the earlier working docs were updated; `iteration_154` now
refers to this document only.
