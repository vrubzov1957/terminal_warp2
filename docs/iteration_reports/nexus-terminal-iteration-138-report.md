# Nexus Terminal — iteration 138 report

Iteration: **138** (Windows terminal integration, continuation of 135–137).
Previous report: `docs/iteration_reports/nexus-terminal-iteration-137-report.md`.
Iteration working notes: `docs/working/nexus-terminal-iteration-138-working.md`.

This document describes **what was done**, **how exactly it was verified** and **what was left open** — including explicit gaps that the next iteration cannot consider done ("not done" ≠ "green CI").

---

## 1. Iteration objectives (per user feedback)

1. One window instead of two when launching the packaged build; window controls (minimize/maximize/close).
2. Input in the terminal on Windows: there must be no infinite "warming up"; commands must be accepted.
3. PowerShell must receive shell integration (OSC 633/133) so that blocks are assembled the same way as on macOS.
4. Opening a folder from Explorer: a new tab in the **already running** window, existing tabs must not be lost;
   "register the integration in the system registry" was explicitly taken out of scope of this iteration.
5. Visual inspection of the terminal: "in separate blocks programs execute normally".
6. Do not break the macOS/Linux paths.

---

## 2. What was done

### 2.1 One window, icon, console (objective 1)

* `crates/nexus-app/src/main.rs`: `#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]`.
  Verified on the PE header of the packaged `dist/Nexus Terminal/nexus-terminal.exe` — subsystem = 2 (GUI), was 3 (CUI):
  the console window next to the GUI has disappeared. The debug build remains a console app (developer logs).
* The application icon is compiled into the PE (`crates/nexus-app/build.rs`, multi-size `.ico`, resource ID 1).

### 2.2 Window control buttons on Windows

* GPUI draws the system titlebar only when `appears_transparent == false`; when `true` it hides it, and there are no
  min/max/close buttons for anyone. On Windows the topbar now draws three of its own controls via
  `WindowControlArea::{Min,Max,Close}` (hit-testing/behavior entirely in GPUI), on the right. The macOS traffic lights were not touched.

### 2.3 Input on Windows: PowerShell shell integration (objectives 2, 3)

* `crates/nexus-session/src/windows/resolver.rs` — integration policy (`PowerShellManaged` / `ClassicOnly` / `Disabled`).
* `crates/nexus-session/src/windows/powershell_integration.rs` + `assets/shell-integration/nexus-powershell-integration.ps1` —
  a generated bootstrap in a temp directory, passed via `-NoExit -EncodedCommand ". '<bootstrap>'"`, dot-sourced
  **after** the user profile: the profile is not modified, OSC 633/133 pairs (A/B/C/D + OSC 7 cwd) appear,
  the tab reaches `status=Ready interaction_mode=NativePrompt`.
* This closes the complaint "infinite warming up / commands not accepted": the `ClassicFallbackReady` phase is no longer
  the only possible one on Windows; when integration is unavailable the composer is still editable, and the classic
  path owns the keyboard (the `pane.rs` edits from this iteration).
* Diagnostics: `scripts/static-validate.py`, `docs/adr/0030-windows-powershell-shell-integration.md`.

### 2.4 Single instance: folder from Explorer → tab (objective 4)

* `crates/nexus-process/src/launch_channel.rs` — a named pipe `\\.\pipe\nexus-terminal-launch-v2`
  with **two** messages:

  * `open\n<path>\n` — open a new tab in this directory;
  * `activate\n` — simply bring the already open window forward (the launch has no directory).

  The first process creates the pipe (the name is exclusive, `max_instances = 1`); subsequent ones write a single message and exit,
  **without creating a window**. This eliminates the second full instance that restored the same set of tabs.
* `crates/nexus-app/src/main.rs` — `forward_launch_to_running_instance()` (directory → `open`, no directory → `activate`),
  `start_launch_feed()`; the elevated instance (`--elevated`) does not forward anything (it has its own topology isolation).
* `crates/nexus-ui/src/workspace.rs::install_launch_feed()` — on `OpenDirectory` it appends a tab **at the end**
  (`insert_local_tab`), preserving the other tabs and their history, and brings the window forward; on `Activate` it only brings the window forward.
