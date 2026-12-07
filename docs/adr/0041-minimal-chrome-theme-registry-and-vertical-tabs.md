# ADR 0041 — Minimal Rex-like chrome, theme registry, vertical tabs and the opt-in skills build

- **Status:** accepted (iteration 148)
- **Date:** 2026-12-07
- **Supersedes:** none
- **Related:** ADR 0040 (split panes, command palette and motion), ADR 0038 (permission-free visual testing)

## Context

Iteration 147 gave each tab a split tree, a `Cmd+P` palette and a compile-time mascot flag. The
result was functionally complete but visually louder than the reference shell: the top bar was
42 px, the composer carried a cwd chip, a branch chip, a diff badge, line counts and a row of
literal shortcut hints, the header held fullscreen/bell/side-panel buttons, and the only theme was
a static palette named “Nexus Eva Dim”.

Iteration 148 is a product/visual iteration with three engineering pieces underneath:

1. removing the Lua runtime from the default binary without deleting its code;
2. replacing the hard-coded palette with a selectable theme registry that drives both UI chrome
   and terminal ANSI colors;
3. adding an opt-in vertical tab rail that participates in the flex layout instead of overlaying
   the terminal.

The output engine is deliberately untouched; the canvas/Ghostty track stays separate (ADR 0039).

## Decision

### 1. Lua and skills are a compile-time feature, default off

`nexus-ui` declares `nexus-skills` as an optional dependency and exposes:

```toml
[features]
skills = ["dep:nexus-skills"]
```

`nexus-app` forwards the feature. Everything that touches the runtime — `AppServices.skills`, the
skill picker branch, mini-app launch/prepare/permission paths, the Skills settings rows and the
skills palette commands — is behind `#[cfg(feature = "skills")]`.

The runtime is not just compiled out, it is also disabled by default when compiled in:
`SkillsConfig::default().enabled = false`. A user who builds with `--features skills` still has to
opt in through config, which keeps the product default identical to the default binary.

**Why a feature and not a config flag:** the goal is to remove `mlua` and the whole skill runtime
from the shipped binary. A config flag cannot shrink the dependency graph or the attack surface.

### 2. Two pickers on the primary modifier; everything else is palette-only

The chord surface is reduced to what the user actually reaches for:

| Chord | Action |
|---|---|
| `Cmd+R` | History search |
| `Cmd+T` | File/folder quick open |
| `Cmd+N` | New tab |
| `Cmd+P` | Command palette |
| `Cmd+,` | Settings |

`Cmd+O` (quick open) and `Cmd+Shift+F` (workspace content search) lose their chords. New Tab moves
off `Cmd+T`; content search, fullscreen, side panel, notifications, private mode and the classic
terminal toggle are palette commands. Every command is still in `COMMANDS`, so the palette and
`scripts/visual-test.sh --action` cannot drift apart.

### 3. The composer is one compact strip; the pane header owns the metadata

`PaneView::render_composer` no longer renders a breadcrumb row, a status row, a branch chip, a cwd
chip, a diff badge or literal shortcut hints. It is a single row of fixed metrics:

```text
COMPOSER_CHROME_HEIGHT        = 8.0
COMPOSER_MIN_EDITOR_HEIGHT    = 28.0
COMPOSER_EDITOR_VERTICAL_PADDING = 6.0
```

The strip keeps only the draft, a transient status (running/interrupt/failure) and the resize
affordance. The pane header (rendered for single-pane tabs too) now carries the information that
used to live in the panel:

- `>_` + running command or directory name;
- the full cwd;
- git `files • +A -D` counts, clickable into Git Review;
- `Running` + `Interrupt` while a block is live;
- the `Terminal` / `Blocks` toggle;
- split right, split down, duplicate, maximize and close icons at fixed width.

The header is the stable place for this data because a split changes the composer's width but not
the header's semantics.

### 4. The composer is resizable from its top edge and remembers its height

A drag payload on the top edge writes `AppearanceConfig.composer_height` (logical pixels), clamped
by `composer_height_limit(viewport)` so the panel can never eat the terminal. The height is
persisted through the normal config writer; double-click (and a palette command) resets it to
`None`, which restores auto height from the draft's visual rows. The old 260 ms “jump” after a
split is replaced by a flush at the settled spring (`finish_pane_layout_animation`) with a 1200 ms
fallback.

### 5. Top bar: 28 px, darker chrome, SSH vector, no control clutter

The top bar is `28 * zoom` px with 24 px controls. Its background is `surface_muted`, which is
darker than the pane surface on Horizon — this is what makes the window chrome read as a separate
frame rather than as another pane. The Hosts text button becomes a monochrome `ssh.svg` icon with a
tooltip; the fullscreen, notification and side-panel buttons are removed from the header and
remain palette commands.

The window root adds `10 * zoom` px of padding around the content. Without it the pane card's
rounded corners sat exactly on the macOS window clip, so the OS corner radius visually “cut” the
card. The padding makes the card corner and the window corner independent.

### 6. Vertical tabs are a runtime setting, not a build variant

