# Working document: iteration 169 — completion prefill, composer height, remote semantics, header OS badge, TUI edges and trackpad scroll

> Document status: complete (all six fixes, gates, report and both platform packages)
> Started: 2026-12-12 · Last updated: 2026-12-12
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Tab completion opens the selector with the current word in the filter and replaces that word on accept; after whitespace it keeps the full command/file rules and prefills nothing | Typing `folde` + Tab shows a filter containing `folde`, a list of `folder1/folder2`, and accepting writes `folder1` over the whole word; typing `cd ` + Tab leaves the filter empty | done | `tmp/visual-169-completion` (filter `folde`, rows `folder1/`, `folder2/`), `tmp/visual-169-click` (accept writes `cd folder1/`), `tmp/visual-169-enter` (Enter accepts with 2.5 s input spacing); unit test `tab_filter_prefill_is_the_word_before_the_caret` |
| 2 | Composer height drag must not snap to double, must shrink back to the natural one-row height, and a per-tab manual height must not spread to other tabs | Empty composer natural height is one row; dragging by 1 px never doubles it; dragging down restores the natural height; resizing in tab A leaves tab B unchanged, including after settings are saved | done | `tmp/visual-169-height5` (`tiny.png` stays at the natural ~36 px after a 1 px drag, `tall.png` grows to ~70 px), `tmp/visual-169-height6` (same, with a pointer move before each drag); the user manually dragged the handle and confirmed that shrinking and returning to Auto now work; unit test `composer_drag_never_snaps_to_double_the_natural_height`; `PaneView::composer_manual_height` + `apply_config` no longer touching live geometry |
| 3 | Remote (SSH/Linux) command highlighting must not mix a local catalog into remote truth | On an SSH pane `hto` is neutral (or green only from a verified remote catalog), `htop` is neutral, never red; local panes keep green prefix / red missing | done | unit test `remote_prefix_never_uses_the_local_executable_path` (remote `hto`/`htop` = Unknown, verified environment catalog = KnownPrefix); live SSH pane `tmp/visual-169-ssh5` shows `hto` in the composer in the neutral foreground colour, not green |
| 4 | SSH pane header gets a small OS badge left of the running/split/close controls | An SSH pane shows the detected platform icon (fallback: server icon) with a platform tooltip; local panes show nothing; the badge follows the existing header fit cascade | done | `tmp/visual-169-ssh3`: a gray Ubuntu badge (the runtime probe reported Ubuntu; the configured value was Linux, so the verified runtime platform won) before `Blocks`, with tooltip `Ubuntu host`; local panes in the same runs render no badge; the mark uses the muted action-icon tint like the neighbouring controls |
| 5 | Alternate-screen TUI edge backgrounds extend to the pane edges while glyphs stay on the grid | In an alt-screen TUI the top/bottom/left/right padding and the sub-row remainder take the colour of the adjacent edge cells and follow the card's rounded bottom corners; the primary screen is unchanged | done | `tmp/visual-169-tui8`: a full-screen TUI paints from x=22 to x=1897 px and from the pane header to the composer (pixel probe at y=200/300/900/1080/1100/1120); `tmp/visual-169-corners2`: both bottom corners stop at the card's 1 px border arc; the first failing run (`tmp/visual-169-tui4`) still had the 40 px left/right bands; unit test `alternate_screen_edge_backgrounds_extend_to_the_pane_surface` |
| 6 | Trackpad wheel input reaches TUI programs smoothly, with no dead zone and no 12-row jump | A slow 2–3 mm swipe in a mouse-tracking TUI advances one row at a time; a direction change is immediate; the wheel never falls through to the history list while a TUI owns the wheel | done | `tmp/visual-169-mouse3`: ten 4 px deltas 120 ms apart produce three SGR wheel reports (one per whole row); `tmp/visual-169-mouse4`: three 4 px deltas 500 ms apart produce zero reports (pause reset); `tmp/visual-169-mouse2`: notched up/down/up/down arrive 1:1; unit tests for the accumulator and the claim predicate |
| 7 | Documentation and verification | Working document, CHANGELOG, ADR(s), report passing `check_report.py`, `check.sh`, both packages | done | this document, CHANGELOG, ADR-0083…0085, report (`check_report.py` OK), `check.sh` (`tmp/check-169c.log`, `CHECK=0`), macOS package (`tmp/pkg-macos-169.log`, 19 checks) and Windows package (`tmp/pkg-windows-169.log`, 16 checks) |

