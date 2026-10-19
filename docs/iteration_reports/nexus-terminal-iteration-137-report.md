# Nexus Terminal — iteration 137 report

Status: **PARTIAL** — local Windows shells now launch, execute commands and stay contained, and that
is proven by tests that run a real shell through a real `ConPTY` on this machine. What is *not*
finished are six Stage-A acceptance rows from the handbook's W01–W25 matrix (resize, close-under-load,
DLL-sideload, rollback, packaged app, performance/resources) and the whole of Stage B, which the
handbook itself defers to a separate gate. Every unexecuted row is recorded as `NOT RUN` in
`docs/qa/windows-terminal-acceptance.md`; none is reported as passing.

Working document: `docs/working/nexus-terminal-iteration-137-working.md`.
Decision records: ADR 0028 (Windows managed PTY lifecycle), ADR 0029 (the `portable-pty` patch).
Continuation: `docs/working/nexus-terminal-iteration-138-working.md`.

---

## 1. Baseline and the role of the input material

- **Source of truth:** the working tree at HEAD `6bfb8ef`, branch `main`, on Windows 11 22H2 build
  22621 x64 (rustc 1.97.1, MSVC). Only code, `docs/`, `patches/`, `scripts/`, `Justfile`,
  `CHANGELOG.md` and `.cargo/config.toml` were touched.
- **`nexus-windows-command-execution-implementation-handbook-v1.md`** — the specification. It stays
  untracked: it is an instruction document, not a product file. Every acceptance claim below maps to
  one of its sections or W-rows.
- **`nexus-windows-command-execution-supplement-v2.md`** — research basis for the locked dependencies.
  Its claims were re-checked against the actual crate sources (see §2); where it and the source
  disagreed, the source won.
- **Repository** — where the defect actually lived.

## 2. Root cause of "команды не выполняются на Windows"

`crates/nexus-session/src/profile.rs` resolved the local shell as
`config.executable → $SHELL → "/bin/zsh"`. Windows normally has no `SHELL`, so every local tab tried
to spawn a POSIX shell that does not exist, `spawn_command` failed and the pane reported a spawn
failure — the reproducible blocker. (From Git Bash, `SHELL=/usr/bin/bash` is equally invalid.) The
literal "not implemented" strings in the tree belong to SSH askpass and the native file picker and
have nothing to do with local shell execution; the handbook's Stage-0 warning about misattribution
applies, and the user's report matches the shell-resolution failure, not those stubs.

A second, independent defect in the locked PTY crate was found while reading its source:
`portable-pty 0.9.0` prefers a bare-name `conpty.dll` (DLL-sideloading surface), passes undocumented
ConPTY flags, cannot attach a Job Object atomically, and **inverts** the `TerminateProcess` result in
both `do_kill` and `WinChildKiller::kill`, so a successful kill was reported as an error and a failed
one was swallowed as success by `WinChild::kill`.

## 3. What was done, by task item

1. **Stage A command execution (done).** A real local Windows shell opens in `ConPTY`, executes
   commands and keeps state across lines. Proven for `cmd.exe`, for Windows PowerShell 5.1 and for
   the zero-configuration resolver path (no `shell.executable` configured anywhere).
2. **Shell identity normalization (done).** `ShellFamily::Cmd` added; basename matching is ASCII
   case-insensitive; one optional `.exe` is ignored for identity only; `pwsh`/`powershell`/`cmd` in
   any casing map correctly; `ShellRuntime` (`PowerShellCore`/`WindowsPowerShell51`/`Cmd`/`Other`)
   describes the runtime. Unknown Windows executables stay `Unknown` and never get POSIX quoting or
   generated POSIX commands.
