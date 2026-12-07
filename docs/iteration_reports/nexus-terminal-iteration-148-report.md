# Iteration 148 report: minimal chrome, Horizon themes, vertical tabs and opt-in Lua

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:** `docs/working/nexus-terminal-iteration-148-working.md`
**ADR:** `docs/adr/0041-minimal-chrome-theme-registry-and-vertical-tabs.md`

## Status

**DONE for the 148 UI/product scope, with one recorded polish follow-up.**

The default build no longer contains the Lua runtime, the composer is a single compact strip, the
pane/split header owns path/git/running/Terminal/split controls, the top bar is 28 px with an SSH
icon, vertical tabs are an opt-in rail that shrinks the terminal, and Horizon / Horizon Bright /
Legacy are selectable live through a theme registry. The one accepted gap is a small jerk at the
end of the split open/close animation; geometry is now flushed at the settled spring, but the tail
of the motion is not yet perfectly smooth (see **Not done and limitations**). The 148+ canvas/Ghostty
track stays deferred.

## What was done

1. **Lua/skills compile out of the default binary — done.**
   `nexus-ui/Cargo.toml` makes `nexus-skills` optional and adds `skills = ["dep:nexus-skills"]`;
   `nexus-app` forwards the feature. Every skill surface in `services.rs`/`pane.rs`/`workspace.rs`
   (service construction, picker branch, mini-app launch/permissions, settings rows, palette
   commands) is behind `#[cfg(feature = "skills")]`. `SkillsConfig::default().enabled = false`
   keeps the runtime off even in the feature build. Evidence: default
   `cargo tree -p nexus-ui` contains 0 `nexus-skills`/`mlua` entries; `--features skills` contains
   2 `mlua` entries; both states pass clippy.
2. **Shortcut surface reduced — done.** `Cmd+R` is history, `Cmd+T` file/folder quick open,
   `Cmd+N` New Tab, `Cmd+P` palette, `Cmd+,` Settings. `Cmd+O` and `Cmd+Shift+F` chords are gone;
   content search, fullscreen, side panel, notifications, private mode and the Terminal/Blocks
   toggle are palette commands. Composer shortcut hints are deleted.
3. **Composer is one compact row — done.** The breadcrumb row, cwd chip, branch chip, diff badge,
   line counts, footer hint row and private/classic buttons are removed. Metrics are constants
   (`COMPOSER_CHROME_HEIGHT = 8`, `COMPOSER_MIN_EDITOR_HEIGHT = 28`,
   `COMPOSER_EDITOR_VERTICAL_PADDING = 6`). The empty-input placeholder is no longer a path chip;
   only “Type while shell starts” remains during bootstrap. The Warp running block keeps its taller
   row and live footer.
4. **Composer resize — done.** The top edge is a drag handle that writes
   `AppearanceConfig.composer_height`, clamped by `composer_height_limit(viewport)`; the value is
   persisted through the config writer, and double-click plus the `Reset Composer Height` palette
   command restore auto height.
5. **Pane/split-tab header owns the metadata — done.** Every pane card renders (single-pane tabs
   included) `>_ command|cwd`, the full path, git `files • +A -D` (clickable into Git Review),
   `Running` + `Interrupt` while a block is live, the `Terminal`/`Blocks` toggle, and fixed-width
   split right/down, duplicate, maximize and close icons. The active outline is the neutral
   `active_border` token, not the accent.
6. **Top bar is 28 px and quieter — done.** Chrome uses `surface_muted` (darker than the pane
   surface on Horizon); Hosts became a monochrome `assets/icons/ssh.svg` with a tooltip; the
   fullscreen, notification and side-panel header buttons are removed. A `10 * zoom` root padding
   keeps the pane card's rounded corners from being clipped by the macOS window corner.
7. **Vertical tabs — done.** `AppearanceConfig.vertical_tabs` (default false) and
   `vertical_tabs_width` (default 200, clamped 140–360). The rail renders in the flex row before
   the tab group, with its own new-tab button, drag divider, width persistence and a Settings toggle
   plus the `Toggle Vertical Tabs` palette command. The horizontal strip is hidden while the rail
   is on.