`AppearanceConfig` gains:

```text
vertical_tabs: bool            // default false
vertical_tabs_width: f32       // default 200, clamped 140..360
```

When enabled, `render_tab_group` renders a left rail inside the existing flex row, so the terminal
and every per-pane composer shrink instead of being covered. The rail reuses the tab item model
(title, close, pinned, color, SSH marker, reorder) and has its own drag divider and new-tab
button. A Settings toggle and the `Toggle Vertical Tabs` palette command switch it live; the width
persists through the same config writer (debounced during the drag, immediate reset on
double-click).

### 7. Themes move to a registry in `nexus-domain`

`crates/nexus-domain/src/theme.rs` owns the theme model:

```text
ThemeId { Legacy, Horizon, HorizonBright }
Theme   { id, name, ui: UiPalette, terminal: TerminalPalette }
```

A process-wide `RwLock<ThemeId>` holds the active theme. `nexus_ui::Palette` becomes a thin
accessor over `active_theme().ui`, and `nexus_domain::TerminalPalette` reads the same theme's ANSI
table. Nothing in the UI calls a per-theme constant directly, so all existing `Palette::surface()`
call sites kept working unchanged.

Rules:

- new installs default to `horizon`;
- the persisted value `"nexus-eva-dim"` (and an empty value) maps to `Legacy`, so upgrading an
  existing install does not silently recolor it;
- `nexus-app` installs the theme from config before the first window renders;
- Settings cycles Horizon → Horizon Bright → Legacy live and writes the new id;
- palette commands `Theme: Horizon`, `Theme: Horizon Bright`, `Theme: Legacy` exist for the
  harness and for keyboard users.

### 8. Horizon values, accent and border policy

Horizon (dark) is adapted from the installed Zed `horizon-extended` theme, which itself follows
`jolaleye/horizon-theme-vscode`:

| Token | Value |
|---|---|
| background | `#1C1E26` |
| surface | `#232530` |
| surface raised | `#2E303E` |
| chrome / `surface_muted` | `#16161C` |
| foreground | `#D5D8DA` |
| muted | `#A6A9B8` |
| faint | `#8A8D97` |
| accent | `#EC697A` |
| border | `#2E303E` |
| active border | `#6C6F93` |

The accent is `#EC697A` — the warm coral the user selected from the Zed Horizon terminal — and it
is distinct from the danger red used for failures. `TerminalPalette.cursor` uses the same accent.

Two rules came out of the visual review and are part of the theme contract:

1. **Chrome is darker than surface.** On a dark theme the top bar uses a darker `surface_muted`,
   not the surface color; otherwise the chrome reads as one more pane.
2. **The active pane border is never the accent.** `UiPalette.active_border` is a neutral gray
   that is *lighter* than `border` on dark themes and *darker* than `border` on light themes.
   Accent-colored outlines competed with the cursor and with error tinting.

Horizon Bright is a real light theme (`Horizon Bright`), not a toggle inside Horizon: white
background, `#FAFAFB` surface, `#14141A` foreground, the same `#EC697A` accent and
`#B7BAC7` active border.

Legacy reproduces the pre-148 palette byte-for-byte, so the theme tests and screenshots can prove
the refactor did not move the old colors.

### 9. A tab is named after its focused pane

Splits mean the active pane can change without the tab changing. The horizontal strip and the
vertical rail therefore resolve the label through one helper:

```rust
fn focused_pane_tab_title(
    running_command: Option<String>,
    remote: bool,
    remote_label: Option<String>,
    directory_name: String,
) -> String
```

Both call sites use `tab.active_pane()` (the focused leaf) and re-render on focus changes
(`focus_pane_in_tab`, `focus_pane_step` and pane-card mouse-down all call `cx.notify()`). Caching a
title at tab creation would name the wrong directory after a split; the helper plus its tests pin
the contract.

## Consequences

### Positive

- The default binary has no `nexus-skills`/`mlua`; the feature build restores the full surface.
- Chrome and terminal colors come from one registry, so a fourth theme is a data change.
- The composer is a stable single-row control with no decorative metadata competing with input.
- Pane metadata lives in the header, where split focus changes cannot move it.
- Vertical tabs shrink rather than cover content.

### Negative / accepted

- Two feature flags (`skills`, `mascot`) and one config flag (`vertical_tabs`) now guard different
  surfaces; contributors must build the feature matrix before shipping UI changes.
- `Legacy` keeps a second color table alive; it is intentionally frozen and should not gain new
  tokens.
- The composer no longer exposes git counts; users who watched them there must look at the pane
  header. This was an explicit product decision.

### Open follow-ups

- Split open/close still shows a small jerk at the end of the animation on macOS. Geometry is now
  flushed at the settled spring, which removed the large step, but the final frames are not
  perfectly smooth; smoothing the tail (spring retarget curve, overlay fade or a one-frame
  freeze at the final ratio) is scheduled for a later polish iteration.
- The line-based canvas and the Ghostty switch remain the 148+ track; the composer and header
  contracts above were written so they do not depend on the engine.
