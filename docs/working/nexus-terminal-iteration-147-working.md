# Working document: iteration 147 — split panes, command palette, animated chrome and mascot off

> Document status: implemented — PARTIAL; see `docs/iteration_reports/nexus-terminal-iteration-147-report.md`
> Prerequisite: iteration 146 is committed first (currently uncommitted by design).
> Source material: `tmp/rec145.md`, `tmp/rec145-2.md`, `tmp/rec145-3.md`, `tmp/rex-ani.mov`,
> `tmp/rex-ani2.mov`, `tmp/rex-panel.png`, `tmp/rex.png`, `tmp/nexus.png`.

## 1. Task

The user wants the Rex-like UI shell next, without mixing it with the engine migration:

| # | Task | Acceptance criterion | State |
|---|---|---|---|
| 1 | Horizontal/vertical split panes | Two or more independent `PaneView`s live in one tab; split right/down, close, focus, resize, maximize, duplicate work | done (local tabs) |
| 2 | Command palette | `Cmd+P` opens a centered searchable palette; commands dispatch real actions; `Settings` is a command and opens a tab | done |
| 3 | Move quick-open | File/path quick-open moves from `Cmd+P` to `Cmd+O`; `Cmd+P` belongs to the palette | done |
| 4 | Remove the top-right avatar circle | The `N` circle and its popup menu disappear; Settings/Shortcuts/Back-to-terminal move into the palette/commands | done |
| 5 | Animated, smooth chrome | Split open/close, tab add/close, focus dimming, pane buttons and palette open/close animate; idle CPU returns to zero | partial: split/focus/palette/tab-add animate; tab close is instant |
| 6 | Mascot behind a feature flag and off | Default build has no `nexus-mascot` dependency and no mascot UI; opt-in feature still works | done |
| 7 | Visual harness coverage | Named actions for splits/palette/tabs produce deterministic screenshots | done |

Explicit non-goals for 147: replacing `TerminalSurfaceHandle` with Ghostty, replacing the block
timeline with a line-based `TerminalCanvas`, SSH/Windows migration, and a full Rex clone.

## 2. What the previous recommendations said, and what is worth doing

### `tmp/rec145.md`

Diagnosis: the “curvature” comes from four competing truths about terminal text
(`alacritty_terminal`, `LiveOutputCapture`, SQLite chunks, GPUI `ListState`), not from GPUI or Rust.
Recommendation: keep Nexus, freeze peripheral crates, capture exact scrolled rows with a small
`alacritty_terminal` patch, move to uniform line virtualization, fix tabs/hints/wide glyphs.

Verdict for 147: **agree with the direction, but most of the core items are already done.**
Iteration 145 added exact scroll capture and running paging; iteration 146 removed the hard break at
24-row boundaries for resident blocks and added the single pane-level canvas baseline. The remaining
part — a fully uniform line-based canvas without `ListState` — is an output-engine project and must
not be bundled into the UI-shell iteration.

### `tmp/rec145-2.md`

Recommendation: do not move GPUI → Iced; keep GPUI; adopt `libghostty-vt` later; render output as
one line-based `TerminalCanvas`; then add Rex-like splits, pill tabs and pane chrome.

Verdict for 147: **agree with no Iced and with the Ghostty direction.** Iteration 146 already built
the feature-gated Ghostty spike and the engine-neutral conformance seam, so the engine decision is
de-risked. The UI work in 147 is deliberately engine-agnostic: it must run on the current
`TerminalSurfaceHandle` and later on Ghostty without another rewrite.

### `tmp/rec145-3.md` (the new request)

A concrete TZ for splits, pane focus/chrome, animated tabs and a `Cmd+P` command palette, with
timings and states captured from the Rex videos. The frame review confirms:

- split opening grows from a thin slot to 50/50 with an ease-out/spring feel (~180–200 ms);
- closing removes the pane from the tree immediately while a snapshot overlay fades and the
  neighbour expands underneath;
