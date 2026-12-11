# Iteration 165 report: Rex-parity polish across chrome, terminal capture, remote hosts and settings

**Project:** Nexus Terminal · **Date:** 2026-12-11 · **Working document:**
`docs/working/nexus-terminal-iteration-165-working.md` · **ADR:** none (no architecture change)

## Status

**PARTIAL**

All twelve requested defects are implemented and the local gate passes. The iteration is marked
partial for one requested item: the command palette keeps the `gpui-component` row metrics, so
"exactly like Rex" is not claimed — footer hints, the 360 px height cap and the magnifier are in
place, but a custom palette is still needed for pixel parity with `tmp/rex_panel3.png`. The Windows
build type-checks and its session/client tests pass; a fresh Windows GUI recording of the
echoed-command and narrow-resize paths is recorded as a limitation because the SSH builder runs in
session 0 and needs `PsExec -i 1` for an interactive desktop.

The first pass implemented the chrome, capture, remote-dialog, palette and quick-open items. Two
follow-up rounds changed the remote-host dialog to the Rex anchored-popover layout (the first
centred modal was rejected against `tmp/rex-remote1.png`), then simplified the connection alerts and
replaced the separate Copy text button with an embedded SVG copy glyph inside a compact grey
command pill. A separate fix evened out the System/Light/Dark appearance cards after the user
reported that the right card touched the settings container edge.

## What was done

1. **Header running dot** — **done**. The `● Running / Interrupt` badge uses `Palette::accent()`,
   the same blue as the active tab's activity dot. Evidence: `tmp/visual-165-a/palette.png`.
2. **Tab outline colour** — **done**. A user colour paints a 1 px outline on horizontal tabs,
   vertical rails, the drag preview and the closing ghost; the old bottom/side strip is removed.
   Evidence: `tmp/visual-165-d/menu.png`, `tmp/visual-165-e/app-captures/app-0006.png`,
   `tmp/visual-165-f/app-captures/app-0013.png`.
3. **Independent theme rails** — **done**. The dark and light rails have explicit `Scrollable` ids
   (`theme-rail-dark-scroll`, `theme-rail-light-scroll`); the user confirmed in the running app that
   they scroll independently. Static contract covers both ids.
4. **Whole-row classic capture** — **done**. `capture_whole_row_height` + `clip_to_whole_rows` clip
   the capture scene to the capture surface and floor the bottom to whole rows in `ScrollMode::Line`;
   Smooth mode keeps pixel rows. Unit test
   `iteration_165_capture_clips_to_whole_rows_only_in_line_mode` passes.
5. **Windows echoed command row** — **done (code; Windows type-check + tests)**. On ConPTY,
   `freeze_surface_output` drops exactly one leading row when it equals the submitted command or
   ends with it (PowerShell echoes the prompt on the same row: `PS C:\Users\me> pwd`), so the
   first real output rows are kept and the raw command is not repeated. Windows `cargo check -p
   nexus-app` passes and the PowerShell one-line regression test passes on the builder. A fresh
   Windows GUI capture is listed under limitations.
6. **Add Remote Host dialog** — **done**. The Rex layout is implemented: the session switcher stays
   open, `Add Remote Host…` gets the accent-filled row, and a focused endpoint field opens beside it
   (`remote-add-popover`) with the magnifier, `ssh://me@host, user@host, /sock` placeholder and the
   helper line. The label field is removed (the label is derived from the endpoint). Esc closes the
   field and returns to the switcher; Enter adds and connects. Evidence: `tmp/visual-165-v`
   (popover), `tmp/visual-165-y` (Esc), `tmp/visual-165-z` (typed), `tmp/visual-165-ao`
   (`accept remote add`).
7. **Remote failure taxonomy and copyable command** — **done**. `RemoteFailureKind::{Unreachable,
   DaemonMissing, Other}` + `RemoteFailure` classify the client error. The unreachable alert is the
   host-agnostic `Server unavailable` / `Check the connection to the server and try again.` (the
   same alert serves daemon-backed sessions and plain SSH tabs). The daemon-missing alert is
   `Nexus daemon is not installed` / `The server is reachable, but the daemon is not running. Run
   the command below.` plus a compact grey pill with the full
   `nexus server install ssh://…` command and an embedded SVG copy icon. Evidence:
   `tmp/visual-165-unreach2/app-captures/app-0024.png`,
   `tmp/visual-165-daemon12/app-captures/app-0027.png`; clicking the pill copied the full command
   (verified with `pbpaste`).
