# Iteration 182 report: Git Review chrome, tab naming, pane history, shortcuts, macOS folder service, GPUI 0.3.0

**Project:** Nexus Terminal · **Date:** 2026-12-31 · **Working document:** `docs/working/nexus-terminal-iteration-182-working.md`

## Status

**PARTIAL**

All ten requested items and the iteration documents are implemented and the full canonical gate
passes on the pinned Rust 1.100.0 toolchain (`./scripts/check.sh` exit 0: static validation, i18n,
intent evaluation, fmt, check, clippy `-D warnings`, 1149 tests passed in 89 suites, 0 failed).
Live GUI and Finder-menu checks (sticky pill, scrollbar drag, smooth scroll feel, agent ring
visual centering, the packaged `.app` Services entry) were not performed in this environment
and are listed under Not done and limitations. Inline tab rename (activation without closing on
mouse release, inline editing, visual placement in the tab) was verified manually by the user;
the follow-up prefill of an already-saved custom name was added after that check and is covered
by unit tests.

## What was done

1. **Git Review sticky file pill — done (follow-up refinement included; live UI check pending).**
   `git_review_sticky_file_index` maps the top visible diff row offset to the owning file and
   `PaneView::git_review_sticky_file_target` feeds a centered floating pill (`rounded_full`,
   `Palette::background` / `Palette::foreground` / `Palette::border`) rendered over the diff
   body. The pill shows the relative path with the directory prefix in `Palette::muted()` and
   the file name in `Palette::foreground()`, split by `git_review_sticky_path_parts` (trailing
   separator kept on the directory part, empty at the repository root; both segments truncate
   with ellipsis inside the pill's max width). Plain click opens the file — as a Zed project
   when the Zed CLI is detected by cheap file-existence probes (repository root + changed file,
   so Zed opens the repo as the workspace with the file active), otherwise the system default
   application; Alt/Option-click reveals the file in the system file manager
   (`reveal_local_target` on the file). The same Zed-first open is used by the Git Review
   file-header links. Evidence: `crates/nexus-ui/src/pane.rs`,
   `crates/nexus-intelligence/src/open_target.rs`; tests
   `pane::tests::git_review_sticky_pill_tracks_the_top_visible_file`,
   `pane::tests::git_review_sticky_pill_splits_directory_from_file_name`,
   `zed_project_opening_rejects_missing_or_invalid_targets_before_launch`,
   `zed_project_arguments_pass_the_root_first_and_the_file_second` and
   `only_zed_like_editor_names_are_accepted_for_project_opening` passed in the gate.
2. **Git Review vertical scrollbar — done (visibility root cause fixed).** A vertical
   `Scrollbar` bound to `git_review_diff_scroll` is rendered over the diff body and follows wheel
   and keyboard scrolling. The first version was invisible because the standalone `Scrollbar`
   resolved its viewport from the scroll handle, and that handle belongs to the diff
   `uniform_list`, which is at least `content_width` wide (600 px × zoom minimum) and scrolled
   horizontally inside the clipped body — so the track was painted at the list's right edge, far
   outside the visible panel. The scrollbar now uses `.viewport_from_layout()`, so its own
   overlay bounds (100% of the diff body, matching the horizontal scrollbar overlay) define the
   visible viewport and the track sits on the panel's right edge. Evidence:
   `crates/nexus-ui/src/pane.rs` (`render_git_review`); covered by the workspace build and the UI
   test suite in `./scripts/check.sh`.
3. **Pixel-smooth scrolling by default — done.** `ScrollMode::Smooth` is the `Default` variant
   and `TerminalConfig::default().scroll_mode` is `Smooth`; docs/comments updated. Evidence:
   `crates/nexus-domain/src/config.rs`; test
   `iteration_154_defaults_use_merino_and_smooth_scrolling` passed in the gate.
4. **Tab rename — done (user manually verified inline rename; latest prefill refinement
   unit-tested).** The tab context menu offers Rename Tab, activated on the menu item's
   `on_click` (mouse up) so the initiating click's release cannot blur/close the new field (the
   earlier mouse-down activation and top-center overlay closed on release; the overlay was
   removed entirely). The tab's own title becomes an inline `InputState` editor inside the tab
   (horizontal strip and vertical rail) with caret, mouse selection and Cmd/Ctrl+A/C/V. It
   prefills the saved custom name when one exists (`tab_rename_initial_value`), otherwise
   starts empty with a blinking caret. Enter or a press outside the field (root capture-phase
   mouse down compared against the field bounds, so even non-focus-taking items trigger it)
   commits; Escape cancels; an empty commit clears `custom_title` so the tab returns to the
   automatic folder/program title. A non-empty custom title overrides the automatic primary
   name regardless of running program/path while the faint cwd path stays on the right, and it
   round-trips through layout/archive (`custom_title` additive serde-default field and
   activity commands). Evidence: `crates/nexus-domain/src/layout.rs`, `layout_diff.rs`,
   `crates/nexus-activity/src/{lib,layout_store}.rs`, `crates/nexus-ui/src/workspace.rs`,
   `crates/nexus-i18n/assets/locales/ru.json`; tests
   `workspace::tests::custom_tab_title_overrides_primary_and_keeps_the_path` (also covers
   `tab_rename_initial_value`) passed in the gate.