3. **Windows resolver (done).** A configured `shell.executable` wins and fails loudly
   (`ResolveError::ExplicitShellUnresolved`) instead of silently launching something else; a bare name
   is resolved through a controlled `PATH` lookup that ignores empty entries *and* the process
   directory, so a project-local `pwsh.exe` cannot shadow a trusted shell. Default order: trusted
   `pwsh.exe` install paths → validated `PATH` `pwsh.exe` → Windows PowerShell 5.1 →
   `%SystemRoot%\System32\cmd.exe` → fail. `/bin/zsh` no longer exists as a Windows fallback.
4. **cwd precedence (done).** explicit config → workspace cwd → `NEXUS_INITIAL_CWD` → home → process
   cwd; an explicitly configured but invalid cwd fails instead of being replaced.
5. **`portable-pty` patch (done).** Canonical diff `patches/portable-pty-0.9.0-nexus-windows.patch`
   (revision `nexus-1`, 321 lines, 5 files) + `patches/portable-pty-0.9.0-manifest.md`; applied with
   POSIX `patch -p1` to a copy of the pristine locked source. Inbox `kernel32` ConPTY loader only
   (no bare-name DLL load), `flags = 0`, `PROC_THREAD_ATTRIBUTE_JOB_LIST` attachment inside
   `CreateProcessW`, corrected kill result handling with `TerminateJobObject` for managed kills. The
   prepare script gates on version + archive checksum + license + individual upstream anchor symbols,
   and verifies on every rebuild that the Python generator reproduces the patch byte-for-byte.
6. **Job Object containment (done).** `nexus_process::ManagedJob` (`KILL_ON_JOB_CLOSE`, single owned
   handle, `terminate`, `as_raw_handle`) is created before the shell can run and kept alive in
   `SessionControl`. A failure to create or attach it fails the launch with
   `ProcessContainmentUnavailable` — there is no uncontained fallback.
7. **Session lifecycle (done, one gap).** `SessionControl::drop` now only requests cancellation; every
   post-spawn worker is started fallibly and converted into `SessionSpawnError::StartWorker { worker }`
   so a failure terminates the job and no half-built session escapes. `SessionSpawnError` exposes
   stable `stage()`/`code()` values. Not done: `SessionHandle::terminate()` still calls the killer
   directly instead of routing over the lifecycle lane (handbook §8.4).
8. **UI (done).** `SessionIo` carries `shell_family`/`shell_runtime`; the pane reads the resolved
   identity and no longer guesses Zsh for a Windows local session (the pre-attach default is
   PowerShell on Windows, Zsh elsewhere); `cmd` gets `cd /d` instead of a POSIX `cd`.
9. **Diagnostics (partially done).** Stable stage names and `NEXUS-WIN-*` codes exist for
   `ResolveShell`, `OpenPty`, `SpawnShell`, `CloneReader`, `TakeWriter`, `ProcessContainmentUnavailable`
   and `StartWorker`, and the release identity (build/edition/architecture, read from the registry) is
   available for logging. Not done: mapping those codes to user-facing pane messages (§10) and the
   full §12.2 structured-field list.
10. **Docs and process (done).** ADR 0028/0029, the W01–W25 acceptance matrix, the updated packing
    README baseline, the `windows-*` Justfile recipes, CHANGELOG, this report, and the next
    iteration's working document.

## 4. Changed and new files

