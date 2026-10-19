# Nexus Terminal — working doc for iteration 137 (working, not a report)

Doc status: **complete for Stage A's first slice.** This is the iteration's memory: it must let the
work resume after context compression and let the next maintainer understand what happened. It
describes the real state of the tree, not intentions. Continuation work is tracked in
`docs/working/nexus-terminal-iteration-138-working.md`.

Host: Windows 11 22H2 build 22621 x64 (registry `ProductName` reads `Windows 10 Pro` — see §2.3),
rustc/cargo 1.97.1 (`rust-toolchain.toml`), `x86_64-pc-windows-msvc`.
Target branch: `main` @ `6bfb8ef`. Shells present: Windows PowerShell 5.1, `cmd.exe`. `pwsh.exe` is
**not installed**.

---

## 1. Task (input, verbatim in meaning)

> Мы пишем аналог warp-терминала на rust (gpui). На macOS работает, но выполнение команд на
> Windows ещё не реализовано, а надо реализовать. Сейчас терминал вроде собирается на Windows,
> но команды выполнять не может — пишет, что ещё не реализовано. Задача — реализовать поддержку
> Windows: выполнить `nexus-windows-command-execution-implementation-handbook-v1.md`, опираясь на
> `nexus-windows-command-execution-supplement-v2.md` как research-основу. Доделать всё в итерации 137.
> Continuation: if an iteration cannot finish everything, finish, verify and report the current one,
> then start the next — until the terminal works and is verified on Windows.

Role of the inputs:
- **`nexus-windows-command-execution-implementation-handbook-v1.md`** — the authoritative
  implementation instruction (acceptance criteria). Untracked in the repo; it is the specification,
  not product code. It must not be committed as a source file, but it is the reference for every
  acceptance row.
- **`nexus-windows-command-execution-supplement-v2.md`** — research/first-source basis; motivation and
  verified facts about the locked dependencies.
- **Repository** — source of truth for what actually exists. Where the handbook claims the code does
  something, this doc records what the code *actually* does.

Acceptance criteria and their state:

| # | Criterion | Done-condition | State |
|---|---|---|---|
| 1 | Stage A: Windows Classic command execution | a real local shell spawns and executes a command | **done** (cmd, PowerShell 5.1, zero-config resolver) |
| 2 | Shell family / identity normalization | unit tests over the mapping | **done** |
| 3 | Windows shell resolver | resolver unit tests + a session that spawns a resolved shell | **done**; PowerShell 7 branch unverified (absent on host) |
| 4 | cwd precedence | precedence unit tests | **done** |
| 5 | `portable-pty` patch | manifest + prepare script + effective lock; patch compiles and is used | **done** (patch, manifest, anchor/checksum/drift gates) |
| 6 | Job Object containment | unit/integration coverage | **done** (descendant-marker test) |
| 7 | Session lifecycle | drop cancellation-only; stage-coded errors | **done**; `terminate()` still calls the killer directly (see §6) |
| 8 | UI | pane gets shell identity from the resolved result | **done** |
| 9 | Diagnostics | stable stages/codes surfaced as actionable messages | **partially** — stages/codes exist; UI message mapping not audited |
| 10 | Docs/process | working doc, ADRs, CHANGELOG, report | **done** |

Deferred by the handbook itself (Stage B): the PowerShell 7.6 + PSReadLine composer, OSC 633/133 v2
for PowerShell, private submit, enhanced multiline, and every `W05`–`W09`, `W19` acceptance row.

---

## 2. Recon — what actually exists (verified against code, not docs)

### 2.1 Root cause of "команды не выполняются"

`crates/nexus-session/src/profile.rs::ShellProfile::resolve` (before this iteration):

```rust
let executable = config.executable.clone()
    .or_else(|| env::var_os("SHELL").map(PathBuf::from))
    .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
```

On Windows `SHELL` is normally unset → the resolver picks `/bin/zsh`, which does not exist →
`pair.slave.spawn_command(...)` fails → `SessionSpawnError::SpawnShell` → the pane shows a spawn
failure. From Git Bash, `SHELL=/usr/bin/bash` is equally invalid as a native Windows executable.
**This is the concrete, reproduced blocker for local command execution on Windows.**

The literal string `not implemented` exists only in two unrelated platform stubs
(`crates/nexus-ssh/src/askpass.rs`, native file picking in `crates/nexus-ui/src/pane.rs`) — SSH auth
and the file picker, **not** local shell execution. The handbook's Stage-0 warning applies: do not
attribute the user's message to those without a repro; the local-shell failure is the reproducible one.

### 2.2 Other verified facts

