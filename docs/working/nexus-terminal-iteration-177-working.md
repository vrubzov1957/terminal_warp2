# Working document: iteration 177 — Git Review focus and live refresh, tab titles, remote host removal, running-command spinner

> Document status: finished for this iteration (report written)
> Started: 2026-12-19 · Last updated: 2026-12-19
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Clicking the Git Review pane text focuses the pane (header click already works; both must focus) | A left click on the review body, header or search sets the workspace focused leaf to that pane and gives keyboard focus to the review surface; clicking the pane header does the same | done (verified) | `.occlude()` removed from `git-review-overlay` / `git-review-wheel-surface`; wheel surface calls `cx.stop_propagation()` on wheel and mouse down; `route_focus` focuses `git_review_focus` when the review is open; visual stand `/tmp/it177-git`: after `click:400,400` on the diff the left terminal header lost focus and the review pane gained it |
| 2 | Git Review content refreshes when Git state changes (commit, reset, edits) while the badge/counters already update | While the review pane is visible, a Git context or HEAD change re-requests the snapshot and replaces rows without losing the user's scroll position; unchanged snapshots do not rebuild rows | done (verified) | `tab_visible` added, `git_watch` polls `tab_active \|\| (tab_visible && git_review_open)`, `request_git_refresh` compares context and `git_watch_signature` (HEAD + ref), calls `refresh_git_review_silently`; accepted signature is captured at request send; `apply_git_review_snapshot_refresh` preserves scroll and ignores equal snapshots; visual stand `/tmp/it177-debug2` log shows `silent refresh sent` + `snapshot applied generation=3 preserve_scroll=true files=0` within one poll after an external `git commit` |
| 3 | Tab label like Rex: left-aligned primary name plus a dim path (home shown as `~`), clipped on the right; same in vertical tabs; optional setting to use the shell interpreter name as the primary label when no command runs (default keeps the folder name) | Horizontal and vertical tabs render `primary` (foreground) + dim path (`~` for the user home); config `appearance.tab_show_shell` defaults to false and, when true, a non-running local tab shows the shell family name; unit tests for the label and path helpers | done (verified) | `focused_pane_tab_title` (returns `TabTitleParts`), `RenderedTabTitle`, `render_tab_title_parts`, `PaneView::tab_shell_name` / `tab_cwd_label`, `tab_cwd_label_for`; `justify_start` in horizontal strip, vertical rail uses `tab_title_row`; tests `two_part_tab_title_keeps_the_primary_name_and_clips_the_path_first`, `tab_cwd_label_folds_the_home_directory_to_tilde`, `shell_name_replaces_the_folder_only_when_enabled_and_idle`; screenshots `/tmp/it177-tabs/idle-tab.png`, `/tmp/it177-vertical/vertical.png`, `/tmp/it177-tilde/home-tab.png` show `zsh` + dim path clipped on the right (and `~` in the isolated HOME) |
| 4 | A remote session-host can be removed from the session list; architecture decision on what happens to the remote daemon | Right-click on a remote host row or remote session row offers "Remove Remote Host…"; a confirmation dialog removes the host from `hosts.json`, closes its sessions/tabs and drops cached tunnels; the remote daemon and its shells are left running (documented); unit test for the inventory + session removal logic | done (verified) | `render_remote_host_context_menu`, entry in `render_session_context_menu`, `render_remote_host_removal_confirmation`, `remove_remote_host`, `remote_host_session_ids`; test `remote_host_session_ids_select_only_sessions_on_that_host`; visual stand `/tmp/it177-remote5`: context menu → dialog → click Remove Host emptied `hosts.json` (`hosts: []`) and showed the toast; dialog explains the remote daemon is kept |
| 5 | Spinner in place of the tab icon while a command runs, tinted by the icon colour, animated efficiently without re-rendering the workspace, optional and off by default | Config `appearance.tab_running_spinner` defaults to false; when enabled a running tab renders an entity-local spinner (its own view re-renders per animation frame, not `WorkspaceView`); spinner uses the tab icon colour (custom tab colour tints it); connection-busy spinners reuse the same entity | done (verified) | `AppearanceConfig.tab_running_spinner` default false; `TabSpinner` entity view with its own `Render`, `tab_spinner_entity` cache/tint update, bundled `assets/icons/spinner.svg`; horizontal and vertical tab icon slots render it when `connection_busy \|\| (tab_running_spinner && tab_activity == Running)` with `icon_color`; screenshots `/tmp/it177-spinner/running-tab.png` and `after-tab.png` show the rotating arc in the icon slot |