| Path | What changed and why |
|---|---|
| `crates/nexus-domain/src/shell.rs` | `ShellFamily::Cmd`; case-insensitive/`.exe`-tolerant identity; `ShellRuntime`; `is_posix`/`is_windows`; identity unit tests |
| `crates/nexus-session/src/profile.rs` | Resolves local shells through the platform resolver; carries `shell_family`/`shell_runtime`; never overwrites an explicit cwd; POSIX bootstrap is POSIX-only |
| `crates/nexus-session/src/windows/mod.rs`, `windows/resolver.rs` *(new)* | Windows discovery order, controlled `PATH` lookup, cwd precedence, default arguments, integration policy, resolver unit tests |
| `crates/nexus-session/src/session.rs` | Stage-coded `SessionSpawnError` with `stage()`/`code()`; job creation/attachment before spawn; fallible worker start; drop is cancellation-only; `SessionIo` carries shell identity |
| `crates/nexus-process/src/lib.rs` | `ManagedJob` (job FFI, `KILL_ON_JOB_CLOSE`, `TerminateJobObject`) and `windows_release()` registry identity + unit tests |
| `crates/nexus-ui/src/pane.rs` | Reads the resolved shell family; Windows pre-attach default; `cd /d` for `Cmd` |
| `crates/nexus-ergonomics/src/lib.rs` | Exhaustive `Cmd` arms extended; **and** the login-shell PATH probe is now POSIX-only, removing a second `/bin/zsh` spawn attempt that failed on every Windows start (`os error 3`) |
| `crates/nexus-intelligence/src/path.rs`, `crates/nexus-local-intent/src/render.rs` | Exhaustive `Cmd` arms extended: `Cmd` gets no POSIX quoter and no POSIX builtin catalog |
| `crates/nexus-session/src/bin/nexus-pty-fixture.rs` *(new)* | Deterministic acceptance fixture (echo/exit-code/stream/query/descendant-tree modes) |
| `crates/nexus-session/tests/windows_conpty.rs` *(new)* | Real-shell `ConPTY` tests: cmd execution, cmd state, PowerShell 5.1 execution, zero-config execution, stage-coded failure |
| `crates/nexus-session/tests/windows_pty_fixture.rs` *(new)* | Footer + exact exit code, cursor-query answer without deadlock, Unicode/metacharacters, job containment |
| `patches/portable-pty-0.9.0-nexus-windows.patch`, `patches/portable-pty-0.9.0-manifest.md` *(new)* | Canonical patch and its manifest (identity, scope, anchors, gates, rebase, removal) |
| `scripts/prepare-portable-pty-windows-patch.sh`, `scripts/patch-portable-pty-windows.py` *(new)* | Materialize + apply the patch; gates; the generator and the newline-preservation fix |
| `scripts/cargo-nexus.sh`, `.cargo/config.toml`, `Cargo.toml` | One generated config with both patches, one effective lockfile, fingerprint-guarded normalization, `windows-sys` features for job objects/registry/security |
| `Justfile`, `scripts/package-windows.sh` | `windows-*` recipes; `--locked` on check/test/clippy/release; packaging README baseline corrected |
| `docs/adr/0028-…`, `docs/adr/0029-…`, `docs/qa/windows-terminal-acceptance.md`, `CHANGELOG.md`, `docs/working/nexus-terminal-iteration-137-working.md`, `docs/working/nexus-terminal-iteration-138-working.md` | Decisions, acceptance matrix, changelog, working docs |

## 5. Important decisions (ADR links)

- **ADR 0028** — one `KILL_ON_JOB_CLOSE` job per session attached at `CreateProcessW` time; no
  uncontained fallback; `SessionControl::drop` performs no native teardown; post-spawn worker failures
  roll the session back; the release preflight warns and logs instead of hard-blocking (the baseline is
  25H2/26200 but this machine is 22621 and ConPTY exists since 10 1809).
- **ADR 0029** — patch exactly `portable-pty 0.9.0` by version + archive checksum, keep the registry
  cache read-only, commit the unified diff as the canonical artifact with a manifest, treat the Python
  script as the generator and prove the two agree, keep the safe-loader/`flags = 0`/atomic-job/kill-fix
  scope, and never auto-track upstream.
- **Measured defect fixed during the iteration:** the generator read and wrote sources in Python text
  mode, so on Windows it rewrote every line as CRLF and inflated a ~110-line semantic patch into a
  2791-line whole-file rewrite that no other host could apply. With `newline=""` the patch is 321 lines
  and reproduces the prepared tree byte-for-byte (verified with `patch -p1` onto a pristine copy).

## 6. Checks

