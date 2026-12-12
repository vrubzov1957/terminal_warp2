# Working document: iteration 159 — interface polish, localization and interaction parity

> **Document status: DELIVERED on macOS and Windows — PARTIAL for E9 persistence (→ 160-F),
> the Ghostty one-line matrix (needs the prebuilt library) and localization coverage (28/68).**
> Started: 2026-12-09 · Last updated: 2026-12-09 (implementation checkpoint 4)
> Roadmap: `docs/working/nexus-terminal-roadmap-152-158.md` (the roadmap now covers 152–159; the
> file name is historical).
> Predecessors: 152/153 (tabs, focus, Ghostty), 154 (Rex settings and themes), 156C (daemon-owned
> layout), 156D (client-resolved colors), 157 (remote), 158 (cleanup and the Settings window host).
> This document now contains the reconnaissance, the architecture sketch, the stage plan and the
> live implementation log (section 14). The plan sections below stay as the design record.

## 1. Decision: a separate iteration 159, not an extension of 158

The batch is not cleanup. It is a UI/UX correctness and parity iteration with one framework-sized
piece (localization), one feature-sized piece (floating panes), one preference-sized piece
(editable shortcuts) and a group of terminal block defects. Adding it to 158 would break 158's own
rule (“do not pull new product ideas into 158”) and would hide a two-iteration body of work under
“cleanup”.

The numbering is **not** swapped:

- 158 keeps its number, scope and 158-A. Historical reports and ADR-0047 already reference 158 and
  158-A; renaming them would make those documents lie.
- 159 is a new, separate iteration for this batch.
- Iteration numbers are definition order, not execution order. The recommended execution order is
  **159 first**, because 158 closes performance budgets and “cleanup” measurements; measuring them
  before the UI churn would waste the pass. The one overlap is the Settings window:
  - 158-A extracts `SettingsView` and opens the real OS window.
  - 159 adds the Shortcuts page, typography scale and Language picker.
  - To avoid a double refactor, 159 builds the settings pages behind the same module boundary
    (`crates/nexus-ui/src/settings_view.rs`) that 158-A will adopt. If 158-A ships first, 159 adds
    pages to the extracted view; if 159 ships first, 158-A is a mechanical move of the pages. Either
    order is valid; the pages are written once.
  - 158's remaining cleanup/perf work (contrast helpers, fullscreen harness, A2 conditional) runs
    after 159.

If 159 exceeds its budget, split it into **159-1** (chrome, blocks, menus, composer, correctness)
and **159-2** (floating panes, git badge, shortcuts, localization, notifications) following the
156C precedent. Do not create an unnumbered “later”.

## 2. Task

States: `not started` · `in progress` · `partial (remaining: …)` · `done` · `unclear (question: …)` ·
`not done (reason: …)`.

| # | Ask (from the request) | Acceptance criterion (verifiable) | State | Recon / code evidence |
|---|---|---|---|---|
| E1 | Tab signal: green dot for a background completion is good; red for a finished non-zero exit; blue for a running command; the signal must sit in the left part of the tab | A scripted background `sleep` shows a blue indicator while running and a green dot on success; a background `false` shows red; the active tab shows no completion dot; the state is unit-tested and captured in the visual harness | done (code + unit test; harness pending) | `render_top_bar` left slot: `workspace.rs` ~12700–12820; `BackgroundCompletionAttention` (`pane.rs` ~3230) already models `Running`/`Unread{failed}`, but the tab renders only `failed()`; `pane.has_running_job`, `pane.last_exit_failed`, `pane.recent_exit_failed` |
| E2 | Shortcut settings like Rex (reference `tmp/rex_settings/6.png`): grouped rows, “Record Shortcut”, search | Settings → Keyboard shortcuts lists grouped actions with the effective chord, records a new chord, rejects conflicts, persists to config, resets one/all, and the binding works without restart | done (code + tests; live rebind manual check pending) | Static list only: `workspace.rs` `SettingsSection::KeyboardShortcuts` ~17808; bindings are compile-time `KeyBinding` in `actions.rs`; GPUI exposes `clear_key_bindings` + `bind_keys` (verified in `gpui-pre 0.3.9`) |
| E3 | Text sizes like Rex (reference `tmp/rex2.png`): tooltips smaller, tab labels a little larger, settings text closer to Rex | One `TextScale` token set drives tabs, tooltips, pane header, settings; screenshots at 4 pane widths and 2 zooms show no clipping; tab title and tooltip sizes match the agreed values | done (tokens; screenshots pending) | Tab title `text_size(px(11.0 * zoom))`; tooltips use gpui-component `.text_sm()`; `AppearanceConfig.ui_font_size` is overridden by literals in most chrome |
| E4 | Localization mechanism like the InkVault project: English first, Russian next, a developer-generated translation file, a translator round trip, and a setting that localizes everything when a catalog exists | `tr("…")` falls back to English with no catalog; `ru.json` changes the migrated surfaces; `scripts/i18n_task.py --export/--import` round-trips; `scripts/i18n_catalog.py --check` passes; Settings shows a Language row only when a catalog is non-empty; switching applies live | partial (crate + scripts + first tranche; coverage 28/68 ids) | External reference: InkVault `crates/app/src/i18n/mod.rs`, `assets/locales/ru.json`, `scripts/i18n_catalog.py`, `scripts/i18n_task.py`; the runtime and first tranche are in `crates/nexus-i18n` |
| E5 | Placeholder text in the input panel | An empty, ready composer shows a faint hint; it disappears on the first character, never overlaps the completion ghost, and does not shift layout | done (placeholder; visual check pending) | Only “Type while shell starts” exists: `pane.rs` ~19310; no idle placeholder |
| E6 | Composer caret: block/console-cube option; Rex-like blue; theme color choice; setting for caret and placeholder | The composer caret uses the theme accent/terminal cursor color; a Block option is available for the terminal grid and, if viable, the composer; the choice persists and is visible in light/dark | done (terminal shapes; composer beam by design) | `colors.caret = accent` in `theme.rs` `apply_component_theme`; composer caret is gpui-base's 1.5 px bar; `TerminalConfig.cursor_style` exists but Settings exposes only “Blink cursor” |
| E7 | Scroll-to-bottom button in the selected theme's background | The button uses menu/surface tokens (not a fixed color), is readable in every theme, and remains visible while the tail is off-screen | done (code; screenshot pending) | `pane.rs` ~16910–16960 uses `surface_raised`/`border` already; visibility is hover-driven |
| E8 | Windows scroll-to-bottom button does nothing in 2/3 cases and blinks out for a fraction of a second | A harness script scrolls up, clicks the button by coordinates, and the tail is reached; 20 consecutive runs pass; no frame shows the button absent while the pointer is on it | done (code; Windows 20-run click test pending) | Visibility depends on `hovered_timeline_block` + `hovered_scroll_to_bottom_block`; the timeline's `on_hover(false)` and absolute-child hit-testing differ on Windows |
| E9 | “Duplicate pane” is wrong; in Rex this button enables a floating pane that leaves the timing/layout and can be dragged by the header | The pane-header button floats/docks the pane; a floating card is draggable by its header, resizable, clamped to the tab, focused by click, and restored after relaunch; layout persistence survives | partial (renderer/drag/resize/clamp done; persistence pending) | `PaneHeaderAction::Duplicate` → `duplicate_focused_pane` (`workspace.rs` ~14074) creates a real split; no floating concept in `Tab`, `SplitTree`, `PersistedTabState` or `LayoutTab` |
| E10 | Context-menu backgrounds follow the theme | Every menu (tab, session, block, palette, hosts) uses one themed surface/border/radius/shadow recipe; no hardcoded near-black | done (shared recipe + themed scrim) | All menus use `surface_raised`/`border`/`rounded_lg`/`shadow_lg`; the last hardcoded `0x0000_0099` scrim (OSC 52 prompt) now uses `rgba_opacity_local(background, 0.55)` with `rounded_xl` |
| E11 | Close confirmation: themed, more rounded, one normal button with red “Close” text | One shared dialog component; `rounded_xl`; scrim from the theme; destructive action is a normal button with `danger` text; Esc/Enter and focus trap work | done (code) | The two close dialogs route through `dialog_button`, use the themed scrim/`rounded_xl`, and share `cancel_close_confirmation`/`confirm_close_confirmation`; the root `capture_key_down` is a modal trap (Esc cancels, Enter confirms, every other key is swallowed) |
| E12 | Git badge: dirty as now; clean repository shows only the branch name; no repository hides the badge; clean click opens Git Review (empty) | Dirty shows counts; clean shows `branch`; detached shows a short hash or is hidden; no repo hides the chip; clicking clean opens an empty-state review | done (code + unit test; visual check pending) | Header renders only `git_changes_summary()` (`pane.rs` ~8235) which is `Some` even with zero changes and prints no branch; `git_changes_badge` is test-only (`pane.rs` ~28220) |
| E13 | Live Git updates when the branch changes from the CLI | A `git checkout` in the pane updates the badge within 1–2 s; creating/removing `.git` switches the badge; tests use a temp repo | done (2 s signature watch + unit test) | `request_git_refresh` (~9721) refreshes on cwd/completed-block change with a 1.5 s cache; no external-change poll/watch |
| E14 | Block separators are sometimes skipped on SSH and Windows: `ls` output and the next `root@host:~#` land together | A coalesced `echo + C + output + D + A + PS1` chunk freezes only the output on both VT engines; the SSH fixture repeats 50 times with no prompt leak | done (code + default-engine test; Ghostty feature test blocked) | Existing alacritty test `coalesced_completion_chunk_does_not_freeze_prompt_rows_into_block` (`terminal_surface.rs` ~2677); the Ghostty surface ignores the prompt arguments (`ghostty_surface.rs` ~502) |
| E15 | Windows shows an extra `PS C:\…>` line after a command's output | A one-line and a five-line command freeze without a `PS ` line; the existing Windows integration test is strengthened and repeated | done (Windows: 5/5 integration tests pass) | `windows_powershell_integration.rs` asserts no `PS ` for five lines and runs a one-line command five times; the ConPTY marker-before-echo/rows order is handled by the anchor floor + deferred settle override |
| E16 | macOS one-line commands (`pwd`, `whoami`, `hostname`) show an empty body | Each of `pwd`, `whoami`, `hostname`, `true` produces the correct body (one line, or genuinely empty for `true`) on Ghostty and alacritty, 20 runs each | implemented for alacritty (20 repeats × 4 commands); Ghostty run pending prebuilt library | Trusted A anchor + unconditional clamp + explicit empty range; `coalesced_one_line_commands_never_freeze_the_prompt_across_repeats` passes on alacritty |
| E17 | Maximize button uses the theme accent when maximization is active; pressing split cancels maximize and returns to normal grouping; animate it | The maximize icon is accent-filled while `tab.maximized == Some(pane)`; split/duplicate/dock clears it with the same spring as unmaximize; the transition is captured | done (code; animation measurement pending) | `toggle_maximize_pane` ~8956; `render_pane_header` does not receive `maximized`; `split_focused_pane` ~8433 does not clear it; only unmaximize seeds springs |
| E18 | Over SSH, verify that the command exit code can be read so failed blocks can be red | Enhanced remote Bash reports `exit_code` for `false`; unknown codes render neutral, never green; classic/third-party modes are documented | done (code + unit test; remote e2e pending) | Remote Bash integration emits `133;D;$status` (`nexus-ssh/src/openssh.rs` ~300–360); projection parses it (`projection.rs` ~915); `status_color` treats `None` as success today |
| E19 | After closing a tab, the tab that becomes visible does not receive keyboard focus (may be fixed since 153) | Open two tabs, close the active one, type; the keystrokes land in the survivor and the caret is visible; harness assertion | done (code; harness assertion pending) | `close_tab_at` (~7893) never calls `focus_active`; it only removes the tab and activates an index |
| E20 | `Cmd+,` and `Cmd+.` open Settings | Both chords open Settings from the terminal and from a pane; a keystroke-parse test and a dispatch test pass | done (code; parse test; dispatch test pending) | `KeyBinding::new("cmd-comma", OpenSettings, …)` (`actions.rs` ~596) is invalid: GPUI parses named keys, `comma` is not one; `cmd-period` is absent; no macOS “Settings…” menu item |
| E21 | Private mode has a visible badge (gray `P` next to the restored `R`) | A private pane shows `P` with a tooltip; leaving private mode removes it; the badge respects width fit | done (code; screenshot pending) | `history_incognito` is private and has only a status message; the header has an `R` badge but no `P` |
| E22 | Remove theme switchers from the `Cmd+P` menu (legacy hardcoded commands) | `Theme: Horizon`, `Theme: Horizon Bright`, `Theme: Legacy` are gone from `COMMANDS`; the palette test no longer asserts them | done (code + test) | `actions.rs` ~219–234 defines three theme commands; the test `iteration_148_has_theme_and_vertical_tab_commands` (~803) checks them |
| E23 | Error block background comes from the theme but is less saturated (alpha/blend, not a flat red) | A failed block uses a low-alpha `danger` fill over the block surface, a readable border, and AA text in all 44 themes; hover is one step stronger | done (code; contrast sweep pending) | `render_block` uses `bg(Palette::danger_soft())` (~17420); Horizon's `dangerSoft` is `#4a2330` |
| E24 | Right-click on a block opens the menu next to the pointer, clamped to the visible window | In a two-pane split, right-clicking the right pane opens the menu at the pointer (±8 px), fully inside the window; screenshot | done (code; split screenshot pending) | `render_block_menu_overlay` (~17991) uses window-relative `MouseDownEvent` coordinates inside a pane-relative absolute overlay and clamps to the window viewport |
| E25 | Faint hover highlight on output blocks, only if it is cheap | Hovering a block raises its fill by a barely visible step; frame-time budget is unchanged (measure before/after) | done (code; frame budget pending) | `render_block` has no `.hover` background; pointer tracking already exists |
| E26 | Clicking a macOS notification opens the terminal and the finished tab, not Script Editor | A notification click activates Nexus, brings the window forward, selects the tab/pane; works with the window closed/minimized; permission-denied falls back to the in-app toast | done (code; bundled-app click test pending) | `desktop_notifications.rs` uses `/usr/bin/osascript display notification` (~83–98), which macOS attributes to Script Editor |
| E27 | Tab-completion selector is the old loaded two-sided card, unlike Cmd+T quick open | The selector above the composer is compact and single-line: no header/footer/two-sided badges, one row per candidate, terminal mono family and the same text size as the composer; Cmd+T/Cmd+R stay identical | done (code + screenshots `nexus-visual-tab-after3`, `nexus-visual-quickopen-after2`) | Added from the 2026-12-09 review; it was not in the original batch. `render_overlay` used the non-minimal layout for `OverlayKind::Completion` |
| E28 | No pointer hover on selector rows above the composer | Hovering a non-selected row raises its surface in Tab completion, Cmd+T quick open and Cmd+R history; the hovered row is distinct from the accent-selected row | done (code; pointer screenshot is subtle) | `render_overlay` rows only had `on_click`; no `.hover` background |
| E29 | A bright Rex-like application icon (low priority, can be selected later) | Several modern OKLCH-gradient candidates with a real terminal mark sit next to the current icon; the shipping ICNS is untouched until a winner is chosen | done (5 candidates + preview) | Added from the 2026-12-09 review; `assets/icons/candidates/`, `tools/icons/generate_icon_variants.py`, `just icons-variants` |

