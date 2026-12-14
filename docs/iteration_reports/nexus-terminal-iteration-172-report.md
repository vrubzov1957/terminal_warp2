# Iteration 172 report: Windows ConPTY parity, remote command evidence and tab chrome

**Project:** Nexus Terminal · **Date:** 2026-12-14 · **Working document:**
`docs/working/nexus-terminal-iteration-172-working.md`

## Status

**SUCCESS**

All eleven original findings are implemented, plus the follow-up content-inset item from the review.
The two Windows root causes were not in the UI logic:
`ConPTY` consumes the application's `DECSET ?1049` and re-emits the screen, and native console
programs do not treat an ETX byte as Ctrl+C. Both are now handled with explicit Windows paths while
macOS keeps its existing behaviour. Enhanced-SSH Tab now mirrors the host Readline buffer instead of
being an explicit partial.

## Findings and status

| # | Finding | Status | Evidence |
|---|---|---|---|
| 1 | Inactive restored tabs show `/` (macOS) or `Nexus Terminal` (Windows) until activated | done | `effective_cwd` order is live snapshot → archived context → spawn cwd; the restore loop seeds an empty archive snapshot from `PersistedPaneKind`; `restored_cwd_beats_process_fallback_for_dormant_tabs`; relaunch capture shows inactive `restore-alpha` (`tmp/visual-restore/restored.png`) |
| 2 | Ctrl+C and Interrupt do not stop `ping -t` on Windows | done | native `CTRL_C_EVENT` for block-mode local commands; a temporary ignore handler protects the attached Nexus process; visual run ended with `exit 0` and `raised a native console Ctrl+C for the child pid=…` (`tmp/visual-win-ping5/after.png`) |
| 3 | Windows fullscreen TUI does not take the terminal | done | instrumented payload showed ConPTY strips `?1049`; hidden cursor + absolute addressing enters synthetic capture; bootstrap log `interaction_mode=AlternateScreenCapture`; `tmp/visual-win-tui4/after.png` has no timeline scrollbar |
| 4 | Scrollbar thumb drifts after a command / while scrolling | done | per-item painted-height samples replace the visible-window EMA; the scrollbar strip is pixel-identical between two screenshots 3 s apart with unchanged content (`tmp/visual-win-scroll-local/tail.png` vs `mid.png`, `magick compare` AE=0) |
| 5 | Windows says OpenSSH is missing from PATH | done | explicit `System32\OpenSSH`, `Program Files\OpenSSH*`, `Program Files (x86)` and Git `usr/bin` candidates; Windows `nexus-ssh` run: 28 passed including `windows_explicit_candidates_resolve_an_installed_openssh_client` |
| 6 | Command palette arrows move the selection off screen | done | `scroll_palette_row_into_view` reveals from painted bounds after `scroll_to_item`; `palette_reveal_scroll_delta_keeps_the_selected_row_visible` |
| 7 | Tab context menu cannot toggle vertical tabs | done | `tab-context-vertical-tabs` row with a check mark calls `toggle_vertical_tabs_action`; open menu captured in `tmp/visual-tabmenu2/after.png` |
| 8 | `WATCH` suggestion inserts uppercase and paints red; manual `watch` is green | done | `ShellFamily`-scoped case-insensitive lookups plus `canonicalize_command_case` for PowerShell/cmd; Bash stays case-sensitive; tests in `nexus-ergonomics` |
| 9 | Remote `hto` green but exact `htop`/`cat` white; remote Tab cannot reach host hinters | done | `KnownDictionary` paints exact curated remote words; `line-report` mirrors the host Readline buffer into the composer on Bash 4+ (Linux 5.2 e2e: `cat REA` + Tab → `cat README.md`); Bash 3.2 keeps the local selector; local PATH never colors remote |
| 10 | Block filter field is too short, clipped and too wide | done | 26 pt control, 10.5 pt text, 268 pt card, `rounded_lg` in both renderers; popover open in `tmp/visual-filter4/after.png`; context-menu entry in `tmp/visual-blockctx/after.png` |
| 11 | Fast scrolling blanks the viewport then flashes rows | done | end-spliced rows are marked stale and get the row pitch before the first wheel/drag; log `applied uniform row-height hints before a user scroll items=3002 row=12.0`; two 600 px scrolls moved exactly 100 rows at row 12 and stayed visible (`tmp/visual-win-scroll-local/scrolled.png`) |
| 12 | Regular output and block header side insets are wider than the reference terminal | done | timeline output inset 20 → 10 pt; block header root `px_1` + 6 pt bands (10 pt total, aligned with output); popover visible in `tmp/visual-filter4/after.png` |