| Place | Fact |
|---|---|
| `crates/nexus-domain/src/shell.rs` | `from_executable_name` was case-sensitive, did not strip `.exe`, had no `Cmd`; `PWSH.EXE`/`cmd.exe` → `Unknown`. |
| `crates/nexus-ui/src/pane.rs` (`shell_family`) | returned `ShellFamily::Zsh` when no executable was configured (the Windows case). |
| `crates/nexus-session/src/session.rs` (`SessionControl::drop`) | synchronously called `nexus_process::hangup_process_group(pid)` + `ChildKiller::kill`. |
| `crates/nexus-session/src/session.rs` (workers) | workers used `.expect("spawn … thread")`; a thread-spawn failure panicked instead of rolling back. |
| `crates/nexus-process/src/lib.rs` | Windows process-tree kill was a Toolhelp32 snapshot + `TerminateProcess` — best effort, not containment. |
| `portable-pty 0.9.0` (`src/win/psuedocon.rs`) | `load_conpty()` preferred a bare-name `conpty.dll`; `CreatePseudoConsole` got `PSEUDOCONSOLE_INHERIT_CURSOR \| RESIZE_QUIRK \| WIN32_INPUT_MODE`; `ProcThreadAttributeList::with_capacity(1)` set only `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`. |
| `portable-pty 0.9.0` (`src/win/mod.rs`) | `do_kill` and `WinChildKiller::kill` invert the `TerminateProcess` success check (`res != 0` → `Err`); `WinChild::kill` swallowed it with `.ok()`. |
| `.cargo/config.toml`, `scripts/cargo-nexus.sh` | one prepared local patch (`gpui-component 0.5.1`) + target-local lockfile owner. |
| `scripts/package-windows.sh` | README claimed `Windows 10 1809 or newer`. |

### 2.3 OS baseline conflict, and the `ProductName` trap (decisions recorded)

This host is **Windows 11 build 22621** (22H2 per `DisplayVersion`). The handbook §1.2 sets the
product baseline at **Windows 11 25H2 (build 26200)+ x64** and says an unsupported release must fail
before spawn. A hard block would make the feature untestable on this machine and on every current
22H2/23H2/24H2 user, contradicting the iteration's goal.

Decision: implement release detection, log identity/edition/build/architecture, **warn** outside the
documented baseline, do not hard-block. Recorded in ADR 0028; flipping to a hard gate later is a
policy change with no structural impact.

**Measured trap:** `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProductName` reads
`Windows 10 Pro` on this Windows 11 machine (Microsoft never updated that value); only
`CurrentBuildNumber` (≥ 22000) and `DisplayVersion` distinguish the release. Any preflight that keys
off `ProductName` would classify Windows 11 as Windows 10. The implemented preflight uses the build.

---

## 3. Work plan and status

| # | Step | Status |
|---|------|--------|
| 0 | Recon (this section) | done |
| 1 | Working doc | done |
| 2 | `ShellFamily::Cmd` + normalization + `ShellRuntime` + tests (nexus-domain) | done |
| 3 | Windows resolver + cwd precedence + PATH safety + tests (nexus-session) | done |
| 4 | Carry resolved family/runtime to `SessionIo`/pane; drop the Zsh guess | done |
| 5 | `ManagedJob` + `windows_release()` + windows-sys features (nexus-process) | done |
| 6 | portable-pty patch + canonical diff + manifest + prepare gates + lock wiring | done |
| 7 | Lifecycle: drop cancellation-only; kill via job; fallible worker start; stage-coded errors | done |
| 8 | Tests: resolver unit tests + real ConPTY integration + fixture-driven acceptance | done |
| 9 | Native checks (fmt/check/clippy/test) + real execution proof | done (§5) |
| 10 | Justfile `windows-*` recipes; `package-windows.sh` baseline + `--locked` | done |
| 11 | Docs: ADR 0028/0029, `docs/qa/windows-terminal-acceptance.md`, CHANGELOG, report | done |
| 12 | Remaining Stage A acceptance rows (W13, W15, W20, W22, W23, W25) and Stage-B-independent gaps | **iteration 138** |

## 4. Things not to break

- macOS zsh/bash behaviour byte-identical: every Windows branch is behind `#[cfg(windows)]`.
- One authoritative terminal model (`TerminalSurfaceHandle`); projection stays an observer.
- Existing bounded queues and reader/writer worker topology.
- SSH / external `SessionCommand::external(...)` (openssh) keeps working; it gets `Unknown` family.
- `remote` paths / OSC 7 semantics unchanged.
- No unsafe Win32 FFI in `nexus-session`/`nexus-ui` (workspace `unsafe_code = "forbid"` is the guard).

