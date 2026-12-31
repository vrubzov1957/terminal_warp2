# Working document: iteration 182 — Git Review chrome, tab naming, pane history, shortcuts, macOS folder service, GPUI 0.3.0

> Document status: completed
> Started: 2026-12-30 · Last updated: 2026-12-31
> This is the iteration's memory. After context compaction, re-read it in full and compare it
> with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

User request (translated from Russian), plus clarifications given in this session:

1. Git Review panel: sticky file name shown as a small floating pill centered at the top of
   the diff; theme style (background + text), fully rounded corners like other theme elements.
2. Git Review panel has no scrollbar — fix it.
3. Terminal scrolling must default to pixel-smooth instead of whole-line snapping.
4. Tabs can be renamed by the user. When a custom name exists, the tab shows it regardless of the
   running program/path, and still shows the path in faint text on the right. The rename field
   must support mouse selection, Shift+arrows and Cmd+C/Cmd+V.
5. The Git change counter in the pane header shows `1 +0 -0` for a newly added (untracked) file
   with many lines — count the new file's lines as additions.
6. Up/Down history in a split tab mixes commands from other split panes of the same tab; history
   must be scoped to the tab + pane.
7. `Cmd+N` creates a new tab (same as the `+` button); `Cmd+Option+N` creates a new
   space/session (clarified twice: first `Cmd+T`, then corrected to `Cmd+Option+N`; `Cmd+T`
   stays Quick Open).
8. Add "open folder" to the macOS Services / Finder context menu, like Ghostty/Rex/Warp
   (`tmp/sys_mac_menu.png`): a "New Nexus Tab Here" service that opens a tab at the folder.
   User pointed out Rex is installed and can be used as a reference.
9. The agent-status ring and dot in the tab strip look off-center — center them exactly.
10. At the end, update to official `gpui` 0.3.0 (the same official GPUI line another local
    project uses; do not mention that project in docs) and Rust toolchain 1.100 if not already.
    Cargo and the toolchain stay pinned.

