# Working document: iteration 154 — Rex feel: line scrolling, Rex settings and themes

> **Document status: PLANNED.** Started 2026-12-08 after 153 was closed.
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
settings-tab chrome, and matches macOS conventions. The first stage extracts the settings view into
its own entity and opens it with `cx.open_window`, sharing a `WeakEntity<Workspace>` for applying
changes. If multi-window state sharing or harness capture proves more than a week of work, the gate
falls back to a **full-window screen inside the main window** (no tab, no ×) and the OS window is
deferred to 158. Either way, the settings entries must stop being a regular tab: the × misalignment
disappears.

### Visual target

- Sidebar 240–260 px: search field, sections with **colored gradient icons** (28×28, radius 8),
  selected pill, generous vertical rhythm.
- Content column max ~720 px: section title + subtitle, grouped cards (radius 12–14, 1 px
  `strokeSubtle`), rows with title/description on the left and a control on the right.
- Choice rows open a **popover/select** (with a caret and the current value); no click-to-cycle.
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

- Runtime registry: `OnceLock<Vec<Theme>>` (or a generated `&'static [Theme]`), keyed by a stable
  `ThemeKey`/`&'static str`; the active key is an atomic. `ThemeId` remains only as a compatibility
  alias for the three old names.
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
- Port script: `scripts/port-rex-themes.py` reads `tmp/rex-color-themes.json` and emits a checked-in
  `crates/nexus-domain/src/theme_rex.rs` (id, name, appearance, source hex, 16 ANSI, core UI tokens).
  It is deterministic; the JSON and the 3 MB palette stay out of the runtime.
- Extended 256-color palette and Display P3 are **out of scope** for 154: use the sRGB `source` hex
  and the standard xterm cube. Note them for a later pass.
- Contrast helpers (`Improve text contrast`, `Force theme palette`) are recorded as candidates for
  158; 154 ships the tokens and the theme picker, not the perceptual rewrite.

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
   whether the settings window is a real OS window or the fallback screen.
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
- No renderer rewrite: the A2 visible-row canvas stays a conditional 158 item.

## 9. Risks

| Risk | Mitigation |
|---|---|
| gpui does not expose momentum phase | Velocity/settle model on top of `Moved` events; a gpui patch only if the spike proves it necessary |
| Chunk boundaries make row snapping ambiguous | Snap within terminal chunks; move chrome by its own height; verify with a block-heavy history |
| Settings window sharing state | `WeakEntity<Workspace>` seam; fallback gate to the in-window screen |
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

## 12. Numbering note

Old 154 (sessions) → 155, old 155 (local daemon) → 156, old 156 (remote daemon) → 157, old 157
(cleanup/perf) → 158. The roadmap and the earlier working docs were updated; `iteration_154` now
refers to this document only.