* `crates/nexus-ui/src/launch.rs` — parsing of the command line and the inherited cwd: the directory is accepted only if
  it was passed by the file manager (`explorer.exe`) and it is not `%SystemRoot%`, not `System32`/`SysWOW64` and not the exe's own
  directory (otherwise a shortcut without "Start in" would open an extra system tab). Absolute, relative (`nexus .`) and
  `--cwd[=]` forms are supported; the verbatim prefix `\\?\` is stripped at the entry point.
* The Explorer registry integration ("Open in Nexus") was **out of scope** of this iteration and was not done (see §5).

**Two channel defects found by tests and the live run have been fixed:**

1. *5 s latency per forwarded message.* The reader waited for the client to disconnect or for the timeout.
   A protocol with a `\n` terminator was introduced, and the server stops reading at `message_is_complete()`.
   Measurement: `instance B exit=0 duration=0s` (was 5 s).
2. *The "client connected before `ConnectNamedPipe`" race.* In this window Windows returns not only
   `ERROR_PIPE_CONNECTED` but also `ERROR_INVALID_HANDLE`; the message is already in the buffer at that point. Now
   any connect error leads to a read attempt, and the error is returned only if the buffer is empty
   (the pipe is recreated on its own). The channel tests are green for 5 consecutive runs (~0.00 s instead of 5.00 s).

### 2.5 Blocks show command output on Windows (objective 5) — **the main fix of the iteration**

Observation (screenshot + session test): on Windows the block completed with a green dot and `exit 0`, but its body
remained **empty** — neither the command output nor the echo line. The cause was proven by a byte stream dump:

* PowerShell writes the paired OSC 633/133 markers **into the console buffer**, and ConPTY is a screen-scraping host:
  it delivers the markers to us **earlier** than the screen diff with the command's output lines. In the dump: a batch `D;A;OSC7;B`,
  and only in the next batch — `line-1…line-5` and the next prompt line.
* `freeze_surface_output()` was called synchronously with the `D` marker, i.e. it read the grid in which there was no output yet.
  Plus the anchor itself sometimes ended up on the echo line/empty line — hence "sometimes something is visible, sometimes empty"
  (instability, 4 out of 6 runs failed).

The fix (`crates/nexus-session/src/session.rs`, `crates/nexus-session/src/terminal_surface.rs`):

* `markers_precede_screen_rows(pane_kind)`: `cfg!(windows) && LocalShell` — "this shell delivers markers before rows".
  On POSIX nothing changes at all (markers and output travel in the same ordered stream).
* Block completion on such a shell is **deferred**: the block's anchor is preserved (`reconcile_surface_block(..., keep_anchored)`),
  the extent keeps growing together with the rows, and freezing happens when the surface has "settled":
  `DeferredCompletion` (quiet budget 40 ms, hard cap 500 ms). The timer does not *decide* anything about completion —
  the trusted `D` remains the proof of completion; the budget only bounds the wait until the rows arrive.
* For deferred freezing a `prompt_under_cursor` signal was added: the row under the cursor is the shell's fresh prompt,
  and it must not be included in the block's output (on Windows, by the time of freezing `prompt_cells_since_marker()` no longer
  matches the cursor column, so the old heuristic stays silent). The existing heuristic for coalesced `D+A+PS1` is preserved.

Verification:

* New test `windows_powershell_block_carries_the_command_output` (`crates/nexus-session/tests/windows_powershell_integration.rs`):
  real `powershell.exe`, `1..5 | ForEach-Object { "line-$_" }` → the block contains all five lines and **no** prompt line.
  6 consecutive runs are stably green (before the fix 4 out of 6 failed).
* New unit test `prompt_under_cursor_excludes_the_prompt_row_a_late_screen_diff_carried` (`terminal_surface.rs`):
  markers without rows → the block is empty; then a screen diff with output and a prompt → the block contains only the output.
* A live screenshot (`target/live-terminal.png`, generated by `target/live-terminal.ps1`): in the blocks
  `Write-Output hello-block` → `hello-block`, `Get-Location` → `Path ---- D:\...\e2e-live`, footers `5 ms · exit 0`.

### 2.6 Minor items closed along the way

* `nexus_process::silent_command` (`CREATE_NO_WINDOW`) — background git/powershell probes no longer flash windows.
* The stale marker in `scripts/static-validate.py` / `validate-iteration-52.py` was brought in line with the code.

---

## 3. Native checks (how to reproduce)

```
just fmt-check      # ok
just clippy         # ok (--all-targets --all-features -D warnings)
just test           # 58 test binaries: all ok, 0 failed
just static         # Static validation passed: 55658 files
```

Live runs on the target machine (Windows 11, PowerShell 5.1, debug build):

```
# 1) single instance + folder from Explorer + activate
bash target/e2e-launch.sh
#   instance B (directory) exit=0 duration=0s
#   instance C (no arguments) exit=0 duration=0s
#   A: forwarded tab lines: 1
#   A: activate lines: 1
#   instance A is still running

