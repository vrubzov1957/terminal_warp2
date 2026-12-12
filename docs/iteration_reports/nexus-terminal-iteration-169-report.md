# Iteration 169 report: word-aware completion, an honest composer grip, remote command truth and a TUI that fills its pane

**Project:** Nexus Terminal · **Date:** 2026-12-12 · **Working document:**
`docs/working/nexus-terminal-iteration-169-working.md`

**Follow-up (2026-12-13):** Tab completion was reworked into a selector session so Tab never
mutates the composer before an explicit commit. See
[the follow-up report](nexus-terminal-iteration-169-completion-followup-report.md) and ADR-0088.

## Status

**SUCCESS**

Six user-reported defects are fixed and verified in the real application: Tab completion prefills
the word under the caret, the composer grip no longer snaps to double height and stays per-pane,
SSH command highlighting no longer borrows the local PATH, SSH pane headers show the host OS, an
alternate-screen TUI paints edge to edge like Rex, and a slow trackpad swipe reaches the TUI one
row at a time instead of being swallowed or collapsed into one twelve-row jump. A seventh issue
found during verification — an automation command regressing the composer to `Starting shell…` and
blocking later commands — is fixed as well.

## What was done

1. **Tab prefill — done.** `open_completion_with_trigger` used to clear the completion filter, so
   the selector opened empty even when the user had typed `folde`. It now pre-fills the filter with
   `completion_filter_word(&text, cursor)`, the same token boundary (`nexus_ergonomics::token_context`)
   that the engine uses for the replacement range, so the visible filter and the accepted
   replacement cannot disagree. A prefilled filter that the user has not edited still auto-accepts
   a single match; any edit keeps the list open. `TabCompletionIntent` carries the prefill text
   alongside the descend depth. Evidence: `tmp/visual-169-completion` (filter `folde`, rows
   `folder1/`, `folder2/`), `tmp/visual-169-click` and `tmp/visual-169-enter` (composer becomes
   `cd folder1/`), unit test `tab_filter_prefill_is_the_word_before_the_caret`.
2. **Composer height — done.** `COMPOSER_MIN_MANUAL_HEIGHT = 72` was exactly twice the empty
   composer's natural height (`COMPOSER_CHROME_HEIGHT + COMPOSER_MIN_EDITOR_HEIGHT = 36`), so any
   drag clamped the panel to double and it could never shrink. The floor is now the natural height;
   `composer_drag_height` treats a 4 px band above natural as Auto, so shrinking back is a real
   reset, and a double-click clears the manual value. Evidence: `tmp/visual-169-height5` (a 1 px
   drag keeps the natural ~36 px height, an upward drag grows to ~70 px), `tmp/visual-169-height6`
   (same with an explicit pointer move before each drag), the user's manual drag, and the unit test
   `composer_drag_never_snaps_to_double_the_natural_height`.
3. **Per-pane height isolation — done.** The manual height lived in the shared
   `AppConfig::appearance.composer_height` and `apply_config` assigned that config to every pane, so
   one drag leaked into other tabs. `PaneView` now owns `composer_manual_height: Option<f32>`; the
   config value is only the startup default and the persisted value, and `apply_config` no longer
   changes live composer geometry. Saving settings still persists the active pane's height for the
   next launch.
4. **Remote command truth — done.** `command_decorations_for_environment` used the local PATH and
   local static specs before any environment-specific branch. SSH panes have no
   `workspace_context`/`environment_digest`, so they fell into the local `path_cache`: `hto` was
   green because the developer's machine has it, while `htop` was neutral. A new
   `local_catalog_authoritative` gate suppresses local PATH/spec answers for remote snapshots that
   have no verified environment catalog; such prefix claims are `Unknown` (neutral, never red).
   Verified remote aliases/functions/builtins still decorate. Evidence: unit test
   `remote_prefix_never_uses_the_local_executable_path` and the live SSH run
   `tmp/visual-169-ssh5`, where `hto` stays neutral in the composer.
5. **Header OS badge — done.** `render_pane_header` resolves `header_platform` from the pane's
   runtime `remote_platform` (a verified probe wins) and falls back to the host's configured or
   inferred platform; local panes have no connection id and render nothing. The badge is a muted
   action-icon tint like the neighbouring controls, sits before `Blocks`, and carries a
   `"{label} host"` tooltip. Evidence: `tmp/visual-169-ssh3` (gray Ubuntu badge; the configured
   value was Linux, the runtime probe reported Ubuntu), `tmp/visual-169-ssh5` (same host, badge
   visible), local panes in every run (no badge).