5. **Untracked file line count — done.** `nexus-intelligence` counts lines of untracked text
   files from `git ls-files --others --exclude-standard -z` (symlinks/binary/large files skipped,
   bounded file count) and adds them to `added_lines`, so a new file with N lines shows
   `1 +N -0`. Evidence: `crates/nexus-intelligence/src/git.rs`; test
   `git::tests::untracked_files_contribute_their_line_count` passed in the gate.
6. **Pane-first history with restored global fallback — done (follow-up fix included; live UI
   check of the merged layers pending).** `nexus-history` schema v6 adds the `pane_key` column,
   cache field, index and pane-scoped query (`hot_candidates_for_pane`); local panes record
   history with their stable daemon pane key. Local Up/Down (`navigate_prompt_history`) now builds
   two priority layers via `prompt_history_local_layered_matches`: first own-pane history
   (`hot_candidates_for_pane` + this pane's non-private blocks + persisted `pane_prompt_history`
   prefetched by `pane_key`), then global history (`hot_candidates_global_local` for all local
   `Typed` rows across tabs, including legacy `pane_key = NULL` rows, plus `external_prompt_history`
   restored for local panes to the pre-iteration-180 global shell-history file prefetch via
   `services.shell_history.search`). Thus a pane without its own history (new tab, pre-migration
   DB rows) immediately recalls global commands for empty or prefix drafts, own commands still
   precede sibling split-pane commands, and sibling panes never mix into the primary layer.
   Evidence: `crates/nexus-history/src/lib.rs`, `crates/nexus-ui/src/pane.rs`; tests
   `pane_key_scopes_split_pane_history_in_sqlite_and_hot_cache`,
   `global_local_history_request_includes_other_panes_and_legacy_rows_only` and
   `prompt_history_local_layers_prefer_own_pane_then_fall_back_to_global` passed.
7. **New-tab and new-session shortcuts — done.** `cmd-n`/`ctrl-n` binds `NewTab` (same action as
   the `+` button), `cmd-alt-n`/`ctrl-alt-n` binds `NewSession`, `cmd-t` stays Quick Open; hints
   and the Settings shortcut table follow the same platform mapping. Evidence:
   `crates/nexus-ui/src/actions.rs`, `crates/nexus-ui/src/workspace.rs`,
   `scripts/static-validate.py`; test `iteration_182_tab_and_session_shortcuts_are_swapped`
   passed in the gate.
8. **macOS Finder/Services folder action — done (unit-tested; Finder menu check pending).**
   `packaging/macos/Info.plist` declares the `openTab` service ("New Nexus Tab Here",
   `NSTextContent FilePath`, filenames/plain-text send types). The new `nexus-macos-services`
   crate registers an AppKit services provider on the running `NSApplication`, reads the selected
   folder from the pasteboard and forwards it via `LaunchMessage::OpenDirectory` to the existing
   launch feed, which opens a new local tab. macOS-only dependencies are cfg-gated; the crate is
   empty on other platforms. Evidence: `packaging/macos/Info.plist`,
   `crates/nexus-macos-services/{Cargo.toml,src/lib.rs,src/imp.rs}`, `crates/nexus-app/src/main.rs`;
   tests `select_folder_picks_the_first_existing_directory` and
   `parse_file_url_decodes_a_folder_url` passed in the gate; `plutil -lint` OK.
9. **Centered agent status ring — done.** The tab status ring and inner dot use explicit
   concentric absolute offsets instead of flex centering. Evidence:
   `crates/nexus-ui/src/workspace.rs`; test
   `workspace::tests::agent_status_inner_dot_is_concentric_with_the_ring` passed in the gate.