Project notes from the user: follow the iterative-development skill (recon -> worklog -> work ->
report docs), pin cargo/toolchain, run long jobs in the background where possible.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Git Review sticky file pill | While the diff is scrolled, the file that owns the top visible row is shown in a centered floating pill with theme surface/text/border and `rounded_full`; a unit test covers the top-visible-file mapping | done | `pane.rs`; `git_review_sticky_pill_tracks_the_top_visible_file` passed |
| 2 | Git Review vertical scrollbar | Vertical `Scrollbar` bound to `git_review_diff_scroll` is rendered over the diff body and stays in sync with wheel scroll; its viewport is the visible diff body (`.viewport_from_layout()`), not the wider horizontally scrolled list | done (visibility fix after user report; live drag check pending) | `pane.rs` `render_git_review`; `nexus-ui` compiles (`Scrollbar::vertical(&self.git_review_diff_scroll).mode(Always).viewport_from_layout()`); gate rerun |
| 3 | Pixel-smooth scroll default | `TerminalConfig::default().scroll_mode == ScrollMode::Smooth` and tests/docs updated | done | `config.rs`; `iteration_154_defaults_use_merino_and_smooth_scrolling` passed |
| 4 | Tab rename | Context menu offers Rename Tab; the tab's title itself becomes an inline `InputState` editor (no overlay) with mouse selection, caret, Cmd/Ctrl+A/C/V; prefills saved custom name (else empty with blinking caret); Enter or outside press commits, Esc cancels; empty commit restores automatic title; name overrides primary title and keeps faint cwd path; survives layout/archive round trips | done (user manually verified inline rename; saved-name prefill unit-tested after) | `layout.rs`, `layout_diff.rs`, `activity`, `workspace.rs`; `custom_tab_title_overrides_primary_and_keeps_the_path` passed |
| 5 | Untracked file line count | Git badge for a repo with one new untracked file of N lines shows `1 +N -0`; helper test covers untracked files, binary and cap | done | `git.rs`; `untracked_files_contribute_their_line_count` passed |
| 6 | Pane-specific history + global fallback (follow-up fix) | Up/Down in a split pane shows its own commands first (`pane_key` hot rows + blocks + persisted `pane_prompt_history`), then global local history (`hot_candidates_global_local` incl. `pane_key = NULL` rows + global shell history files in `external_prompt_history`); a pane/tab with no own history immediately recalls global history | done (unit tests; live GUI check of merged layers pending) | `nexus-history/src/lib.rs` (`hot_candidates_global_local`), `pane.rs` (`prefetch_prompt_history`, `navigate_prompt_history`, `prompt_history_local_layered_matches`); tests `pane_key_scopes_split_pane_history_in_sqlite_and_hot_cache`, `global_local_history_request_includes_other_panes_and_legacy_rows_only`, `prompt_history_local_layers_prefer_own_pane_then_fall_back_to_global` |
| 7 | Shortcut changes | `cmd-n` -> NewTab (same action as `+`), `cmd-alt-n` -> NewSession; `cmd-t` stays Quick Open; platform-correct non-macOS Ctrl chords and hints; UI hints and shortcut table updated; tests updated | done | `actions.rs` (`cmd-n`/`ctrl-n` NewTab, `cmd-alt-n`/`ctrl-alt-n` NewSession), workspace hints; `iteration_182_tab_and_session_shortcuts_are_swapped` passed |
| 8 | macOS folder service | `packaging/macos/Info.plist` declares the service; a macOS services provider registers on the running NSApplication and forwards the folder to the workspace as an extra local tab; pure parsing/forwarding helper tested | done (code + unit tests; Finder menu check pending) | `packaging/macos/Info.plist`, new `nexus-macos-services` crate (macOS-only deps, empty on other OS), `main.rs`; 2 tests passed; `plutil -lint` OK |
| 9 | Centered agent status ring | Ring and inner dot share the same geometric center by construction (absolute offsets); test covers offset math | done | `workspace.rs`; `agent_status_inner_dot_is_concentric_with_the_ring` passed |
| 10 | GPUI 0.3.0 + Rust 1.100 | Cargo pins official `gpui =0.3.0`, `gpui_platform =0.3.0`, `gpui-component =1.2.0`, `gpui-base =1.2.0`; semantic seam ported to gpui-base 1.2.0; Rust 1.100 toolchain; workspace checks pass | done | `Cargo.toml`, `Cargo.lock`, patcher + wrapper scripts, `nexus-ui` 0.3.0 API port, `nexus-app` async window open; pinned `./scripts/check.sh` exit 0 (1142 tests passed, 89 suites), `verify-gpui-base-resolution.sh` passed |
| 11 | Iteration documents | Worklog, ADR(s), CHANGELOG entry, `0.1.182` version bump, report checked by `check_report.py` | done | ADR-0109/0110, CHANGELOG, version `0.1.182`, report (`check_report.py` OK), working doc updated; manifest refreshed |
| 12 | Sticky pill refinement (follow-up request) | Pill uses theme background/text; relative path shows directory prefix in `Palette::muted()` and file name in `Palette::foreground()`; click opens file (Zed project when CLI is detectable, else default app); Alt/Option-click reveals file in file manager; Zed branch studied and implemented cheaply | done (unit tests; live GUI check pending) | `pane.rs` (`git_review_sticky_file_target`, `git_review_sticky_path_parts`, `activate_git_review_sticky_file`, `open_git_review_file`), `nexus-intelligence/src/open_target.rs` (`open_local_target_in_zed_project`, `zed_project_args`, `resolve_zed_cli`); `git_review_sticky_pill_splits_directory_from_file_name` + 3 new open_target tests + existing sticky index test; gate rerun |
| 13 | SSH Enhanced default + Classic keyboard fix (follow-up request) | New hosts and `ssh_config` imports default to Enhanced (Windows excluded; probe failure still falls back to Classic); Classic SSH tab owns keyboard in `ClassicTerminalFallback` and terminal modes instead of dead keyboard | done (unit tests; live GUI input check pending) | `nexus-domain/src/config.rs` (`default_remote_mode = "enhanced"`), `nexus-ssh/src/model.rs` (`SshHostDraft::default`), `config/nexus.example.toml`, `workspace.rs` (`save_ssh_host`, platform pickers), `pane.rs` (`foreground_input_active_for`); tests `classic_fallback_owns_keyboard_for_local_and_classic_ssh_panes`, `new_host_draft_defaults_to_enhanced_mode` |