6. **TUI edge backgrounds — done.** Alternate-screen background spans now extend into the capture
   surface: row 0 to the top inset, the last row to the bottom (including the sub-row remainder),
   column 0 to the left inset and the last column to the right inset, with corners covered by both
   conditions. Glyphs stay on the grid. The extension is clipped to the capture surface and gated
   on `alternate_screen`, so the primary screen keeps its neutral inset. The bottom-row spans that
   reach the card edge also carry the pane card's inner corner radius (10 pt × zoom minus the 1 px
   border, shared with `render_pane_card`), because GPUI's content mask is a rectangular scissor
   and a square quad painted over the card's rounded bottom corners. Evidence:
   `tmp/visual-169-tui8` (TUI background from x=22 to 1897 px and from the header to the composer),
   `tmp/visual-169-corners2` (both bottom corners follow the border arc) and `tmp/visual-169-float`
   (the same in a floating pane), the pre-switch timeline diagnosis in the working document, and
   the unit test
   `alternate_screen_edge_backgrounds_extend_to_the_pane_surface`.
7. **Trackpad wheel — done.** A per-pane `WheelStepAccumulator` keeps the pixel remainder between
   events, emits one SGR wheel report per whole row, resets on a 400 ms pause, a direction change
   or a horizontal gesture, and clamps one event to ten rows. `forward_wheel_to_foreground` consumes
   the gesture whenever the program claims the wheel (alternate screen or mouse tracking), even at
   zero accumulated steps, so nothing falls through to the history list. Evidence:
   `tmp/visual-169-mouse3` (ten 4 px deltas at 120 ms → three wheel reports, one per row),
   `tmp/visual-169-mouse4` (three 4 px deltas at 500 ms → zero reports, pause reset),
   `tmp/visual-169-mouse2` (notched up/down/up/down arrive 1:1), and the accumulator/claim unit
   tests.
8. **Automation submission — done (found during verification).** `run_programmatic_command`
   submitted through `session.submit` but never set `user_command_submitted`, so a long-running
   program regressed the stabilized bootstrap phase to `WaitingForPrompt`: the composer showed
   `Starting shell…`, the app warned that the shell was stuck, and later programmatic commands were
   rejected. It now records the submission exactly like the composer. This is what made the TUI
   harness runs look like a shell failure.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-ui/src/pane.rs` | modified | Completion prefill and `TabCompletionIntent`; pane-local composer height and natural reset; capture edge extension; wheel routing consumed before a whole row; automation submission marks `user_command_submitted`; unit tests |
| `crates/nexus-ui/src/terminal_mouse.rs` | modified | `WheelStepAccumulator` with pause/direction/horizontal reset and a ten-row clamp; per-row SGR reports; tests |
| `crates/nexus-ui/src/workspace.rs` | modified | SSH header platform resolution and the muted OS badge with tooltip; the pane card corner radius is a shared constant for the capture edge background |
| `crates/nexus-ergonomics/src/lib.rs` | modified | `local_catalog_authoritative` gate; remote prefix test |
| `scripts/static-validate.py` | modified | Iteration-169 contract markers |
| `CHANGELOG.md` | modified | Iteration-169 entry |
| `docs/adr/0083-composer-height-is-pane-local-runtime-state.md` | new | Composer geometry ownership |
| `docs/adr/0084-remote-command-validity-never-falls-back-to-local-path.md` | new | Remote command truth |
| `docs/adr/0085-alternate-screen-edges-extend-and-wheel-deltas-accumulate.md` | new | TUI presentation contracts |
| `docs/working/nexus-terminal-iteration-169-working.md` | new | Iteration memory |
| `docs/iteration_reports/nexus-terminal-iteration-169-report.md` | new | This report |

## Key decisions

- The completion prefill uses the engine's own token boundary, so the filter text and the
  replaced range cannot diverge — see `pane.rs` and the completion tests.
- The composer's manual height is pane-local runtime state with the natural one-row height as its
  floor — ADR-0083: `docs/adr/0083-composer-height-is-pane-local-runtime-state.md`.
- Remote command validity never falls back to the local PATH — ADR-0084:
  `docs/adr/0084-remote-command-validity-never-falls-back-to-local-path.md`.
- Alternate-screen edge backgrounds extend to the capture surface and wheel deltas accumulate per
  pane — ADR-0085:
  `docs/adr/0085-alternate-screen-edges-extend-and-wheel-deltas-accumulate.md`.

### Reference implementations

- **Ghostty / Rex** `window-padding-color = extend`: only the background of the edge cells is
  extended into the window padding; glyph origins stay on the grid; alternate screen only
  (`tmp/nex_sides.md`, `tmp/rex_tui_edges1.png`).
- **Rex** wheel handling: accumulate pixel deltas per pane and send one SGR wheel event per whole
  row (`tmp/nex_track.md`).
- **Warp** keeps the grid as the single geometry authority; Nexus keeps the same contract
  (ADR-0081, ADR-0082) and now uses the capture surface as the clip rather than the row-quantized
  content box.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test -p nexus-ui --lib --features lua-config` | passed | 314 tests |