## What was done

1. **Restored tab cwd — done.** `PaneView::effective_cwd` now calls the small `preferred_cwd`
   helper. The workspace restore seeds `state.snapshot.cwd` from
   `PersistedPaneKind::Local { cwd }` / `Project { root }` when the archive snapshot has none. A
   dormant tab therefore names its folder before its PTY attaches on both platforms.
2. **Native Windows interrupt — done.** `SessionHandle::interrupt_native()` sends the core interrupt
   request, then attaches to the child console and raises `CTRL_C_EVENT`. `send_ctrl_c_to_console`
   temporarily installs a Ctrl+C-ignoring handler for the Nexus process itself; the first fixed
   run exposed `STATUS_CONTROL_C_EXIT` (`0xC000013A`), because the attached process received its
   own broadcast. The UI chooses the native path only for a local shell that is not in alternate
   capture, using the new `prefers_native_console_interrupt` helper.
3. **ConPTY fullscreen fallback — done.** The raw WinPTY capture proved `opencode` writes
   `ESC[?1049h`; the instrumented Nexus payload for the same sequence is
   `\u{1b}[?25l\u{1b}[H…` with no `?1049`. `SemanticPerformer` now tracks a hidden cursor and
   absolute cursor moves / full-screen erases after a running command starts. When both are
   present on a Windows engine, it enters a synthetic `AlternateScreenCapture` and sets the
   alternate-screen mode flag; `command_finished` and the next prompt marker end it. The native
   `?1049` path remains authoritative on macOS.
4. **Scrollbar geometry — done.** `TimelineViewportPipeline` stores `item_height_samples`,
   `item_height_sum` and `item_height_count`. A paint updates the sample for that item index only;
   scrolling no longer changes the average. The table is cleared on model reset and truncated on
   `invalidate_from`.
5. **Fast-scroll hints — done.** `apply_timeline_item_count_delta` marks the list stale when it
   appends. `ensure_timeline_item_height_hints` applies `with_uniform_item_height(row_height)` once
   before the next wheel event (line or smooth mode) or selection drag. A unit test pins the
   pixel-to-row mapping; the Windows stress run logged the hint application and scrolled exactly
   50 rows per 600 px at a 12 px row.
6. **Palette reveal — done.** The palette keeps `scroll_to_item` as a fallback and additionally
   reads the painted row/viewport bounds, scrolling by the exact overflow. The pure
   `palette_reveal_scroll_delta` helper has a unit test.
7. **Vertical tabs in the tab context menu — done.** A 32 pt row with a check mark calls the
   existing action and closes the menu.
8. **Windows OpenSSH discovery — done.** Explicit candidates are tried before/after the bare name;
   a failed GUI PATH snapshot is no longer a red toast. The Windows-only test exercises
   `discover_openssh(None)` against the installed inbox client.
9. **Shell-family validity and remote dictionary — done.** Case-insensitive lookups follow
   `ShellFamily` (PowerShell/cmd), not the host OS. `KnownDictionary` is a distinct state for an
   exact curated remote command and paints exact green; `KnownPrefix` remains a prefix hint. The
   local executable cache is never authoritative for a remote context.
10. **Filter popover geometry — done.** Both the transcript and virtual-block popovers use
    `BLOCK_FILTER_CONTROL_HEIGHT = 26.0`, `BLOCK_FILTER_TEXT_SIZE = 10.5`,
    `BLOCK_FILTER_POPOVER_WIDTH = 268.0`, `rounded_lg` and a card height of control + 6.
11. **Remote Tab — done.** Enhanced SSH writes one ordered sequence to the host
    (`line-clear`, draft, Tab, private report key). The verified Bash integration answers with
    `633;Nexus;...;event=line;line=<base64>`; the projection decodes it into
    `ShellIntegrationInfo::line_report` and the UI applies it only for a newer generation with an
    unchanged draft. The binding is installed at the first prompt and advertised only on Bash 4+;
    Bash 3.2 loses `READLINE_LINE`, so it keeps the local selector. Classic SSH forwards Tab as
    before. Evidence: Linux 5.2 protocol run and the unit tests listed below.
