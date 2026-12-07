# Working document: iteration 148 — minimal Rex-like chrome, opt-in Lua/skills, vertical tabs and Horizon

> Document status: implemented (see `docs/iteration_reports/nexus-terminal-iteration-148-report.md`)
> Prerequisite: iteration 147 is implemented but **still uncommitted** at the time of writing. Commit
> 147 first; every stage below assumes the split tree, command palette, mascot flag and visual
> harness from 147 are in the baseline.
> Input: user brief of 2026-12-07 (Lua flag, shortcut cleanup, per-pane smart panel, compact top
> bar, SSH icon, vertical tabs, Horizon theme, 148+ canvas/Ghostty).

## 1. Objective

Make the shell quieter and more deliberate: remove decoration that is not used every minute,
hide experimental machinery behind compile-time flags, and keep the two interactions that matter
(history and file/folder navigation). The target feel is Rex-like minimal chrome with the Warp
advantage kept: every terminal pane owns a smart, resizable input panel.

This is a **visual/product** iteration with two hard engineering pieces: compile-out of the Lua
runtime and a theme registry that can drive both UI and terminal ANSI colors. It must not change
the output engine. The line-based canvas/Ghostty migration remains the 148+ track.

## 2. Task table

| # | Task | Acceptance | State |
|---|---|---|---|
| 1 | Lua/skills behind a compile-time flag, default off | Default `cargo tree` has no `nexus-skills`/`mlua`; skills/mini-app UI, settings, commands and execution are absent; `--features skills` restores them | done |
| 2 | Keep only `Cmd+R` history and `Cmd+T` file/folder quick open | No `Cmd+O`, no `Cmd+Shift+F` chord; new tab moves off `Cmd+T`; footer hint text with shortcuts is gone | done |
| 3 | Per-pane smart panel, minimal | Each split leaf has its own composer; cwd is the empty-input placeholder; branch chip and shortcut hints gone; colored `+N −N` at the far right; private/classic controls move to palette | done |
| 4 | Resizable/dockable composer (Warp feature) | Drag the composer's top edge to resize; height persists; double-click resets; optional top dock via palette | done |
| 5 | Top chrome half height | Top bar 42 px → 28 px target (see §6.2), tabs and controls compact; no visual clipping on macOS traffic lights | done |
| 6 | Header cleanup | “Hosts” becomes a monochrome SSH vector icon; fullscreen arrow, notification bell and side-panel icon removed from the header (palette commands remain) | done |
| 7 | Vertical tabs, opt-in | Setting off by default; left rail lists tabs; width drags; rail pushes terminal and composer instead of overlaying; width persists | done |
| 8 | Horizon theme + Legacy | Theme registry drives UI and terminal ANSI; Horizon is the new-install default; Legacy is selectable in Settings; switching applies live | done |
| 9 | Harness, tests, gates | Screenshots for compact chrome, vertical tabs, minimal composer, Horizon; feature matrix compiles; workspace tests/clippy/static validation pass | done |
| 10 | 148+ canvas/Ghostty track | A written ADR/plan with milestones; no code mixed into the 148 UI diff unless the UI work finishes early | planned (track) |

## 3. Baseline facts (post-147, verified in the tree)