| Command | Result |
|---|---|
| `bash scripts/prepare-portable-pty-windows-patch.sh`, re-run and after a forced rebuild | passed |
| Anchor gate (bogus symbol), checksum gate (wrong expected checksum), drift guard (mutated `.patch`) | all three failed loudly with exit 2 and the expected message; the mutated run also deleted the half-patched tree |
| `bash scripts/cargo-nexus.sh check --locked -p nexus-session --all-targets` | passed |
| `bash scripts/cargo-nexus.sh test --locked -p nexus-domain -p nexus-process -p nexus-session` | passed: domain 53, process 2, session 56, `windows_conpty` 6, `windows_pty_fixture` 4 |
| `bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_conpty -- --test-threads=1` | passed (6/6) |
| `bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_pty_fixture` | passed (4/4) |
| `cargo fmt --all -- --check` | passed (after `cargo fmt --all`) |
| `bash scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed |
| `bash scripts/cargo-nexus.sh check --locked --workspace --all-targets --all-features` | passed |
| `bash scripts/cargo-nexus.sh test --locked --workspace --all-features` | passed: 681 tests, 55 binaries, exit 0, no failures |
| `bash scripts/cargo-nexus.sh build --locked -p nexus-app` | passed (links `nexus-terminal.exe`) |
| Real application run on Windows 11 22621 (see §7.2) | passed: resolved + spawned Windows PowerShell 5.1 in `ConPTY`, reached a ready Classic terminal, and lost its shell when the application was force-killed |
| Handbook W01–W25 matrix | `docs/qa/windows-terminal-acceptance.md`: 10 rows/sub-rows `PASS`, 0 `FAIL`, the rest `NOT RUN` with reasons, plus an application-level run recorded separately |

### 6.1 Workspace test run and pre-existing issues

`bash scripts/cargo-nexus.sh test --locked --workspace --all-features` **passed**: 681 tests across
55 test binaries, exit code 0, no failures and no panics.

Two pre-existing conditions are **not** caused by this iteration and are listed separately:

- `warning: the following packages contain code that will be rejected by a future version of Rust:
  proc-macro-error2 v2.0.1` — a transitive build dependency of a proc-macro crate, present before
  this iteration and untouched by it.
- Any `nexus-ui`/`nexus-app` test that requires a desktop session is environment-dependent; such a
  failure, if it appears, is not attributable to the Windows shell changes.

Nothing in the changed-crate runs was skipped, weakened or suppressed: no `#[ignore]`, no lint
`allow`, and no assertion loosened to make a check pass. The one test whose *expectation* had to change
is W12, and it changed because the measurement disproved the original assumption (see §7.3), not
because it was failing for the implementation.

## 7. What the tests actually prove (and the two measurements worth keeping)

### 7.1 Proven on this machine

- `cmd.exe` executes `set /a 6*7` through `ConPTY` and prints `42`; a variable set on one line is still
  set on the next line of the same session.
- Windows PowerShell 5.1 executes `Write-Output ('6*7=' + (6*7))` and prints `6*7=42`.
- With **no** `shell.executable` configured at all — the path a real user hits — the resolver launches
  a supported Windows shell, `SessionIo` reports it as a Windows family, and a command executed in it
  produces the expected output.
- An explicitly configured but non-existent shell fails at stage `ResolveShell` with code
  `NEXUS-WIN-RESOLVE-SHELL`, and never silently falls back to another shell.
- A footer printed immediately before exit survives the drain, and the process exit code (7) reaches
  the session as the real exit code.
- Force-stopping a session kills a descendant grandchild: the grandchild would write a marker file
  after three seconds, and the file is still absent six seconds after the force-stop — the descendant
  was contained by the Job Object.
- Cyrillic, emoji and shell metacharacters pass through argv, the PTY and the terminal model verbatim.
- The composer's submit path — `SessionHandle::submit`, which is what the pane's Enter key calls, ack
  from the projection worker, bracketed-paste/line-clear decision included — delivers a command to a
  Classic `cmd.exe` session and its output reaches the terminal model. This is the last link between a
  keystroke and a shell, so it is tested rather than inferred from the macOS behaviour.

