# Working document: iteration 167 — Windows completion parity, filterable picker and vertical-tab controls

> Document status: in progress
> Started: 2026-12-12 · Last updated: 2026-12-12
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Windows Tab completion must use the iteration-161 Fig dictionary and look/behave like macOS | Typing `cd ` then Tab on Windows lists first-level directory names from the current directory (no absolute paths, no shell quotes) and rows use the same accent/semibold directory presentation as macOS | in progress | Windows visual capture pending |
| 2 | `cd` completion must enter the first level of the current directory, not a nested path | `cd ` lists `Desktop/`, `Dev/`, … in the current directory; `cd De` lists `Desktop/`, `Dev/`; accepting inserts only the child name after the typed prefix | in progress | macOS visual `tmp/visual-161-cd-mac2`; Windows capture pending |
| 3 | Do not break macOS completion | macOS `cd ` still lists relative directory names with no quotes; the Fig dictionary remains the source; existing completion tests stay green | in progress | macOS visual `tmp/visual-161-cd-mac2` |
| 4 | The completion popup filter input must take focus and show a caret | After Tab or Cmd+T opens the completion list, the caret is in `Filter results` without clicking; typing filters the list live; clicking the filter row also focuses it | done | `tmp/visual-167-mac-cd4`; click-focus wrapper in `render_overlay` |
| 5 | Windows vertical tabs must keep the three classic window controls | In vertical mode on Windows the window still shows minimize, maximize and close at the top right, with native hit-testing | in progress | `windows_vertical_caption_band`; Windows visual pending |
| 6 | Free the top of the vertical layout for the window controls without breaking the rail | The rail and content start below a slim caption band on Windows; macOS keeps the AppKit traffic lights and does not render a second bar | in progress | code; captures pending |
| 7 | Right-click on a vertical tab must open the tab menu | Right-clicking any vertical row opens the same menu as the horizontal tab (rename, colour, pin, close), anchored at the pointer | done (code) | `on_mouse_down(MouseButton::Right, …)` added to the vertical row; visual pending |
| 8 | Custom tab colour must tint the vertical icon, not draw an outline | A custom-coloured vertical row has no coloured border; its icon uses `tab_icon_color`, matching the horizontal strip | done (code) | vertical `border_color` no longer reads `TabColor::tint()`; visual pending |
| 9 | Documentation and verification | Working document, CHANGELOG, ADR if needed, report with `check_report.py`; local gate and Windows package | not started | logs pending |

## 2. Initial repository state

- Branch and commit at start: `main` at `c932e51` (iteration 166 documentation).
- Uncommitted changes at start: `crates/nexus-app/src/main.rs` adds the visual-harness `type:\s`
  escape used to type a trailing space; `crates/nexus-ui/src/pane.rs` contains a temporary
  `nexus::completion` debug line used to diagnose the filter event. Neither is committed yet.
- Previous iteration: 166 closed the vertical rail parity and one-axis drag work on `main`; its
  report is `docs/iteration_reports/nexus-terminal-iteration-166-report.md`.
- `scripts/visual_test.py` remains the visual harness. The Windows builder is
  `user@192.168.3.60`, repository `D:\Xeon\dev\terminal_warp2`.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `crates/nexus-ergonomics/src/lib.rs` | Completion providers, token context, filesystem candidates, shell bridge, dictionary | Find the Windows-only reason the filesystem/Fig path is bypassed; keep `cd` directories-only and relative inserts | `cargo test -p nexus-ergonomics`, Windows `cd ` visual |