## 2. Initial repository state

- Branch `main` at `2b43c2d` ("chore(intent): remove external training cache from git..."), clean tree.
- Workspace version `0.1.181`, `rust-version = "1.99.0"`, `rust-toolchain.toml` channel `1.99.1`.
- Dependencies: `gpui = { package = "gpui-pre", version = "=0.3.9" }`, `gpui-platform = "gpui-pre-platform 0.3.9"`,
  `gpui-component = "=0.7.3"`, `gpui-base = "=0.7.3"` (patched copy via `scripts/cargo-nexus.sh`).
- Toolchains installed: 1.99.1 (active), 1.100.0 available.
- `./scripts/check.sh` is the canonical gate; `just check/test/clippy` wrap cargo with local patches.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-domain/src/config.rs` | `TerminalConfig`, `ScrollMode` | default `Smooth`, docs/tests | config unit tests |
| `crates/nexus-intelligence/src/git.rs` | Git status/badge context | add untracked line counts to `added_lines` | unit test for untracked lines |
| `crates/nexus-ui/src/pane.rs` | Pane, Git Review, composer history | sticky pill, scrollbar, history pane scope, record `pane_key` | nexus-ui tests |
| `crates/nexus-ui/src/workspace.rs` | Tab strip, context menu, shortcuts UI, session switcher | tab rename UI/state, custom title rendering, shortcut hints, tab status ring | nexus-ui tests |
| `crates/nexus-ui/src/actions.rs`, `keymap.rs` | Bindings, palette, shortcut settings | `cmd-n`/`cmd-t` swap, remove `cmd-t` Quick Open, add Rename Tab action | unit tests |
| `crates/nexus-history/src/lib.rs` | SQLite history + hot cache | add `pane_key` column/field and pane-scoped queries, test | nexus-history tests |
| `crates/nexus-domain/src/layout.rs`, `layout_diff.rs`, `crates/nexus-activity/src/{lib,layout_store}.rs` | Layout/archive persistence | additive `custom_title` field + command + diff | domain/activity tests |
| `packaging/macos/Info.plist`, `crates/nexus-app/src/main.rs` (new macOS service module) | macOS app bundle + AppKit services | NSServices entry, services provider, feed to workspace; Rex/Ghostty plist inspected as reference | compile; manual Finder check |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`, `scripts/*gpui*` | Dependency/toolchain pins | official `gpui 0.3.0` + compatible component/base; Rust 1.100 | full gate |
| `docs/adr/`, `CHANGELOG.md`, report | Documents | new ADR(s), changelog, report | `check_report.py` |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Git Review vertical scrollbar is missing because only `.horizontal_scrollbar(...)` is attached; no vertical `Scrollbar` child is rendered | code read `render_git_review`: wheel surface + horizontal scrollbar only | confirmed | add vertical Scrollbar bound to `git_review_diff_scroll` |
| H1b | The added vertical scrollbar was still invisible because a standalone `Scrollbar` takes its viewport from the scroll handle (`UniformListScrollHandle` → `uniform_list` bounds), and the diff list is at least `content_width` (≥ 600 px × zoom) wide and horizontally scrolled inside the clipped body, so the track painted past the panel's right edge | read `gpui-base-1.2.0/src/scrollbar.rs` (`resolved_viewport_bounds`, `overflowing_axis`) and `gpui-component-1.2.0/src/scroll/scrollable.rs` (`render_scrollbar` uses `.viewport_from_layout()`); compared with `render_git_review` list `min_w(content_width)` and `#git-review-unified-horizontal` `overflow_hidden` | confirmed | add `.viewport_from_layout()` to the vertical scrollbar so its own 100%-of-body overlay bounds define the viewport |
| H2 | Badge shows `+0` for a new file because `git diff --numstat HEAD` never includes untracked files, while porcelain status counts the untracked file | code read `query_context`/`parse_porcelain_v2` | confirmed | add untracked file line counts from `git ls-files --others --exclude-standard -z` |
| H3 | History mixing comes from iteration 180 scoping Up/Down to `tab_lineage_id`, which every split pane of a tab shares | code read `navigate_prompt_history`, `hot_candidates_for_tab_lineage` | confirmed | add stable `pane_key` to history rows and filter by it for local panes |
| H4 | Agent ring looks off-center because the dot is centered with flex inside a bordered box, so border layout/subpixel rounding shifts it | code read `tab_status_indicator` | likely; fix by explicit concentric absolute geometry | center both by exact offsets |
| H5 | Custom tab title can reuse the existing `InputState` editing widget (mouse selection, Shift+arrows, copy/paste included) | gpui-base `InputBaseState` has selection/clipboard actions; session rename already uses `InputState` | confirmed | use `InputState` in an inline field inside the tab's title slot (activated on menu item `on_click`); no overlay |
| H6 | Rex exposes Finder folder actions through `NSServices` (`NSMessage newTabAtFolder`, `NSSendFileTypes public.folder`) and an AppKit services provider; Ghostty/Warp use `NSMessage openTab` + `NSSendTypes NSFilenamesPboardType`/`public.plain-text` + `NSTextContent FilePath` | read installed Info.plists and binary strings | confirmed | follow Ghostty provider format with `servicesProvider`, open a new tab |
| H7 | Official GPUI 0.3.0 pairs with `gpui-component 1.2.0` / `gpui-base 1.2.0`; the existing semantic composer patch targets gpui-base 0.7.3 internals and must be ported | crates.io dependency metadata; gpui-base 1.2.0 still has `src/input/base` | confirmed | new `scripts/patch-gpui-base-semantic-input.py` targets 1.2.0; workspace check passes with 0 warnings |