| `cargo test -p nexus-ergonomics` | passed | 49 tests, including `remote_prefix_never_uses_the_local_executable_path` |
| `cargo clippy -p nexus-ui -p nexus-ergonomics --all-targets --features nexus-ui/lua-config -- -D warnings` | passed | `tmp/clippy-169.log` |
| `./scripts/check.sh` | passed | `tmp/check-169c.log`, `CHECK=0` (the earlier run stopped on the parallel `nexus-i18n` race) |
| `python3 scripts/static-validate.py` | passed | 149 700 files; workspace manifest `c1878e754050` |
| `visual_test.py` completion flow (`cd folde` + Tab, click/Enter) | passed | `tmp/visual-169-completion`, `-click`, `-enter` |
| `visual_test.py` composer drag probes | passed | `tmp/visual-169-height5`, `-height6` |
| `visual_test.py` full-screen TUI, alt-screen | passed | `tmp/visual-169-tui8`: background reaches the pane edges |
| `visual_test.py` full-screen TUI, rounded corners | passed | `tmp/visual-169-corners2`: both bottom corners stop at the card's 1 px border arc |
| `visual_test.py` full-screen TUI in a floating pane | passed | `tmp/visual-169-float`: the floating card's bottom-left background follows its rounded border over the workspace |
| `visual_test.py` SSH host + connect | passed | `tmp/visual-169-ssh3` (badge), `tmp/visual-169-ssh5` (neutral `hto`) |
| `visual_test.py` wheel probe | passed | `tmp/visual-169-mouse2`, `-mouse3`, `-mouse4` |
| `./scripts/package-macos.sh` (`main` @ `5ad85ba`, corner fix) | passed | `PKG=0`, `verify-package` 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` (41 MB) |
| Windows `./scripts/package-windows.sh` (via SSH, `main` @ `5ad85ba`, corner fix) | passed | `WINPKG=0`, `verify-package` 16 checks, `dist/Nexus-Terminal-windows-portable.zip` (40.3 MiB); the bundled `nexus.exe --version` reports `nexus 0.1.159` |

**Pre-existing errors:**

- `check.sh` failed in `nexus-i18n` on `russian_catalog_translates_known_messages`: the helper
  `with_language` says it serializes the tests that change the process-wide language but had no
  lock, so a parallel test could restore `English` between `set_language(Ru)` and the assertion.
  It passes when the crate is tested alone (6/6, three consecutive runs) and failed only under the
  workspace parallel load. It now takes a `static Mutex`, which is what the comment always
  promised. This is the only change outside the six reported items; without it the gate is a coin
  flip.
- `check.sh` also caught clippy findings in this iteration's own edits (the cast allowances in
  front of `paint_terminal_scene_chunk_at_bounds` had been dropped, a constant sat after
  statements, the span was taken by reference and one cast lost precision). After the fixes the
  targeted clippy is clean.

**Fixed errors and their regression tests:**

- Composer doubling — `composer_drag_never_snaps_to_double_the_natural_height`:
  `crates/nexus-ui/src/pane.rs`.
- Completion prefill — `tab_filter_prefill_is_the_word_before_the_caret`:
  `crates/nexus-ui/src/pane.rs`.
- Remote prefix borrowing the local PATH — `remote_prefix_never_uses_the_local_executable_path`:
  `crates/nexus-ergonomics/src/lib.rs`.
- Edge backgrounds clipped to the grid — `alternate_screen_edge_backgrounds_extend_to_the_pane_surface`:
  `crates/nexus-ui/src/pane.rs`.
- Per-event wheel rounding — the `WheelStepAccumulator` tests:
  `crates/nexus-ui/src/terminal_mouse.rs`, plus
  `a_running_tui_claims_the_wheel_even_before_a_whole_row_accumulates` in `pane.rs`.

## Commands

```bash
# build the debug harness binary
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty,lua-config"