| `crates/nexus-ergonomics/src/specs.rs`, `assets/completions/*` | Fig tree and curated policies | Confirm `cd` resolves to `ArgumentPolicy::Directories` on Windows and the dictionary is embedded in the packaged binary | dictionary validator, Windows visual |
| `crates/nexus-ui/src/pane.rs` | Completion overlay, `overlay_query` focus and `overlay_query_changed` | Make the filter input the focused element when the overlay opens; ensure every keystroke reaches `PickerState::set_query`; remove temporary logging | macOS filter visual, unit tests |
| `crates/nexus-ui/src/workspace.rs` | Top bar, vertical rail, tab rows, tab menu, caption buttons | Add a Windows caption band above the vertical rail; add the horizontal right-click handler to vertical rows; remove the custom-colour border from vertical rows and keep the icon tint | macOS and Windows visuals, unit tests |
| `crates/nexus-picker/src/lib.rs` | Picker query/refilter | Read-only unless the focus fix exposes a query-update bug | picker tests |
| `crates/nexus-app/src/main.rs` | Visual harness input | Keep the `type:\s` escape and document it | harness run |
| `scripts/visual_test.py` | Harness wrapper and log filters | Add `nexus::completion` to the retained debug targets if the diagnosis needs it | harness log |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | Windows falls back to the old shell bridge because `cd` is not resolved from the dictionary on that platform | Inspect `root_spec_available`, `token.resolved_spec`, `static_spec_available` and run `cd ` completion tests with `ShellFamily::PowerShell`/`Cmd` | rejected | The Windows `cd ` popup uses `Filesystem` rows with backslash separators and the Fig/curated `cd` policy; no shell bridge output |
| H2 | Windows inserts absolute POSIX-quoted paths because `shell_family()` resolves to Bash/Unknown and `quoter_for` picks `PosixShellQuoter` | Compare `candidate_from_file` for Zsh/Bash/PowerShell; inspect Windows `resolved_shell_family` in the log | rejected | The Windows popup shows `AppData\Local\`-style relative inserts, not quoted absolute paths; PowerShell has no POSIX quoter |
| H3 | The overlay filter input receives text but its `InputEvent::Change` never reaches `overlay_query_changed` | Temporary `nexus::completion` log; macOS run with `type:D` after Tab produced no log line | rejected | The target was filtered out by the harness `RUST_LOG`; after adding `nexus::completion=debug`, every keystroke logs `overlay query changed` and the list refilters |
| H4 | The filter input is not focused when the overlay opens; the visible `D` is inserted into a different input | Click the filter row then type; compare captures and logs | partially confirmed | Programmatic focus is true and typing filters; clicking the thin filter row can land on the first candidate row, so the wrapper now focuses the input on a click in its padding |
| H8 | Windows `cd ` auto-descends into a lone directory and shows its nested contents | Windows visual with an isolated HOME containing only `AppData` | confirmed | `cd ` auto-accepted `AppData\` and reopened inside it; the fix keeps directories-only single matches in the list |
| H5 | Vertical rows miss the right-click handler that the horizontal row has | Compare `on_mouse_down(MouseButton::Right, …)` in both render paths | confirmed by inspection | Add the same handler to the vertical row |
| H6 | Vertical rows still paint `TabColor::tint()` on the border, contradicting the iteration-166 icon-only rule | Inspect the vertical row `border_color` expression | confirmed by inspection | Remove the tint branch; keep `tab_icon_color` |
| H7 | Windows vertical mode has no caption bar because `render_vertical_tabs` replaces `render_top_bar` entirely | Inspect the root `if vertical_tabs` branch | confirmed by inspection | Add a Windows-only caption band above the rail/content row |

## 5. Work plan

- [ ] Step 1 — Finish the completion diagnosis: capture the Windows `cd ` popup and the macOS filter event; identify the exact provider/focus path.
- [ ] Step 2 — Fix the completion filter focus/caret and live filtering on macOS without changing the accepted candidates.
- [ ] Step 3 — Make the Windows completion provider choose the same Fig/filesystem path as macOS and keep `cd` inserts relative and unquoted.
- [ ] Step 4 — Add the Windows caption band and the three native caption buttons to vertical mode; keep macOS unchanged.
- [ ] Step 5 — Add right-click to vertical rows and remove the custom-colour border.
- [ ] Step 6 — Add or update unit tests for the pure helpers and the layout/focus contracts.
- [ ] Step 7 — Run the local gate, macOS package, Windows visual build and Windows package.
- [ ] Step 8 — Update CHANGELOG, report and any ADR; run `check_report.py`.

## 6. Decisions, risks, must-not-break

- Decision: keep the completion dictionary and provider ordering from iteration 161; fix the
  Windows-specific selection/focus path instead of adding a second completion engine.
- Decision: the Windows caption band is a thin, full-width row above the vertical rail/content
  row. It reuses `windows_caption_buttons(zoom)` and `WindowControlArea`, so native hit-testing and
  close semantics stay identical to the horizontal top bar.
- Decision: vertical custom colour is icon-only, matching the horizontal strip and iteration-166
  ADR/working decision. No coloured outline.
- Risk: adding a caption band changes the vertical layout height; the rail header, session pill and
  list top inset must stay consistent.
- Risk: focusing the overlay input must not steal focus from the composer when the overlay closes.
  `close_overlay` already restores composer focus; verify Escape and accept paths.
- Risk: Windows shell-family detection may be the actual root cause; do not mask it by hard-coding
  `Zsh`.
- Must not break: macOS traffic lights, Windows caption hit-testing, iteration-154 partial-row
  clipping, iteration-162 first-row anchoring, iteration-158 Settings window identity, remote
  reattach by `pane_key`, and the one-axis tab drag from iteration 166.
- Must not break: the completion popup's keyboard navigation (Tab/arrows/Enter/Escape) and the
  "single Tab match accepts immediately" behaviour.

## 7. Open questions

- Question: does the Windows build run a POSIX shell (Git Bash) or PowerShell by default, and does
  the shell family differ between the local pane and the packaged app? → cautious option: make the
  filesystem candidate presentation independent of the shell family for `cd`, while keeping the
  shell quoter for actual insertion.
- Question: should the filter input show a caret only, or also accept focus by click? → both; the
  input is a normal `Input`, so click focus must work as well as programmatic focus.
- Question: should the Windows caption band be visible in fullscreen? → no; hide it in fullscreen
  and keep the rail's existing top inset.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-12 | `python3 scripts/visual_test.py … tmp/visual-161-cd-mac2` | passed | macOS `cd ` shows `_agent/`, `assets/`, … relative names |
| 2026-12-12 | `python3 scripts/visual_test.py … tmp/visual-167-filterlog` | failed (diagnosis) | filter text appears but no `nexus::completion` event and the list does not refilter |
| 2026-12-12 | `python3 scripts/visual_test.py … tmp/visual-167-filterclick` | failed (diagnosis) | click-then-type run exited 3; inspect capture and log |
| 2026-12-12 | `python3 scripts/visual_test.py … tmp/visual-167-mac-cd4` | passed | `cd ` lists relative directories; typing `D` filters to `dist/`, `docs/`, `dev-docs/`; the filter row shows the focus ring |
| 2026-12-12 | Windows visual `tmp/visual-167-win-cd2` | failed (diagnosis) | `cd ` auto-descended into `AppData\` and showed `AppData\Local\`; max depth and single-match fixes added |

## 9. Step log

- 2026-12-12 — Recon: iteration-161 completion is dictionary-driven on macOS; vertical rows lack
  the right-click handler; vertical rows still tint the border; vertical mode has no Windows
  caption bar. Next: finish the Windows completion capture and the filter-focus diagnosis.
- 2026-12-12 — The filter does refilter; the apparent failure was a filtered debug target and a
  click that landed on the first row. Added `nexus::completion` to the harness log, a focus
  wrapper/ring, a directories-only single-match rule and a shallow `cd` scan. Added the Windows
  vertical caption band, the vertical right-click handler and removed the vertical border tint.
  Next: Windows visual verification.