- inactive panes dim to ~0.6, active cursor is filled `█`, inactive is an outline `▯`;
- pane header icons are right-aligned, fixed-width and only become bright for the active/hovered
  pane;
- long output reflows continuously while the split ratio changes;
- tab pills shrink/expand on add/close without the title sliding under the `×`;
- the command palette is a centered matte overlay with search, grouped commands, shortcut glyphs
  and a footer.

Verdict for 147: **do it, but stage it.** Splits and the palette are independent; the palette,
avatar removal and mascot flag can ship even if the split tree slips.

## 3. Recon findings in the current tree

These are the facts the plan is based on, not assumptions.

| Area | Current state | Implication |
|---|---|---|
| Tab model | `struct Tab { id, pane: Entity<PaneView>, pinned, ssh_host_id, ssh_title, project_workspace_id, color, dormant }` (`workspace.rs` ~822) | A tab is hard-wired to one pane. Splitting needs a group model and a compatibility accessor while the ~48 `tab.pane` call sites migrate. |
| Pane view | `PaneView` already owns terminal, composer, overlays, SSH/local kind, cwd and status | A split leaf can reuse `Entity<PaneView>` unchanged; do not duplicate terminal logic. |
| Tab bar | custom `render_top_bar`; fixed `tab_width` clamped 44..244; absolute title with `text_ellipsis`; no animation | The 145 narrow-tab fix is already present. 147 adds pill styling and width/opacity transitions, not a rewrite of title logic. |
| Settings | `settings_tab_open`, `open_settings`, `OpenSettings`, `Cmd+,`; `render_settings` already renders in the workspace body | “Settings as a tab” exists; only the entry points need to move to the palette and the avatar menu removed. |
| Top-right avatar | `workspace-menu` `N` circle at `workspace.rs` ~8169; opens `render_menu` (~8464) with Settings / Shortcuts / Back to terminal | Remove the circle and menu; the same commands move to the palette. |
| Header actions | Hosts, fullscreen, mascot (conditional), side panel, notifications bell, avatar; widths are summed in `render_top_bar` | Removing the avatar and mascot changes the fixed-width math; keep a compact Hosts / palette / new-tab cluster. |
| Quick open | `OpenQuickOpen`, bound to `Cmd+P` in `NexusPrompt` and `NexusOverlay && Input`; opens workspace path search | Move the binding to `Cmd+O`; keep the action and implementation. |
| Command palette | no workspace-level palette; `gpui-component 0.7.3` already ships `command::{Command, CommandState, CommandItem, CommandGroup}` with query, filter, keyboard navigation and Action keybinding hints | Build the palette around the existing component instead of a custom list. |
| Action registry | `dispatch_named_action` maps stable harness names to real actions; `actions!` lists workspace/prompt actions | Extract one command registry used by both the palette and the harness, so a command cannot exist in one and not the other. |
| Mascot | `nexus-ui` has a hard `nexus-mascot` dependency; `MascotConfig::default().enabled = true`; clock, metrics, header render, settings toggles | Add an optional Cargo feature, cfg-gate imports/fields/functions, and default the config to disabled. |
| Animation | GPUI pinned version has `with_animation`, `request_animation_frame`, and `gpui::spring::{SpringConfig, SpringState}`; Nexus uses almost none of it | Use the built-in spring for split/palette/tab values; drive frames only while something is moving. |
| Layout | GPUI `<div>` flex row/column is used everywhere; pane internals already have their own canvas/overlay | A custom `Element` for split flexing/dividers is the Zed-proven approach; a plain nested flex can be the first shippable step. |

## 4. External references reviewed

Because the generic web search endpoint returned 403, the following sources were fetched directly:

1. **Zed `crates/workspace/src/pane_group.rs`** — the closest public implementation on GPUI.
   - `PaneGroup { root: Member }`, `Member::Pane(Entity<Pane>) | Member::Axis(PaneAxis)`.
   - `PaneAxis { axis, members, flexes, bounding_boxes }`; flex values are normalized, dividers are
     a custom `PaneAxisElement` that paints a 1 px line plus a 4 px hitbox and updates flexes on drag.
   - `split`, `remove`, `resize`, `swap`, `move_to_border`, `maximized`, `zoomed` and
     `bounding_box_for_pane` are the operations Nexus needs.
   - Rendering keeps every pane alive and skips non-maximized panes by returning an empty element;
     the active pane is decorated by a `PaneLeaderDecorator`.