## 2. Initial repository state

- Branch `main` at `95194d2` ("Iteration 176: OSC 52 modal, Git Review scroll/focus/stats, remote sessions and Tab completion").
- Working tree clean at start; stash empty.
- Previous iteration (176) report: PARTIAL (Git Review scroll jitter not reproduced, full `scripts/check.sh` gates not run).
- Live remote host `root@95.182.114.99` is reachable for daemon checks (user granted access).
- `repo_recon.py` summary: Rust workspace, cargo, crates `nexus-*`, docs in `docs/`, iteration reports and working docs present.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`render_git_review`, `route_focus`) | Git Review surface, focus routing | Dropped `.occlude()` from the review overlay and wheel surface; stop wheel/mouse propagation; focus `git_review_focus` from `route_focus` when the review is open | visual click test; build/tests |
| `crates/nexus-ui/src/pane.rs` (`request_git_refresh`, `request_git_review`, `refresh_git_review_silently`, `apply_git_review_snapshot_refresh`, `git_watch`) | Git context polling and review snapshot | Visible-tab flag; refresh review on context/HEAD change; preserve scroll on silent refresh; accepted signature only when snapshot arrives | visual commit test; unit tests for helpers |
| `crates/nexus-ui/src/pane.rs` (`tab_shell_name`, `tab_cwd_label`, `tab_cwd_label_for`) | Tab label inputs | Shell-interpreter name helper and tab path label with `~` | unit tests |
| `crates/nexus-ui/src/workspace.rs` (tab strip, vertical rail, `tab_title_layout`, `tab_title_row`, drag pill) | Tab labels | Two-part label (primary + dim path), left aligned in both strips, setting-driven interpreter name | unit tests; visual captures |
| `crates/nexus-ui/src/workspace.rs` (session switcher, context menus, dialogs) | Remote host rows and sessions | Host/session context menu entry "Remove Remote Host…", confirmation dialog, removal routine | visual test; unit test for session filter |
| `crates/nexus-ui/src/workspace.rs` (`TabSpinner`, `tab_spinner_entity`, tab icon slots) | Tab spinner | `TabSpinner` entity view with its own `Render` so only it re-renders per animation frame; bundled SVG arc | visual capture |
| `crates/nexus-ui/assets/icons/spinner.svg` | Spinner arc | New asset with `currentColor` stroke | visual capture |
| `crates/nexus-domain/src/config.rs` | Settings | `AppearanceConfig.tab_show_shell` (false) and `AppearanceConfig.tab_running_spinner` (false) | config test |
| `crates/nexus-i18n/assets/locales/ru.json` | Russian catalog | New visible strings and Settings rows | `python3 scripts/i18n_catalog.py --check` |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Git Review clicks do not focus because `.occlude()` on the review overlay/wheel surface inserts a `BlockMouse` hitbox in front of the pane card hitbox; GPUI's `hit_test` breaks at the first `BlockMouse` hitbox, so the card's `capture_any_mouse_down` listener reports `is_hovered == false` | Read `gpui-pre-0.3.9/src/window.rs::hit_test`; compare with `render_pane_card` capture handler and `render_git_review` occlude calls | confirmed | removed `.occlude()` and stopped propagation in the wheel surface handlers |
| H1b | Clicking the pane header focuses the hidden shell instead of the review because `route_focus` does not handle `git_review_open` | Read `route_focus` in `pane.rs` | confirmed | focus `git_review_focus` when `git_review_open` |
| H2 | Git Review content is stale because the snapshot is requested only on open and mode change; the 1.5 s Git poll only updates `git_context` | Read `request_git_refresh`, `request_git_review`, `git_watch` | confirmed | refresh snapshot silently on Git context / HEAD change while the review pane is visible |
| H2b | The review pane stops polling when its sibling terminal pane has focus because `git_watch` requires `tab_active` (focused leaf only) | Read `sync_tab_activity` and `git_watch` | confirmed | added `tab_visible` per pane and poll the review whenever it is visible |
| H2c | During the first verification the refresh did not fire after the commit even though a poll ran; the HEAD signature was overwritten before `refresh_git_review_silently` could accept the refresh | Added temporary `warn` logs in `git_watch` / `request_git_refresh` / silent refresh; visual stand `/tmp/it177-debug2` | confirmed | store the signature accepted when the snapshot arrives, not on the poll; retested: refresh applied within one poll |
| H3 | Tab labels cannot show interpreter + path because `focused_pane_tab_title` returns a single string and the label is centered | Read tab strip/vertical rail render code | confirmed | introduced `TabTitleParts { primary, path }`, left-aligned, dim path with `~` |
| H4 | A remote host cannot be removed because the session context menu has no remove action and the host row has no context menu; closing a session keeps the host entry in `hosts.json` | Read `render_session_switcher`, `render_session_context_menu`, `RemoteHostStore` | confirmed | added host/session menu entry, confirmation and removal flow |
| H5 | `Spinner::new()` calls `window.request_animation_frame()`, which notifies `window.current_view()`; rendered directly in `WorkspaceView` every frame re-renders the whole workspace | Read `gpui-pre-0.3.9/src/elements/animation.rs` and `window.rs::request_animation_frame` | confirmed | render the spinner in its own small entity view so animation frames notify only that view |
| H5b | After moving to `TabSpinner`, `Spinner::new()` painted nothing in the tab icon slot | Visual stand `/tmp/it177-tabs`: the icon slot was empty while the command was running; checked that the app does not register the `gpui-kit-assets` bundle that `IconName::Loader` resolves through | confirmed | bundle `assets/icons/spinner.svg` directly and animate it inside `TabSpinner::render`; retested: arc rotates in `/tmp/it177-spinner` |
| H6 | The remote daemon lifecycle is independent of the local host inventory (shared by CLI and other machines) | Read `nexus-client/src/remote.rs` updater and `nexus server uninstall` | confirmed | removing a host only removes the local inventory entry, closes local sessions and drops tunnels; the remote daemon stays running |

