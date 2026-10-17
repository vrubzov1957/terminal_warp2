# Windows terminal acceptance matrix — Stage A

Handbook: `nexus-windows-command-execution-implementation-handbook-v1.md` §14.1 / §20.
Iteration: 137. Status words are exactly `PASS`, `FAIL`, `NOT RUN` — an unexecuted row is never
reported as passing (handbook §14.2).

## Machine and versions

| Field | Value |
|---|---|
| OS | Windows 11 22H2, build 22621, x64 (registry `ProductName` reports `Windows 10 Pro` — see the note below) |
| Registry read via | `nexus_process::windows_release()` → `product_name=Windows 10 Pro`, `display_version=22H2`, `build=22621`, `arch=x86_64` |
| Toolchain | rustc/cargo 1.97.1 (`rust-toolchain.toml`), `x86_64-pc-windows-msvc` |
| Shells present | Windows PowerShell 5.1 (`%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`), `cmd.exe` (`%SystemRoot%\System32\cmd.exe`) |
| Shells absent | PowerShell 7 (`pwsh.exe`) is **not installed** on this host, and is not on `PATH` |
| Patched dependency | `portable-pty 0.9.0` + `patches/portable-pty-0.9.0-nexus-windows.patch`, revision `nexus-1` |
| Artifacts | `crates/nexus-session/tests/windows_conpty.rs`, `crates/nexus-session/tests/windows_pty_fixture.rs`, `crates/nexus-session/src/bin/nexus-pty-fixture.rs` |

**Note on the `ProductName` quirk.** Windows 11 keeps `ProductName = "Windows 10 Pro"` in
`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` and distinguishes the release only by
`CurrentBuildNumber` (≥ 22000) and `DisplayVersion`. A preflight that decided support from
`ProductName` would classify this Windows 11 machine as Windows 10. The implemented preflight reads
the build number, which is why the recorded identity above is reported exactly as read.

**Note on the baseline.** The documented product baseline is Windows 11 25H2 (build 26200)+ x64. This
host is 22621, below it. Per ADR 0028 the preflight logs release identity, edition, build and
architecture and **warns** instead of blocking, because ConPTY exists since Windows 10 1809 and a hard
gate would make Stage A untestable here and unusable for the majority of current installations.

## Application-level verification (the interface a user actually uses)

The tests above drive `SessionManager::spawn` directly. The same path was then exercised through the
shipped application, because a green test suite is not the same as a working terminal window:

| Step | Observation |
|---|---|
| `cargo build -p nexus-app` then run `target/debug/nexus-terminal.exe` | application starts and opens its window |
| Application log, tab bootstrap | `INFO nexus_session::profile: resolved Windows local shell shell=C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe family="powershell" runtime="windows_powershell_51" integration=ClassicOnly` |
| Application log | `INFO nexus_session::session: opened PTY` (7 ms) and `INFO nexus_session::session: spawned terminal session process_id=Some(29464) pane_kind=LocalShell spawn_ms=14` |
| Application log, bootstrap | `previous=WaitingForPrompt next=ClassicFallbackReady … status=Ready interaction_mode=ClassicTerminalFallback attached=true first_snapshot=true` — a usable Classic terminal, not a spawn failure |
| Shell process count while the app ran | 10 `powershell.exe` processes vs a 9-process baseline: exactly one managed shell |
| `taskkill /IM nexus-terminal.exe /F` (a crash, not a graceful close) | count returns to 9 and the spawned pid 29464 no longer exists — `KILL_ON_JOB_CLOSE` terminated the managed shell with the application |
| Log noise after the fix in `nexus-ergonomics` | the previous `login-shell PATH probe failed to spawn shell=/bin/zsh os error 3` warning is gone |

This is the crash-containment half of W16 observed through the product. The remaining W16 half (100
open/close cycles, handle growth) is still `NOT RUN`.

**Product-level observation, not a passing row:** the bootstrap logs `WARN … terminal session has
not finished starting; the shell may be slow or stuck` about 7 s after a Classic Windows shell
starts, because Stage A has no shell-integration prompt marker to wait for. The session is healthy and
`status=Ready`; the wording is misleading on Windows and should be adjusted when the UI diagnostics
are mapped (§10 of the handbook). Recorded here so it is not mistaken for a failing row.

## Matrix

