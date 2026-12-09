# ADR 0065 — Stage the Windows daemon per build

- **Status:** accepted (iteration 156G)
- **Date:** 2026-12-10
- **Related:** ADR-0048 (local daemon owns PTYs), ADR-0064 (Windows AF_UNIX transport),
  `crates/nexus-client/src/lib.rs`, `docs/working/nexus-terminal-iteration-156G-working.md`

## Context

The Windows package is a portable folder containing `nexus-terminal.exe`, `nexus-daemon.exe`,
`nexus.exe`, `ghostty-vt.dll` and assets. Updating it by extracting a new build over the old folder
fails while the daemon is running: Windows locks the mapped executable image, so the new
`nexus-daemon.exe` cannot replace the old one. Stopping the daemon first would kill the sessions the
daemon exists to preserve.

Rex solves the same problem by installing its server as a versioned bundle under
`RexServer/Versions/<build>/` and pointing the launcher at `Current`. The running server keeps its
own build file; a new client can install a new build beside it.

## Decision

On Windows release builds, `nexus-client` stages the daemon before spawning it:

1. The package binary is copied to
   `<data>/daemon/bin/<product-version>-<build-hash>/nexus-daemon.exe`.
2. Every sibling `*.dll` (today `ghostty-vt.dll`) is copied next to it, because the daemon resolves
   runtime DLLs relative to its own executable.
3. The staged copy is spawned with the same `--data-dir`, record and log as before.
4. Older staged directories are pruned on the next start; a directory whose executable is still
   running cannot be removed and is retried later.
5. Debug builds and binaries under Cargo's `target/` keep the direct path for fast iteration.
   `NEXUS_DAEMON_VERSIONED=1|0` overrides the heuristic for tests.

The build hash is FNV-1a over the executable length and modification time, so a rebuild with the
same semver still gets a new directory and cannot collide with a running daemon.

## Consequences

- A portable package can be extracted over the old folder while the old daemon owns panes; the new
  GUI starts the new staged daemon, and the existing `ReplaceOutdated` policy retires the old one.
- The daemon binary is copied once per build (about 90 MB); later launches reuse the staged copy.
- The data directory grows by one daemon copy per retained build. Pruning keeps it bounded, and a
  locked old copy is removed after that daemon exits.
- macOS and Linux keep the package binary; Unix permits replacing a running executable and the
  macOS launchd job already uses the bundled server app.
- The first launch of a new build pays a short copy cost before the daemon starts. The client's
  existing 6 s spawn timeout covers it; a failed copy logs a warning and falls back to the package
  binary.

## Alternatives considered

- **Stop the daemon during package update.** Kills live sessions and requires an installer hook;
  the portable folder has no installer.
- **Install to a new folder for every version.** Works, but leaves the user to manage folders and
  does not fix in-place extraction.
- **Copy the whole package.** Correct but copies hundreds of megabytes; the daemon only needs its
  executable and runtime DLLs.
- **Windows service with a stable launcher.** Requires elevation or a login hook and is a larger
  product decision; 156G keeps the on-demand per-user model.