## 3. Initial repository state

- Branch: `packaging/windows-linux` at `aed3386` (“Plan 156F cross-platform daemon and multiplexer
  parity”). Working tree clean.
- `main`: `07f51f0`, untouched; 156E is not merged.
- 156F is planned in `docs/working/nexus-terminal-iteration-156F-working.md`; 159 must branch from
  `packaging/windows-linux` until 156E merges (same rule as 156F), then rebase on `main`.
- `repo_recon.py`: Rust workspace, 34 crates, GPUI 0.3.9 (`gpui-pre`), gpui-component 0.7.3,
  `nexus-ui` is the render layer, `nexus-session` owns the terminal surface.
- No uncommitted work from another contributor was found.

## 4. Baseline and invariants

- macOS: `cargo test --workspace` 904 passed / 78 suites / 0 failed; 15-check package verifier;
  signed `.app`; visual harness 25 captures.
- Windows: 900 passed / 79 suites / 0 failed; 13-check package verifier; the daemon transport is
  still in-process (156F owns the named pipe).
- Linux: package and daemon/CLI verified in WSL Ubuntu 22.04; native GUI parity is not yet a gate.
- Invariants for 159:
  - `PROTOCOL_VERSION` stays unless a transport-only field requires a bump; floating-pane fields
    are optional and backward-compatible.
  - One layout writer (daemon); the GUI sends commands, never a second layout.
  - The English source text is the message id; a missing translation is English, never a blank.
  - No new fixed colors: chrome reads `Palette`/`Theme`; terminal ANSI colors stay client-resolved
    (156D).
  - macOS remains the visual regression target; Windows and Linux must not regress.
  - Text files stay LF; only `.bat`/`.cmd` use CRLF.

## 5. Code map

| Area | File / symbol | Responsibility | What 159 changes |
|---|---|---|---|
| Tab strip | `crates/nexus-ui/src/workspace.rs` `render_top_bar` ~12103, tab slot ~12700 | Pill, icon, close, drag, tooltip | Add the left status dot; tab title size; clean up the activity state |
| Tab state | `workspace.rs` `Tab` ~998, `sync_tab_activity` ~9099 | Per-tab panes, maximized, dormant | Add `floating`; expose tab activity |
| Pane attention | `crates/nexus-ui/src/pane.rs` `background_completion_attention` ~3230, `last_exit_failed` ~7800, `recent_exit_failed` ~7810, `has_running_job` ~7733 | Completion/exit facts | One `Activity` accessor used by tabs and headers |
| Pane header | `workspace.rs` `render_pane_header` ~13613, `pane_header_fit` ~19149 | Title, cwd, git, status, buttons | Private `P`, clean/dirty git badge, accent maximize, float/dock button |
| Split tree | `crates/nexus-ui/src/split_tree.rs` `SplitNode` ~36, `SplitTree` ~148 | Leaf/axis layout and focus | Leave a floating leaf in the tree; filter it from layout |
| Persistence | `crates/nexus-activity/src/lib.rs` `PersistedTabState` ~291, `TOPOLOGY_SCHEMA_VERSION` ~185 | On-disk tabs/splits | Optional `floating` record; schema 5 |
| Daemon layout | `crates/nexus-domain/src/layout.rs` `LayoutTab` ~76, `LAYOUT_SCHEMA_VERSION` ~17 | Daemon-owned layout | Optional `floating` record; layout schema 3 |
| Terminal boundary | `crates/nexus-session/src/session.rs` `advance_terminal_with_lifecycle_boundaries` ~1469, `freeze_surface_output` ~1716, `settle_deferred_completion` ~1886 | Split bytes at trusted A, freeze output | Record the prompt row at the trusted A boundary; clamp the freeze there |
| Alacritty freeze | `crates/nexus-session/src/terminal_surface.rs` `frame_for_block_locked` ~1541, test ~2677 | Prompt/cell clamp | Keep as the reference; add prompt-row input |
| Ghostty freeze | `crates/nexus-session/src/ghostty_surface.rs` `frame_for_completed_block` ~502, `update_extent` ~708, `reanchor` ~768 | Default macOS surface | Implement the prompt clamp and the coalesced-chunk behavior |
| Windows shell | `crates/nexus-session/src/windows/powershell_integration.rs`; `tests/windows_powershell_integration.rs` | ConPTY integration | One-line and repetition tests for the prompt leak |
| Projection | `crates/nexus-terminal/src/projection.rs` `handle_osc_133` ~872, `prompt_start` ~937 | Marker parsing, exit code | Keep; add prompt-row metadata if needed |
| SSH script | `crates/nexus-ssh/src/openssh.rs` ~260–370 | Remote Bash integration | Verify `D $status`; document classic/third-party |
| Block render | `pane.rs` `render_block` ~17305 | Card fill, border, hover, status | `danger` alpha fill; hover; neutral unknown exit |
| Block menu | `pane.rs` `render_block_menu_overlay` ~17991 | Context menu | Convert to pane-local coordinates and clamp to pane ∩ window |
| Scroll control | `pane.rs` ~16910–16960, fields ~5104 | Jump-to-bottom | Stable tail affordance; themed; click test |
| Close/confirm | `workspace.rs` `render_close_confirmation` ~18683, `render_session_close_confirmation` ~14754, `dialog_button` ~21030 | Destructive dialogs | One dialog component and style |
| Menus | `workspace.rs` `render_tab_menu_overlay` ~14940, `render_session_context_menu` ~14635, `render_command_palette` ~14851 | Menus/palette | Shared themed surface recipe |
| Composer | `pane.rs` `render_composer` ~18984, `Textarea` ~19363 | Prompt, placeholder, caret | Idle placeholder; caret color/shape |
| Settings | `workspace.rs` `render_settings` ~16035, `SettingsSection` ~333, shortcuts list ~17808 | Settings pages | Shortcuts page, Language row, typography |
| Key bindings | `crates/nexus-ui/src/actions.rs` `bindings()` ~560, `COMMANDS` ~190 | Default keymap and palette | Registry, runtime overrides, remove theme commands |
| App menu | `crates/nexus-app/src/main.rs` `install_menus` ~320 | macOS menu bar | Add “Settings…” with `Cmd+,` |
| Theme | `crates/nexus-ui/src/theme.rs` `apply_component_theme` ~136 | Palette → gpui-component | Caret/tooltip/menu tokens |
| Notifications | `crates/nexus-ui/src/desktop_notifications.rs` | Native delivery | macOS UNUserNotificationCenter bridge with a click action |
| Harness | `scripts/visual_test.py` | Captures and input injection | Profiles for tabs, blocks, floating, settings, shortcuts, notifications |

## 6. Recon findings

| # | Finding | How checked | Confidence | Consequence |
|---|---|---|---|---|
| H1 | `cmd-comma` never matches; GPUI parses `comma` as a key name | Read `gpui-pre` `Keystroke::parse`: modifiers are named, the key is the remainder; no `comma` alias | confirmed | E20 is a one-line binding fix, not a focus bug |
| H2 | `Cmd+.` is not bound at all | `grep` for `cmd-period` / `cmd-.` | confirmed | Add it explicitly |
| H3 | The block menu mixes window and pane coordinates | `render_block_menu_overlay` uses `MouseDownEvent.position` (window) inside a `.relative()` pane-content overlay; clamping uses `window.viewport_size()` | confirmed by code; needs a screenshot | Menu appears offset by the pane origin; fix E24 |
| H4 | Closing a tab does not restore keyboard focus | `close_tab_at` has no `window` and no `focus_active` call | confirmed | E19 fix |
| H5 | The Ghostty freeze ignores the prompt clamp arguments | `ghostty_surface.rs` `frame_for_completed_block(_prompt_cells, _prompt_under_cursor)` | confirmed | macOS prompt rows are not excluded; E14/E16 |
| H6 | The alacritty clamp relies on cell arithmetic and a “prompt under cursor” flag | `terminal_surface.rs` ~1581; test ~2677 | confirmed | Replace the heuristic with a prompt-row anchor recorded at the trusted A boundary |
| H7 | Windows `PS` leaks are intermittent because the clamp depends on the cursor column matching the marker cell count | Existing five-line test passes; reports show a one-line leak | hypothesis | E15 needs a one-line/repetition test and the prompt anchor |
| H8 | The macOS notification is attributed to `osascript`, so a click opens Script Editor | `desktop_notifications.rs` shell-out | confirmed | E26 needs a real notification bundle/delegate |
| H9 | The pane-header “duplicate” creates a split, not a floating pane | `duplicate_focused_pane` calls `group.split_at` | confirmed | E9 replaces the action |
| H10 | The git chip has no clean/branch state | Header uses `git_changes_summary`; `git_branch` exists separately; `git_changes_badge` is test-only | confirmed | E12 |
| H11 | Git refresh is event-driven, not a poll | `request_git_refresh` refreshes on cwd/completed block, 1.5 s cache | confirmed | External branch changes can lag; E13 decides poll vs watch |
| H12 | The shortcuts settings page is a static list | `SettingsSection::KeyboardShortcuts` renders `shortcut_row(...)` strings | confirmed | E2 is a real feature, not a style change |
| H13 | The composer caret is already the theme accent | `apply_component_theme` sets `colors.caret = accent` | confirmed | E6 is mostly shape/choice, not color plumbing |
| H14 | A true block caret cannot be done without touching gpui-base; an overlay can only draw a block behind the native bar | Caret quad uses `CURSOR_WIDTH` (1.5 px) and `editor_style.caret`; no per-input shape API; `TextareaState::cursor_bounds()` is public | confirmed | E6 needs a spike: overlay (block+bar) vs fork/patch (true block) |
| H15 | An unknown exit code is painted as success | `status_color`: `Completed` + `exit_code.unwrap_or_default() == 0` | confirmed | E18/E23 render unknown as neutral |
| H16 | The tab dot is only a post-completion marker; running has no blue dot | The left slot shows a spinner only for `connection_busy`, and the dot only when `!command_running` | confirmed | E1 adds the running state |
| H17 | The close modals are duplicated and use a hardcoded scrim | Two render functions, both `bg(gpui::rgba(0x0000_0099))` | confirmed | E11 extracts one component |
| H18 | Type sizes are literals, so `ui_font_size` does not control most chrome | `grep text_size(px(...))`; root applies `effective_ui_font_size` but children override | confirmed | E3 needs a scale, then a targeted sweep |
| H19 | The tab dot and the “running” pill use different vocabularies | Tab: `background_completion_failed`; header: `has_running_job` + success dot | confirmed | Unify in one `Activity` type |
| H20 | The Windows/Linux package is already shippable; 159 is not a packaging iteration | 156E evidence | confirmed | No package script changes except verification |

## 7. Architecture by area

### 7.1 Tab signals (E1, E19, E21)

One `TabActivity` value per tab, derived from the panes, so the tab and the pane header cannot
disagree:

```rust
enum TabActivity {
    Idle,
    Running,                 // at least one pane has a running job
    FailedRecently,          // last completed block in a hidden tab exited non-zero
    SucceededRecently,       // last completed block in a hidden tab exited zero
    Disconnected,            // SSH/daemon state owns the indicator
}
```

- `Running` is blue/accent: a 6 px dot at the left, next to the kind icon, with a slow pulse only
  when reduced motion is off. Do not replace the icon; the kind icon stays. The state already
  exists as `BackgroundCompletionAttention::Running(BlockId)`; the tab renderer simply never reads
  it today (`failed()` only).