10. **Official GPUI 0.3.0 and Rust 1.100 — done.** Workspace pins are `gpui = "=0.3.0"`,
    `gpui-platform = { package = "gpui_platform", version = "=0.3.0", ... }`,
    `gpui-component = "=1.2.0"` (default features off, `gpui-pre` feature enables its `gpui`
    dependency) and `gpui-base = "=1.2.0"`; the semantic composer seam patch was ported to
    `gpui-base 1.2.0` and its prepare/wrapper/verify scripts, `.cargo/config.toml` and
    `Cargo.lock` updated (no `gpui-pre*` package remains except `gpui-pre-macros` required by
    `gpui-component 1.2.0`). `nexus-ui` and `nexus-app` were ported to the 0.3.0 APIs
    (`KeyBinding::load`/`Keystroke::parse_with_os`/`display(os)`, `Modifiers::secondary(cx)`,
    `WindowBounds::centered(None, ..)`, async `open_window` tasks, `ScrollEvent`/`on_scroll`).
    `rust-toolchain.toml` pins `1.100.0`, `rust-version = "1.100"`, and bootstrap/CI/release
    workflows/README follow. Evidence: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
    `scripts/patch-gpui-base-semantic-input.py`, `scripts/cargo-nexus.sh`,
    `scripts/prepare-gpui-base-semantic-patch.sh`, `scripts/verify-gpui-base-resolution.{sh,py}`,
    `.cargo/config.toml`, `crates/nexus-ui/src/{actions,keymap,terminal_keys,workspace,pane}.rs`,
    `crates/nexus-app/src/main.rs`; `./scripts/verify-gpui-base-resolution.sh` passed and the full
    gate passed on Rust 1.100.0.
11. **Iteration documents — done.** Product version bumped to `0.1.182` in `Cargo.toml` and all
    41 workspace entries in `Cargo.lock`; ADR-0109 (GPUI 0.3.0 migration, supersedes ADR-0033)
    and ADR-0110 (iteration-182 product/data decisions) written; CHANGELOG Iteration 182 entry,
    this report and the working document updated; `MANIFEST.sha256` refreshed.
12. **SSH default Enhanced mode and Classic SSH keyboard input — done (unit-tested; user verified
    the root-cause split between Enhanced and Classic host tabs before the fix).** Follow-up after
    user testing of SSH host tabs: on a Classic host tab no injection ran (expected for stored
    `remote_mode = "classic"`; the working host had `"enhanced"` in its `.host.toml`), and Classic
    mode accepted **zero** keystrokes. Root cause of dead Classic input: `PaneKind::Ssh` with
    `RemoteInteractionMode::Classic` projects `InteractionMode::ClassicTerminalFallback`, and
    `foreground_input_active_for` rejected non-`Enhanced` SSH before its `ClassicTerminalFallback`
    branch, while `composer_draft_editable_for` rejects non-`NativePrompt` modes — so neither the
    terminal surface nor the composer installed working key forwarding. Fixed in `pane.rs` by
    letting `ClassicTerminalFallback` own the keyboard for every pane kind (unless inline capture
    is expanded) and admitting all `PaneKind::Ssh` variants in terminal-driven modes. Defaults
    changed so Enhanced is preselected where supported: `SshConfig::default().default_remote_mode`
    is `"enhanced"` (`config/nexus.example.toml` updated), `SshHostDraft::default()` uses
    `RemoteMode::Enhanced` (also covers `ssh_config` imports), and the Add Host form/`save_ssh_host`
    turn Enhanced off for Windows. Existing saved hosts keep their stored mode. Evidence:
    `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/workspace.rs`,
    `crates/nexus-ssh/src/model.rs`, `crates/nexus-domain/src/config.rs`; tests
    `pane::tests::classic_fallback_owns_keyboard_for_local_and_classic_ssh_panes`,
    `nexus_ssh::model::tests::new_host_draft_defaults_to_enhanced_mode`.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | Git Review sticky file pill (theme background/text, muted directory + foreground file name, click/Alt-click activation, Zed-first open), vertical scrollbar with body-layout viewport, pane-key history recording/query, GPUI 0.3.0 scroll/secondary API |