8. **Theme registry — done.** `crates/nexus-domain/src/theme.rs` owns `ThemeId`
   (`Legacy`, `Horizon`, `HorizonBright`), `Theme`, `UiPalette`, `TerminalPalette` values and a
   process-wide active theme. `nexus_ui::Palette` and `TerminalPalette` delegate; `nexus-app`
   installs the configured theme before the first render. New installs default to Horizon; the
   stored `"nexus-eva-dim"` and empty values map to Legacy. Settings cycles all three live;
   palette commands exist for each.
9. **Horizon palette — done.** Accent is `#EC697A` (taken from the installed Zed Horizon terminal),
   chrome is darker than the pane surface, and the active border is neutral gray. Horizon Bright is
   a separate light theme, not a toggle: white background, dark text, same accent, darker active
   border.
10. **Tab label follows the focused pane — done.** Both the horizontal strip and the vertical rail
    resolve the title with `focused_pane_tab_title()` from `tab.active_pane()` (the focused leaf);
    focus changes repaint through `focus_pane_in_tab`/`focus_pane_step`/pane-card mouse-down.
    Verified on the real window: with `sleep 90` in pane 1 and a split, the strip showed
    `terminal_warp2`; after closing the second pane it showed `sleep`.
11. **Static contracts updated, not deleted — done.** `scripts/static-validate.py` now follows the
    moved markers (palette tokens in the theme registry, running affordance in the pane header,
    palette-only side-panel toggle, pastel teal accessor) and adds an `iteration_148_contracts()`
    suite covering the steady-state of this iteration: registry delegation, accent value, skills
    feature, compact composer constants (and the forbidden hint strings), 28 px top bar, vertical
    rail markers and the focused-pane title helper.

## Key decisions

- Skills are a **compile-time feature** so the dependency graph and runtime really disappear; the
  runtime config default is still off inside the feature build.
- Vertical tabs are a **runtime config flag** because the code must ship and the user flips it in
  Settings.
- The header, not the composer, owns metadata. A split changes the composer width, and any control
  anchored in the strip would move with it.
- Themes live in `nexus-domain`, so terminal ANSI, the completed transcript and the GPUI chrome read
  one source. `Palette::*` call sites stayed unchanged.
- The active pane border is deliberately neutral: the accent is reserved for focus/interactive
  color, and an accent outline competed with error tinting.
- `Legacy` is frozen; it exists for upgrade compatibility and must not gain new tokens.
- Tab labels are always resolved from the focused leaf; no cached title survives a split.

## Verification

### Visual runs (real app window, isolated HOME)

| Output | What it proves |
|---|---|
| `/tmp/nexus-visual-148-final2/dark.png` | Final Horizon dark: 28 px top bar with darker chrome, SSH vector icon, compact pane header, neutral active border, inset pane corners |
| `/tmp/nexus-visual-148-final-bright/bright.png` | Horizon Bright: white background, dark text, `#EC697A` accents, darker neutral active border |
| `/tmp/nexus-visual-148-header3/header.png` | Composer with no path placeholder, no git badge, no hints; header carries path/git/running/Terminal/split |
| `/tmp/nexus-visual-148-header-split/split.png` | 3-pane layout: every pane has its own header and composer; inactive panes dim |
| `/tmp/nexus-visual-148-vertical2/vertical.png` | Vertical rail pushes the terminal instead of overlaying it |
| `/tmp/nexus-visual-148-runheader/running.png` | Running block: `Running` + `Interrupt` in the pane header |
| `/tmp/nexus-visual-148-tabtitle-final/split.png` | Tab title `terminal_warp2` (focused pane) while the other pane runs `sleep` |
| `/tmp/nexus-visual-148-tabtitle2/back.png` | After closing the split, the same tab retitles to `sleep` (focus returned to the first pane) |