## 5. Work plan

- [x] Items 1-2: Git Review sticky file pill + vertical scrollbar + tests
- [x] Item 3: default `ScrollMode::Smooth` + tests/docs
- [x] Item 5: untracked file line count in Git badge + test
- [x] Item 6: pane-scoped history (`pane_key` column/cache/query/prefetch) + test
- [x] Item 7: shortcut swap (Cmd+N tab, Cmd+Opt+N session) + platform Ctrl chords/hints + tests
- [x] Item 4: tab rename UI + custom title persistence + tests
- [x] Item 9: centered agent status ring + test
- [x] Item 8: macOS folder service (Info.plist + provider) + test
- [x] Run targeted tests; workspace build on Rust 1.100.0 started
- [x] Item 10: official GPUI 0.3.0 migration (gpui-base 1.2.0 patcher + nexus-ui/nexus-app API port) + Rust 1.100 pins
- [x] Item 11: ADR(s), CHANGELOG, version 0.1.182, manifest, report + `check_report.py`

## 6. Decisions, risks, must-not-break

- Decision: "space" in the user clarification is treated as the app's top-level session
  (`NewSession`), because the app's switchable top-level unit is `Session`; `Cmd+N` becomes
  `NewTab` and `Cmd+Option+N` becomes `NewSession`. Quick Open stays on `Cmd+T`/`Ctrl+T`.
