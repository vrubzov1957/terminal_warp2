# Working document: iteration 156E — desktop packaging completeness

> Document status: in progress
> Started: 2026-12-09 · Last updated: 2026-12-09
> This is the iteration's memory. After context compaction, re-read it in full and compare it with `git status`. It must describe the real state of the working tree, not intentions.

## 1. Task

| # | Task item | Acceptance criterion (verifiable) | State | Evidence |
|---|---|---|---|---|
| 1 | Audit the macOS `.app` produced by `just package-macos` | The bundle and zip contain the GUI, daemon, CLI, nested `Nexus Server.app` and the static Linux helper; signatures and plists are valid | done | `verify-package.py macos` passed; `codesign --verify --deep --strict` passed; zip hashes match the bundle |
| 2 | Finish the Windows portable package | Stage contains `nexus-terminal.exe`, `nexus-daemon.exe`, `nexus.exe`, `ghostty-vt.dll`, `Resources/linux/x86_64/nexus-daemon`, assets and licenses; verifier passes | done | Windows `package-windows.sh`: verifier 13 checks; 24 archive members; executable hashes match |
| 3 | Add a Linux portable package | A new script stages the GUI, daemon, CLI, resources, desktop entry/icon and helper, then creates a `.tar.gz`; verifier passes | done | Built and verified on WSL Ubuntu 22.04: verifier 13 checks, 46 MB archive, live daemon+CLI e2e |
| 4 | Make hidden resources and helper discoverable in portable layouts | `Resources/...` next to the executable and `Resources/linux/<arch>` are checked by skills, Cactus and both helper resolvers | done (unit/code) | `linux_helper_candidates` plus tests; skills/Cactus portable roots added |
| 5 | Add a post-package verifier and static contracts | Packaging fails when a required runtime file or archive member is missing; static validation guards the markers | done | `scripts/verify-package.py`; `packaging_contracts()` in `static-validate.py` passed |
| 6 | Build release automation for all desktop targets | One helper job builds the shared static helper; macOS, Windows and Linux jobs download it, package and upload artifacts | done (workflow) | `.github/workflows/release.yml` |
| 7 | Verify on the real Windows host | Tests, release build, portable package, verifier and the visual harness run; screenshots are captured; regressions are fixed or recorded | done | 900/79/0 tests; package 13 checks; 25 captures and two 1920x1200/2000x1400 screenshots in session 1 |
| 8 | Documentation and report | 156E working document, report, CHANGELOG and README commands are current; no new ADR unless an architectural decision is made | done | `docs/iteration_reports/nexus-terminal-iteration-156E-report.md`, CHANGELOG, README; `check_report.py` passes |

States: `not started` · `in progress` · `partial (remaining: …)` · `done` · `unclear (question: …)` · `not done (reason: …)`

## 2. Initial repository state

- Branch and commit at start: `packaging/windows-linux`, based on `main` at `07f51f0` (`Let the daemon own the layout and the CLI mutate it`).
- Uncommitted changes at start (`git status`): none; the tree was clean.
- Previous iteration 156C-2 is committed and pushed; its macOS visual run and 903-test gate are recorded in the 156C report.
- `repo_recon.py` output: Rust workspace with GPUI/nexus crates, macOS and Windows packaging scripts, and a macOS-only release workflow.
- The Windows copy of this repository was on an older detached commit (`4914bc2`); it was fast-forwarded to `07f51f0` before testing.
- The existing macOS package in `dist/` was produced before this branch and was used as the first verifier target.

## 3. Code map