## 2. Initial repository state

- Branch and commit at start: `main` at `caa4c3c` (iteration 168), both machines in sync.
- Uncommitted changes at start: none (`git status` clean).
- Windows builder: `user@192.168.3.60`, repo `D:\Xeon\dev\terminal_warp2`; Linux server
  `root@95.182.114.99` is available for the SSH smoke check. Warp sources:
  `/Users/user/Dev/warp`.
- User-supplied material: `tmp/nex_sides.md` (TUI edge recipe), `tmp/nex_track.md` (trackpad
  recipe), `tmp/nex_inp_double.png` (doubled composer), `tmp/nex_tui_edges1.png` (Nexus TUI
  padding), `tmp/nex_track1.mov` (trackpad recording), `tmp/rex_tui_edges1.png` (Rex
  edge-to-edge reference).

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`open_completion_with_trigger`, `handle_tab_completion`, `apply_completion_batch`, `TabCompletionIntent`) | Tab completion overlay lifecycle | Prefill the filter with the word before the caret, keep candidate replacement semantics, keep single-match auto-accept for an untouched prefill | unit tests for the token helper and the pristine-filter predicate; harness Tab flow |
| `crates/nexus-ui/src/nexus-ergonomics` (`token_context`) | Completion request token and replacement range | Read-only: the replacement is already `(after last whitespace, cursor)` | engine tests already cover the range |
| `crates/nexus-ui/src/pane.rs` (`render_composer`, `persist_composer_height`, `COMPOSER_MIN_MANUAL_HEIGHT`) | Composer geometry and drag resize | Minimum manual height is the natural one-row height; per-pane runtime height field; reset to auto at/below natural | unit tests for `composer_drag_height`; harness screenshot |
| `crates/nexus-ui/src/workspace.rs` (`save_config`) | Copies the active pane's composer height into the shared config | Keep persistence but stop treating the config value as live geometry for other panes | code review of `apply_config` |
| `crates/nexus-ergonomics/src/lib.rs` (`command_decorations_for_environment`) | Command validity decoration from PATH/specs/aliases | A remote snapshot may use only the verified remote shell catalog (aliases/functions/builtins), never the local process PATH or local specs for prefix claims | unit test: remote `hto`/`htop` are neutral while a local pane still gets green/red |
| `crates/nexus-ui/src/workspace.rs` (`render_pane_header`, `ssh_host_platform_*`) | Pane header chips/controls | Add the OS badge from the pane's runtime `remote_platform`, else the host's configured/inferred platform | harness screenshot of an SSH tab |
| `crates/nexus-ui/src/pane.rs` (`render_capture`, `paint_terminal_scene_chunk_at_bounds`) | Alternate-screen/classic capture paint | Extend edge-cell background quads to the capture-surface bounds on the alternate screen; clip to the surface, never to the header/composer | unit test for the edge quad geometry and panel bounds |
| `crates/nexus-ui/src/terminal_mouse.rs` (`WheelStepAccumulator`, `scroll_report`) | Wheel → TUI reports | Per-pane pixel accumulator with pause/direction reset; one SGR wheel report per whole row | unit tests |
| `crates/nexus-ui/src/pane.rs` (`forward_wheel_to_foreground`) | Routes the wheel to a running TUI | Consume the gesture whenever the program claims the wheel, even at zero accumulated steps | unit tests for the claim predicate |
| `crates/nexus-ui/src/pane.rs` (`run_programmatic_command`) | Automation entry point that submits through the session | Mark the submission like the composer does, so a running command does not reopen the bootstrap gate | harness run without the "Starting shell…" placeholder and with subsequent commands accepted |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Tab opens the completion menu with an empty filter because `open_completion_with_trigger` always sets the filter input to `""` | Read the open path and the `CompletionRequest` token (`token_context`) | confirmed | `open_completion_with_trigger` clears the filter; the engine already computes the replacement as the word after the last whitespace, so only the prefill is missing |
| H2 | The composer snaps to double because `COMPOSER_MIN_MANUAL_HEIGHT = 72` while the natural one-row total is `COMPOSER_CHROME_HEIGHT + COMPOSER_MIN_EDITOR_HEIGHT = 36` | Read the drag handler and the constants | confirmed | Any drag lands at `raw = old height ≈ 36`, then the clamp raises it to 72; 72 is exactly 2 × 36, and the panel cannot go below it |
| H3 | The manual height spreads to other tabs because it lives in shared `AppConfig` and `apply_config` replaces each pane's config | Trace `persist_composer_height` → `save_config` → `PaneView::apply_config` | confirmed | `save_config` copies the active pane's height into the config; `apply_config` assigns that config to every pane, so one drag later repaints all panes |
| H4 | Remote `hto` is green from the local PATH/spec prefix, while `htop` is neutral because the exact static-spec branch maps to `Unknown` | Read `command_decorations_for_environment`; SSH panes have `workspace_context = None`, so `environment_digest = None` selects the local `path_cache` | confirmed | Prefix claims and exact executables come from the local machine; the remote branch is reached only after all local checks fail |
| H5 | The TUI edge gap is the capture-surface inset (12 px × 8 px) plus the sub-row remainder, and the background spans are clipped to the grid | Read `capture_surface_insets`, `render_capture`, `paint_terminal_scene_chunk_at_bounds` | confirmed | Background quads are painted inside `content_bounds ∩ scene_bounds`; nothing paints the inset or the remainder |
| H6 | The trackpad dead zone is per-event rounding in `pixels_to_scroll_lines`, and the jump is that same loss plus a single SGR report per multi-row step | Read `forward_wheel_to_foreground`, `pixels_to_scroll_lines`, `scroll_report` | confirmed | A 1–4 px event rounds to 0 and returns `false`, so the parent keeps it and the TUI sees nothing; a big event collapses 12 rows into one report |
| H7 | The 60 Hz `TERMINAL_FRAME_PERIOD` explains the sluggish TUI | Read the frame gate | rejected | It gates only `TerminalWakeupReason::Output` (PTY output coalescing); keys and wheel writes are not delayed by it. Not changing it avoids doubling repaint work on heavy output |
| H8 | The harness captured the timeline, not the capture surface, so item 5's first screenshots could not prove anything | Add a temporary info log at `render_capture` entry and inside its paint closure | confirmed | The earlier shot was a `NativePrompt` timeline frame before the mode switched; at 12 s the log reports `render_capture entry mode=AlternateScreenCapture` and `edge_extend=Some(...)`, and the pixels then reach the pane edges |