- Decision: history pane identity is the stable daemon `pane_key` (persisted in layout/archive),
  not the per-PaneView random `session_id`.
- Decision: tab custom title is stored additively (`Option<String>`, serde default) in layout
  and archive so old files load and old readers ignore it.
- Decision: macOS services provider is an audited AppKit boundary; it reuses the existing
  `LaunchMessage::OpenDirectory` feed instead of a new path.
- Risk: GPUI 0.3.0 migration is large; any experiment lives in a worktree until it compiles.
- Must not break: SSH/remote-daemon history, existing config loading, layout/archive backward
  compatibility, pinned cargo/toolchain wrappers.

## 7. Open questions

- Resolved: "space" means `Session` (top-level unit in the switcher): `Cmd+Opt+N` = New Session,
  `Cmd+N` = New Tab.
- Resolved: `Cmd+T` is not reassigned; Quick Open keeps `Cmd+T` (prompt/overlays) and its
  palette entry.
- Resolved (user clarification): shortcuts must stay cross-platform. On non-macOS, Cmd maps to
  Ctrl (`Ctrl+N` New Tab, `Ctrl+Alt+N` New Session), hints show the Ctrl labels, and the macOS
  Services provider is cfg-gated with macOS-only dependencies so other platforms compile.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-30 | recon commands (`repo_recon.py`, grep/code reads, crates.io metadata) | passed | see sections 3-4 |
| 2026-12-30 | targeted tests: config smooth default, untracked git lines, both pane history tests, sticky pill, custom tab title, status ring, shortcut swap | passed | each ran separately with pinned toolchain |
| 2026-12-30 | `plutil -lint packaging/macos/Info.plist` and `cargo test -p nexus-macos-services` | passed | 2 tests: folder selection, file URL parsing |
| 2026-12-30 | `cargo fmt --all -- --check` | fixed | ran `cargo fmt --all` afterwards |
| 2026-12-30 | `./scripts/cargo-nexus.sh check --workspace --all-targets` | passed | exit 0 after GPUI 0.3.0 port; log `/tmp/it182-check1.log` (this shell resolved Homebrew cargo 1.101.0 first, so the gate was rerun on pinned 1.100.0) |
| 2026-12-31 | `./scripts/check.sh` on pinned Rust 1.100.0 (after inline tab rename + prefill follow-ups) | passed | exit 0: static validation, i18n (986 ids), current validation, completion dictionaries, intent eval, fmt check, check `--all-features`, clippy `--all-features -- -D warnings`, `test --workspace --all-features` 1146 passed / 0 failed / 0 ignored in 89 suites; log `/tmp/it182-gate7.log` |
| 2026-12-31 | `./scripts/check.sh` on pinned Rust 1.100.0 (after pane-first + global history fallback follow-up) | passed | exit 0: static validation, i18n, current validation, completion dictionaries, intent eval, fmt check, check `--all-features`, clippy `--all-features -- -D warnings`, `test --workspace --all-features` 1148 passed / 0 failed / 0 ignored in 89 suites; log `/tmp/it182-gate8.log` |
| 2026-12-31 | `./scripts/check.sh` on pinned Rust 1.100.0 (after SSH Enhanced default + Classic SSH keyboard fix) | passed | exit 0: all static/i18n/intent/fmt/check/clippy stages and `test --workspace --all-features` 1149 passed / 0 failed / 0 ignored in 89 suites; log `/tmp/it182-gate9.log` |
| 2026-12-31 | `./scripts/check.sh` on pinned Rust 1.100.0 (after sticky-pill and scrollbar follow-ups) | passed | exit 0: 1146 passed / 0 failed in 89 suites; log `/tmp/it182-gate6.log` |
| 2026-12-31 | `./scripts/check.sh` on pinned Rust 1.100.0 (before follow-ups) | passed | exit 0: 1142 passed / 0 failed / 0 ignored in 89 suites; log `/tmp/it182-gate4.log` |
| 2026-12-31 | `./scripts/verify-gpui-base-resolution.sh` | passed | verified `gpui-base 1.2.0` path source `target/nexus-third-party/gpui-base-1.2.0` |
| 2026-12-31 | `plutil -lint packaging/macos/Info.plist` | passed | plist syntax OK |
| 2026-12-31 | `python3 .../check_report.py docs/iteration_reports/nexus-terminal-iteration-182-report.md` | passed | `OK: report is complete, no contradictions found.` |
| 2026-12-31 | Live GUI / Finder menu / packaged `.app` checks | not run | no interactive display session or packaged app run in this environment; manual steps are in the report |

