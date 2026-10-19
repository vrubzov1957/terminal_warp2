# Nexus Terminal — Windows Command Execution Implementation Handbook v1

**Дата:** 17 октября 2026 года  
**Статус:** implementation constitution; вступает в силу после утверждения владельцем проекта  
**Основание:** `nexus.zip` + `nexus-windows-command-execution-supplement-v2.md`  
**Целевая команда:** два Rust-разработчика и частичное участие QA  
**Цель:** выпустить поддерживаемый Windows Classic Terminal, не переписывая существующий terminal engine; после этого отдельно включить проверенную PowerShell shell integration.

---

## 0. Как применять этот документ

Это не обзор вариантов. Решения ниже обязательны для первой реализации. Следующая LLM или maintainer должна выполнять их, а не заново выбирать архитектуру. Изменение защищённого правила требует ADR в `docs/adr/` с причиной, альтернативами, миграцией, тестами и влиянием на macOS.

Приоритет источников:

1. Этот handbook — точная инструкция реализации и критерии приёмки.
2. `nexus-windows-command-execution-supplement-v2.md` — исследовательская основа и ссылки на первичные источники.
3. Исходный код текущего архива — источник фактов о существующем поведении.
4. Внешняя документация — только для проверки системных контрактов, версий и API; она не отменяет решения этого handbook без ADR.

Если в исходниках обнаружится расхождение с описанием, не маскировать его локальным обходом: сначала зафиксировать точный путь, добавить regression test, затем привести код к контракту ниже.

## 1. Краткое решение и границы MVP

### 1.1. Выпускать двумя последовательными этапами

**Этап A — Windows Classic Terminal. Это обязательный первый продуктовый результат.**

- Настоящая локальная интерактивная shell-сессия через системный ConPTY.
- Долгоживущий процесс shell на вкладку; `cd`, environment, функции, aliases, pipeline, REPL, native CLI и TUI сохраняют обычную shell-семантику.
- Поддерживаемые classic shells: PowerShell 7.x, Windows PowerShell 5.1, `cmd.exe`. Только PowerShell 7.6 LTS может быть кандидатом на этап B.
- Unicode, потоковый ввод/вывод, CR redraw, SGR, alternate screen, resize, terminal query replies, Ctrl+C и управляемое закрытие process tree.
- Работа не зависит от Nexus shell integration, PSReadLine, Python, Git Bash, WSL, Cactus или Needle.
- Любая ошибка launch/containment должна показываться с точным stage/error code. Не запускать shell без process containment в качестве тихого fallback.

**Этап B — ограниченный Warp-подобный composer для PowerShell.**

- Только PowerShell 7.6 LTS + PSReadLine 2.4.5, только после реального Windows runtime spike.
- Протокол Nexus OSC 633 + OSC 133, protocol version `2`, capabilities и подтверждённый clean prompt.
- Однострочный composer; один submit — одна команда — один semantic block; cwd, duration и нормализованный pipeline status `0/1`.
- При несовместимости hooks, PSReadLine, profile, policy или input state shell остаётся живым в Classic mode. Автоматического replay команды нет.
- B не блокирует релиз A. Если clean-input invariant не доказан на Windows, B остаётся выключенным; нельзя объявлять его готовым только по результату `cargo test`.

### 1.2. Платформенная политика

- Product baseline: **Windows 11 25H2 x64 (build 26200) или более поздний проверенный общий GA-выпуск**.
- Windows 11 26H2 входит после smoke test на целевой release machine.
- Windows 11 26H1 не включать автоматически только из-за более высокого номера build: у выпуска отдельная область поставки; добавить после проверки целевого hardware.
- Windows 10, Windows Server, ARM64 и неподдерживаемые/preview выпуски Windows не входят в MVP.
- Проверять release identity/edition и архитектуру, а не только сравнивать число build. При неподдерживаемой системе показывать `UnsupportedWindowsRelease` до запуска shell.
- Это продуктовая граница поддержки, а не утверждение, что сам ConPTY API технически требует Windows 11 25H2.

### 1.3. Выбранные технологии

| Область | Обязательное решение | Почему |
|---|---|---|
| Язык/UI | Rust + GPUI остаются | Уже существуют и работают на macOS |
| PTY | `portable-pty 0.9.0` с узким проверяемым local patch | Минимальный объём native Windows кода |
| Windows terminal transport | Inbox ConPTY API из `kernel32.dll`, `flags = 0` | Без второго набора DLL и без небезопасного DLL search |
| Terminal model/parser | Один `TerminalSurfaceHandle` на `alacritty_terminal` | Нет конкурирующих terminal grids/parsers |
| Semantic blocks | Существующий `ProjectionEngine` остаётся наблюдателем | Semantic state не должен становиться вторым VT renderer |
| Concurrency | Blocking reader/writer workers + bounded `flume` queues | Уже используется и диагностируется; Tokio/IOCP не нужны для MVP |
| Process tree | Один Windows Job Object на terminal session | Привязка дерева при создании shell, а не гоняющийся за PID snapshot |
| Shell state | Долгоживущий shell process | Сохраняются cwd, env, aliases, functions, REPL и TUI |
| Shell integration | Session-local temp script; не менять user profiles | Нет постоянной модификации пользовательского shell |
| Updates | Ручная portable ZIP установка | Минимум release/security complexity |

Не использовать `std::process::Command` для каждого Enter, PowerShell runspace host, отдельный batch runner, второй VT parser, собственный async reactor, собственный ConPTY backend или bundled `conpty.dll`/`OpenConsole.exe` в MVP.

## 2. Что обнаружено в исходном архиве

Проверенный архив `nexus.zip`: SHA-256 `9c3c9f04df3159ba181e3a96ba4a1be78fd7c063ec849b1d0b43c3672918c618`; ZIP comment содержит `968c62b1aabc4150de4e8c5fb3f99c0b6952e0eb` (не считать его независимо подтверждённым git HEAD).

- Workspace: Rust edition 2024, `rust-version = 1.97.1`, pinned toolchain в `rust-toolchain.toml`.
- `portable-pty` закреплён на `0.9.0`, checksum из `Cargo.lock`: `b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e`.
- `crates/nexus-session/src/session.rs` уже содержит `SessionManager::spawn_resolved`, reader/writer/model/projection/resize/wait workers, bounded `flume` queues, terminal wakeup coalescing и channel watchdog.
- `crates/nexus-session/src/terminal_surface.rs` уже владеет единственной live terminal model; `Event::PtyWrite` направляет terminal-generated replies через существующий PTY writer. Есть тест DSR `CSI 5 n`; нужен отдельный `CSI 6 n` regression test.
- `SessionControl::drop` сейчас синхронно вызывает Windows process-tree kill и `ChildKiller::kill`; этот путь несовместим с lifecycle supervisor и должен быть удалён для managed terminal sessions.
- `ShellProfile::resolve` сейчас использует `$SHELL`, затем `/bin/zsh`; на Windows это неверный resolver.
- `ShellFamily::from_executable_name` чувствителен к регистру, не удаляет `.exe` и не знает `cmd.exe`; `ShellFamily::Cmd` нужно добавить.
- `Pane::shell_family()` угадывает Zsh, когда executable отсутствует. После изменения UI обязан получать shell identity из одного resolved result.
- `crates/nexus-process/src/lib.rs` использует Toolhelp snapshot + `TerminateProcess` для дерева процессов. Для управляемых PTY-сессий это больше не основной механизм.
- В `crates/nexus-ssh/src/askpass.rs` есть явная заглушка `native askpass broker is not implemented on this platform`; это SSH authentication, а не доказательство отсутствия локального ConPTY spawn. Также есть заглушка native file picker и сообщения об optional Cactus runtime. Нельзя приписывать пользовательскую ошибку локальному shell path без этапа 0.
- `scripts/cargo-nexus.sh` готовит local patch только для `gpui-component 0.5.1`; он должен готовить и `portable-pty 0.9.0` и формировать единый effective lockfile.
- `.github/workflows/ci.yml` запускается только вручную, использует macOS runner и вызывает Cargo напрямую; Windows runtime job отсутствует.
- `scripts/package-windows.sh` уже существует и формирует portable ZIP, но README внутри архива заявляет устаревший Windows 10 1809 baseline.
- `docs/iteration_reports/nexus-terminal-iteration-136-report.md` помечен `PARTIAL`; он описывает bootstrap temp-directory lifetime fix. Сохранить проверку пригодности кешированного bootstrap directory; не возвращать безусловное доверие к временному пути. В отчёте 136 есть macOS tests, но это не доказательство Windows runtime correctness.

**Ключевой диагностический вывод:** сначала определить, что именно выводит `not implemented` и на каком launch stage. Если отказ идёт из SSH askpass, не переписывать ConPTY вместо ремонта askpass; если это локальный shell spawn, идти по этапам ниже.

## 3. Repo tree и границы подсистем

Ниже целевая структура после реализации. Все перечисленные новые файлы добавляются; существующие файлы изменяются только по указанной ответственности.