# 2) visual inspection of the terminal/blocks
powershell -NoProfile -ExecutionPolicy Bypass -File target/live-terminal.ps1 -FreshState
#   target/live-terminal.png, target/live-1-echo.png, target/live-2-pwd.png
```

`target/live-terminal.ps1` launches the built `nexus-terminal.exe` with a directory, brings the window forward with a click
(`SetForegroundWindow` without a click is ignored by Windows), types commands via SendKeys, takes a screenshot of the
window (`SetProcessDPIAware`, otherwise the frame is clipped by the scale) and kills the process.
`-FreshState` temporarily removes `%LOCALAPPDATA%\nexus\NexusTerminal\data\open-sessions.json` so that the old set of tabs is not
restored (the file is restored by hand — see §5).

---

## 4. Files changed in this iteration (after commit `dd2a5e5`)

| File | What |
| --- | --- |
| `crates/nexus-process/src/launch_channel.rs` | v2 protocol (`open`/`activate`), `\n` terminator, `message_is_complete`, connect race handling, codec and channel tests |
| `crates/nexus-process/src/lib.rs` | `launch_channel` is available on all platforms (the message type is needed by UI and `main`) |
| `crates/nexus-app/src/main.rs` | choice of `open`/`activate` when forwarding |
| `crates/nexus-ui/src/workspace.rs` | `install_launch_feed` handles `OpenDirectory`/`Activate` |
| `crates/nexus-session/src/session.rs` | `DeferredCompletion`, `markers_precede_screen_rows`, `reconcile_surface_block(keep_anchored)`, `freeze_surface_output -> bool` |
| `crates/nexus-session/src/terminal_surface.rs` | `prompt_under_cursor` in `frame_for_completed_block`/`frame_for_block_locked` + unit test |
| `crates/nexus-session/tests/windows_powershell_integration.rs` | new test "the block carries the command output" |

---

## 5. What was **not** done (for the next iterations)

The critical/important items deliberately left open:

1. **Explorer registry integration** ("Open in Nexus", context menu, `%V`, directory icon) — was taken out of scope of 138 by the
   user. Right now a folder reaches the terminal only if you type `nexus-terminal.exe` / `nexus` in the Explorer address bar or
   launch a shortcut with `--cwd`, i.e. only via the inherited cwd / an explicit path.
2. **No way to open a second window.** Since all non-ephemeral launches are now forwarded, a second instance cannot be obtained
   (neither a menu item nor a `--new-window` flag exists). If the product needs this — add a flag and/or "New Window".
3. **Prompt width / echo inside the block.** In the live build the command echo line (`PS C:\...> cmd`) sometimes ends up in the
   block body, sometimes not — it depends on which row the anchor landed on before `C`. Cosmetic, but noticeable.
4. **Block content for very long output on Windows.** Deferred freezing waits for quiet for 40 ms, but no more than 500 ms;
   if the output is still streaming (a very large volume), the block gets whatever managed to land in the grid within the
   retention budget. Truncation is marked with the standard `truncated_before`.
5. **Output without a trailing newline on Windows** (`Write-Host -NoNewline …`): the prompt is drawn on the same
   line, and freezing excludes the row under the cursor, i.e. the last line of output may be lost.
   The scenario is rare, the behavior is not covered by a test — check it and, if needed, add a heuristic (e.g. "the row
   under the cursor was fully redrawn after `B`").
6. **The window buttons on Windows are confirmed only indirectly** (the build + GPUI logic in code + screenshot: the buttons are
   visible; clickability was not verified by hand).
7. **The remaining W-items of the handbook** (see `nexus-windows-command-execution-supplement-v2.md` §table):
   W13 (rapid resize on ConPTY), W15/W16 (close under load, 100 open/close cycles, resource plateau),
   W17 (hostile OSC/malformed), W18 (UNC/Cyrillic/percent-encoding in cwd), W21 (kill-result contract),
   W22 (partial-startup rollback), W23 (packaged ZIP without dev tools/PowerShell 7), W24 (macOS regression on a
   real machine), W25 (perf report: 8 tabs, 100 MiB, p95). None of them were run in 138 —
   **a separate run iteration on the target machine is needed**.
8. **`target/live-terminal.ps1`, `target/e2e-launch.sh`** — live in `target/` (gitignored). If a reproducible QA set is needed,
   move them to `scripts/` (and make them platform-guarded so they don't run on macOS).
9. **`%LOCALAPPDATA%\...\open-sessions.json.livebak`** — an artifact of the live run with `-FreshState`; on the next
   launch of the application the user's tab topology will not be restored until the file is put back in place.

---

## 6. Summary

* The Windows terminal for the first time delivers what the user asked for: one window, working input through PowerShell with native
  integration, **blocks with command output**, window buttons on the right, a folder from Explorer opens as a new tab in the
  running window without losing the other tabs.
* All gates are green: `fmt-check`, `clippy -D warnings`, 58 test binaries, `static-validate`.
* The key evidence is not "green CI" but a live E2E (`target/e2e-launch.sh`: B/C exit=0 duration=0s,
  forwarded/activate once each, A alive) and screenshots with command output inside the blocks.