## 9. Step log

- 2026-12-30 — recon complete, working document created. Next: implement items 1-2.
- 2026-12-30 — items 1-9 implemented and targeted tests passed (previous agent).
- 2026-12-30 — item 10: integrated the gpui-base 1.2.0 semantic patcher (idempotent), moved prepare/wrapper/verify scripts and `.cargo/config.toml` to `gpui-base-1.2.0`, switched workspace pins to official `gpui 0.3.0` / `gpui_platform 0.3.0` / `gpui-component 1.2.0` / `gpui-base 1.2.0`, regenerated `Cargo.lock`, ported `nexus-ui`/`nexus-app` to the 0.3.0 APIs, bumped toolchain to 1.100.0, updated CI/release/bootstrap/README/THIRD_PARTY_NOTICES, bumped product version to 0.1.182, wrote ADR-0109/0110 and CHANGELOG entry.
- 2026-12-31 — follow-up on the sticky file pill: theme background/text, plain click opens the file (Zed project root + file when a Zed CLI is present, else system default), Alt/Option-click reveals the file in the file manager; file-header links reuse the same Zed-first open. Zed CLI 1.33.0 is installed at `/Applications/Zed.app/Contents/MacOS/cli` (`--version` works); its CLI help/source confirm space-separated `[PATHS_WITH_POSITION]...` and outermost-directory workspace roots, so `zed <repo-root> <file>` opens the project with the file active. No subprocess probe is used on click: only known-path/`PATH` file-existence checks, with fallback to the default opener on spawn failure.
- 2026-12-31 — fixed two clippy lints under pinned 1.100.0 (`doc_markdown` in `nexus-macos-services`, `assigning_clones` in `workspace.rs`); full pinned gate passed (1142 tests, 89 suites, 0 failed); `verify-gpui-base-resolution.sh` and `plutil -lint` passed; report written and validated by `check_report.py`; manifest refreshed.
- 2026-12-31 — follow-up: Git Review vertical scrollbar still did not appear. Root cause: the standalone `Scrollbar` resolves its viewport from the scroll handle (`UniformListScrollHandle` → `uniform_list` bounds), and the diff list has `min_w(content_width)` (≥ 600 px × zoom) inside the clipped, horizontally scrolled body, so the track was painted past the visible right edge. Fixed with `.viewport_from_layout()` on the vertical scrollbar so the overlay's own layout bounds (100% of the diff body, same as the horizontal scrollbar overlay) define the viewport.
- 2026-12-31 — follow-up: sticky pill path now renders the relative path with the directory prefix in `Palette::muted()` and the file name in `Palette::foreground()`; `git_review_sticky_file_target` returns `(file_index, directory_prefix, file_name)` via `git_review_sticky_path_parts`, covered by `git_review_sticky_pill_splits_directory_from_file_name`. `cargo check -p nexus-ui --all-targets` and targeted tests passed; `cargo fmt --all` clean.
- 2026-12-31 — follow-up: user reported tab rename still showed a brief top-center popup and disappeared. Replaced `render_tab_rename_overlay` entirely with `render_tab_rename_field`: an inline `InputState` rendered in place of the title inside the tab (horizontal strip and vertical rail). Enter commits, Escape cancels (root capture key-down), pressing anywhere outside the field commits via root `capture_any_mouse_down` using field bounds recorded by a canvas; input events are guarded from tab activation/drag; blur commits only when window focus actually moved to another handle. Field starts empty with blinking caret via `input.focus`.
- 2026-12-31 — root cause of rename closing on mouse release found by live user test + agent harness: menu item activated on `on_mouse_down`, so the inline field opened and focused while the click was still held; on release the MouseUp landed behind the closed menu and moved focus to the terminal, blurring the input. Fixed architecturally by activating Rename Tab on the menu item's `on_click` (fires on mouse up, after the initiating gesture is finished). User re-tested manually: rename opens and works in place. Follow-up: `begin_tab_rename` now prefills the saved `custom_title` when present (`tab_rename_initial_value`), else starts empty; unit assertion added.
- 2026-12-31 — follow-up on history: user reported global Up/Down history broken after `pane_key` scoping (new tabs had no Up history for empty or prefix drafts, and Up stopped at pane-only rows). Root cause: iteration 180 replaced global shell-history prefetch in `external_prompt_history` with tab-lineage rows, and iteration 182 narrowed both prefetch and hot cache to `pane_key` alone; additionally all rows recorded before schema v6 have `pane_key = NULL` and were excluded by `hot_candidates_for_pane` and the pane-keyed SQLite prefetch. Fix restores a two-layer local Up/Down chain — own pane (`hot_candidates_for_pane` + non-private blocks + `pane_prompt_history` prefetched by `pane_key`) first, then global local (`hot_candidates_global_local` across all tabs including `pane_key = NULL` rows, plus pre-180 `services.shell_history.search` global history files in `external_prompt_history`) — combined by `prompt_history_local_layered_matches` (prefix filter + cross-layer dedup preserving own priority). Remote branch untouched. Full pinned gate passed (1148 tests, exit 0, commit `ca2748d`).
- 2026-12-31 — SSH host follow-up: user reported a host tab (`31.58.171.99`) had no block injection and accepted no keyboard input, whereas typing `ssh root@...` in a local tab worked; enabling Enhanced on the host fixed blocks, and disabling Enhanced on the working host (`95.182.114.99`) reproduced the dead keyboard. Diagnostics (read-only, passwordless SSH confirmed available): local logs showed `Classic SSH mode selected; enhanced rcfile integration was not requested` for the failing host; authoritative `.host.toml` had `remote_mode = "classic"` on it vs `"enhanced"` on the working host (`ssh.sqlite3` was a stale cache). Both servers reachable, Bash 5.3.9 and 5.2.21 respectively, load normal after reboot, exact `ENHANCED_BASH_PROBE` succeeds on both (~3.1s non-mux wall time — close to the 4s probe timeout). Code root cause of dead keyboard: `PaneKind::Ssh { remote_mode: Classic }` sets `interaction_mode = ClassicTerminalFallback` (`projection.rs`), `foreground_input_active_for` rejected it via `native_foreground_supported` before the `ClassicTerminalFallback` branch (asserted by old test `classic_fallback_owns_local_keyboard_while_ssh_classic_stays_ui_owned`), and `composer_draft_editable_for` also returns false outside `NativePrompt` — so neither `render_capture` nor the composer attached working input. Fix: `foreground_input_active_for` returns true for `ClassicTerminalFallback` for all pane kinds (when `!inline_capture_expanded`) and `native_foreground_supported` includes all `PaneKind::Ssh`. Default Enhanced enabled via `SshConfig::default().default_remote_mode = "enhanced"` and `SshHostDraft::default()` Enhanced, with Windows guard in `save_ssh_host` and new-host platform pickers. Targeted tests on pinned toolchain: `nexus-ssh` 32/32, `nexus-domain` 106/106, `classic_fallback_owns_keyboard_for_local_and_classic_ssh_panes` 1/1 passed.