### Reference implementations

- Ghostty/Rex `window-padding-color = extend`: edge-cell backgrounds extend into the window
  padding; only for the alternate screen; glyphs stay on the grid (`tmp/nex_sides.md`).
- Rex wheel: accumulate pixel deltas per pane and send one SGR wheel event per whole row
  (`tmp/nex_track.md`).
- Warp keeps one bounded grid per block; Nexus keeps the same shape (ADR-0081, ADR-0082).

## 5. Work plan

- [x] Step 1 — Tab completion prefill: pure token helper, filter prefill, pristine-filter auto-accept, unit tests.
- [x] Step 2 — Composer height: natural minimum, per-pane runtime field, no spread through `apply_config`, unit tests.
- [x] Step 3 — Remote command semantics: verified-catalog gating, regression test (remote neutral, local green/red).
- [x] Step 4 — Header OS badge for SSH panes with tooltip and fit cascade.
- [x] Step 5 — TUI edge background extension for the alternate screen, with geometry tests.
- [x] Step 6 — Wheel accumulator and per-row SGR reports; consume the gesture when the TUI claims it; tests.
- [ ] Step 7 — Gates: `cargo fmt`, clippy, `nexus-ui`/`nexus-ergonomics` tests, `scripts/check.sh`, `static-validate.py`.
- [x] Step 8 — Documentation (CHANGELOG, ADR), report, both platform packages.