## 5. Work plan

- [x] Step 1 — Config fields and settings rows (+ i18n) for `tab_show_shell` and `tab_running_spinner`.
- [x] Step 2 — Item 1: Git Review click focus (remove occlude, stop propagation, route_focus branch).
- [x] Step 3 — Item 2: Git Review silent refresh on Git/HEAD change, visible-tab polling, scroll preservation.
- [x] Step 4 — Item 3: two-part tab label (primary + dim path with `~`), left aligned, vertical rail parity, shell interpreter option.
- [x] Step 5 — Item 4: remove remote host from session list (menus, confirmation, removal flow).
- [x] Step 6 — Item 5: entity-local `TabSpinner` for running command (enabled by setting) and connection-busy.
- [x] Step 7 — Tests, build, visual checks, docs (ADR, CHANGELOG), report.

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: removing a remote host is a local forget operation; the remote daemon is not stopped or uninstalled — ADR-0100: `docs/adr/0100-removing-a-remote-host-is-local-forgetting.md`.
- Decision: a Git Review refresh compares Git context and `.git/HEAD`; an equal snapshot is not re-applied, a changed snapshot keeps scroll offsets, and the accepted HEAD signature is the one captured at request send — ADR-0101: `docs/adr/0101-git-review-refreshes-from-git-context-and-head.md`.
- Decision: `appearance.tab_show_shell` defaults to false so the existing folder-name default is kept; the setting only changes the primary label of a non-running local tab.
- Decision: `appearance.tab_running_spinner` defaults to false; the spinner is an entity view so animation frames do not render `WorkspaceView`; the arc is bundled so it does not depend on the gpui-component asset bundle.
- Must not break: Git Review wheel axis lock (one axis per gesture, single tick), local tab labels when the new settings are off, session switcher keyboard navigation, local session closing rules, remote daemon protocol compatibility.

