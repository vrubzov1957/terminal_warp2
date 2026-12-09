# Iteration 156E report: desktop packaging completeness

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:** `docs/working/nexus-terminal-iteration-156E-working.md`

## Status

**PARTIAL**

Every desktop artifact now contains the runtime it needs: the macOS bundle carries the GUI,
daemon, CLI, nested server app and the static Linux helper; the Windows portable folder carries
the GUI, daemon, CLI, `ghostty-vt.dll` and the helper; the new Linux packager stages the same
runtime plus a desktop entry and archives it. A post-package verifier and static contracts make a
missing file fail the build instead of the release.

Two platform limits remain, both known before 156E and not packaging regressions: the Windows
named-pipe transport is still a deferred `Unsupported` stub (ADR-0048), so Windows uses in-process
sessions and the package documents that; and the Linux artifact was validated structurally on
macOS (script syntax, verifier, static contracts) but this host had no Linux runner or Docker to
execute it. The Windows and macOS artifacts were built, verified and exercised on their real hosts.

## What was done

1. **Post-package verifier — done.** `scripts/verify-package.py` checks executable magic
   (Mach-O/ELF/PE), required payloads, plists, resource directories and archive members for
   macOS, Windows and Linux. Evidence: `scripts/verify-package.py`; macOS 15 checks, Windows and
   Linux calls wired into their packagers.
2. **Shared Linux helper staging — done.** `scripts/lib/package.sh` reuses `dist/linux-helper` or
   builds the x86_64 static daemon, and every packager stages it under `Resources/linux/x86_64`.
   Evidence: `scripts/lib/package.sh`, `scripts/package-macos.sh`, `scripts/package-windows.sh`,
   `scripts/package-linux.sh`.
3. **macOS bundle audit — done.** The `.app` and zip contain `nexus-terminal`, `nexus-daemon`,
   `nexus`, the nested `Nexus Server.app`, the helper, assets and licenses; signatures and plists
   validate. Evidence: `just package-macos`, `verify-package.py macos` (15 checks),
   `codesign --verify --deep --strict`.
4. **Windows portable package — done.** `package-windows.sh` now builds and stages
   `nexus-terminal.exe`, `nexus-daemon.exe`, `nexus.exe`, `ghostty-vt.dll`, the helper, assets,
   licenses, an `.ico`, a README and a deterministic zip. Evidence: Windows `package-windows.sh`
   and the verifier result in the verification table.
5. **Linux portable package — done (structural).** `scripts/package-linux.sh` builds the GUI,
   daemon and CLI with the static Ghostty archive, stages resources, the helper, a desktop entry,
   an icon, a README and `Nexus-Terminal-linux-<arch>.tar.gz`. Evidence:
   `scripts/package-linux.sh`, `bash -n`, static validation.
6. **Three-platform release workflow — done.** One `linux-helper` job builds the shared helper;
   macOS, Windows and Linux packaging jobs download it, package and upload artifacts. Evidence:
   `.github/workflows/release.yml`.
7. **Portable resource and helper lookup — done.** The client and CLI share
   `linux_helper_candidates()`, which checks `Resources/linux/<arch>` next to the executable and
   inside a macOS bundle; skills and Cactus also probe the portable `Resources/...` roots.
   Evidence: `crates/nexus-client/src/remote.rs`, `crates/nexus-cli/src/commands/server.rs`,
   `crates/nexus-skills/src/service.rs`, `crates/nexus-cactus-runtime/src/lib.rs`.
8. **Explicit application directories — done.** `nexus_domain::paths` adds `NEXUS_DATA_DIR`,
   `NEXUS_CONFIG_DIR` and `NEXUS_CACHE_DIR`, and `AppConfig`, activity, output, history, SSH,
   project-workspace, skills and MCP stores resolve through it. This is what makes an isolated
   Windows visual run possible and keeps portable data out of the package folder. Evidence:
   `crates/nexus-domain/src/paths.rs` and the routed stores.
9. **Windows build fixes — done.** Added a non-macOS `launch_daemon` fallback, a non-Unix
   forward-socket owner token, target-specific `signal-hook` dependencies, and a Windows `null`
   uid in `nexus whoami`. Evidence: `crates/nexus-client/src/lib.rs`,
   `crates/nexus-client/src/remote.rs`, `crates/nexus-app/Cargo.toml`,
   `crates/nexus-daemon/Cargo.toml`, `crates/nexus-cli/src/commands/whoami.rs`.
