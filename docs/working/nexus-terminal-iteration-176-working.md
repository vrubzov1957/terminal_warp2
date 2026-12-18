# Working document: iteration 176 — OSC 52 dialog, Git Review scroll/focus/stats, remote daemon sessions, remote Tab completion

> Document status: finished for this iteration (report written)
> Started: 2026-12-18 · Last updated: 2026-12-18 21:50
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user reviewed the current build and supplied six findings. Item 6 was added in the same
request: Tab completion in remote sessions (both managed SSH hosts and remote-daemon sessions).

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | OSC 52 clipboard confirmation dialog renders correctly (proper button background, no stray "ma" text, dialog inside the pane) and is dismissible; keys must not leak to the terminal while it is open | Visual capture shows the dialog fully inside the window with readable buttons; Escape and Deny/Allow resolve the request and return focus to the terminal; unit test for focus/key capture | done (verified) | `render_clipboard_confirmation` rewritten: modal focus handle `clipboard_focus`, `track_focus`, `occlude`, key capture (Esc deny / Enter allow / all keys swallowed), styled buttons, preview clipped; harness run: dialog opens focused, `key:a` does not reach the composer, Escape denies and closes, "Allow once" click resolves `allow=true`; user confirmed the window looks right |
| 2 | Git Review horizontal scrolling is too slow horizontally and jitters vertically; must behave like an editor diff preview | Horizontal wheel moves content smoothly across the full diff width; vertical wheel scrolls exactly once (no double delta); a gesture never scrolls both axes (no diagonal movement); horizontal scrollbar works | implemented, verification in progress | `overflow_x_scrollbar()` (gpui-component) never scrolled — verified in the harness (wheel events reached the body handler, content never moved) and reported by the user with a Magic Mouse. Replaced by: inner container `.overflow_hidden().track_scroll(&git_review_horizontal_scroll)` (no native wheel listener applies anything, because overflow is not `Scroll`) plus a transparent occluding `git-review-wheel-surface` in front of the list that owns wheel/mouse events and calls `handle_git_review_wheel`. Horizontal scrolling verified in the harness (content shifts, scrollbar thumb moves). Vertical: first event verified, a second vertical event did not move in the last run — under investigation (temporary debug logs in `handle_git_review_wheel`) |
| 3 | Clicking on Git Review text does not focus the panel (only the header/search click focuses it) | A left click anywhere on the diff body focuses the review surface; Escape closes the review; search input still accepts clicks; unit test | implemented, verified by harness (Escape closes) | `git_review_focus` on the overlay (`track_focus`), focused on open and on `on_mouse_down` of the wheel surface; Escape closes and calls `focus_prompt`; typed keys while the review is focused do not reach the shell |
| 4 | Git Review file headers show per-file additions in green `+N` and deletions in red `-N` to the right of the file name | File header renders green `+additions` and red `-deletions` for the file whose hunks follow in that segment | done (verified) | `git_review_file_stats_labels` + green/red spans; the counters were invisible at first because a `flex_1` spacer pushed them to the far right of the scrollable content, outside the viewport — they now sit directly after the file name. Harness capture shows `M a.txt +1 -1`, `A added.txt +1 -0`, `M big.txt +1 -1`, `M long.txt +1 -1` |
| 5 | Remote daemon session behaves as a session on the remote host: shown as remote (not under "This Mac"), starts in the remote home, `cd ~` and paths are the server's, header/cwd/title identify the remote host; architecture must be correct like Rex | Session switcher lists the remote session under its host, not "This Mac"; pane header shows the remote host; remote shell starts in the server home (`/root`), `cd ~` shows `/root`; local-only services do not use local FS/PATH; verified against the live host | done (verified live) | code as described below; live run on `root@95.182.114.99` with the rebuilt helper: switcher shows `nexus157` under Remote, the opened session has tab/header `root /root`, the shell starts in `/root`. (a) root cause of cwd `/`: `new_with_command_and_backend` computed `session_start_cwd` from local fallbacks and spawned the bootstrap thread with it before `new_remote_at_cwd` overwrote it; added `session_start_cwd_override: Option<PathBuf>` used by remote constructors so empty remote cwd reaches `spawn_pane_io`; (b) `backend.is_remote()` forces `snapshot.cwd_is_remote = true` on init, every snapshot, attach and restore; (c) `is_remote_session()`/`remote_host_id()` helpers replace `PaneKind::Ssh` checks for AI context, startup card, intent tip support, history template/prefetch, hot history; (d) workspace: `tab_remote_identity` drives remote icon/title for remote-daemon tabs in all strip/rail paths, header `remote` = `pane.is_remote_session()`, header platform falls back to integration `remote_platform`; (e) session switcher: `filtered_session_indices` orders local then remote by host, `render_session_switcher_row` helper, remote sessions grouped under host rows in `Remote` section |
| 6 | Tab completion in remote sessions (managed SSH host and remote-daemon session): either forward Tab to the remote shell or feed the custom selector with remote data; choose the architecturally correct option | Remote-daemon pane with Nexus-verified integration uses the existing host-side Readline completion protocol (`line-clear`/`line-report`) and mirrors the completed buffer; when the integration lacks those capabilities, or for classic SSH, plain Tab is forwarded to the remote PTY instead of opening the local filesystem selector; local panes unchanged; unit tests | done (verified live) | live run: `cd /ro` + Tab in a remote session completed to `cd /root/` in the composer; standard bash/zsh integrations bind `\e\C-_` → `__nexus_report_line` (bash `bind -x` at first prompt, zsh ZLE widget in precmd) and advertise `line-report` only after binding; they also report `platform=` (os-release ID or uname); `remote_line_completion_available(pane_kind, remote_daemon, mode, has_session, integration)` accepts `backend.is_remote()`; `handle_tab_completion` routes remote panes with unavailable protocol to `forward_tab_to_remote_shell` (clear+draft+Tab, no report) and never opens the local selector; bootstrap tests updated |