```text
Cargo.toml
Cargo.lock
.cargo/config.toml
Justfile

crates/
  nexus-domain/src/shell.rs
      ShellFamily::Cmd, нормализация identity и shell-independent domain types.
  nexus-process/src/lib.rs
      Единственная audited FFI boundary для ManagedJob/Win32 process lifecycle.
  nexus-session/src/
      profile.rs
          SessionCommand, ResolvedShell, cwd/env resolution entry point.
      bootstrap.rs
          Session-local shell bootstrap; сохранить lease/health-check temp directories.
      session.rs
          PTY orchestration, bounded channels, lifecycle supervisor, public SessionHandle.
      terminal_surface.rs
          Единственная authoritative alacritty_terminal model; DSR/DA replies.
      windows/
          mod.rs
              Windows-only wiring and typed launch errors.
          resolver.rs
              OS preflight, executable lookup, cwd/environment normalization.
          integration.rs
              PowerShell 7.6 + PSReadLine 2.4.5 candidate bootstrap and compatibility gate.
          diagnostics.rs
              Stable launch stages/error codes/native-code mapping.
  nexus-terminal/src/projection.rs
      OSC 633/133 parser, protocol v2 validation, capabilities and semantic state.
  nexus-intelligence/src/path.rs
      PowerShellQuoter; no POSIX quoting for unknown Windows shell.
  nexus-ui/src/pane.rs
      Resolved shell identity, Classic/native input routing, visible actionable errors.
  nexus-session/src/bin/nexus-pty-fixture.rs
      Small deterministic native executable colocated with the integration-test package.
  nexus-session/tests/windows_conpty.rs
      Windows-only real ConPTY/session/lifecycle integration tests; uses Cargo’s fixture-binary path.

assets/shell-integration/
  nexus-powershell-integration.ps1
      Session-local PowerShell wrapper source; never written to $PROFILE.

patches/
  portable-pty-0.9.0-nexus-windows.patch
  portable-pty-0.9.0-manifest.md
      Exact upstream checksum, patch revision, license, symbols, tests and rebase/removal procedure.

docs/
  adr/0028-windows-managed-pty-lifecycle.md
  adr/0029-portable-pty-windows-patch.md
  compatibility/windows-powershell.json
  qa/windows-terminal-acceptance.md
  iteration_reports/windows-command-execution-v1-report.md

scripts/
  prepare-portable-pty-windows-patch.sh
  cargo-nexus.sh                         # prepare both patches + one effective lock
  package-windows.sh                    # update baseline/readme/provenance/checksums
  windows-smoke.sh                      # packaged smoke test entry point

.github/workflows/
  ci.yml                                 # push + pull_request; macOS + Windows
  release.yml                            # manual signed/unsigned release pipeline
```

### 3.1. Dependency direction

- `nexus-domain` must not depend on `nexus-session`, `nexus-process`, GPUI, Win32 APIs or `portable-pty`.
- `nexus-process` must not depend on `portable-pty` or `nexus-session`; it owns safe wrappers around native handles.
- The generated local `portable-pty` patch may depend on `nexus-process`; the direction is allowed because `nexus-process` has no dependency on PTY/session crates.
- `nexus-session` owns shell resolution, session lifecycle and transport orchestration; it must not contain `unsafe` Win32 calls.
- `nexus-terminal` owns protocol parsing/projection and never spawns processes.
- `nexus-ui` displays state and routes input. It does not independently resolve the shell or kill OS processes.
- `nexus-intelligence` quotes generated paths/actions; it must not parse/execute arbitrary user command text.
- `nexus-ssh` askpass stays separate from local shell launch. A local shell fix must not claim to fix SSH authentication.

## 4. Bootstrap sequence — exact order

### Stage 0 — reproduce and attribute the actual error (must happen first)

1. Capture the exact user-visible message and the complete non-secret log span for one failing attempt.
2. Add stable `launch_stage`, `error_code`, and optional native error fields at the boundaries below before changing behavior.
3. Reproduce a local shell session using an absolute trusted `pwsh.exe` path and Classic mode, with enhanced integration disabled.
4. Test the same path with Windows PowerShell 5.1 and `%SystemRoot%\System32\cmd.exe`.
5. Separately reproduce SSH connection/askpass. If the failure is `AskpassUnsupported`, route to the SSH askpass task; do not label it a local shell spawn failure.
6. Save OS release/edition/architecture, Nexus version, shell path/family, launch stage and native error code. Do not capture command text, environment values, terminal output or raw PTY bytes.

**Gate 0:** the failing launch is attributed to a specific stage and subsystem. Merely removing the string `not implemented` is not a pass.

### Stage 1 — shell resolution and error clarity

1. Add `ShellFamily::Cmd` and Windows identity normalization.
2. Introduce one `ResolvedShell` result; `ShellProfile` must no longer guess `/bin/zsh` on Windows.
3. Implement Windows OS preflight and deterministic shell discovery (§6).
4. Add unit tests for resolver order, PATH shadowing, invalid explicit paths, cwd and environment semantics.
5. Add shell identity to the session/pane contract; delete UI-side Zsh fallback for Windows local sessions.

**Gate 1:** resolver tests pass and an invalid explicit shell produces an actionable error without silently selecting a different shell.

### Stage 2 — reproducible PTY dependency patch and process containment

1. Add `ManagedJob` in `nexus-process` with safe RAII API.
2. Add exact patch for locked `portable-pty 0.9.0`; verify crate archive checksum before patching.
3. Use inbox `kernel32.dll` ConPTY exports only; no `LoadLibrary` of a bare `conpty.dll`; set ConPTY flags to `0`.
4. Create Job Object before `CreateProcessW`; pass it via `PROC_THREAD_ATTRIBUTE_JOB_LIST` in the same `STARTUPINFOEXW` list as `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`.
5. Fix the locked `TerminateProcess` return-value inversion and propagate errors; job kill uses `TerminateJobObject`.
6. Add rollback for every partial failure after PTY creation or shell spawn.

**Gate 2:** exact locked dependency patch is reproducible, no shell can start outside its Job Object, and all patch-level tests pass.

### Stage 3 — lifecycle supervisor and Classic Terminal

1. Refactor `SessionControl::drop` to request cancellation only.
2. Add a lifecycle supervisor with its own control/event lane and sole authority over Job Object termination, master close and finalization.
3. Convert all worker creation from `.expect(...)` to fallible `Result`; if any worker fails after spawn, rollback the whole session.
4. Keep exactly one PTY reader, one serialized PTY writer and one authoritative terminal model.
5. Add `CSI 6 n` cursor-position reply test and run real Windows TUI/resize/keyboard tests.
6. Complete the Stage A test matrix before starting composer work.

**Gate 3:** Windows Classic Terminal passes the required A matrix, including close under output load and descendant cleanup. If this gate fails, do not implement B in parallel; fix A first.

### Stage 4 — PowerShell integration spike, then B only if proven

1. Pin first B compatibility line to **PowerShell 7.6 LTS + PSReadLine 2.4.5**. On the date of this handbook, Microsoft documents PowerShell 7.6.6 with PSReadLine 2.4.5; record the actual `pwsh --version` and loaded module version in each compatibility report.
2. Prototype `prompt`/`PSConsoleHostReadLine` wrappers without modifying user profiles.
3. Prove clean-input invariant after normal commands, Ctrl+C, TUI exit and the D→B boundary. Do not rely on undocumented arbitrary CSI `ESC[99;78~` as a line-clear mechanism.
4. If the invariant is proven, implement protocol capabilities and composer submit gate. If it is not, ship A and leave B disabled; no fallback to an unverified line-clear transport.

**Gate 4:** no partial PSReadLine input, no duplicate execution, no false block completion and no regression to Classic session availability.

### Stage 5 — CI, package, security and release

1. Make local builds, CI and packaging use the same prepared dependency graph and effective lockfile.
2. Add Windows `push`/`pull_request` CI and a real interactive Windows 11 desktop acceptance run.
3. Update packaged README, compatibility matrix, third-party notices, checksums and provenance.
4. Run license review and dependency advisory audit against the effective lockfile.
5. Release unsigned internal preview only after A gate; public Windows release requires Authenticode signing and signature verification.

## 5. Contracts and data model

### 5.1. Shell resolution result

Keep `SessionCommand` for existing local/SSH command launchers. Add the resolved shell identity to it (or an equivalent immutable `ResolvedShell` member) rather than resolving it a second time in the UI.

Conceptual contract:

```rust
pub struct ResolvedShell {
    pub executable: PathBuf,             // absolute path after resolution
    pub family: ShellFamily,             // Zsh/Bash/Fish/PowerShell/Cmd/Unknown
    pub args: Vec<OsString>,
    pub cwd: PathBuf,                    // validated filesystem cwd
    pub integration_policy: IntegrationPolicy,
    pub runtime: ShellRuntime,            // e.g. PowerShellCore { version } / WindowsPowerShell51 / Cmd / Other
    // environment delta is private and intentionally not exposed to UI/logging
}

pub enum IntegrationPolicy {
    Disabled,
    ClassicOnly,
    SessionWrapperCandidate,
}

pub enum ShellRuntime {
    PowerShellCore { version: String },
    WindowsPowerShell51,
    Cmd,
    Other,
}
```