| `crates/nexus-intelligence/src/open_target.rs`, `lib.rs` | modified | `open_local_target_in_zed_project` (Zed CLI path probe + project root/file args), `resolve_zed_cli`, cross-platform file reveal in file manager, tests |
| `crates/nexus-ui/src/workspace.rs` | modified | inline tab rename editor in place of the tab title (click-activated on mouse up, prefills saved custom name, Enter/Escape/outside-click, empty restores auto title), shortcut hints, concentric status ring, async Settings window open, GPUI 0.3.0 tracing/scroll API |
| `crates/nexus-ui/src/actions.rs` | modified | `cmd-n` NewTab / `cmd-alt-n` NewSession, `host_os()`, dynamic `KeyBinding::load` shortcut factory, `parse_with_os`/`display(os)` |
| `crates/nexus-ui/src/keymap.rs`, `terminal_keys.rs`, `lib.rs` | modified | dynamic binding installation, `parse_with_os`, `host_os` export |
| `crates/nexus-domain/src/config.rs` | modified | default `ScrollMode::Smooth` + test rename/update |
| `crates/nexus-domain/src/layout.rs`, `layout_diff.rs` | modified | additive `custom_title` field/diff |
| `crates/nexus-activity/src/lib.rs`, `layout_store.rs` | modified | persist/apply tab `custom_title` |
| `crates/nexus-history/src/lib.rs` | modified | schema v6 `pane_key` column/index, cache/query/prefetch, `hot_candidates_global_local` fallback query and tests |
| `crates/nexus-intelligence/src/git.rs` | modified | untracked file line counts in `added_lines` + test |
| `crates/nexus-i18n/assets/locales/ru.json` | modified | rename-tab strings |
| `crates/nexus-app/src/main.rs`, `Cargo.toml` | modified | async `open_window` handling, macOS services provider wiring, GPUI 0.3.0 scroll input |
| `crates/nexus-macos-services/{Cargo.toml,src/lib.rs,src/imp.rs}` | new | cfg-gated AppKit Services provider and tests |
| `packaging/macos/Info.plist` | modified | `NSServices` `openTab` "New Nexus Tab Here" declaration |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | modified | official GPUI 0.3.0 family pins, gpui-base 1.2.0, version 0.1.182, Rust 1.100 |
| `scripts/patch-gpui-base-semantic-input.py`, `prepare-gpui-base-semantic-patch.sh`, `cargo-nexus.sh`, `verify-gpui-base-resolution.{sh,py}`, `.cargo/config.toml` | modified | gpui-base 1.2.0 semantic seam, idempotent patcher, path patch and verification |
| `scripts/static-validate.py` | modified | iteration-155 shortcut contract markers and rename comment |
| `scripts/bootstrap-macos.sh`, `.github/workflows/{ci,release}.yml`, `README.md` | modified | pinned toolchain 1.100.0 |
| `THIRD_PARTY_NOTICES` | modified | GPUI stack line updated to gpui 0.3.0 / gpui-base 1.2.0 / gpui-component 1.2.0 |
| `CHANGELOG.md` | modified | Iteration 182 entry and version bump note |
| `docs/adr/0109-official-gpui-030-migration.md` | new | official GPUI 0.3.0 + gpui-base 1.2.0 decision |
| `docs/adr/0110-iteration-182-pane-history-tab-titles-shortcuts-and-macos-services.md` | new | iteration-182 data/UI/shortcut/macOS boundary decisions |
| `docs/adr/0033-gpui-pre-migration-and-semantic-seam-relocation.md` | modified | marked superseded by ADR-0109 |
| `docs/working/nexus-terminal-iteration-182-working.md` | new | iteration memory and verification log |
| `docs/iteration_reports/nexus-terminal-iteration-182-report.md` | new | this report |

## Key decisions

- Official GPUI 0.3.0 + gpui-base 1.2.0 seam and Rust 1.100 — ADR-0109:
  `docs/adr/0109-official-gpui-030-migration.md`.
- Pane-scoped history by stable `pane_key`, additive `custom_title`, platform-aware shortcuts,
  cfg-gated macOS Services crate, sticky pill click/Zed-project branch — ADR-0110:
  `docs/adr/0110-iteration-182-pane-history-tab-titles-shortcuts-and-macos-services.md`.
- Zed project opening uses only cheap CLI path probes (known locations + `PATH`) and passes
  `[repository_root, file]`; `zed` 1.33.0 CLI help/source (`[PATHS_WITH_POSITION]...`, outermost
  directory as workspace root) confirmed this opens the repository as the project with the file
  active. Any missing CLI or spawn failure falls back to the system default opener.
