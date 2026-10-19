# ADR 0029 — `portable-pty 0.9.0` is patched locally, checksum-pinned and reproducible

**Status:** Accepted for iteration 137
**Date:** 2026-10-17

## Context

Windows command execution depends on four properties the published `portable-pty 0.9.0` does not
provide. Each was verified against the locked source, not against documentation:

1. **The ConPTY loader prefers a bare-name `conpty.dll`.** `load_conpty()` calls
   `ConPtyFuncs::open(Path::new("conpty.dll"))` first and falls back to `kernel32.dll`. A bare name is
   resolved by the default DLL search order, which includes the application directory, the *current
   working directory* and every `PATH` entry. A terminal whose whole purpose is to run commands inside
   arbitrary project directories must not let a `conpty.dll` sitting in that directory be loaded into
   its own process — the classic DLL-sideloading shape.
2. **Non-public ConPTY flags.** The crate created the pseudoconsole with
   `PSEUDOCONSOLE_INHERIT_CURSOR | PSEUDOCONSOLE_RESIZE_QUIRK | PSEUDOCONSOLE_WIN32_INPUT_MODE`
   (`0x1 | 0x2 | 0x4`). `0x2` and `0x4` are internal openconsole bits, not documented API.
3. **No way to attach a Job Object atomically.** `CommandBuilder` has no notion of a job, and the
   crate passes a one-attribute `ProcThreadAttributeList` containing only
   `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`. ADR 0028 requires containment at `CreateProcessW` time.
4. **The `TerminateProcess` result is inverted.** Both `WinChild::do_kill` and `WinChildKiller::kill`
   test `res != 0` and return `Err` on success; failure (zero) is reported as success, and
   `WinChild::kill` then swallows the error with `.ok()`. A kill that silently reports success while
   doing nothing is the worst possible failure mode for a terminal.

A local patch was already the established mechanism in this repository for exactly this class of
problem: `gpui-component 0.5.1` is prepared into `target/nexus-third-party/` by a script, and
`scripts/cargo-nexus.sh` runs every dependency-resolving command against one generated config, one
effective lockfile and `--locked`. Reusing that mechanism keeps one dependency-resolution story
instead of two.

## Decisions

1. **Patch exactly `portable-pty 0.9.0`, identified by version *and* crate-archive SHA-256**
   (`b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e`). The registry cache is read
   only and is never edited. A checksum mismatch is a hard failure.
2. **The canonical artifact is a committed unified diff**: `patches/portable-pty-0.9.0-nexus-windows.patch`
   (revision `nexus-1`, 321 lines, 5 files), documented by `patches/portable-pty-0.9.0-manifest.md`.
   It is applied with POSIX `patch -p1` inside a copy of the pristine source.
3. **The Python patcher is the generator, not a second mechanism.**
   `scripts/patch-portable-pty-windows.py` authors and rebases the patch text; the prepare script
   regenerates with it on every rebuild and fails if the result is not byte-identical to the
   patch-applied tree. Two artifacts that can silently disagree would make the manifest a lie.
4. **Preparation fails loudly on every drift it can detect**: missing/renamed expected upstream
   symbols (anchors are asserted individually, so the patch can never be applied fuzzily to the wrong
   place), missing upstream license, missing Nexus markers in the patched output, and a failed
   apply. A rejected preparation deletes the half-patched tree instead of leaving it for the wrapper
   to consume.
5. **The patched tree stays LF-identical to upstream except for the touched lines.** The generator
   previously read and wrote files in Python text mode, which on Windows rewrote *every* line as CRLF;
   that turned a ~110-line semantic patch into a whole-file rewrite (2791 patch lines) that no other
   host could apply. Reading and writing with `newline=""` fixed it; the patch is now 321 lines and
   applies byte-for-byte to the pristine source.
6. **Scope stays minimal and upstream-shaped.** Five files, all changes `#[cfg(windows)]`-guarded, no
   bundled `conpty.dll`/`OpenConsole.exe`, no second PTY backend, no fallback that drops containment,
   no generic DLL-loader framework.
7. **Dependency direction is unchanged.** `nexus-session` asks `portable-pty` for a child inside a job;
   it never learns about `HPCON`, `STARTUPINFOEXW` or Win32 handles. Unsafe Win32 code exists only in
   `nexus-process` and this pinned crate.
8. **Upstream strategy: report, do not track.** Upstream `main` is never followed automatically. The
   loader hardening, `flags = 0` and the kill-result fix are all upstream-worthy and should be
   contributed; until they ship in a release Nexus keeps the patch. Rebasing is a documented,
   testable procedure in the manifest.

## Consequences

- A `conpty.dll` placed next to a project (or anywhere on `PATH`) can no longer be loaded by the
  terminal's own process; ConPTY comes from the system `kernel32.dll` only.
- Pseudoconsole behaviour depends only on documented API, at the cost of the two internal flags —
  measured consequence on Windows 11 22621: a query reply written into the PTY while the child console
  is in cooked, echoing line-input mode is echoed into the terminal stream rather than being readable
  as a line by a non-shell child (see `windows_pty_fixture.rs`, W12).
- Kill semantics are honest: success is non-zero, errors are propagated with `GetLastError`, and
  managed sessions terminate the job tree rather than the direct child.
- Every dependency-resolving Cargo command now prepares two patches, so a first build after a
  dependency change is slower; the fingerprint in `scripts/cargo-nexus.sh` keeps later runs cheap.
- Removing the patch is documented, and is only correct once upstream ships all four fixes.