Implementation requirements:

- `ResolvedShell` is the only source of executable/family/runtime/cwd used for a local shell session.
- Do not derive `Debug` that prints environment values. A custom `Debug` may show key names and a redacted value count only.
- `SessionCommand::external(...)` used by SSH/external tools defaults to `ShellFamily::Unknown` and `ClassicOnly`; it must not inherit local-shell composer capabilities.
- Pass only non-secret shell metadata to `SessionIo`/`Pane`. Never send environment values to GPUI.
- `ShellProfile::local_workspace` must not overwrite an explicit `shell.initial_cwd`; use the unified cwd precedence in §6.4.

### 5.2. Shell family normalization

Implement in `crates/nexus-domain/src/shell.rs`:

- Compare the executable **basename** using ASCII case-insensitive matching.
- Remove one optional `.exe` suffix for identity only; never rewrite the actual path.
- `pwsh`, `pwsh.exe`, `PWSH.EXE` → `PowerShell` family + `PowerShellCore` runtime.
- `powershell`, `powershell.exe`, any casing → `PowerShell` family + `WindowsPowerShell51` runtime when system binary is resolved.
- `cmd`, `cmd.exe`, any casing → `Cmd`.
- Existing `zsh`, `bash`, `fish` mapping remains valid.
- Unknown Windows executable stays `Unknown`; it must not get POSIX path quoting or generated POSIX commands.

### 5.3. Completion status provenance

Add an explicit status source so the UI never claims an exact native process exit code when it only has a PowerShell pipeline status:

```rust
pub enum CompletionStatusSource {
    UnixShellStatus,
    PowerShellPipeline, // only normalized 0/1 from $?
    ProcessExit,        // actual spawned shell process exit code
}
```

- OSC 133 D for PowerShell carries `0` when `$?` is true and `1` when false.
- This is **pipeline status**, not the exact exit code of every native executable.
- `$LASTEXITCODE` may be stale after a cmdlet. Never use it as a universal replacement for `$?`.
- `exit 7` terminates the shell; final process exit is `7` and is distinct from a command block's pipeline status.
- The UI labels the source honestly. Exact per-external-command exit code is deferred.

### 5.4. Session lifecycle types

Add a lifecycle state independent from `InteractionMode`:

```rust
pub enum LifecycleState {
    Starting,
    Connected,
    Closing,
    Draining,
    Closed,
    Failed,
}
```

`InteractionMode` remains presentation/input ownership (`NativePrompt`, `ClassicTerminalFallback`, `InlinePassthrough`, `AlternateScreenCapture`). Do not overload `Exited`/`Disconnected` to mean that shell integration is missing.

`SessionSpawnError` must expose a stable `stage()` and stable `code()` while retaining the underlying error as `source`. Use typed variants for `ResolveProfile`, `UnsupportedWindowsRelease`, `OpenPty`, `ResolveConPtyApi`, `CreatePseudoConsole`, `ProcessContainmentUnavailable`, `SpawnShell`, `CloneReader`, `TakeWriter`, `StartWorker`, and `IntegrationBootstrap`. Do not return a generic `anyhow` string as the only diagnostic identity.

### 5.5. Native composer capability gate

Implement one shared `supports_native_composer()` contract. The UI, the submit API and workspace startup automation must all check it; a UI-only disable is insufficient.

The gate is true only when all are true:

1. Nexus private marker is valid protocol `version=2`.
2. Session ID and shell identity match the active session.
3. Required shell-specific capabilities are present.
4. The protocol state is a clean prompt: valid A/B sequence, no pending submit and no desynchronization.
5. Startup integration completed before the configured integration deadline.
6. UI input routing is exclusively owned by the composer at submit time.
7. For PowerShell, the Stage 4 clean-input proof is recorded and the loaded PSReadLine version is allowed.

Do not let `prompt_start()` on A alone enable NativePrompt. Existing Zsh/Bash v2 integration must keep working; capability requirements are defined per shell integration profile. PowerShell's required set is `osc133`, `osc7`, `pipeline-status`, `single-line-submit`. `line-clear`, `private-history`, `native-exit-code` and `multiline` must not be advertised by the Windows integration in MVP.

If protocol state becomes malformed, foreign, replayed, missing required fields or desynchronized, ignore the marker, mark metadata unreliable, disable composer submission and preserve the live Classic Terminal. Never replay a command after downgrade.

## 6. Windows shell resolver and launch policy

Implement `crates/nexus-session/src/windows/resolver.rs`; call it from `ShellProfile::resolve` behind `#[cfg(windows)]`. Keep Unix behavior behind its current platform path.

### 6.1. OS preflight

Return `UnsupportedWindowsRelease` if OS identity/edition/architecture is outside the MVP baseline. Include release identity, build, edition and architecture in the diagnostic. Do not infer support from `build >= minimum` alone because Windows 11 26H1 is not automatically part of the general upgrade matrix.

### 6.2. Executable selection order

When `shell.executable` is explicitly configured:

1. Resolve an absolute path or a bare executable name using a controlled PATH lookup.
2. If it does not resolve to a valid executable, return `ResolveShell` with the configured value and resolution reason. Do **not** silently launch another shell.
3. A bare name is resolved against PATH entries, but ignore empty entries and the current working directory to prevent cwd shadowing. Resolve to an absolute path before spawn.
4. Apply Windows executable extension rules deterministically; do not treat an App Execution Alias as proof that a normal executable file exists.

When no executable is configured:

1. Prefer a stable installed PowerShell 7 `pwsh.exe` found in trusted standard installation paths, then a validated PATH candidate. Prefer the PowerShell 7.6 LTS line for B eligibility. Never auto-select preview builds.
2. If PowerShell 7 is absent, use Windows PowerShell 5.1 from `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`.
3. If that is unavailable, use `%SystemRoot%\System32\cmd.exe`.
4. If none resolves, fail with `ResolveShell`; do not guess Zsh, Git Bash, WSL or another shell.

For a PATH `pwsh.exe`, invoke `pwsh.exe --version` (not arbitrary user shell code) to classify the runtime. Non-7.6 stable PowerShell 7 may launch Classic but cannot enable B. Record the version; do not auto-install/update PowerShell or PSReadLine.

### 6.3. Default arguments and integration eligibility

- PowerShell Classic: `-NoLogo`.
- Windows PowerShell 5.1: `-NoLogo`; Classic only.
- `cmd.exe`: `/d` to disable AutoRun for the managed default launch; Classic only.
- PowerShell enhanced candidate: `-NoLogo -NoExit -Command` plus one separate command argument `. "$env:NEXUS_PWSH_INTEGRATION_FILE"`. The script path is passed via environment, not interpolated into shell code.
- Any non-empty custom `shell.args` disables enhanced integration for that launch. Preserve custom args exactly; do not rewrite `-File`, `-Command`, `-EncodedCommand`, `-NonInteractive` or unknown combinations.
- If integration mode is `Disabled`, launch Classic. Windows `Persistent` mode is unsupported for PowerShell; emit a warning and use Classic. Do not edit `$PROFILE`, registry, machine policy or global PSReadLine bindings.
- Materialize the bundled `.ps1` into a session-local `TempDir`, set `NEXUS_PWSH_INTEGRATION_FILE`, retain the existing `Arc<TempDir>` bootstrap guard until session finalization, and validate the directory/files before reuse. Do not place integration files in project cwd.
- If policy, Group Policy, WDAC or AppLocker blocks the script, emit `IntegrationBlocked` and leave shell usable in Classic mode. Never add `ExecutionPolicy Bypass`, `Unrestricted`, registry changes or encoded payloads.

### 6.4. Working directory precedence

Resolve exactly in this order:

1. Explicit `shell.initial_cwd` from config. If explicitly set but invalid, fail; do not silently replace it.
2. Workspace cwd supplied by `ShellProfile::local_workspace`, if valid.
3. Valid `NEXUS_INITIAL_CWD`.
4. User home directory.
5. Valid current process directory.
6. If none is valid, fail with a cwd-specific `ResolveProfile` detail.

Implement this precedence once; do not let `local_workspace` overwrite the explicit config cwd after resolution. Preserve Windows paths as `PathBuf`/`OsString`; Win32 FFI receives UTF-16. ConPTY stream remains UTF-8; never apply CP866/CP1251 decoding or run global `chcp 65001`.

For PowerShell integration, publish OSC 7 only when `$PWD.Provider.Name -eq 'FileSystem'`. Use a percent-encoded `file:///C:/...` URI for drive paths and correct UNC encoding. Do not translate a UNC path into a POSIX path. If the provider is Registry or another non-filesystem provider, keep last known filesystem cwd with a stale marker or use Unknown; dangerous filesystem actions against stale cwd require confirmation.

### 6.5. Environment merge