| Area | Current state | Consequence for 148 |
|---|---|---|
| Top bar | `render_top_bar` is a 42 px row (`h(px(42.0 * zoom))`); controls: drag area, horizontal tabs, new tab, Hosts text button, fullscreen arrow, mascot (feature-gated), side-panel toggle, notification bell, `⌘` palette trigger, Windows captions | Height and control list are the main 148 diff |
| Header actions | Hosts button opens `WorkspaceScreen::Hosts`; fullscreen action is bound to `Ctrl+Cmd+F`/F11; side panel and notifications are toggles | Remove buttons, keep palette commands |
| Tabs | Horizontal strip only; tab pill width clamped 44–244 px; settings is a second pseudo-tab | Vertical tabs must reuse the tab item and add a rail variant |
| Splits | `Tab.group: SplitTree`; each leaf is a `PaneView`; single-leaf tabs render chromeless | Per-pane composer already exists structurally; verify with a split screenshot |
| Composer | `PaneView::render_composer` (≈17900–18600) has a breadcrumb row (cwd chip, branch chip, diff badge, line count), editor, and a footer hint row with literal strings: `Tab complete · → accept hint · ^Y ask Cactus · ^R history · ^T path`, `native prompt`, etc. | Remove/relocate exactly these elements; do not break running/interrupt states |
| Shortcuts | `Cmd+P` palette, `Cmd+O` quick open, `Cmd+T` new tab, `Cmd+Shift+F` workspace search, `Ctrl+R` history, `Ctrl+T` files, `Cmd+Shift+D` split down, etc. | Consolidate to two pickers; resolve the `Cmd+T` conflict |
| Skills/Lua | `nexus-ui` depends unconditionally on `nexus-skills`; that crate owns `mlua`; `cargo tree -i nexus-skills` shows only `nexus-ui → nexus-app` | A single optional dependency + feature is sufficient to compile it out |
| Theme | `theme.rs::Palette` is a block of `const` colors; `AppearanceConfig.theme` is stored but only rendered as “Nexus Eva Dim”; `TerminalPalette` is a static ANSI array in `nexus-domain` | Needs a theme registry and an active-theme seam; default legacy keeps tests stable |
| Settings | Appearance card renders a static theme preview and “Nexus Eva Dim”; General has mascot rows (gated), skills/mini-app rows, reduced motion | Add theme/vertical-tab/composer settings; gate skills rows |
| Mascot | Compile-time `mascot` feature, default off, config default off | Keep as the model for the skills flag |

## 4. Decisions

1. **Two legacy-looking flags, different mechanisms.**
   - Lua/skills is a **Cargo feature** (`skills`), default off, because the point is to remove the
     runtime and dependency from the product binary.
   - Vertical tabs is a **config setting** (default off), because the code must stay available and
     the user expects to flip it in Settings.
2. **One file/folder picker, one history picker.**
   - `Cmd+R` (platform primary) opens history search.
   - `Cmd+T` opens file/folder quick open.
   - `New Tab` moves to `Cmd+N`; the palette still lists it.
   - Content search (`OpenWorkspaceSearch`) loses its chord and stays palette-only.
   - `OpenFiles` is either merged into `OpenQuickOpen` or kept internal; the user-facing surface
     has one file/folder action.
3. **The bottom panel is per pane and stays inside `PaneView`.** Splits already instantiate one
   `PaneView` per leaf, so the composer is naturally per pane. 148 removes data, not the ownership
   model. A split regression test must assert two composers exist and each edits its own draft.
4. **The cwd chip becomes the placeholder.** When the draft is empty and the shell is ready, the
   placeholder is the middle-ellipsized cwd (e.g. `~/dev/terminal_warp2`), not “Run command”.
   “Type while shell starts” remains for the startup state.
5. **The bottom row keeps only the diff badge and transient status.** Branch name/icon is removed
   from the row (branch may live in the diff badge tooltip). `+N −N` uses success/danger colors
   and sits at the far right, still clickable to open Git Review. Hotkey hints are deleted.
6. **Private mode and Terminal/Blocks leave the composer.** They become palette commands
   (`Toggle Private Mode`, `Toggle Classic Terminal`) and remain in Settings. The composer's right
   side keeps only running/interrupt/slow-startup status.
7. **The composer is resizable, bottom-docked by default.** A 4–6 px drag handle on the top edge
   changes a per-tab manual height, clamped by the existing 50% window cap; double-click resets to
   auto. An optional `Dock Composer Top` palette command can move it above the timeline for the
   Warp-like “relocatable” feel. The auto-grow behavior stays for multi-line drafts.
