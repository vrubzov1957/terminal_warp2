# Patch manifest — `portable-pty 0.9.0-nexus-windows`

Nexus patches exactly one third-party crate for Windows command execution. This manifest is the
contract for that patch: what it targets, what it changes, how it is reproduced and how it is
removed. It implements handbook §7.1 (`nexus-windows-command-execution-implementation-handbook-v1`).

| Field | Value |
|---|---|
| Patch file | `patches/portable-pty-0.9.0-nexus-windows.patch` |
| Patch revision | `nexus-1` (321 lines, 5 files) |
| Patch SHA-256 | `f4f064a3732aef45180d2ef1bacbb96cbe1f51b37045e27da3e960a962b4a20d` |
| Base crate | `portable-pty` |
| Base version | `0.9.0` |
| Base crate archive checksum | `b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e` |
| Upstream license | `LICENSE.md` (MIT, 21 lines) — copied with the prepared source, never modified |
| Generator (authoring/rebase tool) | `scripts/patch-portable-pty-windows.py` (SHA-256 `b2b6bbab0381dce92799ffc0286d533b885ae55442212439e8c6311e095fe92a`) |
| Applier / prepare script | `scripts/prepare-portable-pty-windows-patch.sh` |
| Materialized copy | `target/nexus-third-party/portable-pty-0.9.0` (generated, never committed) |
| Effective lockfile | `target/nexus-third-party/Cargo.lock` (owned by `scripts/cargo-nexus.sh`) |
| Upstream source | crates.io registry cache, read-only; the cache is never edited |

The patch is applied with POSIX `patch -p1` from inside the copied source tree. The Python generator
is not a second patch mechanism: it is the tool used to author and rebase the patch text, and the
prepare script proves on every rebuild that regenerating with it produces a byte-identical tree.
If the two ever disagree, preparation fails (`generator output differs from the applied patch`).

## 1. Scope

The patch may touch these five files only. `PATCHED_FILES` in the prepare script is the same list.

| File | What changes |
|---|---|
| `Cargo.toml` | adds `jobapi2` to the `winapi` feature list (needed for `TerminateJobObject`) |
| `src/cmdbuilder.rs` | `CommandBuilder` carries an optional Job Object handle (`set_managed_job_handle`, `managed_job_handle`) |
| `src/win/mod.rs` | `CreateProcessW` creates the child inside the job atomically; `WinChild`/`WinChildKiller` retain the job handle; `terminate_job`; corrected `TerminateProcess` result handling in `do_kill`/`kill` |
| `src/win/procthreadattr.rs` | `ProcThreadAttributeList` supports a second attribute; `set_job` attaches `PROC_THREAD_ATTRIBUTE_JOB_LIST` |
| `src/win/psuedocon.rs` | `load_conpty()` uses the inbox `kernel32` exports only (bare-name `conpty.dll` sideload preference removed); pseudoconsole created with `flags = 0` |

Touched upstream symbols (the patch context, checked by the prepare script before anything is
written; a missing symbol is a hard failure, never a silent rebase):

- `src/win/psuedocon.rs`: `fn load_conpty`, `CreatePseudoConsole`
- `src/win/procthreadattr.rs`: `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`
- `src/win/mod.rs`: `WinChildKiller`, `fn do_kill`
- `src/cmdbuilder.rs`: `impl CommandBuilder`

## 2. Why each change is required

1. **Safe inbox ConPTY loader.** `portable-pty 0.9.0` preferred a bare-name `conpty.dll` found by the
   default DLL search order, which includes the application directory, the current working
   directory and `PATH`. A terminal that launches a user shell from an untrusted directory must not
   let a `conpty.dll` next to the project be loaded (DLL sideloading, handbook §7.2.1, test W20).
   The patched loader resolves the three ConPTY exports from the already loaded system
   `kernel32.dll` only. A missing export is a typed error, not a crash.
2. **`flags = 0`.** The published crate passed `PSEUDOCONSOLE_INHERIT_CURSOR | PSEUDOCONSOLE_RESIZE_QUIRK
   | PSEUDOCONSOLE_WIN32_INPUT_MODE` (`0x1 | 0x2 | 0x4`). `0x2`/`0x4` are internal, non-public flags;
   Nexus uses only documented behaviour (handbook §7.2.2).
3. **Atomic job assignment.** The job is attached through `PROC_THREAD_ATTRIBUTE_JOB_LIST` in the
   `STARTUPINFOEXW` used by `CreateProcessW`, so the shell and everything it creates are contained
   from its first instruction. Assigning the job after `CreateProcessW` returns would race the
   shell's own first child processes (handbook §7.2.3, §7.2.4). Breakaway is not enabled.
4. **Corrected kill semantics.** In `0.9.0` both `WinChild::do_kill` and `WinChildKiller::kill`
   inverted the `TerminateProcess` result: success (non-zero) was reported as an error and failure
   (zero) as success, and `WinChild::kill` swallowed it with `.ok()`. The patch restores the
   documented mapping with `GetLastError` preserved, and managed kills go through
   `TerminateJobObject` (handbook §7.2.7).