| File / module | Responsibility | What to change | What to verify |
|---|---|---|---|
| `scripts/verify-package.py` | Structural post-package verification | New; checks executable magic, required payloads, plists and archive members | macOS bundle passes; missing-file cases fail |
| `scripts/lib/package.sh` | Shared staging helper | New; stage `dist/linux-helper` or build it | macOS/Windows/Linux scripts source it |
| `scripts/package-macos.sh` | macOS bundle/zip | Require helper, verify signature and run verifier | Bundle and zip still valid |
| `scripts/package-windows.sh` | Windows portable folder/zip | Build and copy daemon + CLI, stage helper, update README, verify | Verifier passes on Windows |
| `scripts/package-linux.sh` | Linux portable folder/tar.gz | New; build GUI/daemon/CLI, stage resources, desktop entry, helper and archive | `bash -n`; Linux run and verifier |
| `crates/nexus-client/src/remote.rs` | Remote helper resolution | Check portable `Resources/linux` before the app-bundle parent; share candidates | Unit test |
| `crates/nexus-cli/src/commands/server.rs` | CLI helper resolution | Use the shared candidate list | `nexus-cli` check |
| `crates/nexus-skills/src/service.rs` | Bundled skill roots | Check `Resources/skills` next to the executable | Code review/build |
| `crates/nexus-cactus-runtime/src/lib.rs` | Bundled model/runtime roots | Check `Resources/...` next to the executable | Code review/build |
| `.github/workflows/release.yml` | Release artifacts | Helper job plus macOS/Windows/Linux package jobs | YAML review; real jobs pending |
| `scripts/visual_test.py` | Desktop visual harness | Add a Windows Popen/capture path and isolated data dirs; keep macOS PTY/CoreGraphics path unchanged | macOS smoke run; Windows launch/screenshots |
| `crates/nexus-app/Cargo.toml`, `crates/nexus-daemon/Cargo.toml` | Windows dependency graph | Keep `signal-hook` in `target.'cfg(unix)'.dependencies` (its use is Unix-only) | Windows build no longer compiles the C extension |
| `crates/nexus-domain/src/paths.rs` | App directories | `NEXUS_DATA_DIR`/`NEXUS_CONFIG_DIR`/`NEXUS_CACHE_DIR` overrides shared by GUI, daemon, CLI and stores | Unit/build; Windows isolation |
| `scripts/static-validate.py` | Repository contracts | Add `packaging_contracts()` | Static validation passes |
| `Justfile`, `Makefile`, `README.md` | Developer entry points/docs | Add `package-linux`, document all package commands | `just --list`, static validation |

## 4. Hypotheses and checks

| # | Hypothesis about the cause | How to check | Result | Conclusion |
|---|---|---|---|---|
| H1 | The Windows package omits the daemon and CLI | Read `package-windows.sh` and list `dist/Nexus Terminal` | Confirmed: only `nexus-terminal.exe` and `ghostty-vt.dll` were copied | confirmed |
| H2 | Portable helper lookup only checks the macOS app layout | Read `find_remote_helper` and `find_helper` | Confirmed: both checked `executable_dir.parent()/Resources/linux`, not `executable_dir/Resources/linux` | confirmed |
| H3 | Portable `Resources` next to the exe is not searched by skills/Cactus | Read `bundled_skill_roots` and `discover_*` | Confirmed: both went to the parent directory first | confirmed |
| H4 | The visual harness is macOS-only | Read `visual_test.py` for `pty`, `fcntl`, CoreGraphics/Swift | Confirmed: PTY and window discovery are Unix/macOS-specific; a Windows `Popen`/capture path was added without changing macOS | fixed in 156E |

## 5. Work plan

- [x] Step 1 — Add the shared Linux-helper staging helper and post-package verifier.
- [x] Step 2 — Fix portable helper and `Resources` resolution in the client, CLI, skills and Cactus.
- [x] Step 3 — Add daemon + CLI + helper to the Windows package and verify it.
- [x] Step 4 — Add the Linux portable package script and `just package-linux`/`make package-linux`.
- [x] Step 5 — Add the three-platform release workflow and static packaging contracts.
- [x] Step 6 — Run the real Windows test/build/package/harness and fix regressions.
- [x] Step 7 — Finish 156E docs/report/CHANGELOG. The branch remains unmerged; `main` is intentionally left at its previous commit for the user to review.

Markers: `[ ]` not started · `[~]` partial (state what remains) · `[x]` done

## 6. Decisions, risks, must-not-break

- Decision: packaging uses one shared x86_64 static Linux helper; the user explicitly accepted x86_64 only. No new ADR: this follows the existing remote-install design.
- Decision: release jobs build the helper once and download it into each package, instead of requiring Zig on the Windows and macOS packaging runners.
- Decision: keep Windows and Linux as portable runnable folders plus archives; do not add an installer or package-manager repository.
- Decision: the visual harness must gain a Windows launch/capture path without changing the macOS path. No new ADR unless the capture architecture itself changes.
- Risk: `package-windows.sh` now cross-builds the daemon with `vt-ghostty`; the DLL must be next to both exes.
- Risk: the Linux package depends on system X11/Wayland/font libraries; the README must name them.
- Must not break: the existing macOS signing/bundle, the 156C-2 layout tests, the visual harness macOS behavior, and the remote-helper ELF validation.
- Must not break: no host addresses or personal paths in `docs/**/*.md`.

## 7. Open questions

- Answered: the Windows runner builds the daemon and CLI; the full workspace test is green after the MSVC environment and native-prompt fixes.
- Open: does `visual-test-capture` render frames on Windows via GPUI? → the Windows visual run is the remaining evidence; if it does not, record the limitation.

## 8. Verification log

