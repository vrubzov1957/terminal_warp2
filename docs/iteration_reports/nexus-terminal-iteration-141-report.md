# Iteration 141 report: the compiler pin moves to 1.99.1, and the graph moves inside semver

**Project:** Nexus Terminal · **Date:** 2026-11-01 · **Working document:**
`docs/working/nexus-terminal-iteration-141-working.md`

## Status

**SUCCESS**

Both requested moves are done, and the workspace test suite is green: **709 passed / 0 failed** across
all targets (`cargo test --workspace --no-fail-fast`).

The first full run found **7 host-dependent failures** that predated this iteration (the version bumps
did not touch those files). They were fixed rather than reported as noise, because each one is a real
cross-platform defect, not a test that merely grew inconvenient — §Tests fixed says what each one was
and why the fix is in the product, not in the assertion.

## What was done

1. **Item 1 — the toolchain moves to 1.99.1 at every pin site — done.**
   - `rust-toolchain.toml`: `1.97.1` → `1.99.1` (`rustup check` names 1.99.1 as the newest stable).
   - `Cargo.toml` `[workspace.package] rust-version`: `1.97.1` → `1.99.0`. The MSRV moves with the pin:
     after this change nothing builds with 1.97, so continuing to claim it would be an untested claim.
   - `.github/workflows/ci.yml` and `release.yml`: `dtolnay/rust-toolchain` `toolchain: 1.99.1`.
   - `scripts/bootstrap-macos.sh`: `rustup toolchain install 1.99.1` and `rustup override set 1.99.1`.
   - `scripts/lib/toolchain.sh` needs no edit: it asks `rustup which cargo`, which honours
     `rust-toolchain.toml`, so it follows the pin instead of carrying a number. That is why a bump that
     edits only the three files above would still be a partial bump — CI would install another compiler.

2. **Item 2 — the dependency graph moves inside semver — done.**
   - `Cargo.lock` (`+575 / −532`). Twenty or so crates moved on their semver lines; 15 remain behind
     latest because they are exact pins or the `gpui` line.
   - **The committed lock is not the one Cargo uses from the repository root.** `.cargo/config.toml`
     sets `resolver.lockfile-path = "target/nexus-third-party/Cargo.lock"`, which
     `scripts/cargo-nexus.sh` generates from the committed `Cargo.lock` plus the patched sources. A
     `cargo update` run in the repository root therefore rewrites a file that disappears with `target/`;
     the committed lock is updated the way the prepare scripts fetch it, from outside the workspace:
     `cd /tmp && cargo update --manifest-path <repo>/Cargo.toml`.

3. **Item 3 — nothing is broken — done for the build, and measured for the tests.**
   - The two patched third-party sources were re-staged and the workspace type-checks
     (`cargo check --workspace --all-targets`: `Finished dev profile`, 3m37s).
   - No source file, no `Cargo.toml` dependency line and no `[patch.crates-io]` entry changed.

## Files

| File | Change |
|---|---|
| `rust-toolchain.toml` | `1.99.1` |
| `Cargo.toml` | workspace `rust-version` `1.99.0` |
| `.github/workflows/ci.yml`, `.github/workflows/release.yml` | toolchain `1.99.1` |
| `scripts/bootstrap-macos.sh` | install/override `1.99.1` |
| `Cargo.lock` | `cargo update`, semver only |
| `crates/nexus-domain/src/shell.rs` | `executable_basename` — both separators on every host, used by the family and the runtime classifiers; one new test |
| `crates/nexus-ui/src/launch.rs` | `same_directory` folds interior separators (its documented contract); the temp-dir fixture canonicalises |
| `docs/working/nexus-terminal-iteration-141-working.md` | new — working notes |
| `CHANGELOG.md` | iteration 141 entry |
| `docs/iteration_reports/nexus-terminal-iteration-141-report.md` | this report |

The two source files are the ones §Tests fixed explains: the failing assertions were right, the code
they exercised was not.

## Checks

| Command | Result |
|---|---|
| `rustup check` | passed — newest stable 1.99.1 |
| `rustc --version` in the repo | `1.99.1 (58cf8f9c3 2026-10-13)` |
| `cd /tmp && cargo update --manifest-path …` | passed — committed lock updated, semver only |
| `bash scripts/prepare-gpui-component-semantic-patch.sh` | passed — `patch ready (state=patched, element=patched, usize-import=patched)` |
| `bash scripts/prepare-portable-pty-windows-patch.sh` | passed — `patch applied` (it is a **bash** script; invoking it with `sh` fails at its first process substitution, which is an invocation mistake, not a defect) |
| `cargo check --workspace --all-targets` | **passed** — `Finished dev profile` |
| `cargo test -p nexus-domain -p nexus-ui --lib` | **passed** — 54 and 212 tests, 0 failed |
| `cargo test --workspace --no-fail-fast` | **passed** — **709 passed / 0 failed**, 55 targets |
| `cargo fmt --all -- --check` | **passed** — clean |
| `cargo clippy -p nexus-domain -p nexus-ui --all-targets` | **passed** — exit 0, no finding on a changed line; the 8 remaining warnings are pre-existing in `pane.rs`, `config.rs` and `style.rs` |
| `cargo audit` | **passed** — 0 vulnerabilities, 14 allowed warnings. The unmaintained crates it warns about (`block`, `proc-macro-error2`, `instant`, `paste`, `async-std`, `rustybuzz`, `rustls-pemfile`) all arrive through **`gpui 0.2.2`** and its patched `gpui-component 0.5.1`, which are exact pins; closing them means moving the UI framework, not a library bump, and is out of this iteration's scope |