8. **Top bar target is 28 px.** A literal half of 42 px is 21 px, which collides with the macOS
   traffic-light hit area and makes 10–11 px labels unreadable. 28 px is the practical “twice as
   compact” target: 24 px tabs, 24 px controls, no vertical padding. Expose the constants so the
   user can tune to 24/26 without another layout rewrite. If 21 px is mandatory, the macOS branch
   must hide labels entirely and use a 21 px custom titlebar; that is a separate risk.
9. **SSH is a vector icon, not a glyph.** Add `crates/nexus-ui/assets/icons/ssh.svg` (and a muted
   variant or baked `currentColor`-equivalent) and render with `gpui::svg().data(include_bytes!)`.
   The button keeps a tooltip “SSH” and opens the hosts manager; the screen title remains “Hosts”.
10. **Vertical tabs are a left rail below the top bar.** Layout:
    `top bar → flex_row { vertical_tab_rail, terminal_area }`. The rail has a fixed/drag width
    (default 200 px, min 140, max 360), its own new-tab button, active/pinned/color/SSH marks, and
    a divider with a 4 px hitbox. It is part of the flex flow, so it shrinks the terminal and the
    per-pane composer instead of covering them. The horizontal strip is hidden while the rail is
    on.
11. **Themes move to a small registry in `nexus-domain`.**
    `ThemeId::{Legacy, Horizon}` + `Theme { ui: UiPalette, terminal: TerminalPalette }`.
    `nexus-ui::Palette` becomes a thin accessor over `nexus_domain::theme::active_theme()`, so the
    hundreds of `Palette::surface()` call sites do not change. `TerminalPalette::ansi` also reads
    the active theme. Legacy reproduces today's Eva/Dim values exactly; Horizon uses the values
    from the linked VS Code theme: background `#1C1E26`, surface `#232530`, raised `#2E303E`,
    foreground `#D5D8DA`, muted `#D5D8DA80`, faint `#D5D8DA4D`, accent/cursor `#E95378`;
    ANSI normal `#16161C`, `#E95678`, `#29D398`, `#FAB795`, `#26BBD9`, `#EE64AC`, `#59E1E3`,
    `#D5D8DA`; bright `#EC6A88`, `#3FDAA4`, `#FBC3A7`, `#3FC4DE`, `#F075B5`, `#6BE4E6`,
    `#FDF0ED`. The exact source is `themes/horizon.json` in `jolaleye/horizon-theme-vscode`.
12. **Existing configs keep Legacy; new installs get Horizon.** `AppearanceConfig::default()`
    becomes `horizon`, but `"nexus-eva-dim"` and empty values map to Legacy so an upgrade does not
    silently recolor an existing setup. The Settings row switches both UI and terminal colors
    live.
13. **148 does not touch the output engine.** The line-based uniform canvas and Ghostty migration
    are a separate track (§9). If they land in the same iteration, they get their own ADR and
    gates; the UI diff stays reviewable.

## 5. Code map

| File / module | Responsibility | Planned change |
|---|---|---|
| `crates/nexus-ui/Cargo.toml` | deps/features | `nexus-skills` optional; `skills = ["dep:nexus-skills"]` |
| `crates/nexus-app/Cargo.toml` | feature forwarding | `skills = ["nexus-ui/skills"]`; keep `mascot` |
| `crates/nexus-ui/src/services.rs` | `AppServices` | `skills: Option<SkillService>` or a feature-gated field; constructor gated |
| `crates/nexus-ui/src/pane.rs` | composer, skill routing, mini-app panel | `#[cfg(feature = "skills")]` around skill imports/fields/functions/overlays; composer simplification; placeholder; resizable height; remove hint row/chips/right controls |
| `crates/nexus-ui/src/workspace.rs` | top bar, tabs, settings, commands | shrink top bar; SSH SVG; remove header icons; vertical rail; theme/vertical-tab/composer settings; gate skills settings; palette commands |
| `crates/nexus-ui/src/actions.rs` | bindings/registry | remove `Cmd+O`/`Cmd+Shift+F` chords; `Cmd+R`/`Cmd+T`; New Tab → `Cmd+N`; add private/classic/composer commands; remove skills commands when feature off |
| `crates/nexus-ui/src/theme.rs` | `Palette` | delegate to active theme; keep API |
| `crates/nexus-domain/src/theme.rs` (new) | `ThemeId`, `Theme`, `UiPalette`, ANSI, active registry | new |
| `crates/nexus-domain/src/style.rs` | `TerminalPalette` | read active theme ANSI with legacy fallback |
| `crates/nexus-domain/src/config.rs` | config | `theme` default Horizon; `vertical_tabs` + width; `composer_height`; skills default off |
| `crates/nexus-ui/assets/icons/ssh.svg` | new | monochrome SSH mark |
| `crates/nexus-app/src/main.rs` | startup | set active theme from config before first render |
| `scripts/visual_test.py` | harness | actions/screenshots for vertical tabs, theme, composer height |
| `docs/adr/0041-...` | new | theme registry + vertical tabs + skills flag; 148+ canvas/Ghostty plan gets its own ADR |