| Date and time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-09 | `python3 scripts/verify-package.py macos "dist/Nexus Terminal.app" --archive dist/Nexus-Terminal-macos-unsigned.zip` | passed | 15 checks; daemon, CLI, nested server app and helper present |
| 2026-12-09 | `codesign --verify --deep --strict "dist/Nexus Terminal.app"` | passed | ad-hoc signature valid |
| 2026-12-09 | `unzip -l dist/Nexus-Terminal-macos-unsigned.zip` | passed | required members present; hashes match the bundle |
| 2026-12-09 | `cargo test -p nexus-client --lib remote` | passed | 6 tests, including the new candidate-path test |
| 2026-12-09 | `scripts/cargo-nexus.sh check -p nexus-cli -p nexus-skills -p nexus-cactus-runtime` | passed | portable-path changes compile |
| 2026-12-09 | `python3 scripts/static-validate.py` | passed | `packaging_contracts()` active |
| 2026-12-09 | Windows `cargo test --workspace` | failed (compile) | `nexus-client` called macOS-only `launch_daemon` and Unix-only `nexus_process::current_uid`; both fixed with non-macOS/`not(unix)` fallbacks |
| 2026-12-09 | Windows `cargo test --workspace` (second run) | failed (environment) | `cl.exe` compiled `signal-hook` without `INCLUDE`/`LIB`; the SSH shell did not source `VsDevCmd.bat`. Re-running through the MSVC developer environment |
| 2026-12-09 | `just package-macos` | passed | release build; `verify-package.py macos` 15 checks; archive rewritten |
| 2026-12-09 | Windows `scripts/cargo-nexus.sh build -p clap_derive -p paste` via `VsDevCmd.bat` + explicit linker | passed | Git Bash's `/usr/bin/link.exe` was shadowing MSVC `link.exe`; `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` fixed proc-macro linking |
| 2026-12-09 | Windows `cargo test --workspace` (third run) | failed (compile) | `nexus whoami` still called Unix-only `nexus_process::current_uid`; now emits `null` on Windows |
| 2026-12-09 | Windows `cargo test --workspace` (fourth run) | 76 passed / 7 failed | All failures were `nexus-daemon/tests/daemon_client.rs`: the Windows named-pipe transport is a deferred `Unsupported` stub (ADR-0048) |
| 2026-12-09 | `scripts/cargo-nexus.sh test -p nexus-daemon --test daemon_client` | passed | 7 tests; `#![cfg(unix)]` matches the already-gated CLI e2e and the deferred Windows pipe |
| 2026-12-09 | Windows `cargo test --workspace` (fifth run) | 882 passed / 5 failed | `nexus-ui::launch` tests compared a canonical `\\?\C:\...` path with the product's stripped path |
| 2026-12-09 | `scripts/cargo-nexus.sh test -p nexus-ui launch::tests` | passed | 10 tests; the test helper now strips the Windows verbatim prefix like `validated_directory` |
| 2026-12-09 | Windows `cargo test --workspace` (sixth run) | 476 passed / 1 failed, then stop | `windows_powershell_completes_a_block_submitted_through_the_composer` raced the prompt: completed-block snapshot is still `InlinePassthrough` by design |
| 2026-12-09 | Windows `cargo test --workspace` (seventh run) | 476 passed / 1 failed, then stop | the verified-integration test also asserted NativePrompt before the prompt marker; all PowerShell waits now require both |
| 2026-12-09 | Windows `cargo test --workspace` (eighth run) | passed | 900 passed / 79 suites / 0 failed; after the native-prompt wait fix |
| 2026-12-09 | `scripts/cargo-nexus.sh test --workspace` (macOS, final) | passed | 904 passed / 78 suites / 0 failed after all 156E code changes |
| 2026-12-09 | Windows `scripts/package-windows.sh` | passed | verifier 13 checks; zip 39,516,822 bytes / 24 members; executable hashes match the staged folder |
| 2026-12-09 | Windows visual harness from the SSH shell | failed (environment) | GPUI reported `cannot open windows while headless`: an SSH shell runs in session 0. The interactive console is session 1, so the harness is launched there with PsExec `-i 1` |
| 2026-12-09 | Windows visual harness in session 1 (first run) | failed (harness) | The GUI produced 80 capture frames, but `Popen.stdout.read(65536)` waited for a full buffer, so the startup marker was not seen until EOF. Windows now uses `read1` |
| 2026-12-09 | Windows visual harness in session 1 (final) | passed | exit 0; 25 captures; `initial.png` 1920x1200, `after.png` 2000x1400; `1..20` completed with exit 0 |
| 2026-12-09 | WSL Ubuntu 22.04 `scripts/package-linux.sh` | passed | Rust 1.99.1 + Zig 0.17.1; verifier 13 checks; x86-64 ELF GUI/daemon/CLI; static helper; 46 MB tar.gz |
| 2026-12-09 | WSL packaged `nexus version` / `whoami` / `ls` | passed | `nexus 0.3.0`, protocol 4, platform linux; a real daemon accepted both CLI calls over the packaged Unix socket |
| 2026-12-09 | `cargo fetch --locked --manifest-path Cargo.toml` (offline patcher context) | passed after lock fix | Root lock needed registry source/checksum entries for `gpui-base` and `alacritty_terminal` |
| 2026-12-09 | Windows `cargo test -p nexus-session --test windows_powershell_integration` | passed | 4 tests after waiting for the settled native prompt |
| 2026-12-09 | `git ls-files --eol` + `scripts/static-validate.py` | passed | the only CRLF file was `static-validate.py`; normalized to LF and added `.gitattributes` (`* text=auto eol=lf`, `.bat`/`.cmd` CRLF) |
| 2026-12-09 | `scripts/cargo-nexus.sh check -p nexus-app -p nexus-daemon` | passed | target-specific `signal-hook` still compiles on macOS |
| 2026-12-09 | `NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-vis-smoke --wait 4 --command 'echo harness-ok'` | passed | macOS PTY path unchanged: 11 app captures and `initial.png` |
| 2026-12-09 | `cargo metadata --offline --config 'resolver.lockfile-path="Cargo.lock"'` | passed | refreshed the tracked root lockfile for the `nexus-skills → nexus-domain` edge |
| 2026-12-09 | `python3 scripts/static-validate.py` | passed | 85,497 files; packaging and lockfile contracts satisfied |
| 2026-12-09 | `python3 -m py_compile scripts/visual_test.py` | passed | Windows Popen/capture path added; macOS PTY path preserved |
| 2026-12-09 | `python3 scripts/visual_test.py --help` | passed | harness imports cleanly on macOS after the platform split |
| 2026-12-09 | `bash -n scripts/package-macos.sh scripts/package-windows.sh scripts/package-linux.sh scripts/lib/package.sh` | passed | shell syntax |

