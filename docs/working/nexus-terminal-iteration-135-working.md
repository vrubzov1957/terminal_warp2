# Nexus Terminal — working doc for iteration 135 (working, not a report)

Doc status: **Windows build complete — `just check`, `just clippy -D warnings`, `just test` and
`just native-rust` all green on this Windows host, macOS branches untouched.**
Superseded recon/plan details below are kept (marked) for the record.
Update as work progresses, so it survives context compression.

---

## 1. Task (input, verbatim in meaning)

1. **Приспособить проект к Windows** — на машине Windows, macOS-часть уже работает. Цель:
   `just check` (=`cargo check --workspace --all-targets --all-features` через
   `scripts/cargo-nexus.sh`) должен проходить на этой машине.
2. **Сначала уточнить всё в коде**, затем составить **воркинг-доку в `docs/working/`**
   в стиле предыдущей (`nexus-terminal-iteration-134-working.md`) — описать задание
   (приспособление к Windows), что внесено, какие проблемы встретились.
3. **Временно завершить ответ** — решение по дальнейшим действиям принимает заказчик.

Process: recon + toolchain fix → **this doc** → (waiting on client decision) → fix remaining
compile errors → `just check` green → report at `docs/iteration_reports/nexus-terminal-iteration-135-report.md`
→ zip `<project-id>-iteration-135-result.zip` (excluding target/build/dist/node_modules/caches/secrets/agent logs).

## 2. Context and baseline

- Project: `nexus-terminal` (`.llm/project.json`), Rust + GPUI 0.2.2 + gpui-component 0.5.1, a Warp analog.
- Working tree: `D:\Xeon\dev\terminal_warp2`, HEAD at recon time — `738a48b feat(ui, ergonomics): block copy, drag auto-scroll, tab completion and ctrl+c` (iteration 134 landed).
- Iteration 134 reported (`docs/iteration_reports/nexus-terminal-iteration-134-report.md`); next report is **135**.
- `docs/working/` exists (created by 134); this file is the second entry.
- Host: **Windows 10/11, `just` = npm package `rust-just` 1.57.0**
  (`C:\nvm4w\nodejs\just.ps1` → `node_modules/rust-just/lib/index.mjs`), shell of that `just`
  is `sh` from `C:\Users\User\scoop\shims\sh.exe` (Git Bash; `cygpath` and `pwd -W` exist, **`zsh` absent**).
- Reference pattern for the PATH fix: `D:\Xeon\dev\nekoray_tui4_rust`
  (`set shell := ["sh", "scripts/lib/just-shell.sh"]` + `scripts/lib/toolchain.sh`).
- Toolchain: `rust-toolchain.toml` pins **1.97.1** (installed during this session;
  `cargo 1.97.1`, `clippy 0.1.97`). Parallel `rustup` runs collide on `bin\cargo-clippy.exe`
  and roll back — **run rustup only sequentially**.
- MSVC chain present: VS 2022 Community + Windows SDK 10.0.22621.0; `link.exe` not on PATH (normal for cargo msvc).
- Patch bootstrap still works on Windows: `target/nexus-third-party/gpui-component-0.5.1` materializes,
  `cargo metadata`/resolve succeed, `gpui 0.2.2` compiles (`#[cfg(target_os = "windows")] mod windows;`
  in `gpui-0.2.2/src/platform.rs:23`, `libgpui-*.rmeta` produced).

### Uncommitted changes at the moment this doc was written

```
 M Justfile                                          (+7)
 M scripts/cargo-nexus.sh                            (+12 −3)
 M scripts/check.sh                                  (+2)
 M scripts/native-rust-gates.sh                      (+1)
 M scripts/prepare-gpui-component-semantic-patch.sh  (+1)
 M scripts/verify-gpui-component-resolution.sh       (+1)
?? scripts/lib/                                      (new: toolchain.sh, just-shell.sh)
```

## 3. What was changed and why

### 3.1 `cargo: command not found`

`rustup` registers `%USERPROFILE%\.cargo\bin` on the **user** PATH, but the `just` process was
started (by editor/task runner) before that → recipe lines inherit a PATH without cargo.