- Start from the parent environment snapshot; apply removals, then overrides.
- On Windows compare environment variable names case-insensitively (`PATH`, `Path`, `path` are one key); produce one deterministic final value.
- Do not mutate the parent process environment.
- Do not log environment values. Do not set `WT_SESSION` to impersonate Windows Terminal.
- Continue using existing `TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `NEXUS_SESSION_ID` and Nexus integration version variables according to the existing runtime contract.

## 7. `portable-pty` patch, ConPTY and Job Object

### 7.1. Patch policy

Patch **exactly** `portable-pty 0.9.0` identified by the Cargo.lock checksum in §2. Do not edit Cargo registry cache. Do not follow upstream `main` automatically. Store the patch in `patches/portable-pty-0.9.0-nexus-windows.patch` and document it in `patches/portable-pty-0.9.0-manifest.md`.

The manifest must contain: base crate version/checksum, patch revision, license path, touched upstream symbols, expected source anchors, regression tests, source retrieval steps, rebase procedure and removal procedure. The prepare script must fail if version/checksum/license/expected symbols do not match.

### 7.2. Exact patch changes

1. **Safe inbox loader.** Resolve `CreatePseudoConsole`, `ResizePseudoConsole` and `ClosePseudoConsole` from the already loaded system `kernel32.dll` using `GetModuleHandleW` + `GetProcAddress` (or an equivalent system-only method). Do not call `LoadLibrary` with a bare `conpty.dll` name. Do not search cwd, application directory or PATH for a ConPTY DLL. Missing exports produce a typed `ResolveConPtyApi` error.
2. **ConPTY flags.** Pass `flags = 0`. Do not depend on internal/non-public `0x2`/`0x4` flags. Test cursor position, DSR/DA, resize and TUI behavior on real Windows ConPTY.
3. **Atomic job assignment.** Build `STARTUPINFOEXW` with at least two proc-thread attributes: `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` and `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Keep the attribute list, job handle and attribute values alive until `CreateProcessW` returns and the attribute list is freed. Do not spawn first and assign to the job afterwards.
4. **Job policy.** One Job Object per terminal session with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; do not enable breakaway. If job creation/assignment fails due to nested-job restrictions, EDR or host policy, return `ProcessContainmentUnavailable`; never launch uncontained.
5. **ManagedJob API.** Add `ManagedJob` in `nexus-process` with a safe public contract equivalent to:

   ```rust
   pub struct ManagedJob { /* private owned HANDLE */ }
   impl ManagedJob {
       pub fn new_kill_on_close() -> io::Result<Arc<Self>>;
       pub fn terminate(&self, exit_code: u32) -> io::Result<()>;
       pub fn as_raw_handle(&self) -> windows_sys::Win32::Foundation::HANDLE;
   }
   ```

   `Drop` closes the owned handle exactly once. `as_raw_handle()` is only for the patched PTY crate while an owning `Arc<ManagedJob>` remains alive. All unsafe code and Win32 handle ownership stay in `nexus-process` or the pinned `portable-pty` crate; never add unsafe Win32 FFI to `nexus-session` or `nexus-ui`.
6. **PTY builder hook.** The local `portable-pty` patch adds a Windows-only `CommandBuilder` hook that retains an `Arc<ManagedJob>` until spawn and shares it with the child killer. `nexus-session` creates the job before spawn and attaches it before `spawn_command`.
7. **Kill semantics.** In locked `0.9.0`, fix the inverted `TerminateProcess` success check in both `WinChild::do_kill` and `WinChildKiller::kill`. Success is non-zero; failure is zero and must preserve `GetLastError`. Do not swallow an error into `Ok(())`. In managed sessions `WinChildKiller::kill` uses `TerminateJobObject`; direct-child fallback remains correct for un-managed callers. A successful terminate request is asynchronous; the wait worker must confirm process exit.
8. **RAII/rollback.** Every failure after `CreatePseudoConsole`, Job Object creation or `CreateProcessW` closes all already-created handles and the pseudo-console. Thread startup failures after spawn terminate the job and do not return a usable `SessionIo`.

Do not add a generic DLL-loader framework, a second PTY backend, bundled `conpty.dll`/`OpenConsole.exe`, or a fallback that silently drops containment.

### 7.3. `nexus-process` boundary

The existing `nexus-process` crate is already the intended native process FFI boundary and deliberately does not inherit the workspace `unsafe_code = "forbid"` lint. Add only the Windows Job Object operations and the required `windows-sys` feature set there. Keep Unix signal/process-group semantics unchanged. The legacy Toolhelp-based `terminate_process_tree` must not be used for managed terminal session shutdown; it may remain only if another caller genuinely needs it.

`ManagedJob` is a lifecycle mechanism, **not a sandbox**. It does not prevent a child from starting services/tasks/WMI or otherwise escaping ordinary process-tree assumptions. GUI apps launched inside the shell may close with the tab; document this limitation.

## 8. Session lifecycle and concurrency model

### 8.1. Resource ownership

| Resource | Single owner of lifecycle decisions | Contract |
|---|---|---|
| Job Object | Lifecycle supervisor via `ManagedJob` | `KILL_ON_JOB_CLOSE`; explicit terminate on force-close and after shell exit |
| Child process handle | Child wait worker | Wait/reap and emit exactly one exit result; keep handle until wait completes |
| ConPTY master / `HPCON` | Lifecycle supervisor through `MasterSlot(Option<...>)` | Supervisor alone takes/drops master; resize worker only borrows under short lock |
| PTY output reader | Reader worker | One reader; drains output until EOF/deadline |
| PTY input writer | Writer worker | One serialized writer for user input, terminal replies and ETX |
| Resize | Resize worker | Coalesces to latest size; no native resize on GPUI thread |
| Projection/terminal model | Existing worker topology | One byte stream applied once to authoritative model, then semantic observer |
| `SessionControl::drop` | No native resource ownership | Sends cancellation only; never waits, kills, enumerates processes or closes `HPCON` inline |
| UI | GPUI pane | Reads snapshots/wakeups and sends intents; no process blocking |

### 8.2. Worker pipeline

```text
ConPTY output
    -> one blocking reader
    -> bounded raw-byte queue
    -> TerminalSurfaceHandle / alacritty_terminal (authoritative grid)
       -> bounded semantic-byte queue -> ProjectionEngine (semantic observer)
       -> latest-wins terminal wakeup -> GPUI snapshot/paint

GPUI input + terminal-generated replies + ETX
    -> one bounded serialized writer queue
    -> one blocking writer
    -> ConPTY input

Child wait / reader EOF / close / force-stop / worker failure
    -> lifecycle control lane
    -> lifecycle supervisor
    -> ManagedJob + MasterSlot + final state
```

No second parser, no `ChannelReader` as a second live model, no dropped terminal output chunks as a performance optimization. Inactive/hidden tabs continue draining output so child processes cannot block on a full pipe.

### 8.3. Startup and rollback

1. Resolve shell, OS support, cwd and environment snapshot off the GPUI event loop.
2. Create the managed Job Object (Windows) before the shell can execute.
3. Open ConPTY and create the authoritative terminal model.
4. Spawn shell with both ConPTY and Job List attributes atomically.
5. Clone reader, take writer, create `MasterSlot`, channels and lifecycle supervisor.
6. Start workers one at a time with fallible `thread::Builder::spawn`. Every worker function returns a `Result<JoinHandle<()>, SessionSpawnError>`; remove `.expect(...)` from post-spawn worker creation.
7. If any step after spawn fails, signal startup rollback, terminate the job, close master, close any created resources, wait/reap when possible and return an error. Do not expose `SessionIo` until all required transport/lifecycle owners are active.
8. `Connected` means Classic PTY transport is usable. It does not require shell integration handshake.

### 8.4. Shutdown state machine

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> Connected: PTY + shell + workers ready
    Starting --> Closing: startup rollback
    Connected --> Closing: close tab / force stop / app shutdown
    Connected --> Draining: shell exits
    Draining --> Closing: explicit close / drain deadline
    Closing --> Draining: job terminated and master closed
    Draining --> Closed: child exited and reader EOF
    Draining --> Closed: deadline; tail marked truncated
    Closing --> Failed: unrecoverable cleanup failure
    Closed --> [*]
    Failed --> [*]