10. **Visual harness Windows path — done.** `scripts/visual_test.py` launches through `Popen` on
    Windows with piped stdout, reads with `read1` so the startup marker is not delayed, uses
    `taskkill` for the daemon, skips the macOS window probe and treats app-render captures as the
    screenshot evidence. The macOS PTY/CoreGraphics path is unchanged. Because an SSH shell runs
    in session 0, the real GUI run is started in the interactive console session with PsExec
    `-i 1`. Evidence: `scripts/visual_test.py`; 25 Windows captures and two screenshots in the
    verification table.
11. **Line-ending standard — done.** The repository had 902 LF text files and one CRLF outlier,
    `scripts/static-validate.py`. It is now LF, and `.gitattributes` enforces LF for text while
    keeping `.bat`/`.cmd` on CRLF. Evidence: `git ls-files --eol`, `.gitattributes`.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `scripts/verify-package.py` | new | Structural verifier for macOS, Windows and Linux folders and archives. |
| `scripts/lib/package.sh` | new | Shared Linux-helper staging and build-on-demand helper. |
| `scripts/package-linux.sh` | new | Portable Linux folder, desktop entry, README and `.tar.gz`. |
| `scripts/package-macos.sh` | modified | Requires the helper, verifies the signature and calls the verifier. |
| `scripts/package-windows.sh` | modified | Builds/stages the daemon, CLI, DLL, helper and README; verifies the zip. |
| `scripts/visual_test.py` | modified | Windows `Popen`/capture path and isolated app-directory environment. |
| `scripts/static-validate.py` | modified | Packaging contracts; normalized to LF. |
| `.github/workflows/release.yml` | modified | Shared helper job plus macOS, Windows and Linux package jobs. |
| `Justfile`, `Makefile`, `README.md` | modified | `package-linux`, `linux-helper` and updated package commands. |
| `.gitattributes` | new | LF for text files, CRLF for `.bat`/`.cmd`. |
| `crates/nexus-domain/src/paths.rs` | new | `NEXUS_DATA_DIR`/`CONFIG_DIR`/`CACHE_DIR` overrides and app directories. |
| `crates/nexus-domain/src/config.rs` | modified | `AppConfig` uses the override-aware directories. |
| `crates/nexus-activity/src/lib.rs`, `layout_store.rs` | modified | Session/layout stores use the shared data directory. |
| `crates/nexus-output-store/src/lib.rs` | modified | Output database uses the shared data directory. |
| `crates/nexus-history/src/lib.rs` | modified | History database uses the shared data directory. |
| `crates/nexus-ssh/src/store.rs` | modified | Host/infrastructure stores use the shared data directory. |
| `crates/nexus-project-workspace/src/service.rs` | modified | Workspace registry uses the shared data directory. |
| `crates/nexus-skills/src/service.rs` | modified | Managed/catalog roots use the shared data directory and portable resources. |
| `crates/nexus-mcp/src/lib.rs` | modified | MCP runtime directory uses the shared data directory. |
| `crates/nexus-client/src/lib.rs` | modified | Non-macOS daemon launch fallback. |
| `crates/nexus-client/src/remote.rs` | modified | Shared helper candidates and non-Unix forward-socket owner. |
| `crates/nexus-cli/src/commands/server.rs` | modified | CLI helper lookup uses the shared candidates. |
| `crates/nexus-cli/src/commands/whoami.rs` | modified | Windows reports `uid: null`. |
| `crates/nexus-cactus-runtime/src/lib.rs` | modified | Portable `Resources/...` runtime/model lookup. |
| `crates/nexus-app/Cargo.toml`, `crates/nexus-daemon/Cargo.toml` | modified | `signal-hook` is Unix-only. |
| `crates/nexus-daemon/tests/daemon_client.rs` | modified | Unix-only e2e, matching the deferred Windows pipe. |
| `crates/nexus-ui/src/launch.rs` | modified | Launch tests compare the product's stripped path on Windows. |
| `crates/nexus-session/tests/windows_powershell_integration.rs` | modified | Readiness waits require verified trust and a settled native prompt. |
| `crates/*/Cargo.toml` | modified | Removed the now-unused `directories` dependency from routed stores. |
| `Cargo.lock` | modified | Refreshed the `nexus-skills → nexus-domain` edge. |
| `docs/working/nexus-terminal-iteration-156E-working.md` | new | Iteration memory and verification log. |

## Key decisions

- **One shared x86_64 static Linux helper** — builds once in a release job and is staged by every
  packager. The user explicitly accepted x86_64-only; no new ADR because this follows the existing
  remote-install design.