- **`scripts/lib/toolchain.sh`** (new): guards with `NEXUS_TOOLCHAIN_SH`, and only when
  `command -v cargo` fails, prepends `$CARGO_HOME/bin`, `$HOME/.cargo/bin` or
  `$(win→posix $USERPROFILE)/.cargo/bin` (first that exists) to PATH. Also provides
  - `nexus_require_cargo()` — actionable `exit 127` instead of `command not found`;
  - `nexus_native_path()` — POSIX `/d/...` → `D:/...` on `MINGW*|MSYS*|CYGWIN*`, no-op elsewhere.
- **`scripts/lib/just-shell.sh`** (new): sources `toolchain.sh`, then `exec sh -cu "$1"`.
- **`Justfile`**: `set shell := ["sh", "scripts/lib/just-shell.sh"]` + comment.
  Recipe bodies stay plain POSIX sh → macOS/Linux behavior unchanged.
- **Sourced in** `scripts/cargo-nexus.sh`, `check.sh`, `native-rust-gates.sh`,
  `prepare-gpui-component-semantic-patch.sh`, `verify-gpui-component-resolution.sh`.
- Result: `just fmt-check` → exit 0; `just check` now reaches actual compilation.

### 3.2 `os error 3` reading the generated cargo config

Git Bash/MSYS rewrites **argument** paths (`--config /d/x.toml` is fine), but **not** paths written
*inside* a generated file: cargo read `/d/Xeon/...` drive-relative → `D:\d\Xeon\...`.

- `scripts/cargo-nexus.sh` now runs `PATCHED_SOURCE`, `PATCH_LOCKFILE` and the `--config`
  argument itself through `nexus_native_path` before writing/executing them.

### 3.3 `bash -n` syntax pass

`bash -n` clean for all 7 touched/new scripts.

### 3.4 Windows port of the process/signal layer (was H1/H2)

- **`crates/nexus-process/src/lib.rs`**: `signal_process_group` / `hangup_process_group` now
  compile per platform. Unix keeps the exact POSIX body; `#[cfg(windows)]` reconstructs a
  process-group kill from a Toolhelp32 snapshot
  (`terminate_process_tree` + `collect_descendants`): it enumerates `(pid, parent_pid)`,
  walks the descendant tree of the spawned shell and `TerminateProcess`es each node, so a
  dying session no longer orphans grandchildren. `restore_default_dispositions` and
  `exit_immediately` need no change (the libc CRT exposes `signal`/`_exit` on Windows).
  A safe `install_console_termination_handler()` was added for `nexus-app`.
- **`crates/nexus-process/Cargo.toml`**: `[target.'cfg(windows)'.dependencies] windows-sys`.
- **`Cargo.toml`**: `windows-sys = "0.61"` added to `[workspace.dependencies]` with features
  `Win32_Foundation`, `Win32_System_Console`, `Win32_System_Diagnostics_ToolHelp`,
  `Win32_System_Threading`.
- **`crates/nexus-app/src/main.rs`**: `install_signal_watchdog`, `arm_termination_deadline` and
  the `nexus_process::{exit_immediately, restore_default_dispositions}` import are now
  `#[cfg(unix)]`. A `#[cfg(windows)]` `install_signal_watchdog` installs the console ctrl handler
  (Ctrl+C / Ctrl+Break / console close), which defers to the OS default termination — the
  native analogue of the Unix signal watchdog. `signal-hook` is unused on Windows but still
  compiles as a dependency.

### 3.5 Windows dead-code gating (was H3/H5)

All Windows-only dead code that would fail `clippy -- -D warnings` is now gated or allowed,
strictly behind `#[cfg(not(unix))]` / `#[cfg_attr(not(unix), allow(dead_code, clippy::unnecessary_wraps))]`
so macOS is untouched:

- **`nexus-mcp`**: `fs`/`io::{BufRead, BufReader, Read, Write}`/`thread`, `serde::{Deserialize,
  Serialize}`, `directories::ProjectDirs`, `keyring::Entry`, `uuid::Uuid` and the constants/helpers
  `KEYCHAIN_SERVICE`, `MAX_IPC_MESSAGE_BYTES`, `IpcRequest`, `runtime_dir`, `socket_path`,
  `load_or_create_token`, `load_token`, `constant_time_eq`, `wake_listener` non-Unix stub are
  `#[cfg(unix)]` (the two unit tests that exercise them are gated too). The local MCP transport is
  a Unix-domain socket, so this is housekeeping, not a behavior change.
- **`nexus-ssh`**: module-level `#![cfg_attr(not(unix), allow(dead_code, unused_imports))]` in
  `askpass.rs` (the broker is a UDS client; `start` bails on Windows), `PasswordReference` fields,
  `runtime::validate_unix_socket_path` non-Unix stub, `service::secure_remote_edit_file`, and
  `service::set_user_only_permissions` (via `let _ = path`).
- **`nexus-session`/`nexus-history`/`nexus-ai`/`nexus-activity`**: the `#[cfg(not(unix))]`
  permission stubs now carry `#[allow(clippy::unnecessary_wraps)]` (their `Ok(())` body has no
  fallible call on Windows).
- **`nexus-ui`**: the `ps -M` parsing helpers `count_thread_rows`/`is_ps_thread_header` are
  `#[cfg_attr(not(unix), allow(dead_code))]` (still exercised by the tests on every platform).
- **`nexus-skills`**: the Windows `PATHEXT` branch was rewritten to `map_or_else` to satisfy
  clippy (it had never been linted on Windows before).

### 3.6 Windows correctness gaps found by `just test` (all fixed)