## 9. Step log

- 2026-12-09 — Audited the macOS bundle and zip; found and fixed the portable helper/Resources lookup gaps; added the shared helper staging and verifier; added Windows daemon/CLI/helper and Linux packaging; added release jobs and static contracts.
- 2026-12-09 — The first real Windows `cargo test --workspace` exposed two cross-platform compile errors: the client required macOS `launch_daemon` and Unix `current_uid`. Added a direct-spawn fallback for non-macOS and a PID-based owner token for non-Unix hosts.
- 2026-12-09 — Windows known-folder resolution ignores `HOME`, so the harness could not isolate data. Added `nexus_domain::paths` overrides (`NEXUS_DATA_DIR`, `NEXUS_CONFIG_DIR`, `NEXUS_CACHE_DIR`) and routed `AppConfig`, activity, output, history, SSH, project-workspace, skills and MCP stores through them.
- 2026-12-09 — Windows builds must run inside a Visual Studio developer environment. Git Bash prepends `/usr/bin`, whose GNU `link.exe` shadows the MSVC linker, and cc-rs needs `INCLUDE`/`LIB`; the test wrapper calls `VsDevCmd.bat` and pins `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER`.
- 2026-12-09 — Under the full parallel suite, the verified-integration test had the same class of race: it waited only for `NexusVerified` and then asserted `NativePrompt`. Every PowerShell wait now requires both the verified trust and the settled native prompt.
- 2026-12-09 — The PowerShell composer test asserted `NativePrompt` on the same snapshot that first carried the completed block. `command_started` sets `InlinePassthrough` deliberately and the next prompt marker restores `NativePrompt`, so the test now waits for that settled snapshot.
- 2026-12-09 — The next Windows run reached 882 passing tests. The 5 remaining failures were `nexus-ui::launch` tests that built their expected directory with raw `canonicalize`, which returns a `\\?\C:\...` verbatim path on Windows, while the product deliberately strips that prefix. The helper now applies the same `strip_verbatim_prefix`.
- 2026-12-09 — With the GUI finally running in session 1, the harness still reported a startup failure even though `application.log` had 45 seconds of real output and 80 capture frames. `BufferedReader.read(65536)` on a Windows pipe waits for a full buffer; switching the Windows reader to `read1(65536)` delivers the marker immediately.
- 2026-12-09 — The first Windows visual launch failed with GPUI's `cannot open windows while headless`. This is an SSH-session limitation, not an application bug: the host has an interactive console in session 1 (`query user`), and PsExec `-i 1` starts the same harness as the logged-in user on that desktop.
- 2026-12-09 — The Linux package was built for real on WSL Ubuntu 22.04. WSL root access installed the apt dependencies, Rust 1.99.1 and Zig 0.17.1; the build target was bind-mounted onto ext4 to avoid `/mnt/d` I/O, and SOCKS `172.24.240.1:2081` was used for the slow direct downloads. The verifier passed 13 checks, the GUI/daemon/CLI are x86-64 ELF, and the packaged daemon accepted `nexus whoami`/`nexus ls`.
- 2026-12-09 — The root `Cargo.lock` lacked registry source/checksum entries for the locally patched `gpui-base` and `alacritty_terminal`; the offline patcher runs outside the workspace, so it saw a stale lock. `cargo fetch` from `/tmp` restored them.
- 2026-12-09 — The Windows full suite reached the daemon tests. The 7 failures were the daemon/client end-to-end tests, which cannot run because `nexus-ipc::platform` deliberately returns `Unsupported` for Windows named pipes (ADR-0048). Gated that integration test with `#![cfg(unix)]`, matching the CLI e2e, and documented the Windows in-process limitation in the portable README.
- 2026-12-09 — `nexus whoami --json` built its principal with `nexus_process::current_uid` on every platform. Unix keeps the numeric uid; Windows reports `uid: null` because the peer socket has no uid.
- 2026-12-09 — `signal-hook` is used only by `#[cfg(unix)]` watchdog code but was an unconditional dependency of the GUI and daemon, forcing a native C build on Windows. Moved it to `target.'cfg(unix)'.dependencies` in both crates.
- 2026-12-09 — Gave `visual_test.py` a Windows launch path (Popen with piped stdout, `taskkill` cleanup, no native window probe, app-render captures as evidence) while keeping the macOS PTY/CoreGraphics path unchanged. Next: push the branch, re-run tests/build/package/harness on Windows, rebuild the macOS bundle, write the 156E report, then merge.