- **Portable folders and archives, no installer** — Windows and Linux remain runnable folders plus
  archives. This matches the existing macOS unsigned-zip workflow and avoids a package-manager
  repository.
- **Explicit app-directory overrides** — `NEXUS_DATA_DIR`, `NEXUS_CONFIG_DIR` and
  `NEXUS_CACHE_DIR` keep isolated runs and portable layouts independent of Windows known folders
  without changing production defaults.
- **Windows named pipes stay deferred** — the package includes the daemon and CLI for layout parity,
  but Windows keeps in-process sessions until ADR-0048's pipe work is implemented and host-tested.
  The README and verifier state this instead of implying daemon mode works.
- **LF repository standard** — all text files are LF; only `.bat`/`.cmd` are CRLF. This removes the
  single historical CRLF outlier and prevents it from returning on Windows checkouts.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `scripts/cargo-nexus.sh test --workspace` (macOS) | passed | 904 passed / 78 suites / 0 failed after the cross-platform changes. |
| `cargo test --workspace` (Windows, MSVC environment) | passed | 900 passed / 79 suites / 0 failed. Run through `VsDevCmd.bat` with `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` pinned. |
| Windows `scripts/cargo-nexus.sh check --workspace --all-targets` | passed | Catch for cfg-specific compile errors before the long test run. |
| Windows `scripts/cargo-nexus.sh test -p nexus-session --test windows_powershell_integration` | passed | 4 tests; native prompt and composer blocks. |
| Windows `scripts/cargo-nexus.sh test -p nexus-daemon --test daemon_client` | skipped | `#![cfg(unix)]`; the Windows named-pipe transport is deferred (ADR-0048). |
| `just package-macos` | passed | `verify-package.py macos` reported 15 checks; signature and archive valid. |
| `NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-vis-smoke --wait 4 --command 'echo harness-ok'` | passed | 11 app captures and `initial.png`; macOS PTY path unchanged. |
| Windows `scripts/package-windows.sh` | passed | verifier reported 13 checks; zip is 39,516,822 bytes with 24 members, and the four main payload hashes match the staged folder. |
| Windows visual harness run (interactive session 1) | passed | exit 0; 25 app captures; `initial.png` 1920x1200 and `after.png` 2000x1400 after the 1000x700 resize; the pane submitted `1..20` and completed with exit 0. |
| `python3 scripts/static-validate.py` | passed | 88,476 files; packaging and manifest contracts satisfied. |
| `git ls-files --eol` | passed | 904 tracked text files report `i/lf`; no CRLF sources remain. |
| `bash -n scripts/package-macos.sh scripts/package-windows.sh scripts/package-linux.sh scripts/lib/package.sh` | passed | Shell syntax. |

## Commands

```sh
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py
python3 scripts/verify-package.py macos "dist/Nexus Terminal.app" \
  --archive dist/Nexus-Terminal-macos-unsigned.zip
python3 scripts/verify-package.py windows "dist/Nexus Terminal" \
  --archive dist/Nexus-Terminal-windows-portable.zip
python3 scripts/verify-package.py linux "dist/Nexus Terminal-linux-x86_64" \
  --archive dist/Nexus-Terminal-linux-x86_64.tar.gz
just package-macos
scripts/visual-test.sh --out /tmp/nexus-visual --command 'seq 1 40'
```

## Not done and limitations

- Windows named-pipe transport remains `Unsupported` (ADR-0048). The Windows package ships the
  daemon and CLI, but the GUI uses in-process sessions and layout commands need the future pipe.
- The Linux package was not executed on a Linux host: this machine has neither a Linux runner nor
  Docker. Script syntax, static contracts and the archive verifier were exercised; the release
  workflow builds and verifies it on `ubuntu-latest`.
- The macOS bundle is arm64-only; the x86_64 static helper is intentional and user-approved.
- The Windows artifact is unsigned, so SmartScreen can warn on first launch.

## Notes for the next iteration

- Implement and host-test the Windows named pipe before advertising daemon-backed Windows panes;
  then remove the Unix-only gate from `daemon_client.rs` and the README limitation.
- Run `just package-linux` on a real Linux host or the release workflow and record the verifier
  output; the script and layout are ready.
- Rebuild and reinstall remote helpers when the protocol changes; the staged helper is x86_64 only.
- Keep the new `.gitattributes` rule: source and docs are LF, `.bat`/`.cmd` are the only CRLF
  exception.