| ID | Test | Status | Evidence / reason |
|---|---|---|---|
| W01 | Resolver order and normalization | **PASS** | `crates/nexus-session/src/windows/resolver.rs` unit tests (config wins and fails loudly when invalid, cwd precedence, custom args preserved, PATH ignores cwd shadowing) + `crates/nexus-domain/src/shell.rs` identity tests (`pwsh`/`PWSH.EXE`/`powershell.exe`/`cmd.exe` casing and `.exe`). Live: `default_resolver_launches_a_supported_shell_and_executes_a_command` resolved and launched the host's PowerShell 5.1. |
| W01 (PowerShell 7 branch) | `pwsh.exe` trusted-path/PATH discovery and `pwsh --version` classification | **NOT RUN** | No `pwsh.exe` on this host, in `%ProgramFiles%\PowerShell\7` or on `PATH`. The discovery order and runtime classification are covered by unit tests over synthetic paths, but a real PowerShell 7 launch is unverified. |
| W02 | No PowerShell 7 / integration disabled: PowerShell 5.1 and cmd execute commands in Classic | **PASS** | `windows_powershell_51_executes_a_command_in_classic` (`Write-Output ('6*7=' + (6*7))` → `6*7=42`), `classic_windows_shell_executes_a_command_through_conpty` (cmd, `set /a 6*7` → `42`), `default_resolver_launches_a_supported_shell_and_executes_a_command` (no configured shell at all). |
| W03 | Stateful shell: state persists in one tab | **PASS** (cmd) | `windows_shell_keeps_state_within_one_session`: `set NEXUS_STATE_TEST=persisted` then `echo %NEXUS_STATE_TEST%_%%` observes `persisted` on a later line of the same long-lived process. |
| — | Composer submit path (not a handbook row, but the user's actual keystroke path) | **PASS** | `submit_path_delivers_a_command_to_a_classic_windows_shell`: `SessionHandle::submit("set /a 6*7")` — the path the pane's Enter key takes, including the projection acknowledgement and the bracketed-paste/line-clear decision — executes in `cmd.exe` and `42` reaches the terminal model. |
| W03 | Stateful shell: isolation between tabs | **NOT RUN** | No multi-session isolation test in iteration 137. Each session creates its own shell process and its own Job Object, but that is a reading of the code, not a measurement. |
| W04 | Unicode and quoting survive | **PASS** | `unicode_and_quotes_survive_argv_and_the_pty` passes `Привет-ёмкость-🚀-'quoted'-$env:PATH` through argv and the PTY and observes it verbatim. Generated-quoting injection resistance is covered by the `directory_change_command` handling for `Cmd` (Windows file names cannot contain `"`). |
| W05 | Status provenance (B only) | **NOT RUN** | Stage B is not shipped; `CompletionStatusSource` is not implemented. |
| W06 | Profile/prompt conflicts | **NOT RUN** | No PowerShell integration in Stage A. Tests use `-NoProfile` where a clean environment is needed. |
| W07 | Policy/PSReadLine missing/custom args | **PASS** (Classic half) | Custom `shell.args` are preserved verbatim and force `IntegrationPolicy::Disabled` (resolver unit test `custom_args_are_preserved_and_disable_integration`); no policy, profile or registry write exists in the launch path. Enhanced half: **NOT RUN** (Stage B). |
| W08 | Composer submit/input invariant (B only) | **NOT RUN** | Stage B is not shipped. |
| W09 | Multiline draft (B only) | **NOT RUN** | Stage B is not shipped. |
| W10 | Ctrl+C | **NOT RUN** | Not exercised in iteration 137. `SessionHandle::interrupt()` still sends ETX through the serialized writer, unchanged. |
| W11 | Native TUI (alternate screen, arrows, mouse, resize, key routing) | **NOT RUN** | Requires interactive desktop QA with a real TUI application; not executed. |
| W12 | Terminal queries (`CSI 6 n` cursor report) | **PASS** (host answers, no deadlock) | `terminal_host_answers_a_cursor_position_query_without_deadlock`: the fixture emits `CSI 6 n`, the authoritative host writes the report through `Event::PtyWrite` → `writer.send`, the report is observed in the terminal stream, and the pipeline keeps flowing in both directions (the fixture's own 5 s timeout path, footer and exit code 3 are all reached). |
| W12 | Terminal queries: requesting app consumes the reply in raw mode | **NOT RUN** | Measured consequence of `flags = 0`: a non-shell console child stays in cooked, echoing line-input mode, so ConPTY echoes the reply into the stream instead of delivering a readable line to the child. Reading it requires raw console input mode, which a real line editor or full-screen app sets for itself. Not verified with such an app. |
| W12 | DSR `CSI 5 n`, DA, SGR, CR redraw, split UTF-8/OSC | **NOT RUN** | Only the cursor-position request is covered. |
| W13 | Resize, rapid resize, `COORD` bounds, model/backend agreement | **NOT RUN** | The resize worker is unchanged and untested on Windows in this iteration. |
| W14 | Exit/drain ordering: footer preserved, one final state | **PASS** (ordered exit) | `footer_survives_drain_and_the_exact_exit_code_is_reported`: the footer printed immediately before exit survives the drain and the process exit code 7 reaches the session as `SessionEvent::ChildExited(Some(7))`. |
| W14 | Crash and drain-deadline truncation | **NOT RUN** | No injected crash or expired-deadline case. |
| W15 | Close under load (high output, idle, blocked input, tree) | **NOT RUN** | Not executed. |
| W16 | Job lifecycle: descendants die with the session | **PASS** | `force_stop_terminates_the_whole_job_including_descendants`: the fixture starts a grandchild that writes a marker file after 3 s, the test force-stops the session, and the marker is still absent after 6 s — the grandchild was terminated with the job. Also observed through the product: hard-killing the application removed its managed shell (`KILL_ON_JOB_CLOSE`), see the application-level section above. |
| W16 | 100 open/close cycles, nested-job runner, handle growth | **NOT RUN** | Not executed. |
| W17 | Protocol input (malformed/foreign/replayed OSC) | **NOT RUN** | Stage B protocol is not shipped; existing v2 gates are unchanged and untested on Windows. |
| W18 | cwd precedence and validation | **PASS** (precedence) | Resolver unit tests: explicit `shell.initial_cwd` wins and an invalid explicit cwd fails instead of being replaced; workspace cwd is used when config cwd is absent. |
| W18 | UNC/space/percent/Cyrillic paths, Registry provider, remote POSIX path, OSC 7 | **NOT RUN** | Not exercised; Stage A publishes no OSC 7. |
| W19 | Private Windows submit (B policy) | **NOT RUN** | Stage B is not shipped. |
| W20 | DLL sideload: a fake `conpty.dll` is never loaded | **NOT RUN** | The loader policy is verified by reading the patched source (`load_conpty` resolves `kernel32` only; no bare-name `LoadLibrary`), and the prepare script's anchor gate pins the loader text — but no test plants a fake `conpty.dll` and observes that it is not loaded. |
| W21 | Kill return semantics | **PASS** (indirect) | The patched `do_kill`/`WinChildKiller::kill` propagate errors instead of swallowing them, and `force_stop_terminates_the_whole_job_including_descendants` shows a managed kill actually terminating the tree via `TerminateJobObject`. A direct unit test of the success/failure mapping is **NOT RUN**. |
| W22 | Partial startup rollback | **NOT RUN** | Failure injection after each post-spawn stage is not implemented. The code path exists (worker `spawn` errors return `StartWorker` and the job drops with them), but it is unverified. |
| W23 | Packaged app from Explorer, path with spaces/Cyrillic, no dev tooling | **NOT RUN** | No ZIP was built and launched in this iteration. |
| W24 | macOS regression | **NOT RUN** | No macOS host available in this iteration. All Windows behaviour is `#[cfg(windows)]`-gated and the Unix resolver/drop paths are unchanged, but that is inspection, not a run. |
| — | Application-level smoke test (not a handbook row) | **PASS** | `nexus-terminal.exe` launched, resolved and spawned Windows PowerShell 5.1 in `ConPTY`, reached a ready Classic terminal, and died with its shell on a forced kill — see the application-level section above. |
| W25 | Performance/resources (8 idle panes, 100 MiB output, p95 budgets, handle growth) | **NOT RUN** | No measurements taken in this iteration. |

## Summary

- `PASS`: W01, W02, W03 (persistence), W04, W07 (Classic half), W12 (host answer + no deadlock),
  W14 (ordered exit), W16 (descendant termination, test and product), W18 (precedence), W21
  (indirect), plus two non-handbook rows: the composer submit path and the application-level run.
- `FAIL`: none.
- `NOT RUN`: PowerShell 7 discovery, cross-tab isolation, W05/W06/W08/W09/W17/W19 (Stage B),
  W10, W11, W12 (raw-mode consumption and the remaining query types), W13, W14 (crash/truncation),
  W15, W16 (cycles), W18 (URI/provider), W20, W21 (direct mapping test), W22, W23, W24, W25.

Stage A is **not** releasable on this matrix alone: W13, W15, W20, W22, W23 and W25 are Stage A rows
and are still `NOT RUN`. They are the first items of iteration 138.

## Commands used

```bash
just windows-prepare                                  # patch preparation + drift guard
bash scripts/cargo-nexus.sh test --locked -p nexus-domain -p nexus-process -p nexus-session
bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_conpty -- --test-threads=1
bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_pty_fixture
bash scripts/cargo-nexus.sh clippy --locked -p nexus-session -p nexus-domain -p nexus-process --all-targets -- -D warnings
```