12. **Content insets — done.** Normal output and block chrome use the same compact side inset as
    fullscreen capture. `TIMELINE_OUTPUT_HORIZONTAL_PADDING_AT_100_PCT_PX` drops from 20 to 10; the
    virtual block header uses `px_1` plus 6 pt status/command bands, so the header starts at the
    same 10 pt as output. The filter popover is rendered deferred so list items cannot paint over
    it, and keeps the funnel and its own close button reachable. Evidence:
    `tmp/visual-filter4/after.png` (popover), `tmp/visual-filter6/after.png` (insets).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-domain/src/session.rs` | modified | `line_report` + generation on `ShellIntegrationInfo` |
| `crates/nexus-ui/src/pane.rs` | modified | archived cwd fallback; native interrupt choice; per-index scrollbar samples; uniform row-height hints; remote line completion; compact output/header insets; palette/filter/context-menu support tests |
| `crates/nexus-ui/src/workspace.rs` | modified | archive cwd seed; palette reveal helper and test; vertical-tabs context row |
| `crates/nexus-terminal/src/projection.rs` | modified | `set_lifecycle_mode`, native alt-screen preservation, ConPTY screen-takeover fallback and tests |
| `crates/nexus-ergonomics/src/lib.rs` | modified | `KnownDictionary`, shell-family case-insensitive matching, command-name lowercasing, tests |
| `crates/nexus-session/src/session.rs` | modified | `SessionHandle::interrupt_native`; enable screen-takeover detection on Windows |
| `crates/nexus-process/src/lib.rs` | modified | `send_ctrl_c_to_console` with a temporary Ctrl+C ignore handler |
| `crates/nexus-ssh/src/openssh.rs` | modified | explicit OpenSSH discovery candidates; Windows test |
| `scripts/static-validate.py` | modified | iteration-172 contract markers |
| `CHANGELOG.md` | modified | iteration-172 entry |
| `docs/adr/0089-windows-conpty-loses-native-terminal-signals.md` | new | interrupt and fullscreen decisions |
| `docs/adr/0090-timeline-chrome-follows-item-index-evidence.md` | new | scrollbar, fast-scroll, palette and filter decisions |
| `docs/adr/0091-shell-family-and-remote-command-evidence.md` | new | case sensitivity, remote dictionary and the Tab contract |
| `docs/working/nexus-terminal-iteration-172-working.md` | new | iteration memory and evidence |
| `docs/iteration_reports/nexus-terminal-iteration-172-report.md` | new | this report |

## Key decisions

- **Interrupt is mode-scoped.** One ETX for VT-input readers (TUIs, classic SSH), one
  `CTRL_C_EVENT` for a native console block. The UI decision lives in
  `prefers_native_console_interrupt`.
- **ConPTY's repaint is the Windows fullscreen signal.** A hidden cursor plus absolute addressing
  (or a full-screen erase) after the trusted `C` marker. Synthetic capture ends at the prompt
  because ConPTY never sends `?1049l`.
- **Case sensitivity follows the shell, not the OS.** PowerShell/cmd are case-insensitive; Bash on
  a Windows host stays case-sensitive.
- **Remote evidence is the curated dictionary, never the local PATH.** `KnownDictionary` is a
  presentation state, not a claim that the binary is installed.
- **Scroll hints are applied once per append batch, on the first navigation gesture.** The list
  summary is not rebuilt every frame.
- Full reasoning: ADR-0089, ADR-0090 and ADR-0091.

## Verification

| Check | Result | Details |
|---|---|---|
| `./scripts/check.sh` | passed | `tmp/check-172e.log` → `CHECK=0`; 1093 tests passed, 0 failed; includes fmt, workspace check, clippy `-D warnings`, workspace tests and static validation |
| `nexus-terminal` lib tests | passed | 63 tests, including the ConPTY takeover regression |
| `nexus-ui` lib tests | passed | 326 tests (gate runs `--all-features`; `--lib` without extra features: 321) |
| `nexus-ergonomics` lib tests | passed | 54 tests (gate `--all-features`) |
| `nexus-ssh` lib tests (macOS) | passed | 29 tests |
| `nexus-ssh` lib tests (Windows bench) | passed | 28 tests, including the installed-OpenSSH discovery test |
| Windows `opencode` visual | passed | `interaction_mode=AlternateScreenCapture`, no timeline scrollbar (`tmp/visual-win-tui4/after.png`) |
| Windows `ping 8.8.8.8 -t` + Ctrl+C | passed | native console event, command `exit 0`, app survives (`tmp/visual-win-ping5/after.png`) |
| Windows long-output scroll stress | passed | hints applied, two 600 px gestures = 100 rows at row 12, no blank/top jump (`tmp/visual-win-scroll-local/scrolled.png`) |
| Windows scrollbar stability | passed | `magick compare` of the scrollbar strip between two unchanged-content screenshots: 0 differing pixels |
| macOS inactive-tab restore | passed | relaunch with an extra `restore-alpha` tab keeps the inactive label (`tmp/visual-restore/restored.png`) |
| Tab context menu | passed | right-click opens the menu with Vertical tabs (`tmp/visual-tabmenu2/after.png`); clicking it switches to the vertical rail (`tmp/visual-vtabs/b.png`) |
| Block filter popover | passed | funnel opens the compact 268 pt card (`tmp/visual-filter4/after.png`); the block menu exposes the same action (`tmp/visual-blockctx/after.png`) |
| Remote Tab protocol (Linux Bash 5.2) | passed | `cat REA` + Tab answered `event=line;line=Y2F0IFJFQURNRS5tZCA=` → `cat README.md` (`tmp/remote-tab-linux.log`) |
| macOS package | passed | `scripts/package-macos.sh` + `scripts/verify-package.py`: `MACPKG=0`, 19 checks, `dist/Nexus-Terminal-macos-unsigned.zip` = 43,120,674 bytes, SHA-256 `51305452…0a7b` (`tmp/package-mac-172b.log`); packaged `nexus --version` → `nexus 0.1.159` |
| Windows package | passed | `scripts/package-windows.sh` + `scripts/verify-package.py`: `WINPKG=0`, 16 checks, `dist/Nexus-Terminal-windows-portable.zip` = 42,336,817 bytes, SHA-256 `9910dc0c…4eda` (`tmp/package-win-172d.log`); packaged `nexus.exe --version` → `nexus 0.1.159`, `nexus.exe hosts list` works |

**Pre-existing errors:** none. `tmp/check-172b.log` failed on a transient borrow error in the
mid-iteration helper refactor; the authoritative gate is `tmp/check-172e.log` (`CHECK=0`) on the final reverted
header inset, filter popover and line-report state.

**Regression tests added or extended:**

- `conpty_screen_takeover_enters_capture_without_a_1049_sequence`
- `conpty_late_c_marker_never_demotes_alternate_screen`
- `screen_takeover_detection_stays_off_without_the_windows_opt_in`
- `uniform_height_hints_keep_a_pixel_scroll_on_the_row_grid`
- `palette_reveal_scroll_delta_keeps_the_selected_row_visible`
- `restored_cwd_beats_process_fallback_for_dormant_tabs`
- `native_windows_interrupt_is_used_only_for_block_mode_local_commands`
- `remote_line_report_updates_from_a_verified_session_only`
- `unverified_line_report_never_reaches_the_snapshot`
- `host_completion_requires_enhanced_verified_line_report`
- `host_completion_request_clears_types_completes_then_reports`
- `powershell_matches_command_case_insensitively_but_bash_does_not`
- `powershell_completion_lowercases_the_inserted_command_name`
- `remote_prefix_never_uses_the_local_executable_path` (updated for `KnownDictionary`)
- `windows_explicit_candidates_resolve_an_installed_openssh_client`

## Commands

```bash
./scripts/check.sh
python3 scripts/static-validate.py