- `Cmd+N` = New Tab, `Cmd+Option+N` = New Session, `Cmd+T` = Quick Open; non-macOS uses Ctrl.
- Dynamic shortcut rebinding goes through `KeyBinding::load` with `host_os()` resolving platform
  key spellings where GPUI 0.3.0 no longer accepts a dynamic `&str` in `KeyBinding::new`.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `./scripts/check.sh` (pinned Rust 1.100.0 first on PATH) | passed | exit 0 after the sticky-pill, scrollbar, inline tab rename and history global-fallback follow-ups; static validation, i18n (986 ids), current validation, completion dictionaries, intent eval, fmt check, `check --workspace --all-targets --all-features`, `clippy --workspace --all-targets --all-features -- -D warnings`, `test --workspace --all-features` 1149 passed / 0 failed / 0 ignored in 89 suites; log `/tmp/it182-gate9.log` |
| `./scripts/verify-gpui-base-resolution.sh` | passed | verified `gpui-base 1.2.0` resolves to `target/nexus-third-party/gpui-base-1.2.0` path source |
| `plutil -lint packaging/macos/Info.plist` | passed | plist syntax OK |
| `./scripts/cargo-nexus.sh check --workspace --all-targets` | passed | exit 0 on the first GPUI 0.3.0 port; later pinned `check --all-features` in `./scripts/check.sh` also passed |
| Targeted iteration tests in `test --workspace --all-features` | passed | `git_review_sticky_pill_tracks_the_top_visible_file`, `custom_tab_title_overrides_primary_and_keeps_the_path`, `untracked_files_contribute_their_line_count`, `pane_key_scopes_split_pane_history_in_sqlite_and_hot_cache`, `global_local_history_request_includes_other_panes_and_legacy_rows_only`, `prompt_history_local_layers_prefer_own_pane_then_fall_back_to_global`, `classic_fallback_owns_keyboard_for_local_and_classic_ssh_panes`, `new_host_draft_defaults_to_enhanced_mode`, `iteration_182_tab_and_session_shortcuts_are_swapped`, `agent_status_inner_dot_is_concentric_with_the_ring`, `select_folder_picks_the_first_existing_directory`, `parse_file_url_decodes_a_folder_url` |
| Live GUI / Finder menu / packaged `.app` check | not run | no interactive display session or packaged app run in this environment |

**Pre-existing errors** (existed before the iteration, verified on the base commit):
- `nexus-domain` manifest emits `warning: unused dependency bitflags` during the test build; it is
  a manifest warning, not a gate failure, and was left untouched.

**Fixed errors and their regression tests**:
- Scoping local Up/Down to `pane_key` alone removed global history: freshly opened tabs and panes
  with no `pane_key` rows returned nothing on Up, and every row recorded before schema v6 has
  `pane_key = NULL`, so prior history was invisible to Up/Down too. Fixed with the layered chain
  (own pane first, then global local Nexus rows via `hot_candidates_global_local` and restored
  global shell-history prefetch in `external_prompt_history`); regression tests
  `global_local_history_request_includes_other_panes_and_legacy_rows_only` and
  `prompt_history_local_layers_prefer_own_pane_then_fall_back_to_global`.
- Inline tab rename closed immediately on the click's mouse release: the context menu item
  started rename on `on_mouse_down` and focused the new field while the button was still held;
  releasing then landed on the control behind the closed menu and moved focus away, blurring
  the input. Fixed architecturally by activating Rename Tab on the menu item's `on_click`
  (after mouse up) and rendering the editor inline inside the tab with explicit
  Enter/Escape/outside-press commit semantics. Manually verified by the user; prefill of a
  saved custom name added after that check is covered by unit assertions.
- The Git Review vertical scrollbar was still invisible after being added: a standalone
  `Scrollbar` took its viewport from the diff list's scroll handle, and the list is at least
  `content_width` wide inside the clipped body, so the track was painted beyond the visible
  panel edge. Fixed with `.viewport_from_layout()` (viewport = the overlay's 100%-of-body layout
  bounds); `nexus-ui` compiles and the gate passed.
- `nexus-macos-services/src/imp.rs` failed clippy `doc_markdown` (`AppKit's` without backticks);
  fixed to `` `AppKit`'s `` and clippy passed.
- `tab_title_parts_with_custom_title` failed clippy `assigning_clones` (`parts.primary = title.to_owned()`);
  fixed with `title.clone_into(&mut parts.primary)` and clippy passed.