## 2. Initial repository state

- Branch `main` at `fd19cb5` (iteration 175 refactor); working tree clean at start.
- User config (live): `language = "ru"`, `vt_engine = "ghostty"` (main backend), `security.osc52 = "ask"`.
- Live remote host in local `hosts.json`: `nexus157` / `root@95.182.114.99` → `ssh://root@95.182.114.99`.
- Remote host state (checked over ssh): Linux Ubuntu, `nexus-daemon 0.1.159` running as user service
  with socket `/root/.local/state/nexus-daemon.sock`; helper md5 equals `dist/linux-helper/x86_64/nexus-daemon`.
- A live remote pane exists on the host (`pane_key 4aa24829-…`) with shell `/usr/bin/bash`; its process
  cwd is `/`, not `/root`, and `nexus ls --panes` labels it `root@usknz-4-min: /`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`render_clipboard_confirmation`, `handle_clipboard_request`, `resolve_clipboard_request`) | OSC 52 prompt | correct layout/background/buttons, remove stray text, focus + key capture + dismiss | visual run with OSC 52 escape, unit tests |
| `crates/nexus-ui/src/pane.rs` (`render_git_review`, `render_git_review_unified_row`, fields around 5342) | Git Review surface | remove manual wheel handler; native horizontal container + native uniform-list vertical; add review focus handle and click-to-focus; colored per-file stats | visual scroll/focus capture; unit tests for stats rendering helper |
| `crates/nexus-ui/src/pane.rs` (`new_remote_at_cwd`, `spawn_pane_io`, `effective_cwd`, remote checks) | remote pane identity/behavior | mark remote-daemon panes as remote (`PaneKind` or snapshot/backend), start in daemon home, no local FS/PATH fallbacks | unit tests + live remote session |
| `crates/nexus-ui/src/workspace.rs` (`finish_remote_session`, `render_session_switcher`, session labels) | remote session UI | group remote sessions under their host, not "This Mac"; label/path from remote host | visual run + tests |
| `crates/nexus-daemon/src/main.rs` (`spawn_pane`) | daemon-side shell spawn | verify empty cwd → HOME; mark remote-origin panes remote in snapshot (`cwd_is_remote`, pane kind) | remote daemon test / live host |
| `crates/nexus-domain/src/session.rs`, `crates/nexus-ipc/src/lib.rs` | `PaneKind`, spawn spec | add remote-origin marker if needed without breaking protocol | cargo check/tests |
| `crates/nexus-ui/src/pane.rs` (`handle_tab_completion`, `remote_line_completion_supported`, `request_remote_line_completion`) | Tab completion routing | use host-side completion for remote daemon + enhanced SSH; forward raw Tab for classic SSH / unverified remote; never local selector on remote | unit tests + live remote capture |
| `assets/shell-integration/*`, `crates/nexus-terminal/src/projection.rs` | integration capabilities | verify remote bash/zsh advertise `line-clear`/`line-report` | remote capture of integration banner/caps |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | OSC 52 modal is mislaid out because the overlay is a normal flex child with `absolute().inset_0()` inside a pane whose layout collapses; keys leak because no focus handle/key capture exists | Reproduce with `scripts/visual-test.sh` + OSC 52 command, inspect screenshot and key routing | confirmed and fixed | modal focus handle + `occlude` + `capture_key_down` swallow; card no longer collapses |
| H2 | Git Review jitter comes from both the uniform list and the manual `on_scroll_wheel` applying the vertical delta, while the manual handler only scrolls horizontally when `delta.y == 0` and bypasses native scroll accumulation | Read GPUI `list.rs`/`div.rs` dispatch order (child bubble first) and the current handler | confirmed by code reading; the first fix (gpui-component `overflow_x_scrollbar()`) did not scroll at all | drive both axes from one handler (`handle_git_review_wheel`) on an occluding surface; the list's own wheel listener stays inactive because its hitbox is occluded |
| H2b | gpui-component `Scrollable` wraps the caller element as `content` with `flex_none().w_auto().min_w_full()` and puts the scroll area in a new `div().size_full().track_scroll(...).overflow_x_scroll().lock_scroll_axis()`; wheel events reach the content but the area never moved | Harness: wheel events logged on the body handler, screenshots unchanged for `±240px`; user confirmed with a Magic Mouse | confirmed | do not use the wrapper here; own `ScrollHandle` + `overflow_hidden().track_scroll()` and manual offset |
| H2c | Harness scroll signs: GPUI clamps `scroll_offset` to `[-max, 0]`, so a positive delta is clamped away | `scroll:675,356,240,0` and `0,160` produced no change; `-240`/`-200` did | confirmed | negative delta scrolls content right/down in synthetic input |
| H3 | Git Review click does not focus because the review surface has no `track_focus`/`focus_handle`; only the search `Input` takes focus | Read `render_git_review`: only `Input::new` creates a focus handle | confirmed | add review focus handle, focus on open and mouse-down on the body |
| H4 | File header stats are a single faint string | Read `render_git_review_unified_row`: `format!("+{} -{}", …)` in `Palette::faint()` | confirmed | render separate green/red spans |
| H4b | File header stats invisible although rendered: a `flex_1` spacer pushed them to the right edge of the scrollable content, outside the viewport | Harness capture showed headers without counters | confirmed | place the counters directly after the file name/path |
| H5 | Remote session is shown under "This Mac" because `render_session_switcher` renders every `SessionRecord` in the local `rows` section regardless of `SessionEndpoint`; `finish_remote_session` creates `SessionRecord::new_local` with remote endpoint | Read `render_session_switcher` and `finish_remote_session` | confirmed | filter local group to `endpoint.is_local()`, render remote sessions in the host/remote section |
| H6 | Remote pane behaves locally because the daemon always spawns `PaneKind::LocalShell` with `cwd_is_remote=false`; the client's `new_remote_at_cwd` cannot distinguish it later except via `backend.is_remote()` | Read `spawn_pane_io`, daemon `spawn_pane`, projection `handle_osc_7` | confirmed | mark remote-owned panes as remote in the spawn contract and projection, use `backend.is_remote()` in UI |
| H7 | Remote shell cwd is `/` instead of `/root` | Live host `nexus ls --panes` shows `root@usknz-4-min: /`; `/proc/2675621/cwd -> /`; daemon env HOME=/root | confirmed symptom; root cause found in client (`session_start_cwd` computed before remote override) | `session_start_cwd_override` for remote constructors |
| H8 | Tab on remote daemon falls into the local completion selector because `remote_line_completion_supported` requires `PaneKind::Ssh { Enhanced }` and `tab_token_targets_path_or_directory` uses local FS | Read `handle_tab_completion`, `remote_line_completion_supported` | confirmed | extend host-side completion gate to remote-daemon panes; forward raw Tab otherwise |