```

Rules:

- `SessionControl::drop` only sends a cancellation signal or sets an atomic state; it performs no native kill, wait, Toolhelp snapshot or `HPCON` close.
- The supervisor stops new writes/resizes, uses a dedicated shutdown/control lane that cannot be blocked by a full user-input queue, terminates the job when required, takes and drops the master, and lets the reader drain final output.
- Child exit and reader EOF are independent events; do not assume order. Finalize once both are observed, or when a deadline expires.
- Internal lifecycle events use a dedicated reliable control lane, not the ordinary UI event queue. Never lose `ChildExited`/final state through `try_send` on a full queue. Keep the authoritative final lifecycle snapshot in session-owned state and publish it to the UI; notifications may be coalesced, state may not be lost.
- `ChildExited` must not cause the UI to discard bytes already in flight. If drain deadline expires, set `tail_truncated = true` and record the reason.
- If shell exits by itself, terminate remaining job descendants before finalizing.
- If the app crashes, OS closes job handles and `KILL_ON_JOB_CLOSE` terminates managed processes.
- `SessionHandle::terminate()` requests force-stop over the lifecycle lane; it must not call a native terminate function on the GPUI thread.
- Ctrl+C in foreground sends ETX (`0x03`) through the serialized writer. `InterruptRequested` is not a completion event. Ctrl+C with selected text copies under existing UI policy; Ctrl+Shift+C always copies.
- Close budget: normal close ≤2 seconds; emergency teardown ≤5 seconds. These are acceptance targets, not assumptions that a worker can be forcibly killed. A worker that misses the deadline must be observable and joined when it eventually finishes; do not silently lose its state.

### 8.5. Queues and performance

Keep current queue capacities initially: byte queues 128 chunks, writer 256 items, core/snapshot 64, event 32, resize 2, terminal wakeup 1. Current PTY chunk is 256 KiB; theoretical queue memory is not measured RSS. Add byte accounting and an aggregate queued-input limit of 4 MiB/session; do not retune every queue without measurements.

- `write_all` handles partial writes.
- Full data queue returns `WouldBlock` to the caller; no spin loop.
- ETX and shutdown cannot be lost because the normal input queue is full.
- Resize dimensions clamp to `1..=32767` (`COORD` signed 16-bit); pixel sizes are zero for ConPTY. Model and backend dimensions must match.
- Watchdog observes queue saturation and logs the first saturated hop; it never drops bytes.
- Target Windows acceptance: input-to-paint p95 ≤50 ms under concurrent output; warm empty Classic shell p95 ≤2 s; enhanced prompt p95 ≤3 s with clean profile; 100 MiB output fixture preserves footer and UI responsiveness; 100 create/close cycles show no linear growth in owned handles/threads; eight idle panes do not continuously repaint.

## 9. PowerShell integration and protocol v2

### 9.1. Integration script policy

Add `assets/shell-integration/nexus-powershell-integration.ps1` as the source of a session-local wrapper. `bootstrap.rs` materializes the exact bytes in a temp directory, keeps a `TempDir` guard alive for the session, and passes the path via `NEXUS_PWSH_INTEGRATION_FILE`.

- Do not change `$PROFILE`, machine execution policy, registry, global module installs or global PSReadLine key bindings.
- Do not install/update PowerShell or PSReadLine automatically.
- Run ordinary user profiles in their normal order before dot-sourcing the Nexus session script.
- `Import-Module`/hooks are session-local only. If PSReadLine is absent, not loaded, incompatible or explicitly disabled by the user's profile, stay Classic.
- Hooks must be idempotent. Save the original `prompt` and `PSConsoleHostReadLine`; wrap each exactly once.
- `PSConsoleHostReadLine` calls the original reader exactly once, emits C for a non-empty accepted command before returning it to the host, and returns the original text. Never use `Invoke-Expression` or spawn a second child to run the submitted command.
- At the very beginning of `prompt`, capture `$?` and `$LASTEXITCODE` before logging/helper calls can overwrite them. Emit normalized pipeline status D (`0`/`1`) for a previous submitted command, then A, cwd/OSC 7 when valid, call the user's original prompt and emit B. First prompt has no D.
- Empty Enter, Ctrl+C in line editor, unfinished syntax and nested prompts must not create false completed blocks. Native password input and nested native/TUI input remain passthrough.
- If user's prompt throws, wrapper desynchronizes or hooks disappear, disable integration and keep shell alive in Classic mode.

### 9.2. Compatibility gate

Initial B compatibility allowlist: **PowerShell 7.6.x LTS with loaded PSReadLine 2.4.5**, after the exact installed `pwsh` patch version and Windows build pass the Windows spike. The first report must include exact `pwsh --version`, `$PSVersionTable.PSVersion`, loaded PSReadLine module version, OS release/build/edition and test results. If PSReadLine is not exactly `2.4.5`, B stays disabled until a reviewed compatibility update; do not broaden the allowlist automatically.

PowerShell 7.6.6 is the currently documented patch in the research snapshot. Pinning the LTS line plus PSReadLine module version avoids tying the product to one monthly PowerShell patch while still requiring real runtime verification.

### 9.3. Wire format and capability rules

Keep the existing private OSC 633 + standard OSC 133 model. A PowerShell marker is conceptually:

```text
ESC ] 633;Nexus;session=<session-id>;version=2;shell=powershell;event=A;caps=osc133,osc7,pipeline-status,single-line-submit ST
ESC ] 133;A ST
```

Use corresponding A/B/C/D pairs. `version=2` is protocol version, not PowerShell version. The protocol parser must validate:

- `version=2` exactly; missing/unknown version is not `NexusVerified`. The valid command/prompt cycle is A → B → C → D → A → B; a missing, duplicate or out-of-order event marks the integration desynchronized and disables composer submission until a new session is opened. A bootstrap/catalog marker without protocol fields may not erase a previously verified version/capability set, but it also cannot establish trust by itself.
- Required fields `session`, `shell`, `event`, `caps`; bounded payload length; sanitized capability tokens.
- Session ID and expected shell family match.
- Valid marker sequence/state, no foreign/replayed marker accepted as an execution command or filesystem authorization.
- PowerShell required capabilities are exactly `osc133`, `osc7`, `pipeline-status`, `single-line-submit`.
- PowerShell must not advertise `line-clear`, `private-history`, `native-exit-code` or `multiline` in MVP.

The existing Zsh/Bash v2 integration must not regress: preserve its verified marker behavior and existing `line-clear` capability only for Zsh/Bash where the current binding is implemented. Apply protocol-version validation to all shells, but keep required capability profiles shell-specific so a Windows-only capability change does not silently disable macOS composer.

A matching session ID is not a cryptographic boundary: a child inherits environment and can forge terminal output. Markers drive presentation only; they must not authorize arbitrary commands, filesystem mutations or secret disclosure.

### 9.4. Composer input routing

- In NativePrompt, keyboard input belongs exclusively to the GPUI composer; ordinary user keystrokes are not sent to PSReadLine.
- On submit, validate as a single line, send exactly one command plus CR through the serialized writer, and transition foreground/TUI input ownership using the existing pane routing.
- Before returning to composer, require clean prompt state and valid B/capabilities. A alone is insufficient.
- Do not register arbitrary CSI `ESC[99;78~` as a guaranteed PSReadLine binding; `Set-PSReadLineKeyHandler` documents keys/key chords, not arbitrary CSI byte strings.
- If startup times out, keep the whole session Classic until it is closed and a new tab is opened. No late upgrade and no automatic replay.
- If the spike cannot prove there is no partial PSReadLine input after ordinary command, Ctrl+C, TUI exit and D→B, do not enable B. Do not ship an unverified clear-line transport.

### 9.5. Private submit, multiline and quoting

- `queue_submit_private_with_source` on Windows returns `io::ErrorKind::Unsupported` **before any PTY write** until PSReadLine history suppression is proven race-free and preserves the user's `AddToHistoryHandler`. Never silently send a non-private command. The UI must disable the private-submit toggle on Windows or explain this limitation before submit; preserve the draft and show the Unsupported reason.
- Enhanced composer accepts one line only. If a draft contains LF, preserve the draft and ask the user to switch to Classic with explicit paste confirmation; never split LF into multiple commands or partially execute a block.
- Typed user command text goes through existing `PreparedCommand` validation and CRLF normalization. Do not shell-escape the user's command and do not parse it into argv.
- Add `PowerShellQuoter` to `crates/nexus-intelligence/src/path.rs`: single-quoted literal with `'` doubled; in double-quoted context escape PowerShell `$`, backtick and `"` using PowerShell backtick semantics, not POSIX backslashes. Add the call operator `&` when constructing a generated executable invocation; quoting an argument alone is not a complete safe command.
- Use Windows path separators for generated directory separators. Do not insert raw drag/drop paths if quoting fails.
- `cmd.exe` generated actions/completion insertion stay disabled in MVP. Unknown Windows shell never falls back to POSIX quoting.

## 10. UI foundation and interaction model

Reuse existing GPUI pane, composer, `InteractionMode`, terminal frame wakeups and block timeline. Do not create a second Windows-only terminal widget.

- Session creation remains off the GPUI event loop. Existing `Pane::new_with_command` already launches `SessionManager` on a bootstrap thread; preserve this.
- Pass resolved shell metadata from `SessionCommand`/`SessionIo` to the pane. `Pane::shell_family()` must not independently guess Zsh for a Windows local shell.
- The authoritative grid is `TerminalSurfaceHandle`; UI renders its snapshots/revisions. `ProjectionEngine` observes the same byte stream for semantic markers, blocks and cwd.
- `Connected` means Classic Terminal is usable. Missing integration must not display a permanent blocking spinner or disable all input.
- In Classic mode, the terminal owns raw keyboard input, including arrows/function keys and TUI sequences. In NativePrompt, the composer owns editing only while `supports_native_composer()` is true. Foreground commands/TUI regain terminal input using existing handoff rules.
- Use the existing one-slot latest-wins redraw wakeup. Do not enqueue a full frame for every PTY chunk.
- Preserve current copy, selection, scrollback, alternate-screen and resize behavior. Ctrl+C semantics are as §8.4.
- Display actionable status messages for `ResolveShell`, `UnsupportedWindowsRelease`, `ProcessContainmentUnavailable`, `IntegrationBlocked` and unsupported enhanced features. Avoid showing raw stack traces in the terminal surface; put the stage/code in diagnostics and a concise remedy in UI.
- When the user changes shell config, a new tab resolves the new shell. Do not hot-swap the executable or upgrade integration in an already running session.

## 11. Domain operations and conflict behavior

| Condition/operation | Required behavior |
|---|---|
| Explicit shell path/name is invalid | Fail launch with `ResolveShell`; never fall back silently |
| No default shell resolves | Actionable error listing the expected discovery order; no `/bin/zsh` fallback on Windows |
| Unsupported Windows release/architecture | Fail before spawn with `UnsupportedWindowsRelease` |
| ConPTY exports missing | Fail with `ResolveConPtyApi`; no external DLL fallback |
| Job Object create/assignment fails | Fail with `ProcessContainmentUnavailable`; never spawn uncontained |
| PTY reader/writer/worker setup fails after spawn | Terminate job, close master/resources, report `StartWorker` or precise stage; no partial usable session |
| PowerShell policy blocks integration | Classic Terminal remains usable; warning says integration was blocked; do not bypass policy |
| PSReadLine/version/profile incompatible | Classic mode, no repeated launch and no command replay |
| Integration handshake timeout | Classic mode for the rest of this session; no late upgrade |
| Marker malformed/foreign/replayed | Ignore, mark metadata unreliable and disable composer gate |
| Pipeline fails | Report PowerShell pipeline status 1, not an invented native exit code |
| Shell process exits | Terminate job descendants, drain final output, publish final state once |
| Reader EOF arrives before process wait | Continue lifecycle until child exit/deadline; no premature finalization |
| Close tab during full writer queue | Control lane bypasses data queue; close cannot wait for free queue capacity |
| Private Windows submit requested | Return `Unsupported` before writer enqueue/write; never downgrade to ordinary submit |
| Enhanced multiline draft submitted | Preserve draft and request explicit Classic paste; no partial execution |
| Generated path cannot be quoted | Reject insertion and show a clear error; never insert raw fallback |
| Cwd is Registry/non-filesystem provider | Do not treat it as a filesystem path; stale/unknown cwd and confirm risky actions |
| Native file picker / SSH askpass is unavailable | Report its own subsystem-specific error; do not mislabel it as local terminal execution failure |

## 12. Diagnostics and logging

### 12.1. Stable launch stages

Every failed launch must carry one of these stage names:

- `ResolveShell`
- `UnsupportedWindowsRelease`
- `OpenPty`
- `ResolveConPtyApi`
- `CreatePseudoConsole`
- `CreateJobObject`
- `ProcessContainmentUnavailable`
- `SpawnShell`
- `CloneReader`
- `TakeWriter`
- `StartWorker`
- `IntegrationBootstrap`
- `IntegrationBlocked`
- `AskpassUnsupported`

Use stable error codes (for example `NEXUS-WIN-RESOLVE-SHELL`, `NEXUS-WIN-CONPTY-API`, `NEXUS-WIN-JOB-ASSIGNMENT`, `NEXUS-WIN-WORKER-START`, `NEXUS-WIN-INTEGRATION-BLOCKED`). Keep codes stable across wording changes. Store native Win32 error/HRESULT separately from the stable code.

### 12.2. Required fields

For launch and lifecycle transitions log:

- `session_id`, `pane_kind`, launch stage, stable error code, native code/HRESULT if available;
- Nexus version, Windows release identity/edition/build, architecture;
- resolved absolute executable, `ShellFamily`, runtime version and integration policy;
- PTY patch revision/checksum and effective-lock fingerprint;
- lifecycle state, child-exited/reader-EOF/drain state, `tail_truncated` and shutdown reason;
- worker start/failure state, queue lengths/capacities, bytes read/written, resize count, owned worker/handle counts where measurable;
- integration protocol version, capability names, timeout/conflict reason (not command text).

Never log by default:

- submitted command text, environment values, secrets, passwords, raw PTY bytes or full terminal output;
- the contents of PowerShell profiles or user scripts;
- SSH private key paths/contents or askpass payloads.

Use `tracing` with structured fields and existing `nexus-logging` sinks. Stage-coded errors are the diagnostic source of truth; do not make support depend on grepping user-visible wording. Diagnostics export must redact sensitive values and be safe to attach to a bug report.

## 13. Build and developer workflow

### 13.1. Toolchain

- Keep Rust toolchain pinned at `1.97.1`; do not upgrade the workspace as part of this feature.
- Windows target: `x86_64-pc-windows-msvc`, VS 2022 C++ build tools, Windows SDK and `fxc.exe`.
- Existing `scripts/lib/toolchain.sh` already discovers `fxc.exe` and `scripts/cargo-nexus.sh` calls `nexus_export_shader_compiler`; preserve this behavior.
- The app must build and run without Python/Git Bash/Cactus/Needle at runtime. Python is currently a packaging/dev prerequisite only; the terminal executable must not depend on it.

### 13.2. Patch preparation and effective lockfile

Refactor `scripts/cargo-nexus.sh` so every Cargo dependency-resolving operation follows the same sequence:

1. Prepare exact `gpui-component 0.5.1` source patch as today.
2. Prepare exact `portable-pty 0.9.0` source patch.
3. Write one generated Cargo config under `target/nexus-third-party/` containing both `[patch.crates-io]` entries and one `resolver.lockfile-path` pointing to `target/nexus-third-party/Cargo.lock`.
4. Compute a fingerprint from base `Cargo.lock` SHA-256, both upstream source identities, both patch revisions and patch-script checksums.
5. If the fingerprint changed, copy base `Cargo.lock` to the effective lock and run one deliberate `cargo metadata --format-version 1` resolution with the generated config **without `--locked`** to normalize local path patches. Save the fingerprint only after successful resolution.
6. Run the requested Cargo command with the same generated config and `--locked`. Missing patches, changed checksum, missing license or stale lock are hard failures; never fall back silently to crates.io sources.
7. Validate with `cargo metadata --locked` and `cargo tree -d`; ensure one intended `portable-pty` and one terminal core are used.

Do not let each patch script independently overwrite the effective lockfile. There must be one lockfile owner in the wrapper.

### 13.3. Required Justfile recipes

Add the following recipes and update existing `check`, `test`, `clippy` and `release` recipes to use the wrapper and `--locked`. These are target recipes to implement; they are not claimed to exist in the current archive yet.

```make
windows-prepare:
    ./scripts/prepare-portable-pty-windows-patch.sh

windows-check:
    ./scripts/cargo-nexus.sh check --locked --workspace --all-targets --all-features

windows-test:
    ./scripts/cargo-nexus.sh test --locked --workspace --all-features

windows-clippy:
    ./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets --all-features -- -D warnings

windows-release-build:
    ./scripts/cargo-nexus.sh build --locked -p nexus-app --release

windows-package:
    ./scripts/package-windows.sh

windows-ci:
    just fmt-check
    just windows-check
    just windows-test
    just windows-clippy
    just windows-release-build
```

The actual `Justfile` has `set shell := ["sh", "scripts/lib/just-shell.sh"]`; preserve the POSIX recipe style for macOS and Git Bash. Keep `just package-windows` as the public recipe name, or make `windows-package` a thin alias to it; do not create two different packaging implementations.

Canonical developer gate on Windows:

```bash
just fmt-check
just windows-prepare
just windows-check
just windows-test
just windows-clippy
just windows-release-build
just package-windows
```

The wrapper must also be used for macOS `check`, `test`, `clippy` and `release`, so local patches and lockfile behavior match CI. Formatting-only commands may call `cargo fmt` directly.

## 14. Test plan and acceptance matrix

A green compile is not a Windows runtime pass. Add the fixture executable at `crates/nexus-session/src/bin/nexus-pty-fixture.rs`. It can echo Unicode, read raw input, emit a stream plus footer, issue terminal queries, return an exit code, and spawn a child/grandchild tree. Keep it in the same Cargo package as `crates/nexus-session/tests/windows_conpty.rs` so the integration test can use `CARGO_BIN_EXE_nexus-pty-fixture`. Do not require Python on the end user's machine.

### 14.1. Unit and integration tests

| ID | Test | Pass condition |
|---|---|---|
| W01 | Resolver order and normalization | Config, trusted `pwsh`, Windows PowerShell 5.1, `cmd`; absolute path/family deterministic; `.exe`/case handled |
| W02 | No PowerShell 7 / integration disabled | PowerShell 5.1 and cmd execute commands in Classic |
| W03 | Stateful shell | `Set-Location`, `$env:NEXUS_TEST='ok'`, aliases/functions/pipeline persist in one tab and are isolated between tabs |
| W04 | Unicode and quoting | Cyrillic, emoji and `C:\Тест папка\a'b` survive; generated quoting cannot inject syntax |
| W05 | Status provenance (B only) | Cmdlet success, non-terminating error, `throw`, native failure and `exit 7` distinguish pipeline status from process exit |
| W06 | Profile/prompt conflicts | Default/custom profile, oh-my-posh/foreign OSC, hook reload: no duplicate hooks or false boundaries; conflict downgrades to Classic |
| W07 | Policy/PSReadLine missing/custom args | Shell remains usable or precise error; policy unchanged; no command replay |
| W08 | Composer submit/input invariant (B only) | One submit/one block; C/D order correct; no partial PSReadLine buffer after command, Ctrl+C, TUI exit or D→B; otherwise B disabled |
| W09 | Multiline draft (B only) | Draft preserved; enhanced submit refuses multiline; Classic paste requires explicit confirmation |
| W10 | Ctrl+C | `Start-Sleep`, fixture foreground process, unfinished input and native input: ETX sent; shell remains usable until force-stop |
| W11 | Native TUI | Alternate screen, arrows/F-keys/mouse/resize work; return to prompt works; GPUI does not steal TUI keys |
| W12 | Terminal queries | DSR `CSI 5 n`, cursor query `CSI 6 n`, DA, SGR, CR redraw and split UTF-8/OSC; replies use authoritative writer; no startup deadlock |
| W13 | Resize | Rapid resize and min/max grid do not overflow `COORD`; model/backend dimensions agree |
| W14 | Exit/drain ordering | Shell exit with footer, EOF before/after wait and crash: tail shown or explicitly marked truncated; one final state only |
| W15 | Close under load | Close during high output, idle, blocked input and child/grandchild server stays responsive and removes managed descendants |
| W16 | Job lifecycle | Force terminate app, 100 open/close cycles and nested-job runner: no orphan tree/linear handle growth; assignment failures are visible |
| W17 | Protocol input | Malformed/foreign/replayed OSC and malicious child output cannot authorize actions or enable composer; payload limits hold |
| W18 | cwd/URI/provider | Drive, UNC, spaces, percent, Cyrillic, Registry provider and remote POSIX path are classified correctly; stale cwd does not authorize risky actions |
| W19 | Private Windows submit (B policy) | API returns Unsupported before PTY write; no silent non-private execution |
| W20 | DLL sideload | A fake `conpty.dll` in cwd/PATH is never loaded; only inbox Kernel32 exports used |
| W21 | Kill return semantics | `TerminateProcess` success/failure mapping correct; after success wait confirms exit; no swallowed errors |
| W22 | Partial startup rollback | Inject failure after each stage after spawn; job terminates and all acquired handles/resources are released |
| W23 | Packaged app | ZIP launched from Explorer and a path containing spaces/Cyrillic; Classic works without repo cwd, Python, Git, Rust, Cactus, Needle or PowerShell 7 |
| W24 | macOS regression | Existing zsh/bash bootstrap, NativePrompt, private history, TUI, output drain and shutdown remain correct |
| W25 | Performance/resources | 8 idle panes, 100 MiB output, 100 create/close cycles and p95 budgets in §8.5 pass on a recorded Windows 11 x64 machine |

### 14.2. Required tests by release stage

- Stage A release requires W01–W04, Classic part of W07, W10–W18, W20–W25, plus resolver, `ManagedJob`, patch and rollback unit tests.
- Stage B requires every B-specific case W05–W09 and W19 in addition to Stage A.
- Any skipped real Windows GUI/IME/GPU/TUI test is marked `NOT RUN` with reason, machine, OS build, shell version and test artifact. Do not label it PASS because CI compiled.
- Windows interactive desktop acceptance is mandatory before preview; GitHub-hosted headless runner alone does not prove IME/GPU/TUI behavior.

## 15. Packaging, release and update

### 15.1. Portable ZIP

Keep `scripts/package-windows.sh` as the one packaging implementation and update it to:

- Use the shared `scripts/cargo-nexus.sh` graph and `--locked` release build.
- Fail if patch preparation, release compile, resources or provenance are missing.
- Update `README.txt` to Windows 11 25H2+ x64 baseline; PowerShell 7.6 LTS/PSReadLine 2.4.5 is required only for enhanced composer, not for Classic.
- Stage `nexus-terminal.exe`, actual runtime `Resources/` payloads, `licenses/`, README, version/architecture/minimum OS metadata, SHA-256 checksum and release provenance.
- Keep `conpty.dll` and `OpenConsole.exe` out of the MVP archive.
- Continue generating `.ico` from committed deterministic PNG assets; do not add a new native resource compiler dependency unless separately approved.
- Smoke test from extracted `dist/Nexus Terminal/` with spaces/Cyrillic in path, launched from Explorer and not repository cwd.
- Optional Cactus/Needle artifacts may be absent; their absence cannot disable command execution.

Expected archive: `dist/Nexus-Terminal-windows-portable.zip`.

### 15.2. Signing and manual update

- Internal preview may be unsigned with an explicit warning.
- Public release requires Authenticode signing, timestamping, `signtool verify`, checksum and release provenance. Signing does not guarantee immediate SmartScreen reputation.
- Update remains manual: close Nexus and terminal sessions, extract the new portable version into a new directory, preserve user config/history in app data, launch and smoke test, then remove the old directory after verification. Rollback means launching the previous directory.
- Do not overwrite a running EXE and do not ship production auto-update in this milestone. Any signed updater/manifest/channel/rollback design requires a separate ADR.

### 15.3. License and supply chain

- Audit the exact materialized `gpui-component 0.5.1` license/NOTICE before public release; the research supplement explicitly leaves this unresolved.
- Generate NOTICE/SBOM from the effective dependency graph, including local patches and third-party assets; do not infer licenses from package names alone.
- Run RustSec advisory audit against the effective lockfile before every release; record timestamp, database revision and triage outcome. This handbook does not claim the audit has already run or that dependencies are vulnerability-free.
- Release provenance records base Cargo.lock SHA-256, effective lock SHA-256, both patch revisions/checksums, Rust toolchain, MSVC/Windows SDK and `fxc.exe` version, build commit, OS/test matrix and artifact SHA-256.

## 16. CI/CD

The current CI is manual-only on `macos-14`, and the current release workflow packages macOS only. Change it as follows:

1. Trigger CI on `pull_request`, `push` to the default branch and `workflow_dispatch`.
2. Keep a macOS job and add a **fixed Windows runner label `windows-2025`**; validate that label against GitHub's runner inventory when wiring the workflow. Do not silently switch to an unreviewed floating `windows-latest` label.
3. Both jobs use Rust `1.97.1` and the same `scripts/cargo-nexus.sh` preparation/effective-lock logic.
4. Run fmt, check, tests, clippy and release build; Windows additionally runs resolver/Job Object/ConPTY tests and package-structure smoke.
5. Run shell syntax validation for existing zsh/bash scripts and PowerShell syntax/runtime checks for the new integration script.
6. Release compile is mandatory because GPUI's HLSL shader compiler (`fxc.exe`) is exercised only by release build; `cargo check` alone is not sufficient.
7. Pin each GitHub Action to a full commit SHA at implementation time; give workflow permissions least privilege. Release credentials are available only to a protected release job. Do not upload logs containing command text, environment values or terminal output.
8. Use a separate interactive Windows 11 desktop acceptance report for GPU/IME/TUI/Explorer packaging. A headless runner does not substitute for it.
9. A missing generated patch, source fingerprint mismatch or effective lock mismatch is a hard CI failure, never a fallback to unpatched crates.io source.

Recommended job sequence:

```text
prepare patches + effective lock
    -> fmt
    -> cargo metadata --locked + cargo tree -d
    -> check --workspace --all-targets --all-features --locked
    -> test --workspace --all-features --locked
    -> clippy --workspace --all-targets --all-features --locked -D warnings
    -> build -p nexus-app --release --locked
    -> package Windows ZIP
    -> verify package layout + checksums + licenses
    -> upload unsigned CI artifact
    -> manual desktop acceptance
    -> protected signed release
```

## 17. Upstream strategy

- Treat crates.io `portable-pty 0.9.0` source + checksum as the contract for the local patch. Never treat upstream `main` as proof of locked-release behavior.
- Keep the local patch narrow: safe inbox ConPTY loader/flags, Job List spawn hook, correct kill return handling and tests. No broad backend rewrite.
- Track the upstream `wez/wezterm` repository and review a new `portable-pty` release only during planned dependency updates or a security fix; do not auto-upgrade.
- Submit generic bug fixes upstream where appropriate (notably the `TerminateProcess` return semantics). Keep Nexus-specific Job Object API/integration local unless upstream offers a generic pre-spawn/job hook.
- An upstream merge does not automatically remove the local patch. Verify exact released version, source checksum and regression tests first, then remove the patch in a dedicated change and regenerate the effective lock.
- Rebase checklist: retrieve exact release source, verify archive checksum, inspect upstream diff, apply patch, run patch unit tests, W01/W10–W18/W20–W22, macOS W24, cargo tree, package build and real Windows smoke. Record the new source checksum and patch revision.
- If the patch becomes broad enough to duplicate a backend or requires maintaining a fork, stop and write an ADR; do not gradually grow a private ConPTY implementation without approval.

## 18. MVP, deferred scope and explicit non-goals

### MVP A — required

- Windows 11 25H2+ x64 support policy and preflight.
- Deterministic resolver for configured shell, PowerShell 7, Windows PowerShell 5.1 and cmd.
- Inbox ConPTY through patched `portable-pty 0.9.0` with safe loader, `flags=0`, Job Object atomic assignment and corrected kill semantics.
- Session lifecycle supervisor, bounded queues, terminal query replies, resize, Unicode, Ctrl+C and process tree cleanup.
- Stage-coded diagnostics and actionable UI errors.
- Reproducible local patch/effective lock, Windows CI and portable ZIP.

### MVP B — only after gate

- PowerShell 7.6.x LTS + PSReadLine 2.4.5 verified compatibility line.
- Session-local prompt/read-line hooks, OSC 633/133 v2, cwd, duration and normalized pipeline status.
- Single-line composer and one-submit/one-block semantics.

### Deferred

- Windows private submit/history suppression.
- Enhanced multiline composer.
- Exact native exit code for each external command.
- PowerShell 5.1/cmd rich blocks or generated shell actions.
- WSL, Git Bash as automatic default, SSH askpass integration, Windows Server, Windows 10, ARM64.
- Bundled `conpty.dll` + `OpenConsole.exe`.
- Production auto-update, differential updates and self-repair.
- Full Windows-native file picker, notification parity and unrelated Windows platform gaps.
- Sandboxing or privilege isolation.

### Explicit non-goals

- Replacing GPUI, `nexus-session`, `alacritty_terminal` or `ProjectionEngine`.
- Creating one shell process per Enter.
- Rewriting terminal transport on Tokio/IOCP without profiling evidence.
- Modifying user PowerShell profiles, machine execution policy, registry or global PSReadLine installation.
- Bypassing EDR, WDAC, AppLocker or nested Job Object restrictions.
- Claiming that a Job Object is a security sandbox.
- Silently retrying or replaying a command after a shell integration failure.
- Shipping composer B without proof of the clean-input invariant.

## 19. Architectural rules protected by ADR

The following rules may not be changed without an accepted ADR:

1. Classic Terminal A ships independently from PowerShell composer B.
2. One long-lived shell process per terminal session; no per-Enter batch process.
3. One authoritative `TerminalSurfaceHandle`/`alacritty_terminal` grid and one terminal byte reader.
4. `ProjectionEngine` is a semantic observer, not a second VT parser/grid.
5. No unsafe Win32 FFI in `nexus-session`, `nexus-terminal` or `nexus-ui`; native handles stay behind `nexus-process`/patched PTY boundary.
6. Every managed Windows terminal shell is placed in its Job Object at `CreateProcessW` time; no uncontained fallback.
7. `SessionControl::drop` never performs blocking/native teardown; supervisor owns job, master close and finalization.
8. Reader EOF and child exit are independent; finalization is idempotent and output is drained or explicitly marked truncated.
9. Reader/writer workers and bounded queues remain until measured evidence justifies a change.
10. Shutdown/control path is independent from a full data queue; ETX and close cannot be lost to backpressure.
11. All Cargo dependency-resolving commands use the same prepared local patches/effective lock and `--locked` after preparation.
12. Local third-party patches are checksum-pinned, reproducible and never applied to Cargo registry cache.
13. No arbitrary `conpty.dll` loading and no bundled ConPTY binaries in MVP.
14. No PowerShell policy bypass, profile modification, global module installation or history privacy claim without proof.
15. Protocol version/capabilities/session identity/clean prompt/input ownership gate NativePrompt; A alone is insufficient.
16. Shell identity is resolved once and passed to the UI; UI never guesses Zsh for Windows.
17. Unknown Windows shell never receives POSIX path quoting or generated POSIX actions.
18. Private submit returns Unsupported before PTY write until a race-free suppression implementation is verified.
19. A failing or incompatible integration degrades to Classic without command replay or loss of shell availability.
20. Real Windows runtime/desktop QA is mandatory; compile success is not terminal acceptance.
21. Windows baseline and release compatibility claims must match the tested matrix.
22. Production auto-update, new OS/architecture targets and bundled ConPTY runtime require separate decisions.

## 20. Required ADRs and completion artifacts

Before or during implementation, create:

- `docs/adr/0028-windows-managed-pty-lifecycle.md`: ManagedJob, `PROC_THREAD_ATTRIBUTE_JOB_LIST`, supervisor ownership, rollback, close deadlines and rationale for rejecting uncontained fallback.
- `docs/adr/0029-portable-pty-windows-patch.md`: exact locked source/checksum, patch scope, loader policy, kill fix, dependency direction and upstream strategy.

Before enabling B, add a compatibility report to `docs/compatibility/windows-powershell.json` with exact OS release/build, `pwsh --version`, loaded PSReadLine version, clean-input spike results and pass/fail for each test. If no report is present or any required case is `NOT RUN`, B is disabled.

At the end of Stage A, add `docs/qa/windows-terminal-acceptance.md` and `docs/iteration_reports/windows-command-execution-v1-report.md`. Each row in W01–W25 must be `PASS`, `FAIL` or `NOT RUN`, with machine/OS/shell versions and artifact/log reference. Never mark an unexecuted test as passed.

## 21. Primary references

These references support platform/API facts; implementation choices remain those of this handbook.

- Microsoft, [Windows 11 release information](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information) — release identity/build/support status.
- Microsoft, [CreatePseudoConsole](https://learn.microsoft.com/en-us/windows/console/createpseudoconsole) and [Creating a pseudoconsole session](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session) — ConPTY flags, pipes and process startup.
- Microsoft, [ClosePseudoConsole](https://learn.microsoft.com/en-us/windows/console/closepseudoconsole) — close/drain behavior.
- Microsoft, [DLL search order](https://learn.microsoft.com/en-us/windows/win32/dlls/dynamic-link-library-search-order) — why bare-name DLL loading is not accepted.
- Microsoft, [UpdateProcThreadAttribute](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute) and [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) — atomic job-list startup and lifecycle.
- Microsoft, [TerminateProcess](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess) and [GenerateConsoleCtrlEvent](https://learn.microsoft.com/en-us/windows/console/generateconsolectrlevent) — kill return semantics and console-control limitations.
- Exact locked dependency: [`portable-pty 0.9.0` Windows child source](https://docs.rs/crate/portable-pty/0.9.0/source/src/win/mod.rs), [ConPTY source](https://docs.rs/crate/portable-pty/0.9.0/source/src/win/psuedocon.rs), [manifest](https://docs.rs/crate/portable-pty/0.9.0/source/Cargo.toml), [license](https://docs.rs/crate/portable-pty/0.9.0/source/LICENSE.md).
- Microsoft, [PowerShell 7.6 What's New](https://learn.microsoft.com/en-us/powershell/scripting/whats-new/what-s-new-in-powershell-76?view=powershell-7.6) — PowerShell 7.6.6 and bundled PSReadLine 2.4.5 in the current research snapshot.
- Microsoft, [PSReadLine release notes](https://learn.microsoft.com/en-us/powershell/module/psreadline/about/about_psreadline_release_notes) and [Set-PSReadLineKeyHandler](https://learn.microsoft.com/en-us/powershell/module/psreadline/set-psreadlinekeyhandler?view=powershell-7.6) — version and documented key binding contract.
- Microsoft, [PowerShell profiles](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_profiles?view=powershell-7.6), [Execution policies](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_execution_policies?view=powershell-7.6), and [about_Pwsh](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_pwsh?view=powershell-7.6) — profile order, policy and launch flags.
- Upstream regression reference: [wez/wezterm issue #6783](https://github.com/wez/wezterm/issues/6783) — DSR `CSI 6 n` and terminal host response behavior. Treat it as a regression reference, not proof that all `portable-pty 0.9.0` launches fail.
- Cargo, [resolver lockfile path](https://doc.rust-lang.org/cargo/reference/config.html#resolverlockfile-path); GitHub, [Actions security hardening](https://docs.github.com/en/actions/security-for-github-actions/security-guides/security-hardening-for-github-actions); Microsoft, [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool); RustSec, [Advisory Database](https://rustsec.org/).

## Final architectural commitment

A Windows user must be able to open a local tab and execute commands in a real Classic Terminal even when PowerShell integration is unavailable. The product must identify exactly which launch stage failed, never silently run an uncontained process, never replay a potentially executed command, and never confuse SSH askpass/file-picker gaps with local shell execution. The first release is complete when Stage A passes the Windows acceptance matrix and macOS regressions remain green. Stage B is an independently gated enhancement, not a prerequisite for command execution.