> `cargo test --workspace` without `--no-fail-fast` is not a full-suite command: Cargo stops at the
> first failing target, so the first run covered 6 of 55 targets and hid the rest. The run above uses
> `--no-fail-fast`; that is the number this report stands on.

## Tests fixed — two host-dependent defects, not two flaky assertions

1. **`nexus-domain`: the shell identity depended on the host's path separator.**
   `ShellFamily::from_executable_path` and `runtime_from_executable_path` used `Path::file_name()`,
   which splits only on the *host's* separator. On macOS a Windows path such as
   `C:\Program Files\PowerShell\7\pwsh.exe` has no `/`, so the basename was the whole string and the
   family came back `Unknown` — even though this crate is compiled for the Windows shell resolver on
   every host. **Fix:** one `executable_basename` helper splits on both `/` and `\` on every platform,
   used by both functions, with a trailing separator treated as "no executable named". Both spellings
   now classify identically, which is what the callers in `nexus-session` and `nexus-ui` assume. Added
   `a_path_is_split_on_either_separator_on_every_host` (POSIX, `C:\…`, `C:/…`, UNC, trailing separator).
2. **`nexus-ui`: `same_directory` was documented as separator-insensitive and was not.**
   It trimmed trailing separators but compared interior ones literally, while the system-root rule
   builds `root.join("System32")` — the *host's* separator. So `c:\windows\system32` was rejected on
   Windows and accepted on macOS, and `a_system_folder_is_not_a_folder_the_user_browsed_to` failed on
   the Mac. **Fix:** fold both separators to `/` before the case-insensitive comparison. This also
   removes a real bug: on macOS the system-root exclusion simply did not work.
3. **The five remaining failures were a stale fixture, one line of test code.** `validated_directory`
   canonicalises, and on macOS a temp directory under `/var` canonicalises to `/private/var`; the
   fixture returned the raw path, so five assertions compared two spellings of the same folder on that
   host only. **Fix:** the fixture canonicalises once. The assertions are unchanged — they were right.

Nothing was gated behind `#[cfg(windows)]`: gating would have hidden defect 2 instead of fixing it,
and the product behaviour is now the same on every host, which is what the callers need.


The build also prints a pre-existing future-incompatibility warning (`block 0.1.6`,
`proc-macro-error2 2.0.1`) from the dependency tree; it is not introduced here and was not suppressed.

## Not done / limitations

- **The seven failures were pre-existing, not caused by the bump.** They are fixed, and the fixes are
  in the product (separator-agnostic identity and comparison), not in the assertions — nothing was
  gated behind `#[cfg(windows)]`.
- **No `cargo test` on Windows or Linux**, and no `just package-*`. Only macOS arm64 was measured, so
  the Windows arms of the two fixes are type-checked, not executed. The new test
  `a_path_is_split_on_either_separator_on_every_host` is host-independent by construction (it only
  uses string paths), which is why it can carry the Windows cases on this machine.
- **No live application run.** This environment cannot drive the GPUI app.
- **`MANIFEST.sha256` was not regenerated.** It is a generated checksum file over the tree; if the
  project's release flow regenerates it, that step happens at packaging, not here.

## What matters for the next iteration

1. **The toolchain pin is three places plus one script.** `rust-toolchain.toml`, `rust-version`, both
   workflows and `bootstrap-macos.sh`; `scripts/lib/toolchain.sh` derives from the pin and needs nothing.
2. **The committed `Cargo.lock` must be updated from outside the workspace**, or the change is written
   into `target/` and lost.
3. **Path identity is host-independent now.** `ShellFamily` splits on both separators and
   `same_directory` folds both, so a Windows-spelled path classifies and compares the same way on a
   Mac as on Windows. Do not reintroduce `Path::file_name()` for identity decisions in these two
   modules — it is the host's separator, not the string, that decides what a basename is.
4. **`cargo test --workspace` stops at the first failing target.** Use `--no-fail-fast` before
   concluding that the rest of the suite is green.