## 5. Work plan

- [x] Step 1 — OSC 52 prompt: layout/background/focus/dismiss fixed, verified in the harness and by the user.
- [x] Step 2 — Git Review: per-file stats (verified), click focus + Escape (verified), horizontal scroll reworked to an own handle + occluding wheel surface with a single axis-locked handler (horizontal verified; vertical repeat under investigation).
- [ ] Step 2b — Finish Git Review scroll verification: repeated vertical scrolling, diagonal gesture must move only one axis, remove the temporary `DEBUG review wheel` log, tune gesture hysteresis (user saw twitches), run the new unit test.
- [x] Step 3 — Remote-daemon session identity: remote grouping/label/header, remote cwd/home, no local FS/PATH fallbacks; code done, check passes; live verification pending (needs rebuilt Linux helper + remote integration update).
- [x] Step 4 — Remote Tab completion routing (host-side completion for remote daemon with verified integration; raw Tab fallback); code done, check passes; tests + deploy pending.
- [ ] Step 5 — Run gates (`scripts/check.sh` or targeted equivalents), visual verification, docs/ADR/CHANGELOG, report.

## 6. Decisions, risks, must-not-break

- Main local session must not be disturbed: the live GUI/local daemon/session data are read-only for
  diagnosis; tests and visual runs use isolated HOME. User explicitly allowed reworking remote
  sessions and working in the running app where needed.
- Ghostty (`vt-ghostty`) is the primary backend; visual runs must keep it selected in config.
- Must not break local pane behavior: local completion selector, local Git Review, local session
  switcher grouping, local daemon panes.