2. **Zed architecture docs (DeepWiki/community)** — confirm `PaneGroup` is a binary/recursive tree
   where each leaf is a `Pane`; workspace owns the tree, not the individual pane.
3. **`gpui-component 0.7.3` `src/command/`** — `CommandState` owns query/focus/selection;
   `Command::new(&state).item(CommandItem::new().label(...).action(Box::new(SomeAction)))` renders a
   searchable list and dispatches the real Action on confirm. This removes the need to hand-roll a
   palette, fuzzy filter and keyboard navigation.
4. **`gpui-pre 0.3.9` `src/spring.rs`** — `SpringConfig::step/step_ramp/is_settled/settle_time`
   provide frame-rate-independent, retargetable springs with velocity preservation. This is the
   right primitive for split ratios and pane opacity; `with_animation` restarts on retarget and is
   wrong for “open then close immediately”.
5. **Rex videos** — frame extraction at 0/1/2/9/15/16/20 s (`rex-ani.mov`) and 0–6 s
   (`rex-ani2.mov`) confirms the visual states and timings in `tmp/rec145-3.md`.

## 5. Decisions for iteration 147

1. **Use a Zed-style recursive group, not an animated ratio in the model.**
   `SplitNode::{Leaf(PaneId), Axis { id, axis, children: Vec<SplitNode>, flexes: Vec<f32> }}` with
   normalized flexes. Animation is presentation state (`Spring` per node/leaf), not persisted
   geometry. Drag-resize writes flexes directly; open/close animate the presentation until it
   matches the model.
2. **Local panes first; SSH and project tabs remain single-leaf in 147.**
   `Tab`-level `ssh_host_id` / `project_workspace_id` / `dormant` do not map cleanly to leaves yet.
   The group model will allow leaf metadata later, but 147 will reject Split on SSH/project tabs
   with a status message instead of silently creating a broken pane. This keeps the first release
   safe and testable.
3. **`Cmd+P` = palette, `Cmd+O` = quick open.** Keep `Cmd+Shift+P` as `TogglePinTab` (existing
   binding) unless a command-palette alias is proven necessary. `Cmd+,` remains Settings.
   Split chords: `Cmd+D` = split right, `Cmd+Shift+D` = split down. `Cmd+Shift+D` currently belongs
   to `DuplicateTab`, so `DuplicateTab` moves to `Cmd+Alt+D` (and stays in the palette/context menu).
   `Cmd+W` closes the focused leaf and closes the tab only when it is the last leaf;
   `Cmd+Shift+Enter` toggles maximize.
4. **The command registry is the single source of truth.** `CommandSpec { id, label, keywords,
   shortcut, action }` lives next to `dispatch_named_action`; the palette renders from it and the
   harness dispatches by `id`. A new command is added in one place.
5. **Use `gpui-component::command` for the palette.** Wrap it in an absolute workspace overlay
   (`render_menu`-style) with a matte background, 1 px border and shadow. Do not attempt
   per-element backdrop blur; GPUI is a forward renderer and the matte overlay is the accepted
   fallback from the TZ.
6. **Closing panes uses a visual overlay, never a live PTY squeezed to zero.**
   Remove the leaf from the tree immediately, start the neighbour expansion from the old bounds and
   render a snapshot/placeholder overlay that fades/insets over ~160–180 ms. The PTY is closed in
   the background.
7. **Do not resize the PTY on every animation frame.** The pane renders its current grid under the
   animated bounds; `PTY::resize` is debounced (32–50 ms) or sent once when the spring settles, so
   `zsh`/`p10k`/`htop` do not thrash. The terminal engine may reflow text immediately if cheap.