### 7.2 Observed through the product, not only through tests

Launching the built application is the interface the user actually uses, so it was run on this
machine after the tests passed:

- `resolved Windows local shell shell=C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe family="powershell" runtime="windows_powershell_51" integration=ClassicOnly` — the resolver did its job inside the real app.
- `opened PTY` (7 ms) then `spawned terminal session process_id=Some(29464) pane_kind=LocalShell spawn_ms=14` — a real shell in a real `ConPTY`.
- The tab reached `ClassicFallbackReady … status=Ready attached=true first_snapshot=true`: a usable Classic terminal instead of the previous spawn failure.
- PowerShell process count went 9 → 10 while the app ran (exactly one managed shell), and back to 9 with pid 29464 gone after `taskkill /IM nexus-terminal.exe /F` — crash containment observed end-to-end.
- The run is also what exposed the second `/bin/zsh` defect in `nexus-ergonomics` (a failed spawn logged on every start); the fix removed the warning, verified by re-running the app.

One product-level wording issue was recorded rather than silently tolerated: the bootstrap warns
"terminal session has not finished starting; the shell may be slow or stuck" about 7 s after a
Classic Windows shell starts, because Stage A has no integration prompt marker to wait for. The
session is healthy; the message is misleading on Windows and belongs to the §10 diagnostics work of
the next iteration. It is not counted as a passing acceptance row.

### 7.3 Measurements that changed a design assumption

1. **A `CSI 6 n` reply is answerable but not readable by a non-shell child.** The host writes the
   report through the authoritative writer (`Event::PtyWrite` → `writer.send`) and it reaches the PTY;
   with `flags = 0` the child console sits in cooked, echoing line-input mode, so `ConPTY` echoes the
   report into the stream instead of delivering a readable line. The test therefore asserts on the
   echoed report plus "the pipeline kept flowing in both directions" (the fixture's own timeout path,
   footer and exit code 3 all arrive), and the "requesting app consumes the reply in raw mode" half of
   W12 is `NOT RUN`. This is a documented consequence of `flags = 0`, which the handbook mandates.
2. **`ProductName` cannot discriminate Windows 11 from Windows 10.** `HKLM\SOFTWARE\Microsoft\Windows
   NT\CurrentVersion\ProductName` reads `Windows 10 Pro` on this Windows 11 22H2 machine; only
   `CurrentBuildNumber` (≥ 22000) and `DisplayVersion` distinguish the release. The preflight reads the
   build number, which is why it is correct; a `ProductName`-based check would have mis-classified the
   host.

## 8. Commands for build, run and manual verification

```bash
# Build and gates
just windows-prepare                 # materialize both local patches, gates included
just windows-check
just windows-test
just windows-clippy
just windows-release-build
just package-windows                 # portable ZIP; README states the tested baseline

# Automated proof that a real Windows shell executes commands
bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_conpty -- --test-threads=1
bash scripts/cargo-nexus.sh test --locked -p nexus-session --test windows_pty_fixture

# Run the application
just release && ./target/release/nexus-terminal.exe      # or: just run (debug)
```

Manual verification (to be executed and recorded before Stage A is declared complete):

1. Launch the app on Windows; open a new tab. Expected: a working prompt in Windows PowerShell 5.1
   (`pwsh` is absent on this host) instead of the previous spawn failure. Probe: `Get-Location`,
   `Write-Output hello`, then a state check — `$x = 5` on one line and `$x` on the next must print 5.
2. Set `shell.executable` to a `pwsh.exe` path on a machine that has PowerShell 7 and repeat step 1
   with `Write-Output ('6*7=' + (6*7))`.
3. Containment: run a long foreground command (`ping -n 120 127.0.0.1`), then close the tab. In Task
   Manager, no `PING.EXE` may remain and no `ping` descendant may appear after closing.