## 6. Staged plan

### Stage 0 — Land 147 and baseline audit (0.5 day)

- Commit 147 (split tree, palette, mascot flag, motion) first.
- Record current top-bar/composer screenshots as the “before” set.
- Confirm `cargo tree -i nexus-skills` and `-i mlua` show only the `nexus-ui → nexus-app` path.

### Stage 1 — Lua/skills feature flag (1–1.5 days)

- Make `nexus-skills` optional in `nexus-ui`; add `skills` feature; forward from `nexus-app`.
- Gate `services.rs` `SkillService` construction and field with `cfg`.
- Gate in `pane.rs`: skill imports, `refresh_skills`, `dispatch_skill_command`, mini-app panel
  state/launch/prepare/permission functions, the “Skills” picker branch, and any place that calls
  `self.services.skills`.
- Gate settings rows (`Skills and mini-apps`, `Mini-app completion blocks`) and search entries.
- Gate palette commands for skills; leave a single informational command off by default.
- `SkillsConfig::default().enabled = false` even in the feature build, so the product default is
  off.
- Acceptance: default `cargo tree` has no `nexus-skills`/`mlua`; both feature states compile,
  clippy and tests; visually the skills settings/page and slash commands are absent by default.

### Stage 2 — Shortcut and hint cleanup (0.5–1 day)

- Bind history to `Cmd+R`, quick open to `Cmd+T`, new tab to `Cmd+N`; remove `Cmd+O` and
  `Cmd+Shift+F` chords. Keep content search as a palette command.
- Delete the footer hint row and all literal shortcut strings from the composer.
- Update the Settings → Keyboard Shortcuts table and the palette list.
- Add a small test that the binding table contains no `cmd-o`/`cmd-shift-f` quick-open entries and
  that only one action owns `cmd-t`.
- Acceptance: pressing `Cmd+R`/`Cmd+T` opens exactly one picker each; no shortcut hints remain
  under the composer.

### Stage 3 — Minimal smart panel + resizable composer (1.5–2 days)

- Remove the breadcrumb row's cwd chip, branch chip and line-count chip. Keep only the diff badge
  at the far right (clickable, branch in tooltip).
- Use the cwd path as the empty-input placeholder; keep “Type while shell starts” during bootstrap.
- Remove private/classic controls from the composer; expose palette commands instead.
- Delete the footer hint row; retain a transient status line only for running/interrupt/failure.
- Add the top-edge drag handle and persisted manual height; double-click reset; optional top dock.
- Verify every split leaf renders its own composer and draft.
- Acceptance: screenshot of a 2×2 split shows four independent minimal composers; no `Ctrl`/`⌘`
  hint text; path appears in the placeholder; diff counts at right.

### Stage 4 — Compact chrome and SSH icon (1 day)

- Set top bar height to 28 px (tabs 24, controls 24, 10 px labels); adjust drag region and tab
  width math.