8. **Mascot is an opt-in Cargo feature, disabled by default.**
   `nexus-ui` gets `mascot = ["dep:nexus-mascot"]`; the dependency is optional; all imports, fields,
   clock tasks, metrics and settings rows are cfg-gated. `MascotConfig::default().enabled = false`
   even when the feature is compiled, so the product default is “off”.
9. **Animation must die at the target.** Use one `SpringF32`/`SpringConfig` per animated value and
   request frames only while `is_settled == false` or a closing overlay exists. Respect
   `reduce_motion` by snapping targets immediately. No perpetual decorative loops.
10. **Extract modules instead of growing `workspace.rs`.** New files:
    `split_tree.rs` (model + tests), `split_layout.rs` (custom element/dividers),
    `command_palette.rs` (registry + overlay), `motion.rs` (spring helpers/durations).
    `workspace.rs` keeps orchestration and tab/pane wiring.

## 6. Code map

| File / module | Responsibility | Planned change |
|---|---|---|
| `crates/nexus-ui/src/split_tree.rs` | new | `SplitNode`, `PaneId`, split/remove/focus/resize/maximize/duplicate, invariant tests |
| `crates/nexus-ui/src/split_layout.rs` | new | flex layout, 1 px divider + 4 px hitbox, drag resize, active-pane overlay; adapted from Zed's `pane_group` element |
| `crates/nexus-ui/src/command_palette.rs` | new | `CommandSpec` registry, `CommandState` host, overlay render, confirm dispatch |
| `crates/nexus-ui/src/motion.rs` | new | `SpringF32`, durations/easings, `reduce_motion` helper, settle tracking |
| `crates/nexus-ui/src/workspace.rs` | modified | `Tab` owns `SplitNode` + focused leaf; `active_pane()` compatibility; render group; split actions; remove avatar/menu; header cluster; palette overlay; topology v3; close/running-job/mascot/title aggregation over leaves |
| `crates/nexus-ui/src/actions.rs` | modified | `SplitRight`, `SplitDown`, `ClosePane`, `ToggleMaximizePane`, `FocusPaneLeft/Right/Up/Down`, `OpenCommandPalette`; `Cmd+P`/`Cmd+O` rebinding; registry export |
| `crates/nexus-ui/src/pane.rs` | modified | per-pane focused state, dimming/outline cursor, compact pane header + five buttons, debounced resize hook, pane title/cwd accessors |
| `crates/nexus-ui/Cargo.toml`, `crates/nexus-app/Cargo.toml` | modified | optional `nexus-mascot`; `mascot` feature default off; forward feature from app only if requested |
| `crates/nexus-domain/src/config.rs` | modified | `MascotConfig::default().enabled = false`; keep `animation`/`max_fps` for opt-in |
| `crates/nexus-activity/src/lib.rs` | modified | topology schema v3: `PersistedTabState` gains an optional pane-group tree; v2 input becomes a single leaf |
| `crates/nexus-app/src/main.rs` | modified | visual-test action list includes split/palette commands; no UI wiring |
| `scripts/visual_test.py` | modified | manifest gains split/palette action timings (already generic `--action`) |
| `crates/nexus-ui/src/workspace.rs` tests | modified | topology v2→v3, split close/duplicate/focus, active-pane aggregation |

## 7. Staged plan

### Stage 0 — 146 land + visible chrome cleanup (half day)

- Commit 146, branch for 147.
- Add the `mascot` feature, make `nexus-mascot` optional, cfg-gate all uses, default config off.
- Remove the `N` avatar circle and `render_menu`; move Settings/Shortcuts/Back-to-terminal into the
  command registry and keep `Cmd+,`.
- Remove the mascot slot from `render_top_bar` width math.
- Verify `cargo tree -p nexus-ui` has no `nexus-mascot` by default and
  `--features mascot` still compiles.

### Stage 1 — command palette (1–2 days)