- Protocol compatibility: remote daemon 0.1.159 is deployed; new fields in IPC must be
  backward-compatible (`#[serde(default)]`) or negotiated via existing capability strings.
- Git Review wheel handling is deliberately manual and O(1) per event: one `ScrollHandle` for the
  horizontal offset, the uniform list's `base_handle` for the vertical offset, no per-row work and
  no full re-layout per tick. The occluding surface must stay in front of the list (otherwise the
  list's own listener would apply a second vertical delta) and the horizontal scrollbar layer must
  stay in front of the surface (otherwise its thumb could not be dragged).
- Temporary debug logging (`DEBUG review wheel …` in `handle_git_review_wheel`) must be removed
  before the report.

## 7. Open questions

- Question: should a remote-daemon session be a new `PaneKind` variant or keep `LocalShell` plus a
  remote flag from the spawn contract? → cautious option: keep wire `PaneKind` compatible and add
  remote-origin information via a new optional spawn field / snapshot flag; UI uses
  `backend.is_remote()` as the authoritative source where available.
- Question: why did the second vertical wheel event in the last harness run not move the list?
  → check `max_offset()` of the list `base_handle` and the delivered event in the debug log; the
  first vertical event did move it.
- Question: is the reported twitching caused by axis switching inside one gesture (hysteresis too
  weak: 1.9×/6px, 28 ms gesture separation) or by something else? → tune and re-verify with a
  diagonal synthetic gesture.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-18 20:25 | `git status --short` | passed | clean at `fd19cb5` |
| 2026-12-18 20:25 | live `ssh root@95.182.114.99 …` | passed | daemon active, pane cwd `/`, helper hash matches |
| 2026-12-18 20:25 | `nexus -S ssh://root@95.182.114.99 ls --panes --json` | passed | remote pane `4aa24829` alive, label `root@usknz-4-min: /` |
| 2026-12-18 21:05 | `scripts/visual-test.sh --out /tmp/it176-git3 … --action open-git-review` | passed | file headers show `+N -N` right after the file name |
| 2026-12-18 21:12 | `--input scroll:675,356,±240,0` / `0,±120` with debug wheel logging | failed | wheel events reached the body handler (incl. real momentum stream) but the gpui-component container never moved; positive deltas are clamped by GPUI |
| 2026-12-18 21:20 | own `ScrollHandle` + occluding wheel surface, `scroll:675,356,-240,0` | passed | content shifts horizontally, scrollbar thumb moves |
| 2026-12-18 21:25 | `scroll 0,-200` then diagonal `-400,-100` then `-50,-400` | partial | first vertical event moved the list, horizontal part of the diagonal moved only sideways, the last vertical event did not move (under investigation) |

## 9. Step log

- 2026-12-18 20:30 — Recon of all six items, hypotheses recorded; starting with OSC 52 visual reproduction and Git Review code fixes.
- 2026-12-18 17:40 — Git Review fixes (scroll, focus, colored stats) applied; remote cwd root cause fixed (`session_start_cwd_override`); remote backend flag forced on snapshots; workspace grouping/header/tab identity updated; OSC 52 dialog rewritten with modal focus/key capture; standard bash/zsh integrations extended with `line-report` + platform; remote completion gate extended with raw-Tab fallback. `cargo check -p nexus-ui -p nexus-session -p nexus-terminal` passes (EXIT=0). Visual-test build running.
- 2026-12-18 21:05 — OSC 52 verified by the user. Per-file stats were invisible because of the `flex_1` spacer; counters moved next to the file name and verified in a capture.
- 2026-12-18 21:20 — Horizontal scrolling was broken in the first rework (gpui-component `overflow_x_scrollbar()`); replaced by an own `ScrollHandle` container plus an occluding wheel surface and a single axis-locked handler `handle_git_review_wheel` (`GitReviewScrollGesture`, unit test `git_review_wheel_gesture_locks_to_one_axis`). Horizontal scrolling verified; vertical repeat and hysteresis still open.
- 2026-12-18 21:30 — Working document updated with the real state (items 1 and 4 done and verified, item 2 in verification, items 5 and 6 pending build/deploy/live check) and with the remaining work.
- 2026-12-18 21:45 — Linux helper rebuilt and deployed to `root@95.182.114.99`, service restarted; live run verified remote grouping, header `root /root`, shell in `/root` and Tab completing `cd /ro` → `cd /root/`. The harness could not copy `~/.ssh/id_ed25519` (sensitive-read policy), so the seed directory contains only `config` and `known_hosts` and authentication goes through the SSH agent.
- 2026-12-18 21:50 — Debug logs removed, `cargo fmt` applied, targeted tests green (12 suites), ADRs 0098/0099 and the CHANGELOG section written, report `docs/iteration_reports/nexus-terminal-iteration-176-report.md` validated (PARTIAL: reported scroll twitching not reproduced, full `scripts/check.sh` gates not run).