- Replace the Hosts text button with the SSH SVG icon + tooltip.
- Remove fullscreen, notification and side-panel buttons from the header. Keep
  `ToggleFullScreen`, `ToggleSidePanel`, `OpenSessionLauncher` and a new “Show Notifications”
  palette command.
- Keep Windows caption buttons; verify macOS traffic lights do not overlap the tabs.
- Acceptance: header screenshot at 960×600 and 1440×900; only SSH + `⌘` (plus OS controls) on the
  right; no clipping.

### Stage 5 — Vertical tabs (2 days)

- Add `AppearanceConfig.vertical_tabs: bool` default false and `vertical_tabs_width: f32`
  default 200 (clamped 140–360).
- Render the rail when enabled; reuse the tab item (title, close, pinned, color, SSH marker,
  drag reorder). Include the Settings pseudo-tab.
- Add the rail resize divider; persist width debounced; double-click resets 200.
- Keep the top bar above the rail; the rail is in the flex row so terminal/composer widths shrink.
- Add Settings → Appearance toggle and a palette command `Toggle Vertical Tabs`.
- Acceptance: off = current look; on = left rail pushes panes; dragging width never overlays
  terminal output; restart restores width/state.

### Stage 6 — Theme registry and Horizon (2 days)

- Add `nexus-domain/src/theme.rs` with `ThemeId`, `Theme`, `UiPalette`, ANSI array and a process
  `RwLock` active theme.
- Move Legacy values from `nexus-ui/theme.rs` and `TerminalPalette` into the registry unchanged.
- Add Horizon UI + ANSI values from the linked theme; document the source in the ADR.
- `nexus-ui::Palette` delegates; `TerminalPalette::ansi` delegates; set the active theme at app
  startup and on Settings change.
- Appearance card: theme choice (Horizon / Legacy), preview uses active theme, applies live and
  persists. New installs Horizon; `"nexus-eva-dim"` maps to Legacy.
- Acceptance: switching updates chrome and terminal ANSI immediately; Legacy screenshots match
  147; Horizon screenshot is stable.

### Stage 7 — Harness, tests, report (1 day)

- Add visual actions/screenshots: `toggle-vertical-tabs`, `set-theme-horizon`,
  `set-theme-legacy`, `toggle-composer-dock`, `resize-composer` (or a height action).
- Add tests: theme id mapping, config defaults/migration, shortcut table, composer placeholder
  selection, per-pane composer count via visual assertion.
- Run the full gate matrix (default, `skills`, `mascot`, `skills,mascot`, visual capture).
- Update CHANGELOG, ADR 0041, iteration report, working doc.

## 7. Acceptance checklist

- [x] Default build has no `nexus-skills`/`mlua`; `--features skills` restores complete behavior.
- [x] `Cmd+R` = history, `Cmd+T` = file/folder quick open, `Cmd+N` = new tab; no `Cmd+O`.
- [x] No shortcut hint row or literal `⌃R/⌃T` text remains under the composer.
- [x] Every split pane has its own composer; cwd is the empty-input placeholder; diff badge at the
      far right; no branch chip.
- [x] Composer height is draggable and persists; double-click resets; optional top dock works.
- [x] Top bar is visibly ~half height; tabs/controls do not clip at 960×600.
- [x] Header shows a monochrome SSH vector icon; fullscreen/bell/side-panel buttons are gone.
- [x] Vertical tabs (default off) render a resizable left rail that shrinks terminal/composer.
- [x] Horizon is selectable and Legacy is preserved; switching applies live.
- [x] Idle animation frames are zero after transitions.
- [x] Visual screenshots and feature-matrix gates are recorded in the report.

## 8. Risks and open questions