## 10. Remaining work

1. Commit and push `packaging/windows-linux`; check it out on the Windows host.
2. Run full Windows tests, package and the visual harness; fix failures.
3. Rebuild/verify the macOS app with `just package-macos`.
4. Write the 156E report and CHANGELOG entries; run `check_report.py`.
5. Merge to `main` only after Windows and macOS verification is green.

## 11. Handoff: Windows named pipe (ADR-0048)

**What is missing.** On Unix the GUI and CLI talk to `nexus-daemon` over a Unix domain
socket. On Windows the transport in `crates/nexus-ipc/src/platform.rs`
(`#[cfg(windows)] mod windows`) is a stub: `bind`, `connect` and `accept` return
`Unsupported`. The GUI therefore selects `backend=InProc` and keeps panes inside the GUI
process. `nexus-daemon.exe` and `nexus.exe` are in the portable package, but the daemon
cannot accept a client, and CLI commands that need the daemon (layout) do not work on
Windows. Closing the GUI ends its in-process sessions; there is no background reattach.

**What does work.** The Windows GUI, local terminals in in-process mode, the portable
package and verifier, and daemon-free CLI commands such as `nexus version` and
`nexus whoami`.

**To close it.**
1. Implement the Windows named pipe behind the existing `nexus_ipc::platform` API
   (`bind`, `connect`, `accept`, `try_clone`, timeouts, `shutdown_stream`,
   `remove_endpoint`).
2. Use `\\.\pipe\nexus-daemon-<account>` with the creating account's default ACL;
   handle EOF and peer disconnect cleanly.
3. Let the client spawn and talk to the daemon on Windows, then remove the in-process
   fallback path for normal launches.
4. Remove `#![cfg(unix)]` from `crates/nexus-daemon/tests/daemon_client.rs` and run the
   real daemon/client e2e on Windows.
5. Update the Windows package README (it currently states the in-process limitation).
6. Re-run on the real Windows host: `cargo test --workspace`, `package-windows.sh`, and the
   visual harness in the interactive session (PsExec `-i 1`).

**Why it was deferred.** ADR-0048 requires the Windows pipe to be implemented and
host-tested before the platform claims daemon-backed sessions. Iteration 156E was scoped
to packaging; the package ships the daemon and CLI for layout parity.

**Implementation plan.** `docs/working/nexus-terminal-iteration-156F-working.md` contains the
stage plan, the Windows named-pipe design, the unsafe-code decision, the test matrix and the
Windows/Linux/WSL verification setup. 156F must branch from `packaging/windows-linux` until
156E is merged.