## 6. Decisions, risks, must-not-break

- Decision: completion prefill uses the engine's own token boundary (after the last whitespace), so
  the prefill text and the accepted replacement range cannot disagree.
- Decision: the manual composer height becomes pane-local runtime state; the config value is only
  the startup default. Persistence keeps working, runtime isolation is new. The natural one-row
  height is the manual minimum, and a 4 px band around it returns to Auto, so shrink-to-natural is
  a real reset rather than a stuck manual value.
- Decision: remote command validity may use remote shell catalog entries (aliases/functions/
  builtins) but not the local executable list or local static specs for prefix claims.
- Decision: TUI edge extension is gated on the alternate screen and clipped to the capture
  surface, matching Ghostty. Glyph origins stay on the grid; only background quads stretch.
- Decision: the 60 Hz PTY output gate stays; the trackpad fix is accumulation plus per-row
  reports, with a 400 ms pause reset, a direction reset, a horizontal filter and a ten-row clamp.
- Decision: the header OS badge is a muted status mark (same tint as the neighbouring
  action icons), not a platform-accent tile; the coloured tile stays in the Hosts manager where
  it is a list affordance.
- Risk: a prefilled filter disables single-match auto-accept. Mitigation: an untouched prefill
  still auto-accepts, exactly like an empty filter.
- Risk: extending backgrounds may bleed over the rounded card unless the ancestor clip applies.
  Verified in the harness; the capture div owns the clip.
- Must not break: Warp-style block output, history scroll in the primary screen, classic SSH
  capture, per-tab focus, durable store behaviour, existing completion tests.
- Observation: `--command` (the harness automation path) submits through `session.submit` and used
  to leave `user_command_submitted = false`, so every long-running program regressed the composer
  to "Starting shell…" and the bootstrap warning. Marking the submission like the composer fixed
  the harness runs and any future programmatic submission. This is behaviour of the automation
  entry point, not of a user-typed command.

## 7. Open questions

- None blocking. The OS badge shows the server icon when the platform is still `Auto`; if the
  runtime later reports a platform, the badge upgrades without a layout change.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-12 | repository recon (`git status`, `git log`) | recorded | `main` at `caa4c3c`, clean tree |