| Risk / question | Why it matters | Proposed handling |
|---|---|---|
| Skills gating is spread across `pane.rs` | Missing one `self.services.skills` reference breaks the default build | Gate by compiler errors in both directions; run `check` with and without the feature every stage |
| `Cmd+T` conflict | Today it creates a tab; the user wants file navigation | Decision: New Tab → `Cmd+N`; document in Settings and report. Confirm if the user prefers `Cmd+T` to stay New Tab |
| Top bar “2× lower” | 21 px collides with macOS traffic lights | Target 28 px, constants exposed; if 21 px is required, hide labels and treat as separate titlebar work |
| Theme refactor touches every `Palette` call | A global active theme can surprise tests and startup ordering | Set theme before first render; keep Legacy values byte-identical; test the default mapping |
| Terminal ANSI theming | `TerminalPalette` is static in `nexus-domain` | Active-theme accessor in domain; session reads it; default legacy keeps tests green |
| Composer “relocatable” | Ambiguous: resizable, top-docked, or floating | Ship resizable bottom dock + palette top dock; do not float a second window in 148 |
| Vertical rail and splits | Rail width + recursive pane widths can double-shrink early | Rail is outside the tab width; pane PTY resizes through the existing coalesced path; visual check |
| 147 still uncommitted | 148 changes would mix with the split/palette diff | Commit 147 before Stage 1; do not amend 147 |
| Scope creep into canvas/Ghostty | The UI diff must stay reviewable | §9 is a separate ADR/track; no engine change in 148 unless the UI is finished |

## 9. 148+ track — line-based uniform canvas and Ghostty migration

This is the follow-up the previous recommendations called for. It is **not** part of the 148 UI
deliverable unless the UI stages finish early; it gets its own ADR and gates.

### 9.1 Milestone A — one line-based `TerminalCanvas`

- Render only visible terminal rows through one paint pass, with uniform row virtualization; stop
  using a variable-height `ListState` for the visible grid.
- Keep blocks/history/search as separate surfaces; the canvas owns the grid, not the timeline.
- Serve rows from the authoritative surface frame; no per-chunk DOM fallback in the hot path.
- Acceptance: split drag reflows text every frame at 60 fps on the current engine; no blank-row
  doubling; selection/scroll remain exact.

### 9.2 Milestone B — Ghostty behind the existing seam

- Use the `nexus-vt-engine::VtEngine` conformance corpus from 146 as the gate.
- Implement a runtime engine selection (config/feature) only after the canvas can consume a
  Ghostty viewport without rewriting layout.
- Keep alacritty as the fallback for one release; CI matrix per OS from ADR 0039.
- Acceptance: same 8-case corpus passes on both engines per platform; switching engine does not
  change visible text, cursor placement, or split geometry.

### 9.3 Milestone C — remove the PTY-resize deferral

- Once the canvas reflows without `ioctl`, the split spring can reflow text per frame and the
  40 ms/260 ms geometry policy becomes a fallback for shells that need a stable grid.
- Acceptance: a 120 Hz split open/close has continuous reflow, no prompt thrash, and idle frames
  still return to zero.

## 10. Verification plan

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

# feature matrix
scripts/cargo-nexus.sh check -p nexus-ui
scripts/cargo-nexus.sh check -p nexus-ui --features skills
scripts/cargo-nexus.sh check -p nexus-ui --features mascot
scripts/cargo-nexus.sh check -p nexus-ui --features skills,mascot
scripts/cargo-nexus.sh tree -p nexus-ui | grep -c -E 'nexus-skills|mlua'   # 0
scripts/cargo-nexus.sh tree -p nexus-ui --features skills | grep -c mlua   # >0

# gates
scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# visual
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-compact \
  --screenshot compact=6 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-vertical \
  --action toggle-vertical-tabs --screenshot vertical=8 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-horizon \
  --action set-theme-horizon --screenshot horizon=8 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-split \
  --action split-right --action split-down --screenshot split=9 --wait 4