- The first workspace build against official GPUI 0.3.0 exposed 37 API errors and deprecation
  warnings in `nexus-ui`/`nexus-app` (dynamic `KeyBinding`/`Keystroke`, `secondary(cx)`,
  `WindowBounds::centered`, async `open_window`, `ScrollEvent`/`on_scroll`); ported and verified
  by the pinned gate.

## Commands

```bash
# build (pinned Rust 1.100.0 must be first on PATH)
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh build -p nexus-app

# tests
./scripts/verify-gpui-base-resolution.sh
plutil -lint packaging/macos/Info.plist
./scripts/check.sh

# run
just run
```

**Manual verification:**
1. Open Git Review in a pane with a multi-file diff and scroll down: a centered floating pill at
   the top of the diff must name the file that owns the top visible row with the theme
   background/text, the relative path's directory prefix muted and the file name in the theme
   foreground, and the vertical scrollbar must be visible on the panel's right edge (also with
   lines wider than the panel) and draggable. Plain-click the pill: with Zed installed it must
   open the repository as a Zed project with that file active, otherwise the default application;
   Alt/Option-click must reveal/select the file in the system file manager.
2. Right-click a tab and choose Rename Tab: the title itself becomes an inline field inside
   that tab (no floating dialog). An already-renamed tab shows its saved name in the field; a
   tab without a custom name starts empty with a blinking caret. Select text with the mouse, use
   Cmd+A/C/V, type a new name and press Enter (or click another item): the tab must show the
   custom name with the faint cwd path on the right, including after restarting the app.
   Escape must cancel without changing the current name; committing an empty field must
   restore the automatic folder/program name.
3. In a split tab, run a distinct command in each pane and press Up in each pane: each pane's own
   commands must come first (no sibling command ahead of them). Then open a brand-new tab and press
   Up with an empty draft and with a typed prefix: global history must be recalled. After own
   commands run out, further Up presses must continue into global history; `Cmd+R` (Ctrl+R) must
   still open global history search.
4. Press `Cmd+N` and `Cmd+Option+N` on macOS (Ctrl+N / Ctrl+Alt+N elsewhere): they must create a
   new tab and a new session respectively; `Cmd+T` must still open Quick Open.
5. Scroll the terminal with a trackpad/wheel on a fresh config: scrolling must be pixel-smooth by
   default.
6. Package the macOS app (`just package-macos`), right-click a folder in Finder → Services →
   "New Nexus Tab Here": a new tab must open at that folder in the running window.
7. In SSH host manager, open Add Host: "Enhanced Bash blocks" must be preselected. Connect a Linux
   host in Enhanced mode and confirm blocks and the composer work. Then edit the host to uncheck
   Enhanced Bash blocks (or pick an existing Classic host) and reconnect as a tab-host: the Classic
   terminal must accept typed commands, Enter, Backspace, arrows, Ctrl+C and Cmd+V directly.
8. While an agent is working, inspect the tab strip ring/dot: the inner dot must be centered in
   the ring.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Live visual check of sticky pill, scrollbar drag, smooth scrolling and agent-ring centering; re-check of saved-name prefill in tab rename; live typing check in a fixed Classic SSH host tab | No interactive GUI session was driven by the agent in this environment; inline rename and the Enhanced/Classic SSH behavior split were verified manually by the user, the later refinements are unit-tested | `docs/working/nexus-terminal-iteration-182-working.md` verification log; items 1/2/4/9/12 evidence above |
| Finder Services menu entry and packaged `.app` behavior | Requires packaging and running the macOS app bundle with the updated `Info.plist` | `packaging/macos/Info.plist`; `crates/nexus-macos-services` tests passed |
| Windows/Linux build of the GPUI 0.3.0 port and macOS-only services crate | Only the macOS host gate was run; non-macOS code is cfg-gated | `crates/nexus-macos-services/src/lib.rs`, `.github/workflows/ci.yml` |

## Notes for the next iteration

- Run the manual checklist above on the target Mac, especially the Finder Services entry in a
  packaged build and the tab-rename selection/copy/paste interactions.
- `nexus-domain` still lists an unused `bitflags` dependency; removing it would silence the
  remaining manifest warning.
- Keep running `./scripts/check.sh` with the pinned Rust 1.100.0 directory first on `PATH`: this
  shell resolves Homebrew cargo 1.101.0 first, which emits different clippy lints.
- New untracked files (`crates/nexus-macos-services`, ADR-0109/0110, working doc, report) are not
  in `MANIFEST.sha256` until they are staged/committed; run `just manifest-refresh` after staging.