### Gates (pinned 1.99.1 via rustup)

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all` | clean |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings` | pass |
| `scripts/cargo-nexus.sh test --workspace` | all suites pass, 0 failures (`nexus-ui` 234) |
| `python3 scripts/static-validate.py` | pass |
| `cargo tree -p nexus-ui \| grep -cE 'nexus-skills\|mlua'` | 0 |
| `cargo tree -p nexus-ui --features skills \| grep -c mlua` | 2 |
| `cargo build -p nexus-app --features visual-test-capture` | pass (visual harness build) |

Toolchain note: run every gate with `PATH="$(dirname "$(rustup which cargo)"):$PATH"` so the pinned
1.99.1 wins over Homebrew cargo.

## Commands

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings
scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py
scripts/cargo-nexus.sh tree -p nexus-ui | grep -cE 'nexus-skills|mlua'   # 0
scripts/cargo-nexus.sh tree -p nexus-ui --features skills | grep -c mlua  # 2

scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-final2 \
  --screenshot dark=6 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-final-bright \
  --action set-theme-horizon-bright --screenshot bright=9 --wait 6
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-vertical2 \
  --action toggle-vertical-tabs --screenshot vertical=6 --wait 4
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-148-tabtitle-final \
  --command 'sleep 90' --action split-right --screenshot split=7 --wait 4
```

## Not done and limitations

- **Split animation completion jerk — open polish item.** Open/close is much closer to continuous
  because PTY geometry is applied when the spring settles (`finish_pane_layout_animation`, 1200 ms
  fallback), but the final frames still show a small jerk on macOS. Planned directions: retarget
  the spring curve tail, freeze for one frame at the final ratio, or fade a snapshot overlay at
  close like the reference. Recorded here so a later polish iteration can finish it.
- **Skills feature is compile/clippy-verified, not re-screenshotted.** The runtime surfaces were
  visually exercised in 147; 148 only proves they stay out of the default build and restore under
  the feature.
- **Legacy parity is proven by tests, not screenshots.** `nexus-domain` asserts the Legacy values
  match the pre-148 palette byte-for-byte; the visual run focused on Horizon and Horizon Bright.
- **Splits remain local-tab-only.** SSH and project-workspace tabs still keep a single leaf (scope
  cut from 147).
- **Git counts left the composer.** Users who watched `+N −N` there must look at the pane header;
  this is an explicit product decision.
- **The 148+ line-based canvas / Ghostty migration is untouched.** The composer and header contracts
  were written to be engine-neutral, so they carry over.

## Changed and new files

Modified:

- `CHANGELOG.md`
- `crates/nexus-app/Cargo.toml`, `crates/nexus-app/src/main.rs`
- `crates/nexus-domain/src/config.rs`, `crates/nexus-domain/src/lib.rs`, `crates/nexus-domain/src/style.rs`
- `crates/nexus-ui/Cargo.toml`
- `crates/nexus-ui/src/actions.rs`, `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/services.rs`
- `crates/nexus-ui/src/theme.rs`, `crates/nexus-ui/src/workspace.rs`
- `scripts/static-validate.py`

New:

- `crates/nexus-domain/src/theme.rs`
- `crates/nexus-ui/assets/icons/ssh.svg` (and the assets directory it required)
- `docs/adr/0041-minimal-chrome-theme-registry-and-vertical-tabs.md`
- `docs/working/nexus-terminal-iteration-148-working.md`
- `docs/iteration_reports/nexus-terminal-iteration-148-report.md` (this file)

## Notes for the next iteration

1. Finish the split motion tail: measure frame-to-frame ratio deltas at completion, then choose
   between a softer spring retarget, a one-frame hold, or a close overlay that fades while the
   neighbour expands.
2. Make the “tab follows the active pane” check automatic. `focus-pane-left/right/up/down` are
   already in `COMMANDS`, so the harness can split, step focus and capture the strip after each
   step; today the check was verified manually from the screenshots.
3. If a fourth theme is added, it must be data in `nexus-domain::theme`; do not introduce new
   `Palette` constants or per-theme branches.
4. Keep `Legacy` frozen and keep the feature matrix (`default`, `skills`, `mascot`) in the gate run
   whenever the UI changes.