# Windows: build the harness binary from the patched portable-pty
scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture

# Windows: native interrupt evidence
python scripts/visual_test.py --binary target/debug/nexus-terminal.exe \
  --out tmp/visual-win-ic --command "ping 8.8.8.8 -t" \
  --screenshot before=6 --screenshot after=12 \
  --input key:ctrl-c --input-startup-ms 8000 --quit-after-ms 16000 --keep-home

# Windows: long-output scroll stress
python scripts/visual_test.py --binary target/debug/nexus-terminal.exe \
  --out tmp/visual-win-scroll --command "1..3000 | ForEach-Object { 'line ' + $_ }" \
  --screenshot tail=8 --screenshot mid=11 --screenshot scrolled=15 \
  --input scroll:800,500,0,600 --input scroll:800,500,0,600 \
  --input-startup-ms 10000 --input-delay-ms 1500 --quit-after-ms 18000 --keep-home

# packages
./scripts/package-macos.sh && python3 scripts/verify-package.py --platform macos
```

## Not done and limitations

- **Enhanced-SSH Tab is capability-gated.** Bash 4+ reports `line-report`; Bash 3.2 does not, so the
  composer keeps the local selector there. ADR-0091 records the protocol.
- **The synthetic fullscreen fallback is heuristic.** It can classify a command that hides the
  cursor and addresses the screen without owning the display. It is bounded to the running block,
  does not destroy history, and ends at the prompt. A future ConPTY that forwards `?1049` will take
  the native path automatically.

## Notes for the next iteration

- Revisit `line-report` on Bash 3.2 hosts only if a user needs native completion there.
- If a user still sees fast-scroll jumps on a specific wheel device, capture the device delta mode
  (precise vs notched) and check whether the hint path is reached (`nexus::scroll` debug line).
- Keep the native interrupt and synthetic capture decisions separate: a future change to one must
  not silently change the other.