5. **No uncontained fallback.** No second PTY backend, no bundled `conpty.dll`/`OpenConsole.exe`, no
   generic DLL-loader framework, no path that silently launches without a job (handbook §7.2).

## 3. Repository-side contracts this patch depends on

- `crates/nexus-process` (`ManagedJob`, `KILL_ON_JOB_CLOSE`) owns the job handle and is the only
  place besides this patch with Win32 FFI. `nexus-session` and `nexus-ui` contain no unsafe Win32
  code (handbook §19 rule 5).
- `crates/nexus-session` creates the job **before** `spawn_command` and passes the raw handle via
  `CommandBuilder::set_managed_job_handle`; the owning `Arc<ManagedJob>` is stored in
  `SessionControl` so the handle outlives the child.
- The wrapper `scripts/cargo-nexus.sh` prepares this patch and the `gpui-component 0.5.1` patch,
  generates one config with both `[patch.crates-io]` entries and one `resolver.lockfile-path`,
  normalizes once per dependency-graph change and then runs every request `--locked`
  (handbook §13.2).

## 4. Regression tests and gates

| Gate | Where | Fails before the fix? |
|---|---|---|
| Patch applies to the locked source and produces the Nexus markers | `scripts/prepare-portable-pty-windows-patch.sh` | n/a (build-time gate) |
| Anchor symbols, license and archive checksum match | `scripts/prepare-portable-pty-windows-patch.sh` | n/a (build-time gate) |
| Patch text and generator produce a byte-identical tree | `scripts/prepare-portable-pty-windows-patch.sh` | n/a (drift gate) |
| `TerminateProcess` result mapping and `TerminateJobObject` usage | `crates/nexus-session/tests/windows_conpty.rs`, `nexus-process` unit tests | yes — the inverted check made a successful kill look like an error |
| A real Windows shell executes a command through the patched ConPTY inside a job | `crates/nexus-session/tests/windows_conpty.rs` | yes — before this iteration the resolver picked `/bin/zsh` and the spawn failed |
| A fake `conpty.dll` in the working directory is never loaded (W20) | planned fixture test, iteration 138 — today only the loader source is verified by inspection | no automatic test yet |

## 5. Source retrieval

```bash
# The exact locked sources come from the dependency graph; no manual download is needed.
cargo fetch --locked --manifest-path Cargo.toml
ls "$CARGO_HOME"/registry/src/*/portable-pty-0.9.0        # extracted source
ls "$CARGO_HOME"/registry/cache/*/portable-pty-0.9.0.crate # archive, checksum-verified above
```

`scripts/prepare-portable-pty-windows-patch.sh` performs this fetch itself when the source is
missing, verifies the archive checksum when the `.crate` is cached, and never writes to the cache.

## 6. Rebase procedure (when `portable-pty` is upgraded)

1. Update `EXPECTED_VERSION` and `EXPECTED_CHECKSUM` in
   `scripts/prepare-portable-pty-windows-patch.sh` to the new locked identity, and update this
   manifest's table.
2. Update the anchors in `expected_symbols()` and the anchors inside
   `scripts/patch-portable-pty-windows.py` to the new upstream text. The generator asserts every
   anchor matches exactly once, so an ambiguous anchor fails instead of patching the wrong place.
3. Rebuild the canonical patch text from the generator's output:

   ```bash
   # a = pristine copy of the new upstream source, b = generator output
   diff -ruN a b > patches/portable-pty-0.9.0-nexus-windows.patch   # or the git diff --no-index form
   ```

4. Remove `target/nexus-third-party/portable-pty-0.9.0` and run
   `bash scripts/prepare-portable-pty-windows-patch.sh`; the drift guard must pass.
5. Re-run `just windows-check`, `just windows-test` and the real-shell integration tests, then
   record the new patch revision, SHA-256 and archive checksum here.

Never patch the registry cache, never follow upstream `main` automatically, and never accept a
checksum mismatch.

## 7. Removal procedure

Delete `patches/portable-pty-0.9.0-nexus-windows.patch`,
`scripts/prepare-portable-pty-windows-patch.sh` and `scripts/patch-portable-pty-windows.py`; remove
the `portable-pty` entry from `[patch.crates-io]` in `.cargo/config.toml` and from the generated
config in `scripts/cargo-nexus.sh`; delete
`target/nexus-third-party/portable-pty-0.9.0` plus the fingerprint file; finally delete
`ManagedJob`'s use in `nexus-session` and the ConPTY sections of ADR 0028/0029. Removal is only
correct once upstream ships the safe loader, `flags = 0`, atomic job assignment and the corrected
kill mapping — until then removing this patch re-introduces DLL sideloading, undocumented flags and
uncontained process trees.