## 7. Open questions

- Question: should removing a remote host kill the remote daemon? → cautious option chosen: no; the daemon belongs to the server and can serve other clients; the dialog explains it and `nexus server uninstall` remains the explicit tool.
- Question: should the interpreter fallback apply to remote sessions? → cautious option chosen: no; remote tabs keep the host label.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-19 | `python3 scripts/repo_recon.py .` | passed | branch `main` at `95194d2`, clean tree |
| 2026-12-19 | `./scripts/cargo-nexus.sh check -p nexus-ui -p nexus-domain` | passed | full dependency graph compiled |
| 2026-12-19 | `./scripts/cargo-nexus.sh test -p nexus-ui --lib -- tab_title tab_cwd_label remote_host_session_ids shell_name` | passed | 9 tests, 0 failed |
| 2026-12-19 | `./scripts/cargo-nexus.sh test -p nexus-domain --lib -- iteration_154_defaults_use_merino_and_line_scrolling` | passed | 1 test |
| 2026-12-19 | `python3 scripts/i18n_catalog.py --check` | passed | 982 source ids |
| 2026-12-19 | `NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture,vt-ghostty` | passed | final build after spinner/refresh fixes |
| 2026-12-19 | visual stand `/tmp/it177-git` (`open-git-review`, click diff at 400,400) | passed | click focused the review pane, left pane header dimmed |
| 2026-12-19 | visual stand `/tmp/it177-debug2` (`open-git-review`, external `git commit` in fixture) | passed | log shows silent refresh sent and snapshot applied (files=0, scroll preserved); screenshot timing was 1 s before apply |
| 2026-12-19 | visual stand `/tmp/it177-tabs`, `/tmp/it177-vertical` | passed | tabs show bright `zsh` + dim path clipped right, horizontal and vertical |
| 2026-12-19 | visual stand `/tmp/it177-spinner` | passed | rotating arc in tab icon slot while `sleep 10` runs, icon returns after |
| 2026-12-19 | visual stand `/tmp/it177-remote1..5` | passed | host context menu, dialog, Remove Host empties `hosts.json` and shows toast |
| 2026-12-19 | visual stand `/tmp/it177-settings3` | passed | Appearance shows the "Show shell name in tab titles" row; the spinner row is directly below the fold and was not captured |
| 2026-12-19 | `scripts/check.sh` (first run) | failed | `static-validate`: iteration-148 contract expects `focused_pane_tab_title(` — our rename to `tab_title_parts` broke it; fixed by keeping the contract name. `clippy -D warnings`: 10 lints (6 in new code, 3 pre-existing in `pane.rs`/`workspace.rs`, 1 in a new test); all fixed |
| 2026-12-19 | `scripts/check.sh` (final run) | passed | EXIT=0: static validation, i18n catalog (982 ids), fmt, check, clippy `-D warnings`, workspace tests 1111 passed / 0 failed |

## 9. Step log

- 2026-12-19 — Recon of all five items (item 5 added by the user during the iteration); root causes confirmed in code and GPUI 0.3.9 sources.
- 2026-12-19 — Implemented config settings, Git Review focus + silent refresh, two-part tab labels, remote host removal, and entity-local tab spinner; added spinner SVG asset.
- 2026-12-19 — Fixed refresh signature race found by the visual commit test; fixed blank spinner found by the visual running-command test (bundled SVG instead of gpui-component asset icon).
- 2026-12-19 — Tests, build, visual verification, ADR-0100/0101, CHANGELOG, report.
- 2026-12-19 — Followed the skill gate: restored the `focused_pane_tab_title` contract name, fixed clippy lints (including three pre-existing lints that blocked the gate), reran `scripts/check.sh` — passed (1111 tests); verified `~` tab path in `/tmp/it177-tilde`; updated report.