- `FailedRecently` is `danger`, `SucceededRecently` is `success`. These are *unread* states: a
  background pane that finishes while its tab is hidden produces them; activating the tab clears
  them. Reuse `background_completion_attention` (`pane.rs` ~3230) instead of inventing a second
  unread flag.
- The active tab shows `Running` only; it does not show a completion dot for output the user is
  already looking at.
- `connection_busy` keeps the spinner; `Disconnected` keeps the status color.
- The left slot order is: pin, kind icon, activity dot. The dot is inside the existing
  `tab_gutter.0` allowance, so the title does not shift.
- Unit test the mapping from `(running, last_exit, attention, hidden)` to `TabActivity`; visual
  harness: one tab runs `sleep 3`, a second tab runs `false`, then `true`.

### 7.2 Block boundaries and the prompt anchor (E14, E15, E16, E18)

The current alacritty freeze decides “is the row under the cursor the next prompt?” from a cell count
and a boolean. That is fragile: `prompt_cells` is only exact when the completing batch carried a
fresh trusted A, the PS1 may contain zero-width/OSC pieces, and ConPTY delivers markers before rows.
The Ghostty surface ignores both arguments entirely.

Replace the heuristic with a coordinate that the byte stream already provides:

1. `advance_terminal_with_lifecycle_boundaries` already splits a batch at every trusted A offset.
   Before applying the A bytes, record the cursor row as the block's `prompt_absolute_line`.
2. `BlockAnchor` gains `prompt_absolute_line: Option<i64>`. `begin_block` leaves it `None`.
3. At freeze, `end = min(anchor.max_absolute_line, prompt_absolute_line - 1)`. With a trusted A the
   clamp is unconditional: `true`/silent builtins put C and A on the same row, and the block must
   freeze empty instead of keeping the prompt because the floor was not reached. An empty range is
   emitted explicitly (both `frame_for_block_locked` and Ghostty `snapshot_range` would otherwise
   force `end >= start`). The extent floor only guards unterminated output on the no-trusted-A
   fallback.
4. Keep `prompt_cells`/`prompt_under_cursor` as a fallback for paths that never see a trusted A
   (classic/third-party integration); document that they are advisory.
5. Implement the same clamp in `ghostty_surface.rs`; the default engine must not be the one with
   the weakest boundary. A trusted prompt anchor also suppresses the legacy
   `end.max(cursor_row)` extension, which would re-add the excluded prompt row.

This directly addresses the coalesced `echo + C + output + D + A + PS1` chunk on SSH and ConPTY. The
existing alacritty test is the template; add:
- Ghostty variants of `coalesced_completion_chunk_does_not_freeze_prompt_rows_into_block` and
  `completion_without_fresh_prompt_marker_keeps_unterminated_output_row`;
- a one-line matrix (`pwd`, `whoami`, `hostname`, `true`, `printf x`) on both engines;
- a Windows one-line test with `PS ` exclusion repeated 20–50 times;
- a remote fixture with the Nexus Bash integration and a third-party OSC133 fixture.

For E16 (macOS empty body), do not guess in the plan: instrument `anchor.min/max`,
`prompt_absolute_line`, the cursor, and the emitted row range for one `pwd` on Ghostty. The
hypothesis is that `begin_block` is anchored after the prompt row (or `min` advances past the output)
in the fast-completion path; the fix is in the anchor, not in the renderer. If the prompt anchor
alone does not explain it, keep the instrumentation in the test harness.

**Implemented (159):** the trusted-A anchor is recorded by `advance_terminal_with_lifecycle_boundaries`
and applied unconditionally in both engines. `coalesced_one_line_commands_never_freeze_the_prompt_across_repeats`
covers `pwd`/`whoami`/`hostname`/`true` × 20 repeats on alacritty (Ghostty joins when the prebuilt
library is present) and asserts the exact body, including a genuinely empty body for `true`. The
alacritty suite passes; the Ghostty arm still needs a host with `libghostty-vt`.

For E18, `BlockStatus::Completed` with `exit_code == None` must render neutral (`muted`), not
success. Red is only for a known non-zero code. The remote Bash script emits `D $status`; add a
remote test. Classic SSH and third-party integration have no exit code and must stay neutral.

### 7.3 Error blocks, hover and the tail control (E7, E8, E23, E25)

- Add `Palette::danger_surface()` as `rgba(danger, 0.07)` (one place, so themes only supply
  `danger`). Failed block: fill `danger_surface`, border `rgba(danger, 0.45)`, footer text `danger`.
  Focused/selected keeps the accent border. Hover raises the fill by ~0.02.
- Verify text contrast over the blended fill for all themes; the terminal text itself is not tinted.
- Hover on a normal block: `rgba(foreground, 0.02)`; do not animate it and do not add a second
  layout pass. Measure the frame time on a 200k-line session; if it regresses, skip the hover.
- Replace the hover-only tail button with a **tail affordance**:
  - visible whenever the end of the active (or last) block is below the viewport, independent of
    pointer hover;
  - 32 px circle, `surface_raised` + `border` + `foreground`, hover `surface`, accent focus ring;
  - click scrolls to the active block's bottom (or the tail if there is no active block) and clears
    the pending block click;
  - `occlude` and `stop_propagation` on mouse down/up, as today;
  - hide only when the tail is fully visible, never because of a transient hover transition.
  This removes the Windows flicker and the “2/3 clicks do nothing” failure, because visibility no
  longer depends on a parent hover event that an absolute child can swallow.

### 7.4 Menus, modals and coordinates (E10, E11, E24)

- Add `crates/nexus-ui/src/overlay.rs` with `menu_surface()`, `menu_item()`, `confirm_dialog()`:
  surface `surface_raised`, border `border`, radius `lg` (12) for menus and `xl` (16) for dialogs,
  shadow `lg`, padding 4, item height 28, label 11.5, shortcut `faint`, hover `surface`.
- Scrim: `rgba_opacity(Palette::background(), 0.55)`, not pure black. Both close confirmations use
  the shared component.
- Destructive action: a normal surface button with `danger` text (not a solid red fill), plus a
  subtle `Cancel`. Keep the keyboard order: default is Cancel; Return confirms only when the dialog
  explicitly marks the destructive action focused.
- Block menu: capture the pane content origin in a prepaint `canvas` (the workspace already records
  pane bounds; expose the origin to the pane), store the anchor as `anchor - pane_origin`, and clamp
  to `pane_rect ∩ window_viewport`. The menu must open to the right/below the pointer when it fits
  and flip left/above otherwise, exactly like the tab/session menus.
- Test: split right, right-click in the right pane; assert the menu's window rect is within ±8 px of
  the pointer and inside the window; repeat near the right/bottom edges.

### 7.5 Floating panes (E9, E17)

Floating is a **presentation** of a pane that stays in the tab's split tree. Keeping the leaf avoids
a second pane registry and keeps focus, close and persistence working.

```rust
struct FloatingPane {
    pane_id: PaneId,
    /// Pane-local rectangle in logical pixels, clamped to the tab body.
    rect: PaneRect,
}

struct Tab {
    // …
    maximized: Option<PaneId>,
    floating: Option<FloatingPane>,
}
```

- `render_split_node` skips a leaf whose pane is floating (the same way it skips panes outside
  `maximized`). `render_tab_group` appends the floating card after the split body.
- The card reuses `render_pane_card`/`render_pane_header`, with a shadow and a higher z-index; drag
  by the header updates `rect`; a bottom-right handle resizes with a minimum size (e.g. 320×200);
  clamp to the tab body. Escape does not dismiss it; it is a pane.
- `PaneHeaderAction::Duplicate` becomes `Float`/`Dock` (icon + tooltip). `floating` and `maximized`
  are mutually exclusive. Split/duplicate/maximize on a floating pane docks it first, then runs the
  action (or disables the action with a tooltip; recommend dock-then-act for predictability).
- Persistence: `PersistedTabState.floating` and `LayoutTab.floating` (pane key + normalized rect),
  both `#[serde(default)]`; `TOPOLOGY_SCHEMA_VERSION` 5 and `LAYOUT_SCHEMA_VERSION` 3 (the current
  committed values are topology 4 and layout 2; the 156C-2 layout adapter may already have bumped
  the layout — read the constant before writing). The daemon remains the single layout writer; the
  GUI sends a `FloatPane`/`DockPane` command or, until 156C-2 accepts them, mirrors the UI-local
  state and persists it with the existing tab snapshot.
- Close a floating pane: remove the leaf; if it was the last leaf, close the tab. Restore: the leaf
  is in the tree, so the pane reattaches normally; the overlay is drawn again from the saved rect.
- Visual gate: float a split pane, move it, resize it, type into it, run a split command (dock), and
  relaunch; compare the restored rect.

### 7.6 Git badge (E12, E13, E21)

- Add a render-time state, not a test-only helper:

```rust
enum GitBadge<'a> {
    Hidden,
    Clean { branch: &'a str },
    Dirty { branch: &'a str, files: u32, added: u32, deleted: u32 },
    Detached { short_sha: &'a str },
}
```

- Clean shows `branch`; dirty shows `branch + counts` (keep the current counts readable); detached
  shows a short hash in `faint`; no repository hides the chip. The click opens `open_git_review_split`
  for both clean and dirty; a clean review renders an explicit “No changes in the working tree”
  state, not a blank pane.