```

Manual checks:

1. Default build: no skills/mini-app UI, no Lua; command palette has no skills entries.
2. `Cmd+R` and `Cmd+T` each open one picker; no dead chord opens quick open.
3. Split 2×2; type a different draft in each composer and confirm they do not share text.
4. Drag the composer top edge; restart and confirm height; double-click resets.
5. Toggle vertical tabs; drag rail width; confirm terminal and composer shrink, not overlay.
6. Switch Horizon → Legacy live; confirm terminal ANSI and chrome both change.
7. Header at 960×600: no clipping, SSH icon is monochrome and legible.

## 11. Report / ADR needs

- **ADR 0041:** theme registry (UI + ANSI), vertical-tab layout, skills feature flag and shortcut
  migration. Include the Horizon source and the Legacy compatibility rule.
- **ADR 0042 (148+):** line-based `TerminalCanvas` and Ghostty migration milestones, tied to ADR
  0039's conformance seam.
- **Iteration 148 report:** likely PARTIAL if the 148+ canvas/Ghostty track remains planned; list
  the feature matrix, visual evidence and startup measurements.
- **CHANGELOG:** compact chrome, minimal composer, vertical tabs, Horizon, Lua off.

## 12. Post-implementation notes (as shipped)

The plan above is kept as written; these are the places where the shipped iteration differs or
adds detail.

1. **No path placeholder.** The cwd is not drawn inside the empty composer. The user explicitly
   asked for the single strip without a path; only “Type while shell starts” remains during
   bootstrap. The path lives in the pane header.
2. **Git counts moved to the pane header, not the composer's far right.** The badge was removed
   from the strip entirely; `files • +N −N` (clickable into Git Review) is rendered in the header
   next to the path.
3. **Header ownership is broader than planned.** The header also carries the running command name,
   `Running` + `Interrupt`, the `Terminal`/`Blocks` toggle and the split/duplicate/maximize/close
   icons, so the composer has no status controls at all.
4. **Horizon accent is `#EC697A`.** Taken from the installed Zed Horizon terminal; the earlier
   violet accent was replaced.
5. **Active border is neutral.** `UiPalette.active_border` is brighter than `border` on dark themes
   and darker on light themes; the accent is never used for the active outline.
6. **Chrome is darker than pane surface.** The 28 px top bar uses `surface_muted`; the root adds
   `10 * zoom` of outer padding so the macOS window corner does not clip the pane card corner.
7. **Horizon Bright is a third theme, not a toggle.** Settings cycles Horizon → Horizon Bright →
   Legacy; palette commands exist for each.
8. **Tab labels follow the focused pane.** With splits, the active pane can change without the tab
   changing. The strip and the vertical rail both resolve the label through
   `focused_pane_tab_title()` from `tab.active_pane()`. Verified on the real window: a tab running
   `sleep` retitles to the directory after splitting, and back to `sleep` after the split closes.
9. **Static validation was updated, not bypassed.** Moved markers are followed to their new homes
   (theme registry, pane header, palette command) and a new `iteration_148_contracts()` suite pins
   the registry delegation, the accent, the skills feature, the compact composer, the 28 px top
   bar, the vertical rail and the focused-pane title helper.
10. **Split completion jerk is recorded as a follow-up.** Geometry flushes at the settled spring,
    but the last frames still show a small jerk; smoothing that tail is the first polish item for
    a later iteration (also listed in the report's limitations).

Final evidence: `/tmp/nexus-visual-148-final2/dark.png`,
`/tmp/nexus-visual-148-final-bright/bright.png`,
`/tmp/nexus-visual-148-vertical2/vertical.png`,
`/tmp/nexus-visual-148-header3/header.png`,
`/tmp/nexus-visual-148-header-split/split.png`,
`/tmp/nexus-visual-148-runheader/running.png`,
`/tmp/nexus-visual-148-tabtitle-final/split.png`,
`/tmp/nexus-visual-148-tabtitle2/back.png`.

Gates: `fmt`, workspace clippy, `skills` and `mascot` feature clippy, `test --workspace`,
`static-validate.py`, default `cargo tree` has 0 `nexus-skills`/`mlua` entries, `--features skills`
has 2 `mlua` entries.
