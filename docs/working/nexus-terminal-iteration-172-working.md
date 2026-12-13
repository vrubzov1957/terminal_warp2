# Working document: iteration 172 — Windows parity, remote dictionary and tab chrome

> Document status: complete (gate and both packages green)
> Started: 2026-12-13 · Last updated: 2026-12-14
> This is the iteration's memory. After context compaction, re-read it in full and compare it with
> `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

The user reviewed the terminal after iteration 169 and supplied eleven findings, then a follow-up
review added the content-inset item (12). The Windows bench
(`$NEXUS_WIN_USER@$NEXUS_WIN_HOST`, `D:\dev\terminal_warp2`) and the Linux server
(`root@203.0.113.10`) are available for measurements before and after the app build. Every item is
reproduced or attributed to code here, then either fixed or explicitly left open with a reason.

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Inactive restored tabs show `/` on macOS and `Nexus Terminal` on Windows until activated | A dormant tab names the persisted folder before its PTY attaches | done | `effective_cwd` prefers the archived context; the restore loop seeds `snapshot.cwd` from `PersistedPaneKind`; `restored_cwd_beats_process_fallback_for_dormant_tabs`; relaunch shows inactive `restore-alpha` (`tmp/visual-restore/restored.png`) |
| 2 | Ctrl+C and the Interrupt button do not stop a native command on Windows (`ping -t`) | Ctrl+C stops `ping -t`; a TUI still receives one interrupt | done | native console path fixed to fire for block mode; `ping 8.8.8.8 -t` ended with `exit 0` after `key:ctrl-c`, app survived (`EXIT=0`) (`tmp/visual-win-ping5/after.png`); TUI keeps ETX |
| 3 | Windows TUI does not take the whole terminal; only a fragment is visible while the command runs | A fullscreen TUI paints the full capture surface and hides block chrome | done | ConPTY dump proved `?1049` is stripped; screen-takeover fallback enters `AlternateScreenCapture`; bootstrap log shows it and `tmp/visual-win-tui4/after.png` has no timeline scrollbar |
| 4 | Windows scrollbar drifts for 1–2 s after a command and while scrolling | The thumb height is stable when the viewport and item set are unchanged | done | per-index painted-height samples in `TimelineViewportPipeline`, cleared on model reset and truncated on `invalidate_from` |
| 5 | Windows warns that OpenSSH is not on PATH although `ssh` works in the shell | The capability probe finds the inbox/Win64 client without a red toast | done | explicit `System32\OpenSSH`, Program Files, Program Files (x86) and Git `usr/bin` candidates; Windows-only discovery test |
| 6 | Command palette arrows move the selection off screen | The selected row stays inside the 400 pt list | done | `scroll_palette_row_into_view` uses painted bounds after the `scroll_to_item` request; `palette_reveal_scroll_delta_keeps_the_selected_row_visible` |
| 7 | Tab context menu cannot toggle vertical tabs | The menu has a checkable “Vertical tabs” row that flips the layout | done | `tab-context-vertical-tabs` row calls `toggle_vertical_tabs_action` and shows a check mark; open menu in `tmp/visual-tabmenu2/after.png` |
| 8 | Tab suggests `WATCH`; accepting it paints red, while manual `watch` is green | A case-insensitive shell resolves commands case-insensitively in highlighting | done | `ShellFamily`-scoped lookups and `canonicalize_command_case`; `powershell_matches_command_case_insensitively_but_bash_does_not` and the completion test |
| 9 | Remote `hto` is green, exact `htop`/`cat` become white; remote Tab cannot reach host hinters | Exact curated commands stay green on SSH; Tab runs host completion and mirrors the buffer | done | `KnownDictionary` paints exact remote words; `line-report` OSC mirrors the Readline buffer on Bash 4+ (Linux 5.2 e2e `cat REA` → `cat README.md`); Bash 3.2 keeps the local selector |
| 10 | Block filter field is too short, clipped and too wide | Filter popover control is 26 pt tall and centered, card is 32 pt, both use the shared rounded panel style | done | `BLOCK_FILTER_CONTROL_HEIGHT = 26`, text `10.5`, width `268`, `rounded_lg`, both renderers; geometry test; popover `tmp/visual-filter4/after.png`, menu row `tmp/visual-blockctx/after.png` |
| 11 | Fast scrolling leaves a blank viewport and then catches up at high speed | Fast wheel/drag never scrolls past materialised content | done | end-spliced rows are marked stale and get `with_uniform_item_height(row)` before the first wheel/drag; `uniform_height_hints_keep_a_pixel_scroll_on_the_row_grid` |
| 12 | Regular output and block chrome have wider side insets than the reference terminal | Output text and block header use the same compact side inset as fullscreen capture | done | output inset 20 → 10 pt; header root `px_1` + 6 pt bands = 10 pt; visual comparison (`tmp/visual-filter6/after.png`) and popover (`tmp/visual-filter4/after.png`) |


## 2. Initial repository state

- `main` at `9f1764b` (README rewrite after iteration 169), local tree clean.
- Windows bench at `9f74a58` with a debug build from 2026-12-12 04:08 and a release build from
  2026-12-13 01:57; the debug build is the one the Windows visual harness runs by default.
- Windows interactive session is available through a scheduled task (`/IT`), because a plain SSH
  process is session 0 and the app refuses to open a window there (`cannot open windows while
  headless`). The harness's own self-captures and `NEXUS_VISUAL_TEST_*` environment drive the run.
- The Linux server has `htop`, `cat`, `watch` and a normal PATH; it is the remote dictionary probe.
- User-supplied screenshot: `tmp/nex_small_filter1.png`.

## 3. Code map

| File / module | Responsibility | What changes | What to verify |
|---|---|---|---|
| `crates/nexus-ui/src/pane.rs` (`effective_cwd`) | cwd used by the tab strip and tooltip | fall back to `restored_context.previous_cwd` before the spawn cwd | dormant tab title test |
| `crates/nexus-ui/src/workspace.rs` (restore loop) | dormant tab reconstruction | seed `snapshot.cwd` from the persisted pane kind when the archive has none | restored inactive tab shows the folder |
| `crates/nexus-ui/src/pane.rs` (`interrupt_running_command`) | Interrupt button / Ctrl+C | choose the native console path for block-mode local commands on Windows | `ping -t` stops; TUI still gets one ETX |
| `crates/nexus-session/src/session.rs` (`SessionHandle::interrupt*`) | PTY interrupt | add `interrupt_native` that raises `CTRL_C_EVENT` on Windows and falls back to ETX | unit-testable helper boundary |
| `crates/nexus-process/src/lib.rs` | native process calls | `send_ctrl_c_to_console(pid)` via `AttachConsole`/`GenerateConsoleCtrlEvent` | Windows-only; macOS build unaffected |
| `crates/nexus-ui/src/pane.rs` (`TimelineScrollbarHandle`, `capture_visible_range`) | thumb geometry | average per item index, not only visible items | scrollbar unit test |
| `crates/nexus-ssh/src/openssh.rs` (`discover_openssh`) | OpenSSH discovery | add inbox/Win64/Git candidates on Windows | discovery unit test / Windows run |
| `crates/nexus-ui/src/workspace.rs` (`move_command_palette_selection`) | palette scroll | reveal the selected row with an explicit bounded list | unit test of the reveal arithmetic |
| `crates/nexus-ui/src/workspace.rs` (`render_tab_menu_overlay`) | tab context menu | add a checkable Vertical tabs row | menu render / static contract |
| `crates/nexus-ergonomics/src/lib.rs` | command validity + completion | case-insensitive lookups for PowerShell/cmd; exact curated spec paints green on remote | unit tests |
| `crates/nexus-ui/src/pane.rs` (capture) | fullscreen TUIs | why Windows never enters `AlternateScreenCapture` | Windows visual run after rebuild |
| `crates/nexus-ui/src/pane.rs` (filter popover) | block filter field | 28–30 pt height, 10–11 pt text, rounded card | visual run |
| `crates/nexus-ui/src/pane.rs` (wheel/tail) | fast scroll | investigate the item-count sentinel and blank viewport | stress run |

## 4. Investigation

| # | Question | Method | Result | Conclusion |
|---|---|---|---|---|
| H1 | Why is the inactive title wrong? | Read `tab_directory_name` → `effective_cwd` | `snapshot.cwd` is empty for a dormant restore; `session_start_cwd` falls back to process cwd | restore must carry the persisted cwd |
| H2 | Does Windows receive Ctrl+C at all? | Windows visual run with `ping 127.0.0.1 -t` + `key:ctrl-c` | Still Running; no block change | ETX is not a console control event for native console apps |
| H3 | Are TUI programs in alternate screen? | Captured a real ConPTY byte stream with `pywinpty`, then instrumented the projection with the actual Nexus bytes | the probe contains `ESC[?1049h`; the Nexus payload contains `ESC[?25l ESC[H …` and no `?1049` — ConPTY consumes the switch and repaints the visible rows | the mode transition cannot come from `?1049` on Windows; detect the repaint signature |
| H4 | Is the alt-screen parser wrong? | Fed the same bytes to the existing parser tests | parser tests pass; normal macOS TUIs switch | the parser is correct; the Windows stream lacks the sequence |
| H5 | Why is the thumb drifting? | Read `TimelineScrollbarHandle` | `avg_item_height` is an EMA over the last painted viewport; changing visible item types changes the total while the content is unchanged | use per-index height samples |
| H6 | Why does SSH discovery fail? | Compare `discover_openssh` to the bench PATH | only `/usr/bin/ssh` and `ssh` are tried; GUI PATH may be stale, explicit inbox paths are stable | add explicit Windows candidates |
| H7 | Why does remote `cat` go white? | Read `command_decorations_for_environment` | exact `specs` match returns `Unknown`, which paints no span; local PATH is deliberately not authoritative | exact curated spec should be a known command |
| H8 | Does the filter popover come from one renderer? | Search constants and both block renderers | transcript and virtual block renderers both use the same 18 pt constants | change the constants and both popovers |
| H9 | Is Tab already passed in classic SSH? | Read `handle_busy_composer_key_down` | yes: classic/capture mode encodes `0x09` | only the native-prompt SSH case is intercepted; forwarding it without the draft would desynchronise the remote line editor, so this needs a deliberate contract |
| H10 | Does ETX stop `ping -t`? | Windows visual runs before and after the native-console branch | the old run was inconclusive at the screenshot instant; with the branch fixed to fire for block mode the command ends and `session` logs a raised console Ctrl+C | the native path is required and now selected |
| H11 | Why does fast scrolling blank the viewport? | Read GPUI `ListState` summaries and the timeline append path | end-spliced rows are `Unmeasured` with zero summary height until painted; `scroll_by` crosses them in one step, then measurement moves the content | stamp the row pitch on the list before the first wheel/drag after an append |

## 5. Work plan

- [x] Step 1 — Recon, Windows scheduled-task visual runs, ConPTY byte capture.
- [x] Step 2 — Write this working document.
- [x] Step 3 — Fix restored tab cwd/title and add tests.
- [x] Step 4 — Implement Windows native interrupt and verify `ping -t`.
- [x] Step 5 — Stabilise scrollbar geometry.
- [x] Step 6 — SSH discovery candidates.
- [x] Step 7 — Palette scrolling and the vertical-tabs context row.
- [x] Step 8 — Case-insensitive local highlighting and remote exact-spec highlighting.
- [x] Step 9 — Filter popover geometry.
- [x] Step 10 — Diagnose the Windows alt-screen/TUI path with a fresh debug build.
- [x] Step 11 — Fast-scroll blank viewport investigation.
- [x] Step 12 — ADR(s), CHANGELOG, report, static contracts, gates, macOS and Windows packages.
- [x] Step 13 — Review follow-up: compact output/header insets, deferred filter card, remote Tab line report, visual captures.

## 6. Decisions and risks

- **The Windows GUI needs the interactive session.** Visual checks run through a temporary
  scheduled task (`/IT`), not through the SSH process, because GPUI refuses to open a window in
  session 0.
- **Native interrupt is a separate path from `interrupt()`.** TUIs keep the single ETX byte; native
  console programs get one `CTRL_C_EVENT`. Sending both would interrupt a TUI twice. The UI selects
  the native path only for a local block that is not in alternate-screen capture, including the
  synthetic Windows capture.
- **ConPTY strips `?1049`; the repaint is the signal.** The Nexus PTY payload contains
  `ESC[?25l ESC[H …` and no alternate-screen switch. A hidden cursor plus absolute addressing (or a
  full-screen erase) after `C` enters a synthetic capture, which the next prompt marker ends. The
  fallback is enabled only on Windows; macOS keeps the native `?1049` path.
- **Case-insensitive matching is shell-scoped.** PowerShell and cmd resolve commands without case;
  POSIX shells do not. The lookup rule must follow `ShellFamily`, not the host OS, so an SSH pane
  running Bash stays case-sensitive.
- **Remote exact commands use the curated dictionary as evidence.** `Unknown` means “we cannot
  verify”; a command present in the remote platform dictionary is a known word and paints exact.
- **Remote Tab uses a report channel, not a lone key route.** The UI writes line reset + draft +
  Tab + a private report key in one PTY write; the verified Bash integration answers with the
  completed Readline buffer over `633;Nexus;...;event=line`. Applying only a newer generation with
  an unchanged draft prevents a late reply from overwriting a newer draft. Bash 3.2 reports
  `bind -x` success but loses `READLINE_LINE`, so `line-report` is advertised only on Bash 4+; those
  hosts keep the local selector.
- **End-spliced rows carry a row-pitch hint before the first scroll.** The list summary is rebuilt
  only when a user scroll follows an append batch, never per frame.
- **Do not “fix” Windows by changing macOS behaviour.** Every platform branch is explicit and the
  macOS gates must stay green.

## 7. Verification evidence

| Date | Check | Result | Evidence |
|---|---|---|---|
| 2026-12-13 | Windows visual: `ping -t` + Ctrl+C (old build) | screenshot before the key; log ended in `NativePrompt` after it | `tmp/visual-win-ic/after.png` was inconclusive |
| 2026-12-13 | Windows visual: `opencode` before the fix | block card / timeline scrollbar, `InlinePassthrough` | `tmp/visual-win-tui3/after.png` |
| 2026-12-13 | Instrumented Nexus bytes for the ESC probe | payload `\u{1b}[?25l\u{1b}[H…`; no `?1049` | ConPTY consumes the switch and repaints the screen |
| 2026-12-14 | Windows visual: `opencode` after the screen-takeover fallback | `interaction_mode=AlternateScreenCapture`; no timeline scrollbar | `tmp/visual-win-tui4/after.png`, `tmp/visual-win-tui-new/application.log` |
| 2026-12-14 | Windows visual: `ping 8.8.8.8 -t` + Ctrl+C | native event raised, command `exit 0`, app survives (`EXIT=0`) | `tmp/visual-win-ping5/after.png`, `tmp/visual-win-ic/application.log` |
| 2026-12-14 | Windows visual: 3000-line scroll stress | two 600 px gestures moved 100 rows at row 12; no blank or top jump | `tmp/visual-win-scroll-local/tail.png`, `mid.png`, `scrolled.png` |
| 2026-12-14 | Scrollbar stability | scrollbar strip identical across two unchanged-content screenshots | `magick compare -metric AE` = 0 |
| 2026-12-14 | macOS inactive-tab restore | inactive `restore-alpha` tab keeps its folder label | `tmp/visual-restore/restored.png` |
| 2026-12-14 | Tab context menu + vertical tabs | menu row present; clicking switches to the vertical rail | `tmp/visual-tabmenu2/after.png`, `tmp/visual-vtabs/b.png` |
| 2026-12-14 | Block filter popover | compact card opens; block menu exposes the action | `tmp/visual-filter4/after.png`, `tmp/visual-blockctx/after.png` |
| 2026-12-14 | Remote Tab protocol | Linux Bash 5.2 reported the completed Readline buffer | `tmp/remote-tab-linux.log` |
| 2026-12-14 | Output/header insets | output and header start at the same compact inset | `tmp/visual-filter6/after.png` |
| 2026-12-14 | Windows `nexus-ssh` tests | 28 passed, incl. installed OpenSSH discovery | remote bench run |
| 2026-12-14 | `nexus-terminal` lib tests | 63 passed | including `conpty_screen_takeover_enters_capture_without_a_1049_sequence` |
| 2026-12-14 | `nexus-ui` lib tests | 326 passed (`--all-features`; 321 with `--lib`) | includes the cwd, palette, interrupt-choice, filter and uniform-hint tests |
| 2026-12-14 | `nexus-ergonomics` lib tests | 54 passed (`--all-features`) | case-insensitive and remote dictionary tests |
| 2026-12-14 | `nexus-ssh` lib tests | 29 passed | Windows-only discovery test is compile-checked on macOS and runs on the bench |
| 2026-12-14 | Full macOS gate | `CHECK=0`, 1093 tests passed, 0 failed | `tmp/check-172e.log` (fmt, check, clippy `-D warnings`, workspace tests, static validation) |
| 2026-12-14 | Windows package | `WINPKG=0`, 16 checks, zip 42,336,813 bytes, SHA-256 `371bee26…2c5b` | `tmp/package-win-172c.log` |
| 2026-12-14 | macOS package | `MACPKG=0`, 19 checks, zip 43,120,674 bytes, SHA-256 `51305452…0a7b` | `tmp/package-mac-172b.log` |

## 8. Open questions

- **Bash 3.2 hosts keep the local selector.** `bind -x` there reports success but runs with an empty
  `READLINE_LINE`, so `line-report` is advertised only on Bash 4+. Revisit only if a user needs
  native completion on a macOS host with the system Bash.
- The synthetic Windows capture is bounded by the prompt marker. A future ConPTY build that
  forwards `?1049` will take the native path automatically; the fallback does not need removal.
- Fast-scroll repair is verified by the list-state unit test; the long-output stress run passed on
  the Windows bench.