8. **Remote session reuse** — **done**. Opening a host that already has a live remote tab switches
   to that session instead of spawning a new PTY. The live test
   `remote_pane_survives_detach_and_reattaches` passes against `ssh://root@95.182.114.99`
   (`reused == true`).
9. **Command palette** — **partial**. Footer hints (`↑↓ navigate   ↩ run`), the 360 px max height
   and the magnifier placeholder are in place; the row metrics and selection colour are still the
   global `gpui-component` theme, so exact Rex parity is not claimed. A custom palette is the
   follow-up.
10. **Quick open** — **done**. `Cmd+T`/`Cmd+O` route to `open_files`; typing filters the current
    directory's first-level entries and Enter inserts the selected name into the prompt without
    executing it. Evidence: `tmp/visual-165-g`/`-i` (picker), `tmp/visual-165-j` (`Car` filters),
    `tmp/visual-165-k` (`Cargo.toml` inserted).
11. **Remove the top-bar Settings button** — **done**. The sliders/Settings button is gone; `Cmd+,`,
    `Cmd+.` and the menu still open Settings. Static contracts reject `id("open-settings")` and
    `sliders.svg`.
12. **Narrow-resize artefact** — **done**. Ghostty reflow reanchors the running block at the cursor
    and appends repeated carry-over captures; live frames merge the carry-over. Regression test
    `reflow_restarts_the_running_block_at_the_cursor_and_keeps_the_carryover` passes. Evidence:
    `tmp/visual-165-c/narrow.png`.

### Follow-up corrections

- **Appearance mode cards.** The cards had a fixed 172 pt width, so the row overflowed the settings
  card and the Dark card ended on the container edge (left margin 43 px, right margin 0 px at 2×).
  The card root is now `flex_1` and the bordered preview is `w_full` with a 172 pt cap, so the three
  cards split the row evenly. Verified: `tmp/visual-165-settings4/themes.png` — margins 43 px on
  both sides with equal 30 px gaps.
- **Alert wording and copy control.** The first version named the host (`Can't reach bad`) and
  printed a long paragraph with the SSH error and two install paths. The final version is
  host-agnostic and short; the command is one grey pill with an embedded copy glyph, so Retry is the
  only standalone action.

## Changed and new files

| File | Change |
|---|---|
| `crates/nexus-ui/src/workspace.rs` | Running dot, tab outline, theme rail ids, Rex remote-add popover, short remote alerts, embedded copy pill, session reuse, palette footer, Settings button removal, appearance-card layout. |
| `crates/nexus-ui/src/pane.rs` | Quick-open routing; whole-row capture clip + unit test. |
| `crates/nexus-session/src/ghostty_surface.rs` | Reflow reanchor and carry-over append/merge + regression test. |
| `crates/nexus-session/src/session.rs` | ConPTY echoed-command drop in `freeze_surface_output`. |
| `crates/nexus-session/src/terminal_surface.rs` | `boundary_clamps_to_submit_floor()` getter/handle method. |
| `crates/nexus-client/src/remote.rs` | `RemoteFailureKind`, `RemoteFailure`, classified `From<RemoteError>` + test. |
| `crates/nexus-client/src/lib.rs` | `DaemonError::RemoteFailure` and re-exports. |
| `crates/nexus-cli/src/error.rs` | `RemoteFailure` match arm. |
| `scripts/static-validate.py` | Iteration-165 contract (updated for the popover id and the whole-row helper). |
| `docs/working/nexus-terminal-iteration-165-working.md` | Working document with the stage log and evidence. |
| `docs/iteration_reports/nexus-terminal-iteration-165-report.md` | This report. |
| `CHANGELOG.md` | Iteration-165 entry. |

## Key decisions

- **Rex anchored popover instead of a centred modal.** The switcher stays open and the endpoint
  field sits beside it, matching `tmp/rex-remote1.png`. The label field was dropped; the label is
  derived from the endpoint.
- **Host-agnostic failure copy.** The same alert is used for daemon-backed remote sessions and plain
  classic SSH tabs, so the title is `Server unavailable` rather than a host name. Raw SSH errors
  stay in the logs, not in the toast.
- **One compact command pill.** The command and the copy control share one grey surface with an SVG
  glyph; there is no second text button to compete with Retry.
- **Whole-row capture in Line mode only.** Smooth mode keeps pixel rows, preserving the iteration-154
  timeline contract.
- **Reflow reanchors at the cursor.** The running block restarts at the live cursor and keeps the
  carry-over rows; the live frame merges the carry-over instead of duplicating it.