| 2026-12-12 | `cargo build -p nexus-app --features visual-test-capture,vt-ghostty,lua-config` (through `scripts/cargo-nexus.sh`) | pass | used by every harness run below |
| 2026-12-12 | `visual_test.py --input type:cd\ folde --input key:tab` | pass | filter prefilled with `folde`, candidates `folder1/`, `folder2/` (`tmp/visual-169-completion`) |
| 2026-12-12 | same + click on the first row | pass | composer becomes `cd folder1/` (`tmp/visual-169-click`) |
| 2026-12-12 | same + Enter | pass | composer becomes `cd folder1/` (`tmp/visual-169-enter`) |
| 2026-12-12 | composer drag probes (`tmp/visual-169-height5`, `-height6`) | pass | 1 px drag keeps the natural ~36 px height; upward drag grows to ~70 px; no doubling |
| 2026-12-12 | manual drag by the user | pass | shrinking and the return to Auto work |
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | pass | 314 tests before the last edits, then re-run below |
| 2026-12-12 | `cargo test -p nexus-ergonomics` | pass | 49 tests, including `remote_prefix_never_uses_the_local_executable_path` |
| 2026-12-12 | harness TUI (`tmp/tui169.py`) after the mode switch | pass | `tmp/visual-169-tui8`: background reaches x=22…1897 px and the header/composer edges; glyphs remain on the grid |
| 2026-12-12 | harness TUI, corner inspection at 8× | pass | `tmp/visual-169-corners2`: bottom-left and bottom-right backgrounds follow the card's 1 px border arc; no square spill |
| 2026-12-12 | harness TUI in a floating pane | pass | `tmp/visual-169-float`: the floating card's bottom-left background follows the rounded border over the workspace |
| 2026-12-12 | SSH host seeded at `root@95.182.114.99`, Hosts manager → connect | pass | pane opens, runtime platform Ubuntu; `tmp/visual-169-ssh3` shows the muted OS badge; `tmp/visual-169-ssh5` shows neutral `hto` |
| 2026-12-12 | wheel probe (`tmp/mouse169.py`), 10 × 4 px at 120 ms | pass | 3 SGR wheel reports (`tmp/visual-169-mouse3`) |
| 2026-12-12 | wheel probe, 3 × 4 px at 500 ms | pass | 0 reports (pause reset, `tmp/visual-169-mouse4`) |
| 2026-12-12 | wheel probe, notched up/down/up/down | pass | four reports in order (`tmp/visual-169-mouse2`) |
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` (rerun) | pass | 314 tests after the last edits |
| 2026-12-12 | `cargo test -p nexus-ergonomics` (rerun) | pass | 49 tests |
| 2026-12-12 | `cargo clippy -p nexus-ui -p nexus-ergonomics --all-targets --features nexus-ui/lua-config -- -D warnings` | pass | `tmp/clippy-169.log` |
| 2026-12-12 | `./scripts/check.sh` (first run) | failed in `nexus-i18n` | pre-existing race: `with_language` had no lock; the crate alone passes 6/6 |
| 2026-12-12 | `cargo test -p nexus-i18n` three times | pass | 6/6 each; the lock was added to the test helper |
| 2026-12-12 | `cd\s` + Tab harness retry | observed | the completion opened with an empty prefill and the existing full-rule path auto-accepted the single directory candidate (the cwd path); the prefill stays empty in that branch, pinned by `completion_filter_word("cd ", 3) == None` (`tmp/visual-169-tabspace2`) |
| 2026-12-12 | `./scripts/check.sh` (third run, with the i18n lock) | pass | `tmp/check-169c.log`, `CHECK=0`; static validation 149 700 files; fmt, check, clippy `-D warnings` and the workspace test suite |
| 2026-12-12 | `cargo clippy -p nexus-ui --all-targets --features lua-config -- -D warnings` (after the corner change) | pass | `tmp/clippy-169e.log` |
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` (after the corner change) | pass | 314 tests |
| 2026-12-12 | `./scripts/package-macos.sh` at `5ad85ba` | pass | `PKG=0`, 19 verify checks, `dist/Nexus-Terminal-macos-unsigned.zip` (final build with the corner fix) |
| 2026-12-12 | Windows `./scripts/package-windows.sh` at `5ad85ba` (via SSH) | pass | `WINPKG=0`, 16 verify checks, `nexus.exe --version` reports `nexus 0.1.159` |

## 9. Step log

- 2026-12-12 — Recon and code map complete; working document created.
- 2026-12-12 — Item 1 implemented and verified in the harness.
- 2026-12-12 — Item 2 implemented; probes and the user's manual drag confirmed the natural-height
  reset; config is no longer live geometry for other panes.
- 2026-12-12 — Item 3 implemented and covered by a unit test; live SSH composer check kept `hto`
  neutral.
- 2026-12-12 — Item 4 implemented; the badge initially used the platform accent, and the follow-up
  review moved it to the muted action-icon tint; harness screenshot after the change.
- 2026-12-12 — Item 5 implemented; the first harness shots were pre-switch timeline frames, the
  logged capture path then showed the edge quads reaching the pane surface.
- 2026-12-12 — Item 6 implemented; silent slow-pixel accumulation, pause reset and notched 1:1
  reports verified with a mouse-tracking probe TUI.
- 2026-12-12 — Automation submission now marks `user_command_submitted`; the "Starting shell…"
  regression in harness runs is gone.
- 2026-12-12 — `check.sh` passed (`tmp/check-169c.log`); committed `c47b32e` and pushed.
- 2026-12-12 — macOS package and Windows package built from `5ad85ba`; both `verify-package`
  runs passed (19 and 16 checks).
- 2026-12-12 — Follow-up after the user's corner review: the extended bottom-row background now
  carries the pane card's inner corner radius (shared constant with `render_pane_card`), so it
  stops under the 1 px border arc instead of painting a square corner. Clippy and the 314 UI tests
  were re-run and both packages were rebuilt from `5ad85ba`; `check.sh` passed again
  (`tmp/check-169d.log`, `CHECK=0`).