- Live refresh: keep the completed-block trigger; add a cheap check while the pane is active and the
  process is local: compare `.git/HEAD` (and the current branch's ref mtime) every ~2 s, or use a
  filesystem watcher if one is already a dependency. Do not poll on remote panes. Measure the cost;
  if a watcher is too large, keep the 2 s check behind the existing 1.5 s cache.
- Tests: temp repo → clean → dirty → `git checkout -b` → `rm -rf .git`; assert the badge transitions
  and the empty review.
- Private badge: `pane.is_private()` accessor; a gray `P` next to `R`, width-gated by
  `pane_header_fit`, tooltip “Private mode: commands are excluded from history”.

### 7.7 Composer placeholder and caret (E5, E6)

- Placeholder: `tr("Type a command…")`, drawn in the same row box as the prompt and the ghost,
  only when the composer is empty, the session is ready, and no inline ghost is present. It must not
  be a second layout row; use the existing `show_run_command_placeholder` position.
- Caret color: the composer caret is already `colors.caret = accent`. If the theme's terminal
  cursor should win, add `appearance.composer_caret` (`Accent` default, `Terminal` optional) and set
  the input style's caret color per frame if the API allows; otherwise document that the UI accent
  is the product default.
- Block caret: a Stage 0 spike decides between:
  - **A. Overlay:** paint a cell-sized rounded rect at `TextareaState::cursor_bounds()` behind the
    text, keep the native bar on top, and accept that the block does not invert the glyph. Cheap,
    no dependency change; visual quality is “block + bar”.
  - **B. Patch `gpui-base`:** expose a cursor width/shape in the editor style, then paint a true
    block. This needs a pinned local fork or an upstream change and a long-term maintenance note.
    Do not pick B without the spike.
- Settings: “Blink cursor” stays; add “Cursor shape” for the terminal grid (`Beam`/`Block`/
  `Underline`, from `TerminalConfig.cursor_style`). Add “Composer cursor” only if A/B ships.
- Acceptance: empty/typed/ghost states, light/dark screenshots, no horizontal shift when the
  placeholder disappears, and a block-caret screenshot if the spike lands.

### 7.8 Settings: shortcuts and typography (E2, E3)

**Shortcut registry.** `actions.rs` already owns the commands and the default keymap. Extend the
metadata and build the keymap from it:

```rust
struct ShortcutSpec {
    action_id: &'static str,
    label: &'static str,
    group: ShortcutGroup,          // Global, Window, Tabs, Panes, Terminal, Composer
    contexts: &'static [&'static str],
    default: &'static str,         // e.g. "cmd-shift-p"
}
```

- `defaults()` returns the current `bindings()` plus the palette commands; `effective(config)`
  replaces the overridden chords.
- `apply_keymap(cx)` calls `cx.clear_key_bindings()` and `cx.bind_keys(...)`; call it at startup and
  after every save. GPUI 0.3.9 exposes both APIs (verified).
- Config: `AppConfig.shortcuts.overrides: BTreeMap<String, Vec<String>>`; validate the parse, the
  context, conflicts within a context, and reserved OS chords (`cmd-q`, `cmd-tab`, `cmd-space`).
- Settings page: group headers, a search field, a row per action (label + effective chord + Record),
  “Reset” per row and per group. Recording captures the next key down at the settings root, displays
  the chord in the Mac glyph form, rejects a bare letter, and shows a conflict inline. Escape cancels;
  Backspace clears.
- Tooltips already use `Tooltip::action`, which reads the keymap, so they update for free.
- Tests: `Keystroke::parse` for every default; an override dispatch test (`cmd-shift-p` → the
  action); conflict rejection; config round-trip; a fresh config equals the defaults.

**Typography.** Add `crates/nexus-ui/src/typography.rs`:

```rust
struct TextScale { caption: f32, small: f32, body: f32, tab: f32, title: f32, display: f32 }
impl TextScale { fn from_config(config: &AppConfig) -> Self { /* base = effective_ui_font_size */ } }
```

Target values (tune against `tmp/rex2.png`): tabs 12.0, tab close 14, tooltips 10.0, pane header
10.5, settings body 11.5–12, row titles 12.5, section titles 15/20, captions 9.5. Replace the
literals in the touched surfaces only (tabs, header, tooltips, settings, menus); do not do a blind
global replace. The tooltip helper wraps gpui-component `Tooltip` and applies `.text_size(...)`;
gpui-component's internal tooltips keep their own size unless the global theme's small size is
changed (note this as a known limitation).

158-A remains the host extraction (`SettingsView`, shared config store, second window). 159 writes
the pages behind a `settings_view`-shaped module so the extraction is a move, not a rewrite.

### 7.9 Localization (E4)

Port the InkVault model, not its code:

- New crate `nexus-i18n` (no GPUI, no domain UI): `Language { En, Ru }`, `tr(&'static str)`,
  `tr_args(&'static str, &[(&str, &str)])`, `set_language`, `available`, `catalog_ids`.
- English is the identity; there is no `en.json`. The Russian catalog is
  `crates/nexus-i18n/assets/locales/ru.json`, embedded with `include_str!`, parsed once into a
  leaked `'static` table behind a `OnceLock`; the active language is an `AtomicUsize`.
- A missing id falls back to the English sentence. A malformed catalog falls back to English and
  logs, never to blank labels.
- `AppConfig.language: Language` (`#[serde(default)]`), validated like other config fields. The
  settings picker is shown only when `available().len() > 1`; a language with an empty catalog is
  not offered. Switching applies live: `set_language`, re-apply component theme, `cx.notify()`, and
  refresh the native menus.
- Scripts, adapted from the InkVault project:
  - `scripts/i18n_catalog.py --check`: parse, non-empty values, no dead keys, no duplicates, literal
    ids, placeholder parity. `--report` prints coverage per language.
  - `scripts/i18n_task.py --export --language ru --out <dir>` writes one self-describing
    `TRANSLATION-TASK.md` (rules, glossary, JSONL payload); `--import` validates ids/slots and
    writes `ru.json`; `--dry-run` checks only.
  - Nexus policy: partial catalogs are allowed while the UI is being migrated; the audit fails on
    dead keys, duplicates and slot mismatches, and reports coverage. Do not enforce 100% until the
    migration list is closed.
- First tranche (must be translated for the first Russian build): app menu, command palette
  labels/keywords, settings section titles and rows, tab/context menus, composer placeholder,
  notification titles/bodies, common buttons (`Cancel`, `Close`, `Apply`, `Reset`). Everything else
  falls back to English and is listed by `--report`.
- Rule for later stages: any new or changed user-visible string goes through `tr`/`tr_args`; do not
  add raw English literals in the migrated surfaces.
- The translator handoff is a data change: the developer generates the task file, the translator
  edits the payload, the importer writes the catalog, and the audit proves the result. Changing an
  English message retires its translation visibly (the report names it).

### 7.10 macOS notifications (E26)

- Replace the `osascript` shell-out with a real notification posted by the app bundle:
  `UNUserNotificationCenter` (`objc2-user-notifications` is the likely binding) with a delegate.
  Request authorization once; if denied, fall back to the in-app toast and a Settings notice.
- The payload carries `pane_key`, `tab_id` and `session_id` in `userInfo`. `didReceive` activates
  the app, brings the window forward (restore if miniaturized), selects the session/tab and focuses
  the pane. This is the part that cannot be done by `osascript`.
- Keep the existing queue and the “completion only” contract; keep Windows/Linux as they are. The
  Windows toast has no click action today; note it as a later parity item.
- Spike first: a minimal delegate that posts and receives a click in a signed `.app`; a debug build
  without a bundle id may not show notifications. Do not promise click behavior before the spike.
- Tests: a manual checklist (window open, window closed, app quit, permission denied, Do Not
  Disturb), plus a unit test for the payload mapping.

### 7.11 Quick fixes (E17, E19, E20, E21, E22)

- **E20:** `KeyBinding::new("cmd-,", OpenSettings, …)` and `"cmd-."`; add a macOS
  `MenuItem::action("Settings…", OpenSettings)`. GPUI's `MenuItem::action` has no key-equivalent
  argument, so the menu is the discoverable path and the workspace binding is the actual chord;
  verify both separately. Localize the label when the language changes by re-installing the menus.
- **E22:** delete the three `SetTheme*` commands and update the palette test. Themes stay in
  Settings, where they belong.
- **E19:** thread `&mut Window` through `request_close_tab`/`close_tab_at` (or defer focus to the
  next frame) and call `focus_active` after the survivor is chosen. Keep the last-tab behavior
  (create/close) intact.
- **E17:** pass `maximized: bool` into `render_pane_header`; the icon helper takes a `selected`
  flag and paints `accent`/`accent_soft` when set. `split_focused_pane`, `duplicate_focused_pane`
  and `begin_async_ssh_split` clear `tab.maximized` and seed springs before the split.
- **E21:** `is_private()` + `P` badge, gated by `pane_header_fit` like `R`.

## 8. Work plan

Markers: `[ ]` not started · `[~]` partial · `[x]` done. Every stage is independently shippable.

### Stage 0 — Spikes, instrumentation and decisions (2–3 days)

- [ ] Harness profile: add named scenarios (tabs, blocks, floating, settings, shortcuts) and
  screenshot/input assertions to `scripts/visual_test.py`; no product code yet.
- [ ] Block-boundary repro: a script that runs `pwd`/`whoami`/`hostname`/`true` 20 times on Ghostty
  and alacritty, and a ConPTY one-line run on Windows; record the anchor min/max and prompt rows.
- [ ] Caret spike: overlay vs `gpui-base` patch; record the quality/maintenance trade-off.
- [ ] Notification spike: UNUserNotificationCenter delegate in a signed bundle; click delivery.
- [ ] Floating persistence decision: `PersistedTabState`/`LayoutTab` fields and schema versions.
- [ ] i18n inventory: count translatable strings per surface; confirm the first tranche.

Exit: a short decision note per spike in this document; no product behavior changed.

### Stage 1 — Localization foundation (3–4 days)

- [ ] `nexus-i18n` crate, `tr`/`tr_args`, `Language`, live switch, identity fallback.
- [ ] `AppConfig.language`, validation, settings Language row.
- [ ] `scripts/i18n_catalog.py` and `scripts/i18n_task.py`; static validation hook.
- [ ] First-tranche migration; `ru.json`; coverage report.
- [ ] Live switch test and a screenshot in English and Russian.

Exit: a Russian catalog exists, the app switches live, and every later stage can use `tr`.

### Stage 2 — Quick correctness and chrome (2–3 days)

- [ ] E20 (`cmd-,`, `cmd-.`, macOS Settings menu), E22 (remove theme commands).
- [ ] E19 (focus after tab close).
- [ ] E21 (private badge).
- [ ] E17 accent/reset on maximize (animation can land with Stage 6).
- [ ] E3 first pass: tab 12, tooltip 10, header 10.5; type scale module.

Exit: the four small defects are fixed with tests; the visual harness shows the new sizes.

### Stage 3 — Tab signals (2 days)

- [ ] `TabActivity` mapping, unread semantics, left-slot dot, clear on activation.
- [ ] Unit tests for the state machine; harness: background `sleep`, `false`, `true`.
- [ ] Ensure the active-tab dot does not duplicate the block status.

Exit: E1 acceptance.

### Stage 4 — Block boundaries and terminal correctness (4–6 days)

- [ ] Prompt-row anchor in `BlockAnchor` and the byte-boundary scanner.
- [ ] Alacritty clamp uses the anchor; Ghostty implements the same clamp.
- [ ] Ghostty variants of the coalesced-chunk and unterminated-output tests.
- [ ] One-line matrix on macOS; ConPTY one-line matrix on Windows.
- [ ] Unknown exit → neutral; remote enhanced Bash exit-code test.
- [ ] Hand the visual work (E7/E8/E23/E25) to Stage 5 once the boundary tests are green.

Exit: E14/E15/E16/E18/E23/E7/E8 acceptance; the 904/900 gates stay green.

### Stage 5 — Menus, dialogs, scroll and hover (3–4 days)

- [ ] Shared menu/dialog style; both close confirmations converted.
- [ ] Block menu coordinate conversion and clamping; split-pane UI test.
- [ ] Themed tail button with stable visibility; Windows click test.
- [ ] Optional hover fill, measured.

Exit: E10/E11/E24/E7/E8/E25 acceptance; screenshots in light/dark.

### Stage 6 — Floating panes and Git (5–7 days)

- [ ] `Tab.floating`, renderer filter, overlay card, drag/resize/clamp/focus.
- [ ] Float/Dock button replaces Duplicate; split/maximize docks first.
- [ ] Persistence fields and schema bumps; relaunch restore.
- [ ] Git badge states, clean review empty state, live refresh.
- [ ] Maximize animation and accent (finish E17).

Exit: E9/E12/E13/E17 acceptance; a floating pane survives relaunch.

### Stage 7 — Composer (2–3 days)

- [ ] Idle placeholder (i18n), no ghost overlap.
- [ ] Terminal cursor shape setting; composer caret choice per the Stage 0 decision.
- [ ] Light/dark screenshots.

Exit: E5/E6 acceptance.

### Stage 8 — Settings shortcuts and typography (4–6 days)

- [ ] Shortcut registry, runtime `clear_key_bindings` + `bind_keys`, config overrides.
- [ ] Recording UI, conflict detection, reset, search, groups.
- [ ] Type scale applied to settings, tabs, tooltips, menus.
- [ ] 158-A coordination: the page lives behind the `SettingsView` seam.

Exit: E2/E3 acceptance; the settings page matches the Rex reference closely enough for review.

### Stage 9 — Notifications (2–3 days)

- [ ] UNUserNotificationCenter bridge, authorization, delegate, payload.
- [ ] Click → activate window → select tab/pane.
- [ ] Fallback to the in-app toast; manual checklist.

Exit: E26 acceptance on a signed bundle.

### Stage 10 — Verification, docs, package (2–3 days)

- [ ] Full gates on macOS, Windows, Linux (native preferred; WSL documented).
- [ ] Visual evidence per stage; package verifiers.
- [ ] Report, CHANGELOG, roadmap status, any ADR (floating layout, localization, notification
  bridge, shortcut storage).
- [ ] Update the Windows/Linux README only if 159 changes user-visible behavior there.

Exit: the report is `SUCCESS` only if every E item is done; otherwise `PARTIAL` with the remaining
items and the reason.

## 9. Test matrix

| Layer | macOS | Windows | Linux |
|---|---|---|---|
| Tab activity state machine | required | required | required |
| Tab focus after close | required (harness) | required | required |
| Block boundary unit (alacritty + Ghostty) | required | required (alacritty) | required |
| One-line commands (`pwd`, `whoami`, `hostname`, `true`) | required | required (PowerShell) | required |
| SSH coalesced chunk / prompt row | required (fixture + live) | required (fixture) | required |
| Exit code known/unknown | required | required | required |
| Error fill contrast over all themes | required | required | required |
| Tail button click + no flicker | required | required (20 runs) | required |
| Block menu position in a split | required | required | required |
| Floating pane drag/resize/restore | required | required | required |
| Git badge states + live branch change | required | required | required |
| Shortcut record/apply/conflict | required | required | required |
| Localization switch + fallback | required | required | required |
| Notification click | required (manual) | n/a (no click action) | n/a |
| Package verifier | required | required | required |
| Visual screenshots | required | required (interactive session) | native desktop preferred; WSLg best effort |

Commands (repository root; Windows needs the MSVC environment):

```sh
cargo fmt --all -- --check
scripts/cargo-nexus.sh check --workspace --all-targets
scripts/cargo-nexus.sh test --workspace
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
python3 scripts/i18n_catalog.py --check
python3 scripts/i18n_catalog.py --report
scripts/package-macos.sh
scripts/package-windows.sh
scripts/package-linux.sh
```

Windows: `VsDevCmd.bat -arch=x64 -host_arch=x64`, then
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=%VCToolsInstallDir%bin\HostX64\x64\link.exe`; GUI/visual
runs need an interactive session (PsExec `-i <session>`), not SSH session 0. WSL: build on ext4, not
`/mnt/d`; apt dependencies, Rust 1.99.1, Zig 0.17.1; SOCKS proxy for slow downloads.

## 10. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Floating panes touch the daemon layout and both persistence schemas | layout corruption or lost panes | Optional fields with defaults; one writer; schema tests; restore gate |
| Prompt-anchor change alters block extents | clipped output or leaked prompt | Keep the old clamp as a fallback; golden tests for one-line, multi-line, unterminated and TUI |
| Ghostty and alacritty diverge | one engine fixes macOS only | Implement the same boundary tests on both; no engine-specific renderer logic |
| Block caret needs a dependency fork | maintenance and build risk | Stage 0 decides; ship the accent/beam first, block second |
| Shortcut overrides collide with OS or component bindings | a broken or unreachable chord | Validation, conflict UI, reserved list, `clear_key_bindings` + full rebuild |
| i18n migration is open-ended | half-translated UI | First tranche is explicit; coverage is reported; new strings must use `tr` |
| Notification permission is not granted in dev | no click evidence | Signed bundle spike; in-app fallback; manual checklist |
| Windows visual runs need an interactive session | no evidence from CI | Self-hosted/manual PsExec gate, as in 156E |
| Menu coordinate fix regresses tab/session menus | misplaced menus | Shared helper and screenshot tests for all three menus |
| Typography sweep breaks narrow layouts | clipping | Scale tokens, width tests, harness at 4 widths |

## 11. Open questions

1. **Execution order:** 159 before 158 (recommended), or 158-A phases 0–2 first and 159 after? The
   only hard dependency is the settings page host.
2. **Block caret:** overlay (cheap, block+bar) or `gpui-base` patch (true block, fork)? Decide in
   Stage 0; do not promise before.
3. **Floating layout transport:** add `FloatPane`/`DockPane` to `LayoutCommand` now, or persist the
   UI state with the tab snapshot until 156C-2 accepts commands? The first is cleaner; the second is
   smaller.
4. **Git refresh:** a 2 s idle check or a filesystem watcher? Prefer the cheapest correct option; do
   not poll remote panes.
5. **i18n coverage policy:** partial catalogs with a report, or a full-coverage gate per migrated
   surface? Recommend partial until the migration list is closed.
6. **Notification bridge:** `objc2-user-notifications` vs a tiny helper app? Prefer in-process; the
   helper only if objc2 cannot receive the click in a GPUI app.
7. **Tab dot semantics:** should a failed exit persist until the tab is activated, or fade after a
   timeout? Recommend persist-until-viewed, matching the current unread attention.
8. **Duplicate pane:** keep “duplicate” as a context-menu action after the header button becomes
   Float/Dock? Recommend yes, but it is not required by 159.

## 12. Non-goals

- No Windows named-pipe/daemon transport (156F).
- No new theme format, contrast policy or P3 palette (158).
- No full UI redesign; the Rex screenshots are the reference, not a pixel contract.
- No full translation of every string in this iteration; the first tranche plus the framework.
- No terminal mouse reporting, TUI input or scroll-model changes (separate track).
- No packaging changes except the verification scripts and README truthfulness.

## 13. References

- `docs/working/nexus-terminal-roadmap-152-158.md` — roadmap and 159 home.
- `docs/working/nexus-terminal-iteration-158-working.md` — cleanup/perf and 158-A (Settings window).
- `docs/working/nexus-terminal-iteration-154-working.md` — Rex settings, themes, deferred items.
- `docs/working/nexus-terminal-iteration-156C-working.md`, `docs/adr/0050-layout-ownership-before-cli-mutation.md`
  — layout ownership.
- `docs/working/nexus-terminal-iteration-156D-working.md`, `docs/adr/0054-client-resolved-terminal-colors.md`
  — client-resolved colors.
- `docs/working/nexus-terminal-iteration-156E-working.md` — packaging and Windows/Linux evidence.
- `docs/working/nexus-terminal-iteration-157-working.md` — remote transport and reconnect.
- `crates/nexus-ui/src/workspace.rs`, `pane.rs`, `actions.rs`, `theme.rs`.
- `crates/nexus-session/src/session.rs`, `terminal_surface.rs`, `ghostty_surface.rs`,
  `tests/windows_powershell_integration.rs`.
- `crates/nexus-domain/src/layout.rs`, `crates/nexus-activity/src/lib.rs`.
- `crates/nexus-ssh/src/openssh.rs`, `crates/nexus-terminal/src/projection.rs`.
- `crates/nexus-ui/src/desktop_notifications.rs`.
- `scripts/visual_test.py`, `scripts/static-validate.py`.
- External reference (local checkout, not a path in this repository): the InkVault i18n module,
  `assets/locales/ru.json`, `scripts/i18n_catalog.py`, `scripts/i18n_task.py`.
- Visual references: `tmp/rex2.png`, `tmp/rex_settings/6.png`.

## 14. Implementation log (checkpoint 1, 2026-12-09)

> This section is the compression-safe continuation point. Read section 14 first after a context
> loss, then run `git status` and `git diff --stat`, then continue with “Next steps” below.
> The tree is **not committed** yet. Branch: `packaging/windows-linux`. Baseline was `bde1b63`
> (planning commit); all code below is uncommitted on top of it.

### 14.1 Decisions taken for implementation

| Question | Decision | Reason |
|---|---|---|
| Execution order | 159 now, remaining 158 after | User asked for full 159; cleanup budgets must follow UI churn |
| Block caret | Stage 0 spike still open; no `gpui-base` fork yet | Overlay is the safe first option; do not fork before measuring |
| Floating layout transport | UI-local `HashMap<TabId, FloatingPane>` first; persistence to be added after the renderer works | Keeps the daemon single-writer invariant; avoids a protocol/schema change mid-iteration |
| Git refresh | 2 s `.git/HEAD`/ref check behind the 1.5 s cache | Cheapest correct option; no watcher dependency |
| i18n coverage | Partial catalogs with a coverage report | Migration is open-ended; audit fails only on dead keys, duplicates and slot mismatches |
| Notification bridge | GPUI already ships `SystemNotification` + `UNUserNotificationCenter` on macOS | No new dependency; use `cx.show_system_notification` and `cx.on_system_notification_response` |
| Tab dot semantics | Persist unread until the tab is activated | Matches existing `BackgroundCompletionAttention` |

### 14.2 Completed in this checkpoint

**i18n foundation (E4 partial)**
- New crate `crates/nexus-i18n` (`Cargo.toml`, `src/lib.rs`, `assets/locales/ru.json`).
  English is the message id; `tr`/`tr_args`, `Language::{En,Ru}`, `set_language`, `available`,
  `catalog_len`, identity fallback, malformed-catalog fallback.
- Workspace member added to root `Cargo.toml`; `nexus-domain` and `nexus-ui` and `nexus-app`
  depend on it. `AppConfig.language: nexus_i18n::Language` added in
  `crates/nexus-domain/src/config.rs`.
- `scripts/i18n_catalog.py` (`--check`, `--report`) and `scripts/i18n_task.py`
  (`--export`, `--import`, `--dry-run`). The catalog audit scans literal `tr(...)` calls plus
  palette `command!("id", "Label", …)` labels and settings nav labels.
- `scripts/static-validate.py` gained `iteration_159_contracts()`: validates `ru.json`, rejects
  the old `cmd-comma` spelling and requires `cmd-,`.
- Settings → General shows a Language row only when `available().len() > 1`; switching calls
  `choose_language` → `set_language` + save. Palette labels, settings nav/title/description,
  app menu labels, and the Settings menu item use `tr`.
- Current catalog: **27 translated / 67 scanned source ids = 40.3%**. `--check` passes. The
  catalog was deliberately trimmed to used ids so the dead-key audit stays green while migration
  continues.

**Quick fixes (E17, E19, E20, E21, E22)**
- `actions.rs`: `cmd-comma` → `cmd-,`, added `cmd-.`; removed the three `SetTheme*` actions and
  palette commands; replaced the old palette test with `iteration_148_has_vertical_tab_and_layout_commands`,
  `iteration_159_removes_theme_commands_from_the_palette`, and
  `iteration_159_settings_chords_parse_and_dispatch` (asserts `Keystroke::parse` yields `,`/`.`,
  not the named key `comma`).
- `workspace.rs`: removed `SetTheme*` handlers/imports/`on_action` registrations; added
  `focus_after_tab_close` (set by `close_tab_at`, consumed at the start of `Render::render` to call
  `focus_active`).
- `pane.rs`: `is_private()`; `render_pane_header` shows a gray `P` badge with tooltip, gated by
  new `PaneHeaderFit.private` (`at(240.0)`).
- Maximize icon is accent-tinted when `tab.maximized == Some(pane)`; `seed_maximize_restore_for_split`
  seeds the same springs as unmaximize and is called by `split_focused_pane` and
  `duplicate_focused_pane`.
- `nexus-app/src/main.rs`: `nexus_i18n::set_language(config.language)` before tracing; macOS app
  menu now has `MenuItem::action("Settings…", OpenSettings)`; `OpenSettings` exported from
  `nexus-ui`.

**Tab activity (E1)**
- `pane.rs`: public `TabActivity { Idle, Running, SucceededRecently, FailedRecently }` and
  `PaneView::tab_activity()` derived from `has_running_job()` + `background_completion_attention`.
- `workspace.rs`: horizontal and vertical tab pills render a 6 px left dot for any non-idle
  activity (`Palette::accent` running, `success`, `danger`). The old `background_completion_failed`
  path was removed from the tab slot.

**Terminal block boundaries (E14/E15/E16 partial)**
- `BlockAnchor` (both `terminal_surface.rs` and `ghostty_surface.rs`) gained
  `prompt_absolute_line: Option<i64>`.
- New `TerminalSurfaceHandle::note_prompt_row_at_cursor()` dispatches to both engines. The
  alacritty implementation records `scroll_total + cursor.line`; Ghostty records
  `trimmed_total + cursor_screen_y()`.
- `TrustedCommandBoundaryScanner` now reports both trusted `event=A` (`PromptStart`) and
  `event=C` (`CommandStart`). `advance_terminal_with_lifecycle_boundaries` calls
  `note_prompt_row_at_cursor()` at A and the existing confirm at C.
- Alacritty freeze clamps `max_absolute_line` to `prompt_absolute_line - 1` when that stays above
  `min_absolute_line`, with the old cell/cursor heuristic as fallback. Ghostty
  `frame_for_completed_block` now actually uses `prompt_cells`/`prompt_under_cursor` and applies
  the same clamp (the parameters were previously ignored).
- New tests:
  - `trusted_scanner_reports_prompt_and_command_boundaries` (session.rs) — passes.
  - `prompt_anchor_excludes_the_next_prompt_row_on_both_engines` (terminal_surface.rs) — passes
    for alacritty; the Ghostty arm is compiled only with `--features vt-ghostty`.
- Existing alacritty coalesced/unterminated tests were not modified.

**Unknown exit + error block (E18/E23/E25)**
- `completed_exit_color(Option<i32>)`: `Some(0)` success, `Some(nonzero)` danger, `None` muted.
  Used by the live block and the virtual renderer; new unit test
  `unknown_exit_code_is_neutral_not_success`.
- `Palette::danger_surface()` = theme `danger` at 7% alpha; `Palette::danger_border()` = 45%.
  Failed block fill/border switched from the solid `danger_soft` to these tokens.
- Output blocks now have a cheap hover fill: foreground 2% (danger 10% on failed blocks), disabled
  for focused/selected blocks. Not measured yet.

**Tail affordance (E7/E8)**
- Visibility no longer depends on `hovered_timeline_block`/`hovered_scroll_to_bottom_block`.
  New `timeline_tail_affordance_block()` picks the active (or newest) block and asks
  `timeline_block_needs_scroll_to_bottom`. The control stays visible while the tail is off-screen,
  which removes the Windows blink/click loss; the button remains themed
  (`surface_raised`/`border`/`foreground`) and 30 px.

**Block menu coordinates (E24)**
- `PaneView` gained `content_bounds: Rc<Cell<Option<Bounds<Pixels>>>>`, recorded by a prepaint
  canvas on the pane root; the root is now `.relative()`.
- `render_block_menu_overlay` converts `MouseDownEvent` window coordinates to pane-local by
  subtracting `bounds.origin`, uses the pane's own width/height for flip/clamp, and no longer
  subtracts the 42 px top bar.

**Menus and dialogs (E10/E11 partial)**
- Both close confirmations (tab and session) and the SSH-auth/workspace modals now use a themed
  scrim `rgba_opacity(Palette::background(), 0.55)` instead of the hardcoded `0x0000_0099` /
  `0x0000_00aa`.
- Tab and session close panels use `rounded_xl`.
- `dialog_button` is now a normal `surface` button with `border` (or danger 45% border) and
  `danger` text for destructive actions, instead of a solid red fill. Hover raises the surface.

**Floating pane (E9 partial, in flight)**
- Added `FloatingPane { pane_id, rect: FloatingRect { x, y, width, height } }`,
  `FloatingDragState`, and `WorkspaceView` fields `floating_panes: HashMap<TabId, FloatingPane>`,
  `floating_drag`, `tab_group_bounds`.
- `PaneHeaderAction::Duplicate` renamed to `Float` (“Float / Dock Pane”); the button calls
  `toggle_floating_pane`; split/duplicate paths call `seed_maximize_restore_for_split` and
  `dock_floating_pane` will be called by the remaining split paths.
- `toggle_floating_pane` centers a 68% × 62% card, clamps to ≥320×200, clears maximize, focuses
  the leaf. `dock_floating_pane()` and `active_floating_pane()` exist.
- **Not wired yet:** `render_tab_group` does not pass the floating pane to `render_split_node`, the
  floating card is not rendered, drag/resize handlers are not attached, and persistence is not
  added. The code currently compiles because these are unused methods/fields, but E9 is not usable.

### 14.3 Verification run (checkpoint 1)

| Command | Result | Notes |
|---|---|---|
| `scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` | passed | after all edits in 14.2 except the floating renderer; finished in 7.12 s |
| `scripts/cargo-nexus.sh check -p nexus-session` | passed | after the prompt-anchor changes |
| `scripts/cargo-nexus.sh test -p nexus-session -- prompt_anchor` | passed | 1 test, default alacritty engine |
| `scripts/cargo-nexus.sh test -p nexus-session -- trusted_scanner` | passed | scanner A/C test |
| `scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty -- prompt_anchor` | not run / failed to build | `nexus-vt-ghostty/build.rs` panics: prebuilt libghostty-vt is not staged in this environment |
| `python3 scripts/i18n_catalog.py --check --report` | passed | 27 translated / 67 ids, 40.3% |
| `python3 scripts/i18n_task.py --export --language ru --out /tmp/nexus-i18n-test` | passed | 37 rows exported |
| `python3 scripts/i18n_task.py --dry-run --language ru --input …` | passed | 3 translations valid in the test payload (most were empty) |
| `cargo metadata --config 'resolver.lockfile-path="Cargo.lock"'` | passed | added `nexus-i18n` to the checked-in `Cargo.lock` (11 insertions, patch source/checksum lines preserved) |

Not run yet: full `cargo test --workspace`, clippy, `cargo fmt --check`, `scripts/static-validate.py`
after the latest edits, Windows build/tests, visual harness, packaging.

### 14.4 Next steps (resume here)

1. **Finish floating pane renderer (E9).**
   - Add a `floating: Option<PaneId>` parameter to `render_split_node` and return an empty flex
     cell for that leaf; pass `self.active_floating_pane().map(|f| f.pane_id)` from
     `render_tab_group`.
   - Render `self.render_floating_pane(floating, window, cx)` after the body: absolute card at
     `rect`, `shadow_lg`, `z_index`, reusing `render_pane_card`/`render_pane_header`.
   - Attach `on_mouse_down` on the floating header title to set `floating_drag`; add
     `on_mouse_move`/`on_mouse_up` on the tab-group root to move and clamp the rect. Add a
     bottom-right resize handle using the same state with `resizing: true`.
   - Call `dock_floating_pane()` at the start of `split_focused_pane`, `duplicate_focused_pane`,
     `toggle_maximize_pane`, and `begin_async_ssh_split`.
   - Remove the map entry when a tab closes (`close_tab_at`) and when the floating leaf closes.
   - Persist later (see 14.5); do not claim E9 done before drag/resize/restore are verified.
2. **Compile + focused tests** after the floating wiring; fix borrow/lifetime issues.
3. **Remaining items in this order:** E2/E3 shortcuts+typography (Stage 8), E5/E6 composer
   (Stage 7), E12/E13 git badge (Stage 6), E26 notifications (Stage 9), E10/E11 focus trap and
   shared menu recipe, E15/E16 Windows/macOS matrices.
4. **Full gates** (`cargo test --workspace`, clippy, fmt, static validation, visual harness) and
   the Windows host run; then write the report/ADR and update CHANGELOG/roadmap.

### 14.5 Known risks / open items from this checkpoint

- Floating persistence is **not** implemented; the current map is memory-only. The planned
  schema is topology 5 / layout 3 with `#[serde(default)]` fields, but do not bump until the
  renderer and restore path are verified.
- `content_bounds` is recorded by a canvas child; verify it is populated before the first
  right-click in a fresh pane (the fallback uses the full window).
- Ghostty tests cannot run here without the prebuilt `libghostty-vt`; the Ghostty clamp is
  code-reviewed and compiled only in a feature build on a host that has the library.
- The i18n catalog is intentionally partial. New/changed user-visible strings must use `tr` or
  the catalog audit will report a dead key.
- No code is committed yet; `git diff` is the review surface. `main` remains `07f51f0`.

## 15. Implementation log (checkpoint 2, 2026-12-09)

> Read this section after a context loss. Checkpoint 1 (section 14) still describes the
> foundation; this section covers the second implementation pass. The tree is still **not
> committed**. Branch: `packaging/windows-linux`; baseline planning commit `bde1b63`.
> Follow-up architecture for the shortcut registry and the optional Lua layer:
> `docs/working/nexus-terminal-iteration-160-working.md`.

### 15.1 E9 floating pane (renderer complete, persistence deferred)

- `FloatingPane { pane_id, rect }`, `FloatingDragState`, `FloatingDragPayload`/`Preview` live in
  `workspace.rs`. `WorkspaceView` owns `floating_panes: HashMap<TabId, FloatingPane>`,
  `floating_drag`, `tab_group_bounds`.
- The leaf stays in the split tree. `render_split_node` takes `floating: Option<PaneId>` and
  returns an empty flex cell for that leaf; an axis skips it (including its divider) so the
  surviving panes expand. `split_node_is_floating` is the shared predicate.
- `render_tab_group` records its bounds with a canvas, passes the floating leaf, and renders
  `render_floating_pane` above the body: absolute card at `rect`, `shadow_lg`, `rounded`,
  `overflow_hidden`, resize handle in the bottom-right corner.
- Dragging: the pane header title container is focusable by id only when floating; `on_mouse_down`
  seeds `floating_drag` and `on_drag(FloatingDragPayload)` starts the gesture. The tab-group root
  has `on_drag_move` (calls `update_floating_drag`), `on_mouse_up`, `on_mouse_up_out` to clear.
- Pure helpers `floating_moved_rect` / `floating_resized_rect` clamp to the tab body and enforce
  the 320×200 minimum. Tests `floating_move_clamps_to_the_tab_body` and
  `floating_resize_keeps_a_usable_minimum_and_stays_inside_the_tab` pass.
- Dock-before-layout-change is wired into `split_focused_pane`, `duplicate_focused_pane`,
  `toggle_maximize_pane` and `begin_async_ssh_split`. Closing the floating leaf removes the map
  entry in `close_focused_pane`; closing the tab removes it in `close_tab_at`.
- **Still missing:** persistence across relaunch. The map is memory-only; the planned schema is
  layout version bump with `#[serde(default)]` (see 160 worklog). Do not mark E9 fully done.

### 15.2 E2 shortcut registry (Rust layer; Lua deferred to 160)

Decision after researching the installed Rex app, its `init.lua` (`rex.bind("cmd+k", ...)`), the
Rex resolved-keymap JSON (`{action, keys, source}` layers: default / init.lua / recorded), Ghostty
(keybind config lines, no scripting) and `tmp/LUA_CONFIG_LAYER_RECOMMENDATIONS.md`:

- **159 ships a Rust keymap registry, not a Lua layer.** The registry is the compile target a Lua
  loader will feed in 160. This keeps 159 reviewable and avoids a second config writer.
- `nexus-ui/src/actions.rs`:
  - `ShortcutSpec { id, label, group, context, default_chord, action_name, make }` and the
    `SHORTCUTS` table (25 workspace/pane/view actions, single primary binding each).
  - `platform_chord(macos, other)` keeps platform defaults readable.
  - `effective_shortcut(overrides, spec)`, `shortcut_spec(id)`, `shortcut_display(chord)`.
  - `apply_shortcut_overrides(cx, overrides)`: snapshot the live keymap, drop only the actions in
    `SHORTCUTS`, `clear_key_bindings()`, restore everything else (component + non-rebindable
    defaults), then re-add one binding per spec. This is a full live rebuild without re-running
    component registration and without `Unbind`/`NoAction` residue.
  - `validate_shortcut`: GPUI parse, modifier requirement (function keys exempt), macOS reserved
    chords, conflict against the effective chord of the same context using `chords_equal` (parsed
    key + modifiers, so `cmd-alt-x` and `alt-cmd-x` conflict).
  - `chord_from_keystroke`: canonical `ctrl-alt-cmd-shift-key` for config storage.
  - `init` loads `AppConfig::load_or_default().shortcuts` and applies it before the first window.
- `AppConfig.shortcuts: BTreeMap<String, String>` with `#[serde(default)]`.
- Settings UI (`render_shortcut_settings`, `render_shortcut_row`, `render_shortcut_capture`):
  grouped rows, effective chord, default/custom source, Record, per-row Reset, Reset all, filter
  input, Copy as Lua. Recording captures `KeyDownEvent` on the settings root (focus handle
  `shortcut_capture`); Esc cancels, bare modifiers keep waiting, conflicts show a notice.
- Tests: `iteration_159_shortcut_specs_are_unique_and_parse`,
  `iteration_159_shortcut_conflicts_are_rejected`,
  `iteration_159_shortcut_chords_normalize` (all pass).
- Known limitation to document in the report: rebinding replaces the action's single primary
  binding; actions with several context aliases (history, quick open) are deliberately not in the
  rebindable table yet. 160 removes this limitation by making aliases part of the spec.

### 15.3 E3 type scale

- `theme::TextScale::from_ui_font_size` is the single scale: `body`, `rem` (×1.1), `tab` (×1.1),
  `pane_header` (×0.95), `settings_title` (×1.7), `settings` (×1.0).
- `window.set_rem_size` now uses `TextScale::rem()` in `new_with_config` and after settings save,
  so gpui-component `text_sm`/`text_xs` (tooltips, inputs) follow the UI font size instead of a
  fixed 16 px rem. Tooltips are now smaller than tab labels.
- Applied to the workspace root, horizontal/vertical tab labels, pane header title,
  `section_title`, settings description and shortcut rows.
- Screenshots at 4 pane widths / 2 zooms are still pending.

### 15.4 E5/E6 composer hint and cursor

- E5: an idle, ready composer shows `tr("Type a command")`; the starting state keeps
  “Type while shell starts”. The hint is hidden when a ghost/tip/workspace-search is present, so it
  cannot overlap completion text. `ru.json` gained `"Type a command": "Введите команду"`.
- E6: `Palette::terminal_cursor()` / `terminal_cursor_text()` expose the theme tokens.
  `TerminalCursorOverlay` carries `style` + `text_color`; the paint path draws a full cell (Block),
  a 1.5 px bar (Beam) or a 2 px bottom line (Underline), and a block cursor paints the glyph with
  the cursor-text color. Settings → Terminal gained a Beam / Block / Underline row.
  The composer caret stays gpui-base's beam (documented); its color already comes from the theme
  accent via `apply_component_theme`.

### 15.5 E12/E13 git badge and live refresh

- `GitBadge { Clean { branch }, Changes { files, additions, deletions } }` and
  `git_badge_for(&GitContext)` in `pane.rs`. No repository → `None`; clean → branch (shortened to
  28 chars); dirty → counts; detached head → short hash via `display_branch()`.
- The pane header renders the branch with a `⎇` glyph for clean repositories; the counts keep the
  old layout. Clicking either opens Git Review.
- Live refresh: `git_watch_signature(cwd)` walks to the repository root, reads `.git/HEAD` (and
  the ref file, and the `gitdir:` pointer for worktrees) without running git. A per-pane 2 s timer
  skips inactive panes and disabled git, and calls `request_git_refresh` with the 1.5 s cache
  invalidated when the signature changes.
- Tests: `iteration_159_git_badge_hides_no_repo_and_shows_branch_when_clean`,
  `iteration_159_git_watch_signature_tracks_head_and_ref` (pass).

### 15.6 E26 macOS notification click

- On macOS the completion notification now goes through
  `cx.show_system_notification(SystemNotification { tag, ... })` instead of `osascript`, so macOS
  attributes it to Nexus and not Script Editor. Tag format:
  `nexus-completion:<session_id>:<pane_key>`.
- `workspace.rs` keeps a thread-local `WeakEntity<WorkspaceView>` (set in `new_with_config`) and
  exports `focus_notification_target(tag, cx)`: activates the app, activates the first window,
  finds the session/tab/pane by tag and focuses it.
- `nexus-app/src/main.rs` registers `cx.on_system_notification_response`: activate app, focus the
  tagged pane, or reopen a window when none exists. `desktop_notifications.rs` remains the
  Windows/Linux notifier (macOS-only dead-code allowances added).
- Still pending: a manual click test from a bundled `.app` (dev `cargo run` cannot register with
  `UNUserNotificationCenter`).

### 15.7 Verification after checkpoint 2

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` | passed, no warnings |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib -- iteration_159` | 5 shortcut/settings tests passed |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib -- floating_` | 2 clamp tests passed |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib -- iteration_159_git` | 2 git tests passed |

### 15.8 Remaining 159 work

1. E10/E11: one shared menu/dialog recipe and the dialog focus trap.
2. E15/E16: Windows one-line and macOS one-line matrices; Ghostty feature test on a host with the
   prebuilt library.
3. E9 persistence (layout schema bump) — see the 160 worklog for the design.
4. Full gates: `cargo fmt --check`, workspace tests, clippy, static validation, i18n audit, visual
   harness; then Windows/WSL checks.
5. Report, CHANGELOG, roadmap. ADRs for implemented decisions are already written; see 15.9.

### 15.9 ADRs written for this iteration

Only decisions that are implemented have ADRs; planned 160 work has none.

- ADR-0056 `0056-config-driven-keymap-registry.md` — keymap registry and selective rebuild.
- ADR-0057 `0057-floating-panes-over-split-tree.md` — floating presentation over the split tree.
- ADR-0058 `0058-macos-notification-focus-routing.md` — GPUI notification bridge and tag routing.
- ADR-0059 `0059-localization-runtime.md` — English ids, partial catalogs, audit.
- ADR-0060 `0060-prompt-anchored-block-boundaries.md` — trusted OSC 133;A anchor.
- ADR-0061 `0061-git-status-signature-polling.md` — 2 s `.git` signature polling.
- ADR-0062 `0062-tab-activity-projection.md` — tab dot projection and unread semantics.
- ADR-0063 `0063-type-scale-and-cursor-tokens.md` — TextScale, rem, terminal cursor tokens.

The 160 worklog references these and defers the Lua-layer ADR until the loader exists.

## 16. Implementation log (checkpoint 3, 2026-12-09)

> Read this section after a context loss. Checkpoints 1 (section 14) and 2 (section 15) still
> describe their own state; this section records what changed after them.

### 16.1 E10/E11: modal keyboard trap and one scrim token

- `WorkspaceView::active_close_confirmation`, `cancel_close_confirmation` and
  `confirm_close_confirmation` make the two close dialogs modal: the root `capture_key_down`
  handler swallows every key while a dialog is open, maps Escape to cancel and Enter to the
  destructive action, and never forwards a key to the terminal behind the scrim. The dialog
  buttons call the same two methods, so Enter and a click cannot diverge.
- The OSC 52 clipboard prompt was the last hardcoded `rgba(0x0000_0099)` scrim; it now uses
  `rgba_opacity_local(Palette::background(), 0.55)` and `rounded_xl`, matching the menu/dialog
  recipe (`surface_raised`, `border`, `rounded_lg`/`rounded_xl`, `shadow_lg`, `occlude`).
- Theme commands were already removed from `Cmd+P`; menus keep the shared recipe.

### 16.2 E15/E16: prompt anchor hardened on one-line and empty output

The trusted-A clamp in `terminal_surface.rs` and `ghostty_surface.rs` is now unconditional when a
`prompt_absolute_line` is recorded. An empty-output one-line command (`true`, a silent builtin)
puts C and A on the same row; the previous "only clamp above the extent floor" rule kept the prompt
row. Both surfaces now emit an explicitly empty range in that case:

- alacritty `frame_for_block_locked` skips the snapshot when
  `prompt_absolute_line - 1 < min_absolute_line` instead of letting `snapshot_rows_incremental`
  force `end >= start`;
- Ghostty suppresses the legacy `end.max(cursor_row)` extension when a prompt anchor exists, so
  the excluded prompt row cannot come back.

Tests:

- `crates/nexus-session/src/session.rs` —
  `coalesced_one_line_commands_never_freeze_the_prompt_across_repeats`: `pwd`, `whoami`,
  `hostname`, `true` × 20 repeats through the real `TrustedCommandBoundaryScanner` and
  `advance_terminal_with_lifecycle_boundaries`, asserting the exact body and no prompt leak.
  Alacritty passes; the Ghostty arm is compiled only with the feature and needs the prebuilt
  `libghostty-vt`.
- `crates/nexus-session/tests/windows_powershell_integration.rs` —
  `windows_powershell_one_line_output_never_leaks_the_next_prompt`: five rounds of a one-line
  `Write-Output`, asserting the block carries its token and no `PS ` row. Windows-only; not run on
  this host.

### 16.3 Verification after checkpoint 3

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh test -p nexus-session --lib` | 76 passed, 0 failed |
| `scripts/cargo-nexus.sh test -p nexus-session` | all runnable targets passed |
| `scripts/cargo-nexus.sh check -p nexus-ui -p nexus-app` | passed, no warnings |
| `scripts/cargo-nexus.sh clippy -p nexus-session -p nexus-i18n --all-targets -- -D warnings` | passed |
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed (after formatting `workspace.rs` and the i18n test imports) |
| `scripts/cargo-nexus.sh check -p nexus-session --features vt-ghostty` | blocked: `GHOSTTY_VT_LIB_DIR` is unset (no prebuilt library on this host) |

Clippy also fixed two pre-existing `nexus-i18n` lints: a redundant `as u8` cast on
`Language::index()` and a single-element `for` loop in `available()`.

### 16.4 Remaining before the report

1. E9 persistence (layout schema bump with fractions and `#[serde(default)]`) — designed in the
   160 worklog, deferred from 159.
2. Ghostty run of the one-line matrix on a host with `libghostty-vt`.
3. Windows/WSL verification of the whole iteration, including the new one-line test.
4. Full workspace tests, `scripts/static-validate.py`, `python3 scripts/i18n_catalog.py --check
   --report`, visual harness screenshots for E2/E3/E5/E6/E9/E12/E21/E23/E24/E25.
5. Report, CHANGELOG, roadmap; commit only after review.

## 17. Implementation log (checkpoint 4, 2026-12-09)

> Read this after a context loss. Sections 14–16 remain accurate for their own checkpoints; this
> section records the review fixes made after checkpoint 3.

### 17.1 Windows regression found by the real ConPTY run

The first Windows run showed that the unconditional trusted-A clamp from checkpoint 3 was too
aggressive on ConPTY: the two output tests
(`windows_powershell_block_carries_the_command_output` and the new one-line test) timed out with
`blocks=1` because the frozen body was empty. ConPTY delivers the OSC 133 markers *before* the
output rows, so the A row recorded in `prompt_absolute_line` is stale by settle time.

Fix: `frame_for_completed_block` now treats `prompt_under_cursor = true` (the deferred settle path)
as authoritative and replaces the stored A row with the current cursor row before clamping. A
stale trusted anchor no longer wins over the prompt the shell actually drew under the cursor.
Added `deferred_settle_prefers_the_prompt_under_the_cursor_over_a_stale_anchor` in
`terminal_surface.rs`; the macOS `nexus-session` suite is green (78 tests).

Also fixed the Windows-only clippy gate: `nexus-output-store`'s non-Unix `secure_directory` /
`secure_file` keep the Unix signature and now carry
`#[allow(clippy::unnecessary_wraps)]`. This was pre-existing, not a 159 regression.

The second Windows run exposed the *head* half of the same ConPTY ordering: the trusted C can
arrive before the echoed command row, so the boundary anchored on the prompt row and late echo
damage lowered the block floor onto `PS C:\Users\example> Write-Output …`. Two guards now keep it
out:

- `anchor_block_at_cursor_locked` floors the confirmed C row at the `begin_block` anchor (the row
  after the submit prompt), so a stale C cannot move the start upward;
- the deferred settle path raises `min_absolute_line` back to the output boundary before freezing,
  because the late output/echo damage can still lower it.

New regression test: `conpty_marker_before_echo_keeps_the_prompt_and_echo_out_of_the_block`.
`nexus-session` is green at 78 tests.

### 17.2 E27/E28: compact composer selectors and hover

`render_overlay` gained a `compact` mode that covers `History`, `WorkspaceSearch` and
`Completion`:

- one 28 px row per candidate, no header, no footer, no two-sided badge column;
- `Palette::background()` card with one border and the same `shadow_md` as quick open;
- terminal mono family (`resolved_font_family`) and the composer's
  `effective_terminal_font_size()` for both the primary row and the filter placeholder;
- the filter input is borderless and uses the same mono size (completion needs its own query
  because the candidate text is not the shell draft);
- non-selected rows get `.hover(surface_raised)` with `cursor_pointer`, shared by Tab completion,
  Cmd+T quick open and Cmd+R history; the accent-selected row keeps `accent_soft`.

`scripts/visual_test.py` also gained `--input-startup-ms`, because the visual harness sent input at
2.5 s while the isolated zsh prompt was ready only around 11 s; without it the scripted Tab never
reached the composer.

Evidence: `/tmp/nexus-visual-tab-before` (old loaded card), `/tmp/nexus-visual-tab-after3`
(compact mono selector), `/tmp/nexus-visual-quickopen-after2` (quick open unchanged).

### 17.3 macOS verification after checkpoint 4

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh test --workspace` | 80 suites, 0 failed |
| `scripts/cargo-nexus.sh test -p nexus-session --lib` | 78 passed, 0 failed |
| `scripts/cargo-nexus.sh test -p nexus-ui --lib` | 274 passed, 0 failed |
| `scripts/cargo-nexus.sh fmt --all -- --check` | passed |
| `python3 scripts/static-validate.py` | passed |
| `python3 scripts/i18n_catalog.py --check --report` | 28/68 translated (41.2 %), no dead keys |
| Visual: `/tmp/nexus-visual-tab-before` → `-tab-after3` | old loaded card → compact mono single-line selector |
| Visual: `/tmp/nexus-visual-quickopen-after2` | Cmd+T keeps the same compact geometry and mono size |

### 17.4 WSL Linux verification

Same commit (`e652c42`), shallow clone on ext4 (not `/mnt/d`), Rust 1.99.1:

| Command | Result |
|---|---|
| `check -p nexus-session -p nexus-i18n -p nexus-output-store` | passed |
| `test -p nexus-session --lib` | 78 passed, 0 failed |
| `check -p nexus-ui -p nexus-app` | passed (2 m 36 s) |

### 17.5 Icon candidates (low priority)

Five bright candidates were generated next to the shipping icon; `assets/icons/NexusTerminal.icns`
and the current PNG/SVG are untouched. Stops are authored in OKLCH and converted to sRGB by
`tools/icons/generate_icon_variants.py`, which emits SVG plus 1024/512/256 PNGs and a contact sheet.
Variants: Aurora (pink→violet→cyan→mint), Solar Flare (lime→amber→coral→pink), Electric
(blue→cyan→mint), Lagoon Glass (teal→blue→violet with a translucent inner panel) and Orchid
(magenta→pink→orange→amber). Each has a white terminal mark, a subtle accent cursor dot, a glass
sheen, low-opacity grain and the macOS squircle radius. Regenerate with `just icons-variants` /
`make icons-variants`. The preview is `assets/icons/candidates/preview.png`; selection is deferred.

### 17.6 Remaining after checkpoint 4

1. Ghostty run of the one-line matrix on a host with `libghostty-vt`.
2. Floating-pane persistence (E9) — designed for 160-F.
3. Remaining visual screenshots listed in 16.4 and the frame-budget hover measurement.
4. Bundled-`.app` notification click test.
5. Widen the Russian catalog beyond 28/68 ids.
6. Report/CHANGELOG/roadmap are written; icon selection is deferred.


## 18. Follow-up fixes after checkpoint 5

### 18.1 Hosts manager responsive grid

The hosts manager is now a row-first wrapping grid instead of a stacked list. Breakpoints are
derived from the window width: one full-width card below 900 pt, two columns from 900 pt, three
from 1400 pt. Cards keep normal 8 pt gaps, the grid starts at the content edge, and the page
budget subtracts the scrollbar gutter so two cards never wrap into one column. The math lives in
`hosts_grid_columns` / `hosts_grid_card_width` and is covered by two unit tests
(`hosts_grid_uses_one_two_and_three_columns_at_the_documented_breakpoints`,
`hosts_grid_cards_fit_one_row_without_wrapping`).

Visual evidence: `/tmp/nexus-visual-159-hostgrid10` (960 pt, two columns), `-hostgrid14` (1450 pt,
three columns), `-hostgrid-narrow` (700 pt, one column). All fill horizontally before wrapping.

The hosts-screen text was harmonized: host name 11.5, search input 11.5, toolbar buttons 10.5,
saved count 10.0, status 9.5, address 10.0, section title 13.0, empty-state title 11.5. The
toolbar wraps at narrow widths so "+ New host" is never clipped (evidence:
`/tmp/nexus-visual-159-narrow-toolbar/narrow.png`).

### 18.2 Vivid platform tiles

The solid dark platform square became a 135-degree Oklab gradient tile with a white platform SVG,
matching the settings section icons. Glyphs are individual Simple Icons SVGs (CC0) compiled in
with `include_bytes!`; no icon-pack dependency was added. `server.svg` and `windows.svg` are local
drawings. The label next to the tile uses a brighter companion accent so it stays readable on the
dark chrome.

Evidence: `/tmp/nexus-visual-159-platforms/platforms.png` shows all eleven platforms (server,
Linux, Ubuntu, Debian, Fedora, RHEL, CentOS, Alpine, Arch, macOS, Windows).

### 18.3 Classic SSH presentation

A classic SSH pane now shows a static grey `Classic` badge in the pane header: no pointer cursor,
no hover, no click handler, and a tooltip explaining that block mode needs Bash integration on the
remote host. Enhanced/local panes keep the working `Blocks`/`Classic` toggle. Evidence:
`/tmp/nexus-visual-159-classic-badge/classic.png`.

### 18.4 SSH closed state is a bottom-right alert

The centered yellow modal was replaced by a bottom-right alert built like the reconnect toast:
`surface_raised`, tinted border, rounded-xl, shadow, icon circle, title, host, detail and a hint.
It no longer blanks the tab and stays visible on direct (classic) SSH tabs. Evidence:
`/tmp/nexus-visual-159-ssh-alert/connected.png`.

### 18.5 Windows SSH fallback actually opens the default shell

The earlier Windows guard only covered hosts explicitly marked `platform = "windows"`. An
auto-detected Windows host with Git Bash or WSL `bash` on PATH answered the Bash probe with
`uname = Linux`, so the POSIX launcher was injected into cmd and died on `true`. The probe now
starts with `unset NEXUS_WINDOWS &&`; cmd/PowerShell short-circuits before `bash`, the probe
fails, and the pane falls back to a live classic shell. Unit tests:
`enhanced_probe_is_guarded_against_non_posix_shells`,
`bash_probe_rejects_git_bash_behind_a_windows_openssh_server`,
`bash_probe_accepts_linux_uname`.

Live evidence: `/tmp/nexus-visual-159-ssh-win2/output.png` and
`/tmp/nexus-visual-159-classic-badge/classic.png` show the Windows banner and `C:\Users\example>`
prompt in a Classic pane, with no injected-command error.

### 18.6 Enhanced Linux exit codes and signals

Against a local Ubuntu 24.04 sshd container and a real Linux host:

| Case | Result |
|---|---|
| `false` | red dot, `exit 1`, faint red block fill (`/tmp/nexus-visual-159-enhanced2/failed.png`) |
| `sleep 30` + Ctrl+C | orange dot, `3.00 s`, `interrupted` (`/tmp/nexus-visual-159-enhanced/running.png`) |
| real Linux host | Enhanced connection + `false` → `exit 1` (`/tmp/nexus-visual-159-95/failed.png`) |

### 18.7 Icon candidates expanded

`tools/icons/generate_icon_variants.py` now draws fox, cat, owl, whale, rocket, ghost, jellyfish
and Nexus orb marks on new OKLCH gradients. The mascots use curves and round caps, and their main
fill is a vertical gradient: opaque white at the top, about 62 % opaque at the bottom, so the
background shows through the lower body like the Rex dinosaur. The preview is a 4-column review
sheet with a blurred colour halo behind each tile. Thirteen candidates plus the shipping icon are
in `assets/icons/candidates/preview.png`; the shipping ICNS is unchanged.

### 18.8 macOS checks after the follow-up

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | passed |
| `clippy -p nexus-ssh -p nexus-ui --all-targets -- -D warnings` | passed |
| `test -p nexus-ui` | 277 passed, 0 failed |
| `test -p nexus-ssh` | passed |
| `test -p nexus-session --test shell_integration_zsh` | 1 passed |
| `i18n_catalog.py --check --report` | 28/68 (41.2 %), no dead keys |
| `static-validate.py` | passed (132 896 files) |
| `generate_icon_variants.py --check` | 53 files |

### 18.9 Windows final verification (commit `ce07c2c`)

| Command | Result |
|---|---|
| `clippy --workspace --all-targets -- -D warnings` | passed |
| `test -p nexus-session --test windows_powershell_integration` | 5/5 passed |
| `test -p nexus-ssh` (earlier run at `7076edf`) | passed |

The five ConPTY tests include the one-line ×5 matrix that guards the duplicated `PS C:\...` row,
the block-output boundary, native prompt/CWD, composer submission and the classic fallback.

### 18.10 Remaining for a Windows GUI session

The SSH bench is headless (session 0), so the Windows-local GUI checks still need an interactive
session: the scroll-to-current-block click and block separators. The duplicated prompt row is
covered by `windows_powershell_one_line_output_never_leaks_the_next_prompt`; the GUI click itself
is not observable from SSH.

## 19. Edge-case round after checkpoint 5 (2026-12-09)

The user confirmed on the installed release that a notification click now opens Nexus Terminal,
selects the tab where the command finished, and leaves the composer ready for typing. The
`pane_key` lookup plus the deferred focus fixed the last notification defect.

### 19.1 Windows client/server is not implemented yet — 156G

The requested Windows scenario (open a window, run `ping`, close the window, reopen, the ping must
continue) was measured on the Windows bench at `113202b` with the visual harness:

| Observation | Evidence |
|---|---|
| `--daemon` requests the daemon | `requested_backend=daemon` in `tmp/win-daemon-g/manifest.json` |
| the client falls back to in-process sessions | `nexus-daemon unavailable; falling back to in-process sessions error=daemon I/O: the Windows named-pipe client is not enabled in this build`; `daemon_active=false` |
| the first run owns the PTY in the GUI process | PID `35272`, session `c251d198-90d4-4d75-b325-ea611fb17f31` |
| the relaunch starts a new shell instead of reattaching | PID `39696`, session `7099a1fa-61e0-4aad-b40f-35054849a218`; the restored block is `running · interrupted` with two old replies |
| the harness reports the limitation without failing the run | `WARNING: daemon backend unavailable on Windows; the run used in-process sessions`, exit 0 |

This is the known 156E/156F boundary, not a 159 regression: the Windows named-pipe transport in
`nexus-ipc::platform` is still an `Unsupported` stub (ADR-0048). The focused implementation and
verification plan is now `docs/working/nexus-terminal-iteration-156G-working.md`; 159 must not
claim Windows daemon parity.

### 19.2 Windows block separators and duplicated prompt row

Five consecutive Windows GUI runs executed `echo one`, `echo two`, a two-line `Write-Output`, a
five-row loop and `Get-ChildItem | Select-Object -First 5`. Every run shows one header per block,
the output inside the block, and no extra `PS C:\…>` row after the output. Evidence:
`tmp/win-sep159-1..5/result.png` on the bench (copied locally as `/tmp/win-sep-local/result-*.png`).
This closes the GUI half of 18.10; the ConPTY unit matrix remains the fast regression guard.

### 19.3 Git badge flashed a one-file change on launch

The header asked for a Git context while the shell was still bootstrapping. That context can
describe the launch directory rather than the directory the restored shell settles in, so a clean
repository briefly showed `1 • +0 -0`. `PaneView::bootstrap_ready()` now gates the chip until the
first prompt (or the classic fallback) is ready. The visual harness also copies the developer's
`~/.config/git/ignore` into its isolated HOME; without it `.claude/settings.local.json` is
untracked and every clean-repository screenshot shows a false one-file badge.

### 19.4 Autocomplete could suggest the draft twice

A history row produced by an old full-line acceptance (`sleep 20sleep 20`) was still offered when
the draft was `sleep 20`: the contextual path only required `starts_with`, and the overlay history
candidate replaced `0..cursor` with the whole row. The shared
`nexus_ergonomics::next_command::command_reintroduces_draft` now rejects both the glued and the
whitespace-separated repeat, and it is applied to the contextual candidate selection, the
contextual install path, the completion overlay history candidates and the fallback ghost.
`nexus_domain::collapsed_repeated_command` additionally identifies a row that is internally a
whole-command duplicate, so a corrupted `sleep 20sleep 20` is refused even when the draft is only
`sleep` (the prefix-relative check cannot see that case). The same helper is applied by
`nexus-history` when recording and when warming the hot cache, so existing corrupted rows cannot
propagate to any surface. Regression tests cover the helper, the contextual prefix selection with
both a full and a short prefix, the overlay history candidate and the history store.

### 19.5 Ctrl+C while a command runs

The composer placeholder says “Press Ctrl+C to stop”, but the prompt-scoped `Ctrl+C` binding only
cleared the draft. `prompt_copy_or_clear` now interrupts the running command when no overlay or
selection owns the keystroke; copying a selection still wins. This was observed on the real Linux
SSH pane, where a synthetic `Ctrl+C` left `sleep 30` running.

### 19.6 macOS → Linux SSH, repeated checks

Against `root@<remote-host>` with the enhanced Bash integration:

| Case | Result |
|---|---|
| `false` | red dot, `exit 1`, faint red block fill (`/tmp/nexus-visual-159g-linux-false2/result.png`) |
| `echo alpha; echo beta` then `ls /tmp | head -5` | separate blocks, correct output, `exit 0`, no prompt leak (`/tmp/nexus-visual-159g-linux-flow/result.png`) |
| `sleep 30` + synthetic `Ctrl+C` before 19.5 | stayed running; fixed and re-checked after the build |

The Windows SSH bench is reachable from macOS only as a classic pane (no Bash integration), which
matches the 18.5 fallback and remains covered by the classic-badge evidence.

### 19.7 Hosts screen typography and the imported badge

The hosts inventory now sets the terminal mono family once on its root. Search, host names,
addresses, platform labels, status, saved counts, toolbar buttons and the empty state all use the
same 10.5 pt body size; hierarchy comes from color and weight only. The search placeholder is
“Filter hosts”. The host editor drawer is narrower (372 pt), uses the same mono 10.5 pt fields
through `hosts_form_input`, drops the redundant subtitle and favorite paragraph, and compacts the
header/footer padding. The “+ New host” action now uses the same bordered surface as the other
toolbar buttons with accent-colored text instead of a filled accent background.

The only smaller text is the imported-config badge at 7.5 pt. Its `⌂` character was replaced by a
small `import.svg` tray-and-arrow glyph and the label is now `imported`, so the card says what the
badge means without a folder-name implementation detail. The SVG needs an explicit
`.text_color(...)`: the GPUI SVG element paints nothing when `style.text.color` is `None`.

Visual evidence: `/tmp/nexus-visual-159g-hostsui3/hosts.png` (imported badge + new-host button) and
`/tmp/nexus-visual-159g-hostsui3/editor.png` (compact mono drawer with the
`imported-ssh-config` folder). The harness gained `--seed-ssh-host-folder LABEL=FOLDER`, which
moves the host TOML into that directory because the store derives the displayed folder from the
path.

### 19.8 Build note

A plain `cargo build` on Windows fails at `set_managed_job_handle` because the Windows-only
patched `portable-pty` is materialized by `scripts/cargo-nexus.sh`. All Windows runs in this
checkpoint used `bash scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture`.

## 20. Handoff state after the hosts/autocomplete round (2026-12-09)

This section is the resume point if the context is handed to another session.

### 20.1 Code changes not yet committed

| File | Change |
|---|---|
| `crates/nexus-domain/src/history_repair.rs` | `collapsed_repeated_command` detects a whole-command repeat (glued or one space) and is shared by history and completion; unit tests added |
| `crates/nexus-ergonomics/src/next_command.rs` | `command_reintroduces_draft` rejects both repeat shapes; contextual candidates skip internally repeated rows; tests added |
| `crates/nexus-ergonomics/src/lib.rs` | Completion-overlay history candidates and contextual install/compute paths reject repeated drafts; tests added |
| `crates/nexus-history/src/lib.rs` | Recording and hot-cache warm collapse repeated commands; tests updated |
| `crates/nexus-ui/src/pane.rs` | Git chip gated on `bootstrap_ready`; prompt-scoped Ctrl+C interrupts a running command; fallback ghost rejects repeated rows |
| `crates/nexus-ui/src/workspace.rs` | Hosts inventory mono 10.5 pt, “Filter hosts”, compact 372 pt editor, smaller imported badge with `import.svg`, bordered accent-text “+ New host” |
| `crates/nexus-ui/assets/icons/import.svg` | New tray-and-arrow glyph; the SVG needs `.text_color(...)` or GPUI paints nothing |
| `scripts/visual_test.py` | Copies the real Git ignore into the isolated HOME; `--seed-ssh-host-folder LABEL=FOLDER` moves a seeded host into that folder |
| `docs/working/nexus-terminal-iteration-156G-working.md` | New focused Windows client/server plan with the measured fallback evidence |

### 20.2 Verified in this round

- Notification click on the installed release: user confirmed the correct tab and composer focus.
- Windows client/server: `--daemon` still falls back to InProc; relaunch creates a new shell, ping does
  not continue. Evidence `tmp/win-daemon-g` on the bench and section 19.1.
- Windows block separators / duplicate `PS` row: five consecutive GUI runs clean, section 19.2.
- macOS → Linux enhanced `false` → red `exit 1`; multi-line and `ls` blocks separated cleanly.
- Autocomplete: a seeded `sleep 20sleep 20` / `sleep 20 sleep 20` row is not offered for `sleep 20`
  or `sleep`; the clean `sleep 20` row still suggests ` 20`. Evidence
  `/tmp/nexus-visual-159g-suggest*`.
- Git chip no longer shows the false one-file badge; the dirty badge reflects the actual worktree.
- Hosts inventory and editor screenshots: `/tmp/nexus-visual-159g-hostsui3/{hosts,editor}.png`.
- macOS → Windows classic SSH: banner, `C:\Users\example>` prompt and static grey `Classic` badge;
  `/tmp/nexus-visual-159g-winssh/result.png`. The typed command was sent before the pane was ready,
  so it did not execute; this is a harness timing limitation, not a connection failure.

### 20.3 Status after `ee2fbb5`

Done:

1. Clippy: full workspace `--all-targets -- -D warnings` passed (`/tmp/clippy-159j.log`, EXIT=0).
2. macOS gates: fmt, static validation (177532 files), i18n audit (65/68), `just icons-check`
   (18 artifacts), and `nexus-domain`/`nexus-ergonomics`/`nexus-history`/`nexus-ui` tests
   (101/34/19/278) all pass.
3. Changes committed and pushed as `ee2fbb5`.
4. The Windows bench and the WSL Ubuntu clone pulled `ee2fbb5`.
5. WSL at `ee2fbb5`: `check -p nexus-session -p nexus-i18n -p nexus-output-store` passed;
   `test -p nexus-session --lib` 78 passed; `check -p nexus-ui -p nexus-app` passed in 39.4 s;
   `test -p nexus-ui --lib` 277 passed.
6. Windows at `ee2fbb5`: `test -p nexus-session --test windows_powershell_integration` 5/5
   passed.
7. Windows `.exe` rebuilt from `ee2fbb5` with
   `"C:\Program Files\Git\bin\bash.exe" -lc "… cargo-nexus.sh build -p nexus-app --features
   visual-test-capture"` (1 m 51 s, EXIT=0). Plain `bash` in a remote cmd resolves to WSL and
   produces a Linux ELF at `target/debug/nexus-terminal`; that pitfall is documented above.
8. Windows hosts screen at `ee2fbb5`: `/tmp/nexus-win-hosts159/hosts.png` shows “Filter hosts”,
   the mono 10.5 pt inventory, the visible `import.svg` + `imported` badge and the bordered
   accent-text “New host”; `editor.png` shows the compact 372 pt drawer with the
   `imported-ssh-config` folder.
9. Windows five-run separator matrix at `ee2fbb5`: all five runs captured `result.png`; the
   montage `/tmp/nexus-win-sep159/montage.png` shows clean separators and no duplicated
   `PS C:\…>` row.
10. Windows scroll-to-current-block: after scrolling up, the button is visible at
   `(920,525)` (`/tmp/nexus-win-scroll159/montage.png`); the click jump was verified earlier at
   `113202b`, this round only re-confirmed the button is rendered in the scrolled state.
11. macOS release package: `scripts/package-macos.sh` finished with 15 checks; the bundle was
    installed to `/Applications/Nexus Terminal.app`, `codesign --verify --deep --strict` passed
    and the app launches. The notification click was already confirmed manually.

Still open:

1. `156G` is a plan only; do not claim Windows daemon parity in the 159 report.
2. Floating-pane restore on Windows was verified at `113202b`; the hosts/autocomplete changes do
   not touch the persistence path, so it was not repeated on `ee2fbb5`.