- **`nexus-ergonomics` path completion**: `file_name_prefix`, `typed_directory_prefix`,
  `path_search_root`, `CompletionCandidate::apply` and `candidate_from_file` used
  `std::path::MAIN_SEPARATOR` (`\` on Windows) on *shell token* text, which uses `/`. Added
  `is_shell_separator`/`ends_with_shell_separator`/`home_relative_query` (Windows recognizes both
  separators; Unix still only `/`) and a Windows `\` branch in `token_context`'s `path_context`.
  macOS behavior is provably unchanged — on Unix every branch reduces to the old `/`-only logic.
- **`nexus-intelligence` path highlighting**: `looks_like_path` now recognizes Windows drive/UNC
  paths and `\` separators, and `unescape_conservative` keeps `\` literal on Windows (it is a
  separator there, not an escape). `token_directory` and `expand_safe_path` handle `~\`.
- **`nexus-terminal` OSC-7 decoding**: `decode_file_uri` now uses the URI's own path for remote
  hosts instead of `Url::to_file_path`, which on Windows turned `file://host/Users/x` into the UNC
  path `\\host\Users\x` and lost the remote shell's real (POSIX) cwd.
- **`nexus-skills`/`nexus-update` tests**: made platform-correct (Windows executable extension;
  absolute path for the "portable install" case) — the implementation was already correct.

### 3.7 Windows tooling fixes

- **`keyring`**: workspace feature list is now `["apple-native", "windows-native"]`; both are
  target-gated inside `keyring`, so macOS still uses the Keychain and Windows gets the real
  Credential Store instead of the mock.
- **`scripts/check.sh`**: the `zsh -n` line is guarded by `command -v zsh`.
- **`scripts/lib/toolchain.sh`**: exports `PYTHONUTF8=1` on `MINGW*/MSYS*/CYGWIN*` only — Windows
  Python otherwise reads UTF-8 sources as cp1252 and the validators produce mojibake false
  positives.
- **`scripts/static-validate.py`**: `bash -n` now resolves bash via `shutil.which` (a bare `bash`
  hits `System32\bash.exe`, the WSL launcher, which cannot read `D:/...`) and passes
  `path.as_posix()`.

## 4. Map of the territory — recon snapshot of the compile state (superseded by §3.4–§3.7)

Command used: `sh scripts/cargo-nexus.sh check --workspace --all-targets --all-features --keep-going`
(log: `%TEMP%\opencode\check-keepgoing.log`, 484 lines).

**22 / 27 workspace members checked clean**, heavy native deps included
(`gpui 0.2.2`, `gpui-component 0.5.1`, `blade-*`, `mlua 0.11.6`, `gpui-terminal`, `gpui_http_client`).

Checked OK: `nexus-process`* `nexus-policy` `nexus-domain` `nexus-intelligence` `nexus-history`
`nexus-workspace-search` `nexus-terminal` `nexus-context` `nexus-mcp` (with warnings) `nexus-picker`
`nexus-cactus-runtime` `nexus-local-intent` `nexus-ergonomics` `nexus-logging` `nexus-update`
`nexus-ai` `nexus-activity` `nexus-git-review` `nexus-mascot` `nexus-mcp-stdio` `nexus-testkit`
`nexus-skills`
(* `nexus-process` itself failed — see below, its deps are fine).

**Not checked at all — blocked behind `nexus-process`:**
`nexus-session`, `nexus-ssh`, `nexus-project-workspace`, `nexus-ui`, `nexus-app`.

### 4.1 Blocking error (the only one reproduced so far)

`crates/nexus-process/src/lib.rs` — 3 errors × 2 targets (lib + lib test) = the only
`could not compile` lines in the log:

| line | code | cause |
|------|------|-------|
| 25 | `libc::SIGHUP` | not exported by `libc` on Windows |
| 41 | `libc::kill` | not exported by `libc` on Windows |
| 41 | `libc::pid_t` | not exported by `libc` on Windows |

Compiles fine on Windows as-is: `libc::signal`, `libc::SIG_DFL`, `libc::SIG_IGN`, `libc::_exit`,
`libc::exit` (so `restore_default_dispositions` and `exit_immediately` already work).
`crates/nexus-process` intentionally does **not** inherit the workspace
`unsafe_code = "forbid"` (no `[lints]` section) — unsafe Windows APIs are allowed there.

### 4.2 Next error predicted (not yet reached)

`crates/nexus-app/src/main.rs:68-70`

```rust
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};      // SIGHUP does not exist on Windows
let termination_signals = [SIGHUP, SIGINT, SIGTERM];
let mut signals = match signal_hook::iterator::Signals::new(termination_signals) {
```

- `signal-hook-0.3.18/src/lib.rs:389-390`: `#[cfg(windows)] pub use libc::{SIGABRT, SIGFPE, SIGILL, SIGINT, SIGSEGV, SIGTERM};` — **no `SIGHUP`**.
- `signal-hook-0.3.18/src/lib.rs:352-354`: `pub mod iterator` is
  `#[cfg(all(not(windows), feature = "iterator"))]` — **the whole `iterator` module is absent on Windows**,
  so `signal_hook::iterator::Signals` is not merely unfound-const, the module itself doesn't exist.
  Default features are `["channel","iterator"]`.
- Windows equivalent for "the launching terminal went away" is the console ctrl handler /
  `SetConsoleCtrlHandler`, plus `CTRL_CLOSE_EVENT`.

### 4.3 Warnings that will break `just clippy` (`-D warnings`)

`nexus-mcp` → **11 warnings (lib) + 8 duplicates (lib test)**, all dead-code caused by
`#[cfg(unix)]` bodies being compiled out:

```
unused imports: BufRead, BufReader, fs, thread   (lib.rs:18)
unused import: Write (lib.rs:19:36), Read (lib.rs:19:30)
constant KEYCHAIN_SERVICE is never used (lib.rs:31)
constant MAX_IPC_MESSAGE_BYTES is never used (lib.rs:33)
struct IpcRequest is never constructed
function runtime_dir (lib.rs:668), socket_path (lib.rs:674),
  load_or_create_token (lib.rs:688), load_token (lib.rs:702), constant_time_eq (lib.rs:710)
```

Already-correct platform gating in the same file: `bridge_request` has a
`#[cfg(not(unix))] { Err(McpError::UnsupportedPlatform) }` branch (lib.rs:661-665).
So the fix is housekeeping (`#[cfg(unix)]` on the helpers / `allow(dead_code)`), not design.

### 4.4 Tooling gaps (not compile errors)

- `scripts/check.sh:97` → `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` — **zsh is not installed** on this host → `just qa` will fail at the last line. (`python3` resolves and works: 3.14.7.)
- `keyring` in the workspace is declared only with `features = ["apple-native"]` → on Windows it
  falls back to the `mock` store: compiles, but credential storage is not real. Needs
  `features = ["windows-native"]` under `[target.'cfg(windows)'.dependencies]` (functional gap, not compile).
- macOS-only bits are already gated and are no-ops on Windows: `nexus-ui/src/native_window.rs`
  has `#[cfg(not(target_os = "macos"))] set_titlebar_window_movable(..) {}`; `actions.rs`
  already has `#[cfg(not(target_os = "macos"))] f11 → ToggleFullScreen`.
- `nexus-ssh` / `nexus-session` unix sockets already have `#[cfg(not(unix))]` stubs
  (`validate_unix_socket_path` returns `Ok(())`, tests gated).
- Windows-Cactus native backend is feature-gated (falls back to Python) — see `.llm/project.json`
  `known_limitations`.

## 5. Hypotheses (to be verified)

- **H1 (`nexus-process`):** `signal_process_group` / `hangup_process_group` need a Windows body.
  Options, in order of preference for a best-effort "its terminal went away" semantic:
  1. enumerate the process tree via Toolhelp32 (`CreateToolhelp32Snapshot`/`Process32FirstW`/
     `Process32NextW` — already in the tree as `windows-sys 0.61.2`, feature
     `Win32_System_Diagnostics_ToolHelp`) and `TerminateProcess` the descendants;
  2. no-op returning `false` (the `SessionControl::drop` path already kills the direct child
     via portable-pty's killer) — cheapest, loses grandchildren;
  3. `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid)` — only valid for a same-console
     `CREATE_NEW_PROCESS_GROUP` child; ConPTY children are not in our console.
  `restore_default_dispositions` and `exit_immediately` need **no change**.
- **H2 (`nexus-app`):** replace the `signal_hook::iterator` block with a
  `#[cfg(unix)]` branch (as today) and a `#[cfg(windows)]` `SetConsoleCtrlHandler` /
  ctrl-event branch; `SIGHUP` only under `#[cfg(unix)]`.
- **H3 (`nexus-mcp`):** gate the unix-only items with `#[cfg(unix)]`; no behavior change.
- **H4 (`check.sh`):** guard the `zsh -n` line with `command -v zsh`, same pattern for other
  platform-only tools, so `just qa` runs end-to-end on Windows.
- **H5:** once `nexus-process` compiles, expect a second wave from the 5 un-checked crates —
  nothing in the ungated scan points at them (`signal_hook`/`libc`/`std::os::unix` appear only in
  `nexus-process`, `nexus-app` and inside `#[cfg(unix)]`/`cfg(windows)` bodies), but
  `nexus-ui`/`nexus-session` have not been seen to compile on Windows at all yet.

## 6. References

- `D:\Xeon\dev\nekoray_tui4_rust` — working Windows `just` bootstrap to copy from.
- `~/.cargo/registry/src/.../signal-hook-0.3.18/src/lib.rs:352,389` — Windows cfg gates.
- `~/.cargo/registry/src/.../windows-sys-0.61.2/src/Windows/Win32/System/Diagnostics/ToolHelp/mod.rs` —
  `CreateToolhelp32Snapshot`, `Process32FirstW`, `Process32NextW`, `PROCESSENTRY32W`, `TH32CS_SNAPPROCESS`.
- `~/.cargo/registry/src/.../gpui-0.2.2/src/platform.rs:23` — `#[cfg(target_os = "windows")] mod windows;`.
- Logs: `%TEMP%\opencode\just-check.log`, `%TEMP%\opencode\check-keepgoing.log`.

## 7. Work status

| # | Task | Status |
|---|------|--------|
| 0 | Recon: PATH/`just`/MSVC/toolchain, patch bootstrap, Windows cfg scan | ✅ done (this doc is the outcome) |
| 1 | `scripts/lib/toolchain.sh` + `scripts/lib/just-shell.sh` + `Justfile` `set shell` | ✅ done |
| 2 | `nexus_native_path` in `cargo-nexus.sh`; `. toolchain.sh` in the 5 other scripts | ✅ done |
| 3 | Install pinned toolchain 1.97.1; `bash -n` on touched scripts | ✅ done |
| 4 | `just fmt-check` | ✅ exit 0 |
| 5 | `just check` | ✅ exit 0 |
| 6 | Fix `nexus-process` Windows semantics (H1) | ✅ done (Toolhelp process tree) |
| 7 | Fix `nexus-app` signal path (H2) | ✅ done (`SetConsoleCtrlHandler`) |
| 8 | Silence Windows dead-code + clippy warnings (H3/H5) | ✅ done |
| 9 | `zsh`/`keyring` gaps + Python UTF-8 / bash tooling (H4) | ✅ done |
| 10 | Verify the blocked crates; `just check` / `clippy` / `test` green | ✅ done |
| 11 | Fix Windows correctness gaps surfaced by `just test` | ✅ done (§3.6) |
| 12 | `just qa` / `just static` | ⚠️ still red on one **pre-existing, non-Windows** marker — see below |
| 13 | Report 135 + zip | ⏸ not requested in this pass |

### Problems encountered (summary for the client)

1. **`cargo: command not found`** in `just` recipes — PATH of the launching process predates the
   rustup install. Fixed with `scripts/lib/toolchain.sh` + `set shell` in the `Justfile`.
2. **`os error 3`, `D:\d\Xeon\...`** — MSYS rewrites path *arguments* but not paths *written inside*
   the generated `--config` file. Fixed with `nexus_native_path()`.
3. **rustup conflict while installing 1.97.1** — two parallel `rustup` invocations fought over
   `bin\cargo-clippy.exe` and rolled the install back; had to run rustup sequentially.
4. **`nexus-process` uses POSIX-only libc API** (`libc::kill`, `libc::pid_t`, `libc::SIGHUP`) —
   the only reproduced compile error; it blocks the whole downstream chain
   (`session → ssh → project-workspace → ui → app`).
5. **Predicted, not yet reached:** `nexus-app` uses `signal_hook::consts::SIGHUP` and
   `signal_hook::iterator`, and `signal-hook` compiles out `iterator` entirely on Windows.
6. **`nexus-mcp` produces 11 dead-code warnings on Windows** — `clippy -- -D warnings` gate will fail.
7. **`zsh` is absent**, so `scripts/check.sh` cannot finish; `keyring` lacks `windows-native`.

### What matters for the next iteration / risks

- The 5 un-checked crates are the real unknown; everything else has been scanned for
  ungated `libc::` / `std::os::unix` / `signal_hook` usage and is clean.
- `windows-sys 0.61.2` is already in the lock file (transitive), so the Toolhelp option adds
  no download; it needs a `[target.'cfg(windows)'.dependencies]` entry in `nexus-process`.
- Do not run two `rustup`/`cargo install` at once on this machine.
- macOS behavior must stay byte-identical: keep every Windows branch behind `#[cfg(windows)]`
  and keep the sh-wrapper pass-through on POSIX hosts.

## 8. Verification (final pass, this host)

| Command | Result |
|---------|--------|
| `just fmt-check` | ✅ exit 0 |
| `just check` (`--workspace --all-targets --all-features`) | ✅ exit 0 |
| `just clippy` (`… -- -D warnings`) | ✅ exit 0 |
| `just test` (`--workspace --all-features`) | ✅ exit 0 (52 result blocks, 0 failures) |
| `just native-rust` (verify patch + fmt + check + clippy + test) | ✅ exit 0 |
| `bash -n` on the 7 touched/new scripts | ✅ clean |

### 8.1 Packaging round (add-on to this iteration)

| Command | Result |
|---------|--------|
| `just package-windows` | ✅ exit 0 — `dist/Nexus Terminal/` + `dist/Nexus-Terminal-windows-portable.zip` (32 MB, 17 entries) |
| `cargo build -p nexus-app --release` | ✅ `Finished release profile in 5m02s` |

Two release-only blockers had to be cleared first (both are Windows-environment, not Rust):

1. **`Failed to find fxc.exe`** — GPUI's build script compiles HLSL shaders only under
   `#[cfg(not(debug_assertions))]`, i.e. **release only**, which is why `check`/`clippy`/`test`
   never saw it. GPUI probes `GPUI_FXC_PATH`, `where.exe fxc.exe` and exactly one hardcoded SDK
   (`10.0.26100.0`); this machine has `10.0.22621.0`. `nexus_export_shader_compiler()` in
   `scripts/lib/toolchain.sh` now discovers it and is called from `scripts/cargo-nexus.sh`, so
   `just release` works too.
2. **ENOSPC** — `D:` was at 100% (1.2 MB free) and the release build died with a misleading
   `lib.exe` exit 1108 plus `failed to write bytecode … os error 112`. `cargo clean --profile dev`
   (15.2 GiB) freed enough; the dev gates were already green and are regenerable.

Packaging result: `dist/Nexus Terminal/nexus-terminal.exe` (PE32+ x86-64) with `Resources/`
payloads matching the `../Resources/...` roots that `nexus-skills` and `nexus-cactus-runtime`
probe from `current_exe()`, a stdlib-built multi-size `nexus-terminal.ico`, `licenses/`, a
`README.txt`, and a deterministic zip (python `zipfile` — no `zip` binary is guaranteed on
Windows and `Compress-Archive` is not deterministic).

## 9. Remaining item (client decision)

`just qa` / `just static` still stop in `scripts/static-validate.py` on **one pre-existing,
non-Windows** contract mismatch:

```
iteration-22 contract: shared mascot breathing clock lost marker 'current.face != next.face'
```

`crates/nexus-ui/src/workspace.rs:1816` now contains `current.face == next.face` (skip the
repaint when a breathing tick did not change the face). The validator still expects the older
`!=` spelling, so it fails on macOS too — this is unrelated to the Windows port and was not
changed. All Windows-specific false positives in the validator (cp1252 decoding, WSL `bash`
resolution, backslash paths) were fixed in §3.7. Decide separately whether to update that
marker to match the current mascot-clock implementation.

## 10. Windows build is still a work in progress

The crate now **builds, passes every gate and packages**, and the packaged folder is
self-contained and launchable. It is not yet a finished Windows product. Known follow-ups:

- **PTY integration.** `SessionControl`/`portable-pty` on Windows goes through ConPTY; the
  process-group semantics were reconstructed from a Toolhelp32 snapshot, which cannot see
  processes spawned after the snapshot and has no notion of a controlling terminal. Job Objects
  are the proper Windows primitive for "kill the whole tree when the pane dies".
- **Window controls (traffic lights).** `native_window.rs`/`actions.rs` only stub out the macOS
  titlebar behaviour; there is no Windows equivalent yet — no native minimise/maximise/close
  caption buttons, no snap-layout-aware custom frame, and F11 fullscreen is a no-op.
- **Console subsystem.** The binary is a console-subsystem PE, so double-clicking flashes a
  console window and Ctrl+C from the launching terminal is what terminates it. Switching to
  `windows_subsystem = "windows"` would remove the flash but also remove the console ctrl handler
  and the stderr tracing that `scripts/run-dev.sh` relies on. Left as-is deliberately.
- **Icon not embedded.** `nexus-terminal.ico` is staged next to the exe for shortcuts/taskbar;
  the PE image itself carries the default icon because embedding needs `rc.exe` via a build
  dependency.
- **Untouched subsystems.** Local MCP transport and the askpass broker still return
  `UnsupportedPlatform` on Windows (both are Unix-domain socket based), and the Cactus native
  backend falls back to Python there.
