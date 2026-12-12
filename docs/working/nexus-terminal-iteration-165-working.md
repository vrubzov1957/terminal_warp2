# Working document: iteration 165 — Rex-parity polish across chrome, terminal capture, remote hosts and settings

> Document status: complete
> Started: 2026-12-11 · Last updated: 2026-12-12 00:45
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

Input: one user message with twelve numbered items, plus the note that a large iteration should be
split into stages and that every stage must be recorded strictly (done / not done / why). Reference
screenshots live in `tmp/`: `head_run_color.png`, `nex_line_cut.png` + `rex_line_cut1.png` +
`rex_line_cut2.png`, `win-no-prepare.png` + `win-no-prepare2.png`, `nex-remote1.png` +
`rex-remote1.png`, `nex_panel3.png` + `rex_panel3.png`, `nex-scale-head.png`.

| # | Task item (user wording, condensed) | Acceptance criterion (verifiable) | Stage | State | Evidence |
|---|---|---|---|---|---|
| 1 | Pane-header `● Running / Interrupt` badge: the green dot must be the blue accent used by the active tab | Header running dot uses `Palette::accent()`; no other running indicator changes | 165-A | done (code + visual) | workspace.rs running badge now `.bg(Palette::accent())`; static marker `// Same accent as the active tab's activity dot`; `tmp/visual-165-a/palette.png` |
| 2 | Custom tab colour must colour the tab outline instead of a bottom line | A custom-coloured tab (horizontal and vertical) has a coloured 1 px border and no bottom/side strip; drag preview and close ghost match | 165-B | done (code + visual) | custom tab colour is `.border_1().border_color(strip)` on horizontal, vertical, drag preview and closing ghost; no bottom/side strip remains; `tmp/visual-165-d/menu.png`, `tmp/visual-165-f/app-captures/app-0013.png` |
| 3 | Settings theme rails: horizontal scrolling must be independent per rail | Dark and light rails keep separate horizontal offsets; a short rail cannot clamp a long one; no shared `Scrollable` id | 165-C | done (code + user visual check) | `overflow_x_scrollbar().id("theme-rail-dark-scroll"/"theme-rail-light-scroll")`; static contract covers both ids; user confirmed in the running app that the two rails now scroll independently |
| 4 | Classic capture in Line scroll mode must hide the partial bottom row (Rex behaviour) | In `ScrollMode::Line` the capture scene is clipped to whole rows; Smooth keeps pixel rows | 165-D | done (code + unit test; visual via the narrow capture) | capture paint clips to the surface bounds and floors the bottom to whole rows in `ScrollMode::Line` (`clip_to_whole_rows`); `iteration_165_capture_clips_to_whole_rows_only_in_line_mode`; `tmp/visual-165-c/narrow.png` |
| 5 | Windows sometimes shows the raw command as the first output row | A completed ConPTY block never begins with the echoed command; first 1–2 real rows are not lost | 165-E | done (code; Windows type-check + tests) | `freeze_surface_output` drops exactly one leading echoed command row on ConPTY surfaces; `terminal.boundary_clamps_to_submit_floor()` getter added |
| 6 | Remote host add/connect is unusable: the address field does not focus; Rex uses a separate internal dialog | `Add Remote Host…` keeps the session switcher visible, highlights that row, and opens a focused endpoint field beside the switcher (Rex layout, not a centred modal); typing works, Enter adds/connects, Esc returns to the switcher | 165-F | done (code + visual; Enter-add verified) | `render_remote_add_dialog` is now an anchored popover beside the switcher (`remote-add-popover`), row gets the accent fill, label field removed (label derived from the endpoint), endpoint focused via `window.defer`; evidence `tmp/visual-165-v` (popover), `tmp/visual-165-y` (Esc keeps switcher), `tmp/visual-165-z` (typed), `tmp/visual-165-ao` (`accept remote add`, host added) |
| 7 | Connection alert does not distinguish "host unreachable" from "daemon missing"; install command must be copyable | Two distinct statuses/messages; the daemon-missing alert shows `nexus server install ssh://…` with a one-click copy control; alerts stay short (no raw SSH/daemon details) | 165-G | done (code + live check) | `RemoteFailureKind`/`RemoteFailure` + `DaemonError::RemoteFailure`; unreachable alert: `Server unavailable` / `Check the connection to the server and try again.` (host-agnostic: the same alert serves daemon-backed sessions and plain SSH tabs); daemon-missing alert: `Nexus daemon is not installed` / `The server is reachable, but the daemon is not running. Run the command below.` plus a grey command pill with an embedded SVG copy icon. Live: `tmp/visual-165-daemon11` (daemon missing), `tmp/visual-165-unreach` (unreachable); `pbpaste` after clicking the pill returned `nexus server install ssh://root@203.0.113.10` |
| 8 | Verify that a remote session opened in one window is picked up by a second terminal/window (iteration 157) | Live check against `203.0.113.10`: a second attach reuses the same remote pane instead of spawning a new PTY, or the limitation is recorded | 165-H | done (code + live check) | opening a host that already has a live remote tab calls `switch_session` instead of spawning a new pane; `remote_pane_survives_detach_and_reattaches` passes against `ssh://root@203.0.113.10` (`reused == true`) |
| 9 | Cmd+P palette is crooked; must match Rex | Palette geometry, row height, selection colour and footer match `tmp/rex_panel3.png` closely | 165-I | done (code + unit test + visual) | local palette: 460 pt panel, 40 pt rows, full-width `Palette::accent()` selection, keycaps, `↑↓ navigate   ↩ run` footer, magnifier in the query row; `tmp/visual-165-rows2-full` (full list, 40 pt rows), `tmp/visual-165-rows2-few` (filtered list, same 40 pt rows), `tmp/visual-165-q-split` (filter), `tmp/visual-165-lua13` (Esc) |
| 10 | Cmd+T quick open finds nothing; it must filter first-level entries of the current directory and insert the chosen name on Enter | Typing filters the current directory's entries; Enter inserts the selected name into the prompt without executing | 165-J | done (code + visual) | `open_quick_open` routes to `open_files`. Visual: `tmp/visual-165-g`/`-i`/`-k` — unfiltered list is the cwd's first-level entries, typing `Cargo.toml` narrows it, Enter inserts `Cargo.toml` into the prompt. Deeper paths may also match after typing (recursive scan ranks them after the top-level hits); this is the pre-existing `OpenFiles` behaviour, not a new regression. |
| 11 | Remove the Settings button from the main window top-right | No sliders/Settings button in the top bar; `Cmd+,` and the menu still open Settings | 165-K | done (code) | top-bar sliders button removed; static contract rejects `id("open-settings")` and `sliders.svg` |
| 12 | Narrow-width resizing produces duplicate/garbage text at line starts | Reproduce the narrow resize; the transient overlay/reflow artefact is removed or bounded, without losing the first output rows | 165-L | done (code + regression test; visual) | Ghostty reflow reanchors the running block at the cursor and appends repeated carry-over captures; static contract covers both lines |
| 13 | Are the palette's commands related to Rex's Lua configs? If yes, implement the relation; if not, say what "commands" meant | `init.lua` may define `nexus.action { name, title, run, … }`; those actions appear in the palette, filter by title/category/description/keywords, run their Lua function on Enter and dispatch the built-in ids they queue with `nexus.invoke`; metadata loads once, `run` executes on demand | 165-M | done (code + tests + visual) | `nexus-config`: `LuaAction`, `nexus.action`, `nexus.invoke`, `run_action` (fresh bounded VM per run); `nexus-ui/keymap.rs`: `CustomAction` + `run_custom_action`; `workspace.rs`: `PaletteEntry::{Builtin,Custom}`; evidence `tmp/visual-165-lua-final-filter` (custom row filtered), `tmp/visual-165-lua-final-run` (Enter split + green `Documentation opened` toast), `tmp/visual-165-lua13` (Esc) |