- **Palette stays on `gpui-component`.** The footer/height/magnifier polish is safe; a custom palette
  is a separate, larger change and is left as a follow-up.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | After updating the two stale iteration-165 markers. |
| `cargo check -p nexus-ui -p nexus-client -p nexus-cli` | passed | Final alert wording compiles. |
| `cargo test -p nexus-session --features vt-ghostty` (macOS) | passed | 98 tests; includes the reflow regression test. |
| `cargo test -p nexus-client` (macOS) | passed | Includes the unreachable/daemon-missing classification test. |
| Windows `./scripts/cargo-nexus.sh check -p nexus-app` | passed | `WIN_CHECK_EXIT=0`; the wrapper materialized the Windows-only patched `portable-pty`. |
| Windows `./scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty` | passed | Full suite: all 5 `windows_powershell_integration` tests (including the one-line and wrapped-echo cases) and all 4 `windows_pty_fixture` tests. |
| Windows `./scripts/cargo-nexus.sh test -p nexus-client` | passed | Includes the live `remote_pane_survives_detach_and_reattaches` test. |
| `./scripts/check.sh` | passed | `CHECK_EXIT=0` on the final code; full workspace fmt/check/clippy/test gate, log `tmp/check-165-full7.log`. |
| `./scripts/package-macos.sh` | passed | `PACKAGE_EXIT=0`; 19 package checks; archive `dist/Nexus-Terminal-macos-unsigned.zip`; log `tmp/package-165.log`. |

## Commands

```bash
# static contracts
python3 scripts/static-validate.py

# focused checks
./scripts/cargo-nexus.sh check -p nexus-ui -p nexus-client -p nexus-cli
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty
./scripts/cargo-nexus.sh test -p nexus-client

# full gate and package
./scripts/check.sh
./scripts/package-macos.sh

# visual harness (Ghostty build)
NEXUS_LIBGHOSTTY_VT=1 ./scripts/cargo-nexus.sh build -p nexus-app \
  --features "visual-test-capture,vt-ghostty"
NEXUS_VISUAL_TEST_SKIP_BUILD=1 python3 scripts/visual_test.py \
  --binary target/debug/nexus-terminal --out tmp/visual-165-...
```

**Manual verification:**

1. Open Settings → Appearance: the System/Light/Dark cards have equal margins on both sides.
2. Open Settings → Themes and scroll each rail horizontally: the other rail does not move.
3. Open the session switcher → `Add Remote Host…`: the switcher stays open, the row is highlighted
   and the endpoint field is focused; Esc returns to the switcher; Enter adds the host.
4. Connect to a reachable host with no daemon: the short `Nexus daemon is not installed` alert shows
   the command pill; click the pill and paste to confirm the full command.
5. Connect to an unreachable host: `Server unavailable` with the connection hint.
6. Run `Cmd+T`, type part of a file name, press Enter: the name is inserted into the prompt, not
   executed.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Exact Rex palette parity | The palette is still the `gpui-component` `Command` widget; row metrics and selection colour come from the global theme. Footer hints, the 360 px cap and the magnifier are done. A custom palette is the follow-up. | `crates/nexus-ui/src/workspace.rs` palette wrapper; `tmp/visual-165-g` |
| Fresh Windows GUI recording of items 5 and 12 | The SSH builder is in session 0; an interactive GPUI run needs `PsExec -i 1`. The Windows build type-checks, and the automated PowerShell/ConPTY tests (5 integration + 4 PTY fixture) pass, but the echoed-command and narrow-resize frames were not re-recorded as GUI screenshots on Windows this iteration. | Windows logs `tmp/win-session-tests3-165.log`, `tmp/win-check-165.log` |
| Command pill hit area under the synthetic harness | The synthetic click only lands on the pill's right portion (the app-render and hit-test are offset a few points for the absolute toast); real pointer input is unaffected. Copy was still verified end-to-end via `pbpaste`. | `tmp/visual-165-daemon7`…`-10`; `pbpaste` result |

## Notes for the next iteration

- Build a local palette if pixel parity with Rex is still required; keep the footer hints and the
  height cap.
- Record the Windows echoed-command and narrow-resize paths in an interactive session (`PsExec -i
  1`) once the builder desktop is available.
- Keep the `RemoteFailureKind` split when adding new transports; the alert copy is intentionally
  short and host-agnostic.
- Do not reintroduce a fixed width on the appearance cards; the row must stay `flex_1` with the
  172 pt cap on the preview only.