4. Crash containment: with a long-running command in a tab, kill `nexus-terminal.exe` from Task
   Manager. No managed shell or descendant may survive (`KILL_ON_JOB_CLOSE`).
5. Restart/remount: open and close ten tabs in a row and confirm each new tab starts a working shell
   and that no growing pile of `powershell.exe`/`cmd.exe` remains.
6. Unicode: paste `Привет-ёмкость-🚀-'quoted'` into a PowerShell tab and confirm it echoes and executes
   unchanged.
7. Resize: drag the window, maximise, and enter/leave alternate screen in a full-screen TUI (`vim`,
   `fzf`); the grid must not overflow or disagree with the backend.

## 9. Not done, and limitations

| Item | Reason |
|---|---|
| Stage B (PowerShell 7.6 + PSReadLine composer, OSC 633/133 v2 for PowerShell, private submit, enhanced multiline, `CompletionStatusSource`) | Deferred by the handbook itself behind a compatibility gate; not attempted. `docs/compatibility/windows-powershell.json` is therefore not created, which is exactly the condition that keeps B disabled. |
| W13 resize, W15 close-under-load, W16 100 open/close cycles, W22 startup rollback, W23 packaged app from Explorer, W25 performance/handle budgets | Stage A rows that need new tests runs; not executed in this iteration. |
| W20 DLL-sideload test | The loader policy is enforced and pinned by the patch anchors, but no test yet plants a fake `conpty.dll` and observes that it is not loaded. |
| W11 native TUI, W24 macOS regression | Need an interactive desktop session and a macOS host respectively. Not run; reported as `NOT RUN`, never as passing. |
| PowerShell 7 discovery (`pwsh.exe` trusted paths, `pwsh --version` classification) | `pwsh` is not installed on this host. Unit tests cover the ordering logic; the live branch is unverified. |
| `SessionHandle::terminate()` routing over the lifecycle lane | Known gap: it calls `ChildKiller::kill()` on the caller's thread. On Windows that is `TerminateJobObject` (fast, asynchronous), but handbook §8.4 wants the request to go through the supervisor lane before the UI can call it. |
| §12.2 structured log fields, §10 actionable UI messages for each stage code, §16 Windows CI job | Not implemented this iteration; the stage codes exist but are not yet mapped to user-facing text, and CI still has a single macOS, manual-only workflow. |
| Handbook §15.2 signing/provenance, §17 upstream contribution | Out of scope for this iteration and not claimed. |

## 10. What matters for the next iteration (138)

Ordered by risk, cheapest first:

1. **Move `terminate()` onto the lifecycle lane** (handbook §8.4) — small, and it removes the only
   remaining native call reachable from the UI thread.
2. **W20 DLL-sideload test** — plant a `conpty.dll` in the session cwd and assert the process still
   resolves ConPTY from `kernel32`. Cheap and closes a security-shaped row.
3. **W13 resize and W22 rollback tests** — resize bounds (`COORD` clamping, model/backend agreement)
   and injected worker-start failures; the code paths exist, they need proving.
4. **W14 crash/drain-deadline truncation** and **W15 close-under-load** using the existing fixture.
5. **W23 packaged app**: build the ZIP and launch it from a path with spaces and Cyrillic, with no
   repository cwd and no developer tooling on `PATH`.
6. **W16 cycles and W25 budgets**: 100 open/close cycles with handle/thread counts, 8 idle panes,
   100 MiB output and the p95 budgets — needs instrumentation that already exists (`channel_gauges`,
   session performance samples).
7. **Windows CI** (handbook §16) running the `windows-*` recipes, with the interactive-desktop rows
   explicitly excluded and marked as manual.
8. Then `docs/iteration_reports/windows-command-execution-v1-report.md` (handbook §20) can be written
   honestly, once every Stage-A row is `PASS` or has a recorded, justified `NOT RUN`.