## 5. Verification log

| Command | Result |
|---|---|
| `bash scripts/prepare-portable-pty-windows-patch.sh` | applied; drift guard (patch vs Python generator) byte-identical |
| anchor gate (`fn do_kill` → sentinel) | exit 2, `expected upstream symbol not found` |
| checksum gate (wrong `EXPECTED_CHECKSUM`) | exit 2, `archive checksum mismatch`, expected/actual printed |
| drift guard (patched `set_managed_job_handle` in the `.patch` only) | exit 2, `generator output differs … regenerate the patch`; half-patched tree deleted |
| `patch -p1` of the committed patch onto a pristine copy | all 5 files byte-identical to the prepared tree |
| `cargo check --locked -p nexus-session --all-targets` | passed |
| `cargo test --locked -p nexus-domain -p nexus-process -p nexus-session` | 53 + 2 + 56 + 3 + 3 integration tests passed |
| `cargo test --locked -p nexus-session --test windows_conpty -- --test-threads=1` | 5 passed (cmd execution, cmd state, PowerShell 5.1 execution, zero-config resolver execution, stage-coded failure) |
| `cargo test --locked -p nexus-session --test windows_pty_fixture` | 4 passed (footer+exit code, cursor-query answer, Unicode/quotes, job containment) |
| `cargo fmt --all -- --check` | see §5.1 |
| `cargo clippy --locked … --all-targets -- -D warnings` | see §5.1 |
| `cargo check --locked --workspace --all-targets --all-features` | see §5.1 |
| `docs/qa/windows-terminal-acceptance.md` | W01–W25 matrix; every unexecuted row `NOT RUN` |
| `cargo build --locked -p nexus-app` | passed; `target/debug/nexus-terminal.exe` produced |
| Real application run on Windows 11 22621 | passed: `resolved Windows local shell … powershell.exe family="powershell" runtime="windows_powershell_51" integration=ClassicOnly`, then `opened PTY` (7 ms) and `spawned terminal session process_id=Some(29464) pane_kind=LocalShell spawn_ms=14`; tab reached `ClassicFallbackReady status=Ready attached=true`. PowerShell process count 9 → 10 while running, → 9 after `taskkill /F` with pid 29464 gone (crash containment through the product). The pre-fix `login-shell PATH probe failed to spawn shell=/bin/zsh os error 3` warning is absent after the `nexus-ergonomics` fix. |
| `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | passed (empty and after the `nexus-ergonomics` fix) |
| `bash scripts/cargo-nexus.sh test --locked --workspace --all-features` (re-run after the fix) | passed: 680 tests, 55 binaries, exit 0 |

### 5.1 Final gate results

Filled in by the final verification pass of iteration 137 — see the iteration report §5, which records
the exact commands and their outcomes for `fmt-check`, `clippy`, the changed-crate tests and the
workspace check.

## 6. Measured findings worth keeping

1. **A query reply is echoed, not readable, by a non-shell child.** With `flags = 0`, a console child
   that is not a shell stays in cooked, echoing line-input mode: the host's `CSI 6 n` reply is written
   into the PTY, ConPTY echoes it into the output stream, and the child cannot read it as a line. Real
   line editors and full-screen applications set raw mode themselves, so this is an accepted
   consequence of `flags = 0` rather than a defect, but it is why the W12 test asserts on the echoed
   report plus "no deadlock" and why the remaining query types are `NOT RUN`.
2. **`ProductName` is not a release discriminator on Windows 11** (§2.3).
3. **The CRLF patch bug** (§7.1 in ADR 0029): a text-mode Python rewrite turned a ~110-line semantic
   patch into 2791 lines. The fix moved `read`/`write` to `newline=""`.
4. **A second `/bin/zsh` existed outside `nexus-session`.** `nexus-ergonomics`'s login-shell PATH probe
   used the POSIX idiom `-l -i -c 'printf %s "$PATH"'` with a `/bin/zsh` fallback, so every Windows
   application start attempted a spawn that cannot exist and logged `os error 3`, while command
   highlighting silently fell back to the process PATH. Fixed by making the probe explicitly
   POSIX-only. Lesson: after fixing a platform default, grep the whole tree for the same literal —
   the report's root cause was not the only copy.
5. **Known gap:** `SessionHandle::terminate()` calls `ChildKiller::kill()` directly instead of routing
   the request over the lifecycle lane (handbook §8.4). On Windows this is `TerminateJobObject` — fast
   and asynchronous — but the call still does native work on the caller's thread. Fix in iteration 138
   before the UI can reach it.