# tests
./scripts/cargo-nexus.sh test -p nexus-ui --lib --features lua-config
./scripts/cargo-nexus.sh test -p nexus-ergonomics

# gate
./scripts/check.sh

# completion prefill evidence
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169-completion \
  --command 'cd /Users/user/Dev/terminal_warp2/tmp/complete169' \
  --command-startup-ms 4000 --input 'type:cd folde' --input 'key:tab' \
  --input-startup-ms 7000 --input-delay-ms 1200 --wait 11 --quit-after-ms 13000 --keep-home

# TUI edge evidence
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169-tui8 --command 'python3 tmp/tui169.py' \
  --command-startup-ms 4000 --wait 11 --quit-after-ms 16000 --keep-home

# SSH header + remote semantics
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169-ssh3 \
  --seed-ssh-host 'linux=root@95.182.114.99#linux' --action open-hosts \
  --action-startup-ms 5000 --input-startup-ms 8000 --input 'click:210,158' \
  --wait 14 --quit-after-ms 23000 --keep-home

# wheel evidence (mouse-tracking probe TUI)
python3 scripts/visual_test.py --binary target/debug/nexus-terminal \
  --out tmp/visual-169-mouse3 --command 'python3 tmp/mouse169.py' \
  --command-startup-ms 4000 --input-startup-ms 9000 --input-delay-ms 120 \
  --input 'move:480,300' --input 'scroll:480,300,0,4' ... \
  --wait 16 --quit-after-ms 24000 --keep-home
```

**Manual verification:**
1. Open an SSH host and confirm the small muted OS icon before `Blocks`, with an OS tooltip, and
   that a local pane has no such icon.
2. Type `hto` and `htop` on the Linux host: neither may be green from the local machine.
3. In a split, run a full-screen TUI: its background must reach the pane edges while the text keeps
   its grid inset; returning to the shell must restore the neutral inset.
4. Swipe the trackpad slowly inside the TUI: it advances one row per row; reverse direction
   immediately; the block list must not scroll underneath.

## Not done and limitations

none

## Notes for the next iteration

All six requested fixes are implemented and verified in the application; the observations below
are design notes and testing notes, not unmet work.

- The harness's synthetic pixel wheel events are delivered at 50–120 ms intervals; a real trackpad
  sends them faster. The accumulator is time-based, and the user confirmed the feel of a real Magic
  Mouse swipe on the build.
- A TUI that does not paint its last columns keeps the neutral band for those columns, by design:
  only cells the program owns extend. The harness TUI repaints once the grid settles; a real TUI
  repaints on `SIGWINCH`.
- The OS badge is OS-only for now, as requested. A distribution badge (e.g. Ubuntu vs generic
  Linux) comes from the same `SshHostPlatform` enum when the runtime probe reports it, but the
  header does not yet distinguish configured vs verified in its tooltip copy.
- `run_programmatic_command` now marks a submission like the composer; the automation entry point
  still does not update the controller's next-command feedback or the draft, because it has no
  draft. That is intentional and does not affect user-typed commands.
- The composer height is not persisted per pane; only the last resized pane's height becomes the
  startup default. Per-pane persistence would need a tab/session layout record.

- The header fit cascade currently hides the OS badge when `show_status` is false. If a narrow pane
  needs the platform as the only sign of the remote host, consider keeping it while dropping text
  chips first.
- The completion prefill is derived from the composer draft before the overlay opens; a future
  multi-cursor or selection-aware completion should reuse the same `token_context` call instead of
  re-reading the text.
- `WheelStepAccumulator::STALE_AFTER` is 400 ms. A heavier momentum phase might justify a
  velocity-aware reset, but the current value matches the extents observed with a Magic Mouse.
- The iteration-169 contract markers in `scripts/static-validate.py` pin the new entry points; if
  the capture paint moves to a new module, move the markers with it.