- Add `CommandSpec` registry and `command_palette.rs` using `gpui-component::command`.
- Bind `OpenCommandPalette` to `Cmd+P`; move `OpenQuickOpen` to `Cmd+O`.
- Commands: Split Right/Down, Close Pane, Toggle Maximize, New/Close/Next/Previous Tab, Move Tab
  Left/Right, Open Settings, Toggle Hosts/SSH, Toggle Side Panel, Clear Terminal.
- Palette overlay: absolute center, 500–540 px, matte `rgba(26,27,32,0.94)`, 1 px border, shadow;
  open 140 ms, close 100 ms; `Esc` closes; `Enter` dispatches.
- Add `open-command-palette` to `dispatch_named_action` and the visual harness.
- Acceptance: `Cmd+P` opens, typing filters, Enter runs the real action, `Settings` opens the
  existing settings tab, avatar is gone.

### Stage 2 — split tree without animation (2–3 days)

- Add `SplitNode` and `PaneId`; `Tab` gains `group: SplitNode` and `focused: PaneId`; add
  `fn active_pane(&self) -> &Entity<PaneView>` and migrate the ~48 `tab.pane` reads in batches.
- Implement `split`, `remove`, `focus_next/prev/direction`, `resize`, `maximize`, `duplicate`.
- Render with nested flex first (no custom element) to get correctness; local tabs only.
- Actions + keybindings: `Cmd+D` split right, `Cmd+Shift+D` split down, `DuplicateTab` moves to
  `Cmd+Alt+D`, `Cmd+W` close pane (tab close only when last leaf), `Cmd+Shift+Enter` maximize.
- Topology: schema v3, persist the tree and focused leaf; restore v2 as a single leaf.
- Aggregate tab title/status/cwd/close-confirmation/mascot activity across leaves.
- Tests: split/remove invariants, close last pane closes tab, duplicate copies cwd, focus order,
  topology round-trip, v2 migration.
- Acceptance: 2×2 local split layout works; each pane has its own shell and composer; close last
  pane closes the tab; restart restores the tree.

### Stage 3 — pane chrome and focus (1–2 days)

- Compact pane header: `>_ cwd`, right-aligned five buttons (split H, split V, duplicate,
  maximize, close) with fixed reserved width.
- Active pane: opacity 1.0, filled cursor `█`; inactive: opacity ~0.58, outline cursor `▯`;
  focus transition 120 ms.
- Pane card: `rounded_lg`, `gap 6–8 px`, 1 px border; active border slightly brighter.
- Only the active pane shows the composer in full; inactive panes do not run autocomplete/Cactus.
- Acceptance: clicking anywhere in a pane focuses it; the header path never shifts when buttons
  appear/disappear; cursor state matches the screenshot.

### Stage 4 — animation and polish (2 days)

- `motion.rs` spring for split flexes and pane opacity; retarget without snapping.
- Closing overlay: snapshot/fade/inset 160–180 ms, neighbour expands, PTY closes in background.
- Tab pills: width/opacity spring on open/close, 12+ tabs stay ellipsized and never slide under `×`.
- Palette: 140 ms open / 100 ms close, Y -8 px + opacity.
- Debounce PTY resize during drag/split animation; final resize when settled.
- `reduce_motion` snaps all targets immediately.
- Acceptance: 10 rapid split/close cycles with no jump; idle `request_animation_frame` count is 0
  one second after the last animation.

### Stage 5 — visual harness and gates (1 day)

- Add `--action split-right`, `split-down`, `close-pane`, `maximize-pane`,
  `open-command-palette`, `open-settings` to the harness.
- Capture before/after split and palette screenshots; assert two panes / two tabs / palette rows.
- Run fmt, workspace clippy, visual-feature clippy, workspace tests, static validation,
  `check_report.py`; write report and ADR if the split persistence format changes.

## 8. Acceptance checklist

- [x] `Cmd+P` opens the command palette; `Cmd+O` opens quick open; `Cmd+,` opens Settings.
- [x] Avatar `N` and its popup menu are gone; Settings is reachable from the palette and opens a tab.
- [x] Split Right/Down creates a real second shell; both panes accept input; focus follows the click.
- [x] Close/maximize/duplicate work; closing the last leaf closes the tab; running-job confirmation
      checks all leaves.