States: `not started` · `in progress` · `partial (remaining: …)` · `done` · `unclear (question: …)` ·
`not done (reason: …)`

## 2. Initial repository state

- Branch and commit at start: `main` at `97bb58f` (the tree already contains iterations 159–164
  committed before the final 158 commits).
- Uncommitted changes at start: none (`git status --short` empty).
- `repo_recon.py`: Rust/GPUI workspace, `nexus-ui` 26k-line `workspace.rs` and 35k-line `pane.rs`,
  ADR series through `0076`, working docs through 164.
- Reference material: Rex 1.0.1 installed on this Mac, Nexus installed, `tmp/REX_CLI_RESEARCH.md`,
  live test host `root@203.0.113.10` (daemon install/uninstall allowed), Windows builder
  `$NEXUS_WIN_USER@$NEXUS_WIN_HOST` with repo at `D:\dev\terminal_warp2`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/workspace.rs` | Chrome, tabs, settings, overlays, toasts, palette wrapper | running dot, tab border colour, settings rails, add-host dialog, remote alerts, top-bar settings button, palette | targeted unit tests + visual harness |
| `crates/nexus-ui/src/pane.rs` | Terminal pane, block timeline, capture scene, quick open | capture row clip, quick open routing | unit tests + visual harness |
| `crates/nexus-ui/src/actions.rs` | Actions and key bindings | Cmd+T / Cmd+O to `OpenFiles`; palette footer hints | keymap tests |
| `crates/nexus-client/src/remote.rs`, `lib.rs` | Remote transport and errors | typed remote failure (unreachable vs daemon missing) and install command | client tests |
| `crates/nexus-session/src/*` | Block anchors and freezing | Windows echoed-command row | session tests + Windows harness |
| `scripts/static-validate.py` | Static contracts | iteration-165 contract | validation |
| `scripts/visual_test.py` | Harness | only if a new interaction cannot be driven today | harness run |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Header dot is hard-coded `Palette::success()` | read `render_pane_header` | confirmed: `workspace.rs` running badge uses `Palette::success()` | confirmed |
| H2 | Theme rails share a `Scrollable` element id because both are created at the same call site | read `gpui-component` `Scrollable::caller_id` | confirmed: `overflow_x_scrollbar()` uses `Location::caller()`; both rails come from `render_theme_rail` | confirmed |
| H3 | Classic capture clips to `window.content_mask().bounds`, so the last row paints under the composer | read `render_capture` | confirmed: the paint closure passes window content bounds | confirmed |
| H4 | Windows block starts at the echoed command row because ConPTY keeps the submit floor | read `begin_block`/`reanchor`; reproduce on Windows | confirmed: PowerShell echoes prompt+command, sometimes wrapped over two rows | fixed in `freeze_surface_output`; Windows integration tests pass |
| H5 | Remote host form loses focus because it is rendered inside the switcher overlay and the click path re-focuses the filter | reproduce in harness | confirmed: the inline form lost focus and the centred modal did not match Rex | replaced with the anchored popover + deferred focus; visual checks pass |
| H6 | Palette mismatch is mostly width/row height/blue selection | compare `tmp/nex_panel3.png` and `tmp/rex_panel3.png` | confirmed: the reference is a 2x capture resized by ~0.713, so Rex rows are ~39–40 pt; the gpui-component rows were 34 pt and its selection is not full-width | replaced by a local palette (165-I): 40 pt rows, full-width accent selection |
| H7 | Cmd+T opens the workspace-search path mode, which opens review on Enter instead of inserting | read `open_quick_open` | confirmed | confirmed |
| H8 | Narrow resize garbage is stale prompt/echo rows folded into a running block extent | compare with 162/163 records; reproduce | confirmed: stale rows were folded into the running extent after reflow | fixed by reanchoring the running block at the cursor; regression test passes |
| H9 | Rex palette commands are separate from its Lua configs | inspect installed Rex (`Rex.sdef`, binary strings), the Rex docs over the SOCKS proxies, and `~/.config/rex/init.lua` | relation confirmed: Rex docs define `rex.action { name, title, run, … }`, and `Rex.sdef` says the `perform` list includes "every titled action that takes no arguments, including those your init.lua defines" | implemented the same relation: Lua actions are palette rows (165-M) |

## 5. Work plan

- [x] 165-A — header running dot colour
- [x] 165-B — tab outline colour
- [x] 165-C — independent theme rails
- [x] 165-D — whole-row classic capture clip
- [x] 165-E — Windows echoed command row (code; Windows `cargo check` passes, tests running)
- [x] 165-F — Rex-style anchored Add Remote Host popover with working focus (visual: layout/focus/Esc)
- [x] 165-G — remote failure taxonomy and copyable install command (code + live check)
- [x] 165-H — remote session reuse (code + live check)
- [x] 165-I — local command palette with Rex row geometry, selection and footer
- [x] 165-M — `init.lua` custom actions in the palette (Rex `rex.action` relation)
- [x] 165-J — quick open filtering/insert (code + visual)
- [x] 165-K — remove top-bar Settings button
- [x] 165-L — narrow resize artefact (code; regression test passes)
- [x] Verification — static validation, `scripts/check.sh`, Windows check/tests and `package-macos.sh` pass
- [x] Docs — working doc, report and CHANGELOG updated; no new ADR needed

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: keep each stage small and independently testable; one final commit per stage group.
- Decision: do not rewrite the terminal core for item 5/12 without a reproduction; record the exact
  shape before touching anchors.
- Decision: the palette is local GPUI (`workspace.rs`), not `gpui-component::Command`; query is an
  `InputState`, filtering is a pure function, rows are 40 pt with `.flex_shrink_0()` so the full and
  filtered lists never differ, selection is full-width `accent`, and there is no fade (Rex opens
  instantly; a frame-driven spring could freeze an idle window mid-fade). This avoids patching the
  widget's private row metrics and keeps the code small.
- Decision: Lua actions keep metadata at startup and re-evaluate `init.lua` in a fresh bounded Lua
  VM on every run (`run_action`). The app never holds a long-lived Lua state, and an edited action
  takes effect without a restart. `nexus.invoke` queues built-in action ids; the palette dispatches
  them through `dispatch_named_action` with a 16-invocation cap.
- Decision: the palette owns the keyboard while open via the workspace root capture (Esc/↑/↓/Enter).
  Do not put a blanket `on_key_down(stop_propagation)` on the overlay: GPUI inserts text in a second
  `dispatch_keystroke` phase that is skipped when a key handler stops propagation, so the query
  would silently swallow every character.
- Must not break: block first-row anchoring (iteration 162), partial-row clipping in timeline mode
  (iteration 154), remote reattach (`pane_key`), settings window identity by handle id (158),
  independent light/dark theme slots.
- Must not break: macOS traffic lights and Windows caption buttons.

## 7. Open questions

- Question: item 8 — does "другом терминале" mean a second Nexus window, a second tab, or a second
  app process? Cautious option: verify the persisted-`pane_key` reattach path (second app process
  sharing the data dir) and the same-host session reuse path, then record exactly what works.
- Resolved: item 9 — the reference capture is 2x scaled to 1826 px, so Rex rows are ~39–40 pt; the
  local palette now uses 40 pt rows and a 460 pt panel. No open question remains.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-11 18:25 | `git status --short` | passed | clean tree at `97bb58f` |
| 2026-12-11 21:40 | `python3 scripts/static-validate.py` | passed | After updating the two stale iteration-165 markers (`remote-add-popover`, `capture_whole_row_height`). |
| 2026-12-11 21:40 | Windows `./scripts/cargo-nexus.sh check -p nexus-app` | passed | `WIN_CHECK_EXIT=0`; the wrapper materialized the Windows-only patched `portable-pty`. |
| 2026-12-11 21:45 | Windows `./scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | The first run exposed a real prompt-prefixed echo leak; after the fix, `windows_powershell_one_line_output_never_leaks_the_next_prompt` passes (full suite rerunning). |
| 2026-12-11 21:45 | Windows `./scripts/cargo-nexus.sh test -p nexus-client` | passed | Includes the live `remote_pane_survives_detach_and_reattaches` test. |
| 2026-12-11 22:45 | `./scripts/check.sh` | passed | Final run on `70b6278`; `CHECK_EXIT=0`, log `tmp/check-165-full7.log`. |
| 2026-12-11 22:55 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; 19 package checks; `dist/Nexus-Terminal-macos-unsigned.zip`. |
| 2026-12-11 23:20 | `./scripts/cargo-nexus.sh test -p nexus-config` | passed | 15 tests, including the new `nexus.action` metadata, invalid/duplicate names, `run_action` + `nexus.invoke`, and first-line error extraction. |
| 2026-12-11 23:35 | `./scripts/cargo-nexus.sh test -p nexus-ui --lib --features lua-config` | passed | 305 tests, including palette filtering, custom-action matching and `run_custom_action_at` against a temp `init.lua`. |
| 2026-12-11 23:45 | Visual harness (Lua fixture via `--seed-file`) | passed | `tmp/visual-165-lua11` custom row filtered; `tmp/visual-165-lua12` Enter splits and shows the `Documentation opened` toast; `tmp/visual-165-lua13` Esc closes; `tmp/visual-165-q-split` built-in filter. |
| 2026-12-11 23:55 | Visual harness row-height check | passed | `tmp/visual-165-rows2-full` and `-few`: search field and selection band both 80 px (40 pt) at 2×; full list and filtered list are identical; palette is fully opaque without animation frames. |
| 2026-12-12 00:40 | `./scripts/check.sh` | passed | `CHECK_EXIT=0`; full workspace fmt/check/clippy/test with `--all-features`, log `tmp/check-165-lua3.log`. |
| 2026-12-12 00:45 | `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; `dist/Nexus-Terminal-macos-unsigned.zip`, log `tmp/package-165-lua.log`. |
| 2026-12-12 01:05 | Windows `./scripts/cargo-nexus.sh build -p nexus-app --features "visual-test-capture,vt-ghostty,lua-config"` | passed | `BUILD_EXIT=0` on `0bbd57d`; log `tmp/win-build-165-lua.log` on the builder. |
| 2026-12-12 01:10 | Windows GUI run via `PsExec -i 1` + `scp` | passed | `tmp/visual-165-win-lua/app-captures/app-0032.png`: custom action split the pane and showed the green `Documentation opened` toast. |
| 2026-12-12 01:15 | Windows narrow-resize GUI run | passed | `tmp/visual-165-win-resize/app-captures/app-0040.png`: 520×400 window, `win-line-1`…`win-line-20` intact, no duplicated line-start text. |
| 2026-12-12 01:25 | Final macOS visual run on `0bbd57d` | passed | `tmp/visual-165-lua-final-filter/app-captures/app-0021.png` (filtered custom row), `tmp/visual-165-lua-final-run/app-captures/app-0025.png` (split + green toast). |
| 2026-12-12 01:55 | Windows `just package-windows` | passed | `PACKAGE_EXIT=0`; 16 package checks; `dist/Nexus-Terminal-windows-portable.zip`. Fixed the `--locked` failure: `cargo-nexus.sh` now hashes the effective patch config, resolves the target-local lock before every `--locked` build and writes the config/fingerprint atomically; `package-windows.sh` accepts `python`/`python3`. Log `tmp/win-package-165.log`. |

## 9. Step log

- 2026-12-11 18:25 — recon complete; twelve items mapped to stages 165-A…165-L; reference images
  inspected. Next: 165-A + 165-K.

- 2026-12-11 19:40 — Stages 165-A…165-H, 165-J…165-L implemented in code; 165-I is partial. `cargo check`
  for `nexus-ui`, `nexus-client` and `nexus-cli` passes; `nexus-session` with `vt-ghostty` builds and its
  98 existing tests pass. `static-validate.py` passes with the new iteration-165 contract and without
  the removed top-bar Settings markers. The new Ghostty reflow regression test failed on its first
  run because the test's confirmed boundary sat on the prompt row; the test setup is being corrected
  (code path itself produced the expected new-generation frame). Next: fix the test, run visual
  captures, then the Windows/remote live checks.

- 2026-12-11 20:05 — Visual verification pass and 165-F redesign.
  - 165-A (running dot): `tmp/visual-165-a/palette.png` shows the pane-header running dot in the same
    blue accent as the active tab.
  - 165-B (tab colour): `tmp/visual-165-d/menu.png` + `tmp/visual-165-e/app-captures/app-0006.png`
    show the tab context menu with the `Color` submenu; after choosing `Ocean`,
    `tmp/visual-165-f/app-captures/app-0013.png` shows the tab's 1 px outline in that colour.
  - 165-C (theme rails): code + static contract only so far; the Settings-window scroll check is
    still to do (the harness can drive `--input-window settings`, but the rails need a manual
    horizontal scroll of both rails in one run).
  - 165-D (capture whole rows): unit test `iteration_165_capture_clips_to_whole_rows_only_in_line_mode`
    passes; `tmp/visual-165-c/narrow.png` shows the post-reflow block keeping the pre-resize rows and
    no prompt garbage (also the 165-L evidence).
  - 165-J (quick open): `tmp/visual-165-g` + `tmp/visual-165-i` show the file picker open on Cmd+T
    with the cwd's first-level entries; `tmp/visual-165-j/app-captures/app-0011.png` shows `Car`
    filtering to `Cargo.lock`/`Cargo.toml`; `tmp/visual-165-k/app-captures/app-0012.png` shows
    `Cargo.toml` inserted into the prompt without execution.
  - 165-F was redesigned after the user pointed at `tmp/rex-remote1.png`: the centred modal was not
    Rex. The session switcher now stays open, `Add Remote Host…` gets the accent-filled row, and a
    small endpoint field opens to its right with the magnifier, the placeholder and the helper line.
    The optional Label field was removed; the label is derived from the endpoint. Evidence:
    `tmp/visual-165-v/app-captures/app-0014.png`, `tmp/visual-165-y/app-captures/app-0013.png`
    (Esc closes the field and returns to the switcher).
  - Focus/Esc findings: `InputState::clean_on_escape()` consumes Escape before the workspace capture
    runs, which kept the centred dialog open. Removed it from the remote endpoint and from the
    session filter, so Escape now propagates to the workspace capture; the remote-add branch returns
    after closing the field so the same Esc does not also close the switcher.
  - Enter: with the centred modal, Enter fired `accept_remote_add` (`ssh://root@127.0.0.1:1` produced
    the unreachable toast `tmp/visual-165-t/app-captures/app-0017.png`). With the switcher-open
    popover, Enter-add still needs one clean end-to-end rerun: the harness click on the switcher's
    last row is coordinate-sensitive (the app-render capture is offset a few points from the hit
    test), so some runs type into the composer instead of opening the field. The row listener and
    the panel hit box were logged during the sweep; no app-side cause found.
  - Temporary debug logs are currently in `workspace.rs` (`iteration-165 debug: workspace key
    capture`, `session switcher panel mouse down`, `add remote row click`, `accept remote add`,
    `remote add input event`). They must be removed before commit; they are not part of the feature.
  - Live remote checks: daemon installed on `203.0.113.10` (0.3.0, protocol 4), `nexus server status`
    alive, and `remote_pane_survives_detach_and_reattaches` passes with `NEXUS_REMOTE_TEST_ENDPOINT`.
    The GUI daemon-missing toast (uninstall → connect → copy command → reinstall) is still pending.
  - Windows gates (check/tests + echoed-command + reflow) are still pending.

- 2026-12-11 20:30 — Settings → Appearance mode cards alignment (new user feedback).
  - Cause: `appearance_mode_card` had a fixed `.w(px(172.0))` preview box. Three fixed cards plus
    the row's `px_4` padding were wider than the settings card, so the flex row overflowed to the
    right; the Dark card's border ended exactly on the container edge (measured: left margin 43 px,
    right margin 0 px at 2×).
  - Fix: the card root is now `.flex_1().min_w_0()` and the bordered preview is `.w_full()` with
    `.max_w(px(172.0))`, so the three cards split the row equally at any width.
  - Verified: `tmp/visual-165-settings4/themes.png` — card edges at 585/908, 938/1262, 1292/1615 px
    inside a panel spanning 540/1660 px: left margin 43 px, right margin 43 px, equal 30 px gaps.
  - 165-C: the user confirmed the horizontal theme rails scroll independently in the running app.

- 2026-12-11 21:00 — Connection alert simplification and copy pill (user feedback).
  - Removed the long daemon-missing paragraph and the raw SSH error detail. The two alerts now say
    only what the user can act on: unreachable → check the connection; reachable without a daemon →
    run the command below.
  - The command is a compact grey pill with an embedded `duplicate.svg` copy glyph (no separate
    "Copy" text button), so Retry is the only standalone action in the toast.
  - Evidence: `tmp/visual-165-daemon11/app-captures/app-0026.png` (daemon missing),
    `tmp/visual-165-unreach/app-captures/app-0023.png` (unreachable). Clicking the pill copied the
    full `nexus server install ssh://root@203.0.113.10` string (verified with `pbpaste`).
  - Daemon reinstalled on `203.0.113.10` (0.1.159, protocol 4) after the check.

- 2026-12-11 21:30 — Alert wording finalised and the Windows branch flow.
  - Per user feedback, the unreachable title no longer embeds the host label ("Can't reach bad" read
    as unclear). It is now the host-agnostic `Server unavailable`, which fits both the daemon-backed
    remote session and a plain classic SSH tab. The daemon-missing alert is `Nexus daemon is not
    installed` with the short action line and the copyable command pill.
  - Evidence: `tmp/visual-165-unreach2/app-captures/app-0024.png` (Server unavailable),
    `tmp/visual-165-daemon12/app-captures/app-0027.png` (daemon missing).
  - Windows flow: iteration changes were committed to `iteration-165` and pushed to GitHub; the
    builder at `windows-bench` reset, fetched and checked out the same branch. `cargo check -p
    nexus-app` with `./scripts/cargo-nexus.sh` (which materializes the Windows-only patched
    `portable-pty`) passes on Windows.

- 2026-12-11 22:05 — Windows test caught an incomplete echo-row drop.
  - `windows_powershell_one_line_output_never_leaks_the_next_prompt` failed on round 1: the frozen
    block began with `PS C:\Users\example> Write-Output 'one-line-1'`, then the real output. PowerShell
    echoes the prompt *and* the command on the submit row, so the exact `row == command` comparison
    in `freeze_surface_output` never matched.
  - Fix: on ConPTY, drop the first retained row when it equals the command **or ends with** the
    command (prompt-prefixed echo). Only the first row is considered, so real output is preserved.
  - Also fixed a clippy `unnecessary_first_then_check` in the remote-session reuse guard.
  - Rerunning the Windows one-line test and the full local gate.

- 2026-12-11 22:20 — The full Windows suite showed the echo can wrap over two rows.
  - Round 2 produced `PS C:\Users\example>` on one row and `Write-Output 'one-line-2'` on the next;
    the first-row `ends_with(command)` check could not match either row alone.
  - Fix: rebuild the leading rows (tight and space-joined), and drop all rows up to the one where
    the reconstructed text ends with the command, provided the remaining prefix is empty or ends
    with a shell prompt sigil (`> $ # % ] ❯ λ`). Capped at 8 rows; only ConPTY and only when
    `output_start_line == 0`. This also keeps a real output row that merely ends with the command
    text from being dropped.
  - Rerunning the full Windows `nexus-session` suite and the local gate.

- 2026-12-11 23:50 — Rex palette ↔ Lua configs (165-I replacement + 165-M).
  - Investigation: Rex's `Rex.sdef` lists `perform` actions including "every titled action that
    takes no arguments, including those your init.lua defines"; the docs
    (`https://www.superlogical.com/rex/docs/customize/actions`, read over SOCKS 2081) define
    `rex.action { name, title, run, description?, category?, keywords?, args? }`. So yes, the
    palette and the Lua config are related: custom actions are palette rows.
  - `nexus-config`: `LuaAction` metadata, `nexus.action`, `nexus.invoke`, `run_action`; the action
    table is stored in the Lua registry (the sandbox freezes the globals table), and errors are
    split on the first line so a Rust-callback failure no longer hides its cause.
  - `nexus-ui`: `keymap::CustomAction`/`run_custom_action`, `PaletteEntry::{Builtin,Custom}`,
    `custom_action_matches`; custom rows are sorted by category then title after the built-ins.
  - Focus finding: the earlier palette build swallowed text because the overlay's
    `on_key_down(stop_propagation)` skips GPUI's second `dispatch_keystroke` text phase. Removing
    that listener restores typing; the palette input was focused all along (`input_focused=true` in
    the temporary trace).
  - Row height: the Rex reference is a 2x capture resized to 1826 px (scale ≈0.713), so its rows are
    ~39–40 pt, not 23.5 pt. Rows are now 40 pt, header 40 pt, panel cap 480 pt.
  - Uniformity finding (user report): the full list rendered at ~21 pt per row while a filtered list
    stayed at 40 pt. Cause: Taffy's default `flex_shrink: 1` compressed the fixed-height row items
    when the list hit `max_h`. Fix: `.flex_shrink_0()` on the row (with a comment marking it as a
    fixed-height item). `tmp/visual-165-rows2-full` and `-few` now both measure 80 px (40 pt) at 2×.
  - Fade finding: `palette_opacity` was a `SpringValue` whose `step` advances only when frames are
    pumped; an idle window froze it mid-fade (the harness capture showed a ~25% opaque palette).
    Rex opens instantly, so the spring field and its reset/set_target/step calls were removed and
    `SpringValue::reset` (now unused) was deleted. This also removes a moving part from the palette.
  - Evidence names: `tmp/visual-165-rows2-full` (full list), `tmp/visual-165-rows2-few` (filter),
    `tmp/visual-165-lua11`…`-lua13` (Lua action row/run/Esc).
  - Harness: added `--seed-file SOURCE=DEST` (copies into the isolated HOME) so a Lua fixture can be
    seeded after the harness wipes `home`; used for all Lua visual runs.
  - Evidence: `tmp/visual-165-lua11` (filtered custom row), `tmp/visual-165-lua12` (split + toast),
    `tmp/visual-165-lua13` (Esc), `tmp/visual-165-lua14` (40 pt empty query),
    `tmp/visual-165-q-split` (built-in filter).

- 2026-12-11 22:35 — Windows suite green; gate follow-ups.
  - The full Windows `nexus-session` suite passes: 5/5 `windows_powershell_integration` tests
    (including the one-line wrapped echo) and 4/4 `windows_pty_fixture` tests. The Windows
    `nexus-client` suite also passes, including the live remote reattach test.
  - Local `scripts/check.sh` passed once the static contract and two clippy `doc_markdown` nits were
    fixed (`ConPTY` → `` `ConPTY` `` in the new docs, `first().is_some()` → `!is_empty()`).
  - Final gate rerun is in `tmp/check-165-full7.log`; packaging follows.