- [x] Inactive panes dim; active pane buttons are visible; header text
      never shifts. (Hollow inactive cursor is not implemented; the current terminal paints no normal-mode cursor.)
- [x] Split open, focus change, tab add and palette open animate; `reduce_motion` disables them. (Pane close fades an overlay; tab close is instant.)
- [x] No `request_animation_frame` after animations settle (idle CPU ~0).
- [x] Default build excludes `nexus-mascot`; mascot UI absent and config default off; opt-in feature
      still renders.
- [x] Topology v3 round-trips a split tree; v2 archives restore as a single pane without data loss.
- [x] Visual harness produces deterministic split and palette screenshots.

## 9. Risks and open questions

| Risk / question | Why it matters | Proposed handling |
|---|---|---|
| 48 `tab.pane` call sites | A partial migration can read the wrong pane for title, cwd, close, persistence or mascot | Add `active_pane()` and migrate by feature area; compiler is the checklist; add regression tests for each aggregate |
| SSH/project tab metadata is tab-level | Splitting an SSH or project tab needs per-leaf metadata and restore semantics | Local-only splits in 147; return a clear status message for SSH/project; design leaf metadata in 148 |
| PTY resize during animation | 120 Hz `ioctl` makes `zsh`/`p10k` thrash | Animate bounds only; debounce PTY resize 32–50 ms or settle-triggered |
| Topology schema v3 | Bad migration can lose restored tabs | Versioned enum, default v2→single leaf, bounded tree depth/leaf count, round-trip tests |
| Palette focus vs terminal focus | `Cmd+P` must work while the prompt/composer or a TUI has focus | Bind at workspace level, restore previous focus on close, test prompt/TUI/overlay contexts |
| `gpui-component` command API | It is an external component pinned at 0.7.3 | Wrap it; if a required behavior is missing, keep the CommandState and render rows in Nexus, do not fork blindly |
| Spring retarget | Open→close mid-animation must not jump | Use `SpringConfig::step` with preserved velocity; no `with_animation` for split ratios |
| Mascot cfg cleanup | Many fields/functions/metrics are intertwined with activity | Gate imports/fields/render/clock/settings; keep activity summary independent; compile both feature states |
| Scope creep into engine | The TZ sits next to the Ghostty/line-canvas work | 147 must not change `TerminalSurfaceHandle`, `LiveOutputCapture`, SQLite chunking or the 24-row fallback |

## 10. Verification plan

```bash
# normal gates
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# mascot feature states
scripts/cargo-nexus.sh check -p nexus-ui
scripts/cargo-nexus.sh check -p nexus-ui --features mascot

# visual harness
scripts/visual-test.sh --out /tmp/nexus-visual-147 --action split-right
scripts/visual-test.sh --out /tmp/nexus-visual-147 --action split-down --action open-command-palette
scripts/visual-test.sh --out /tmp/nexus-visual-147 --action open-settings
```

Manual evidence:
1. Open a tab, split right and split down; run `seq 1 20` in two panes and confirm independent output.
2. Close a pane mid-animation; confirm the overlay fades while the neighbour expands and the shell exits.
3. Resize the window and the divider; confirm text reflows and the shell prompt does not flicker.
4. Press `Cmd+P`, type `split`, confirm the palette filters; Enter creates a split.
5. Press `Cmd+O` and confirm the file/path picker opens instead of the palette.
6. Remove the avatar; confirm Settings still opens as a tab from `Cmd+,` and the palette.
7. Build the default binary; confirm no mascot is visible and `cargo tree` has no `nexus-mascot`.

## 11. Report and ADR needs

- ADR 0040: split-tree model, local-only scope, topology schema v3, animation/PTY-resize policy.
- Iteration 147 report: likely PARTIAL if SSH/project splits and the line-based canvas remain out.
- Update `CHANGELOG.md` with the visible product change: splits, palette, no avatar/mascot by default.
