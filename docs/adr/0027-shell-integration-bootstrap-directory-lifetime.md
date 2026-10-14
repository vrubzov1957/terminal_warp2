# ADR 0027 — The shell integration bootstrap directory is a lease, not an asset

**Status:** Accepted for iteration 136
**Date:** 2026-10-15

## Context

Every local tab gets shell integration by starting the shell with `ZDOTDIR` (zsh) or
`--rcfile` (bash) pointing at a generated directory that holds a wrapper rc file plus
`nexus-integration.{zsh,bash}`. That directory is what installs the OSC 633 `A`/`B`/`C` markers the
pane needs to verify a native prompt; without it the shell still starts but is integration-free.

Iteration 13 (`feat(terminal): add instant session bootstrap`) replaced the original per-session
directory with a process-lifetime cache (`static ZSH_BOOTSTRAP: OnceLock<Arc<TempDir>>` and the two
bash variants) so identical files would be written once per process instead of once per tab. The
cached entry was returned unconditionally, with no check that it still existed.

The directory is created by `tempfile::Builder::…tempdir()`, i.e. under the OS temporary directory
(`$TMPDIR`, on macOS `/var/folders/.../T`). macOS purges entries there that have not been accessed
for three days — `dirhelper`, started by the `com.apple.periodic-daily` launch job. A terminal
application routinely stays open longer than that. The result was a process-wide, permanent
failure that only a restart cleared: every session spawned after the purge received a dead
`ZDOTDIR`, produced no OSC 633 traffic, exhausted the 5 s shell-integration warm-up budget, and
landed in `ClassicFallbackReady` — the phase the interface labels "Warming up terminal". Diagnostics
captured exactly that state after 3.249 days of uptime (`process_uptime_ms = 280_735_984`), with
all eight channel gauges empty and new sessions logging no PTY reads while old sessions kept
working.

The defect is not macOS-specific. Any agent that removes a temporary path — a cleanup daemon, a
`/tmp` reaper, a container image reset — reproduces it, on every platform. Linux distributions
ship `systemd-tmpfiles` with comparable time-based cleanup for `/tmp`.

## Decisions

1. The shared bootstrap directory is treated as a **lease**: it may be reused only while it is still
   usable, and every spawn verifies that before handing it to a shell. Verification requires the
   directory to exist *and* every file the wrapper promises (`ZSH_BOOTSTRAP_FILES` /
   `BASH_BOOTSTRAP_FILES`) to exist and be non-empty, because a purge may remove the directory or
   only its contents.
2. A cache entry that fails verification is **rebuilt and swapped in**, not returned and not
   treated as fatal. The rebuild happens under the cache lock so concurrent tab spawns cooperate on
   one winner instead of racing to create several directories; the replaced guard is dropped after
   the lock is released so its deletion cannot delay another tab's spawn. Sessions already holding
   the previous `Arc<TempDir>` are unaffected.
3. The sharing optimisation itself is kept. Rewriting identical files for every tab was the reason
   the cache was introduced and remains worthwhile; only the unconditional trust in an OS-managed
   path was wrong.
4. Rebuilding emits a `WARN` naming the directory, so the next occurrence of this failure is
   provable directly from the log instead of being inferred. Previously the warm-up log line
   (`managed_wrapper=true`) could not distinguish a healthy cache from a dead one, which is why the
   original capture could not be closed on evidence alone.
5. The recovery stays out of the UI and out of the bootstrap state machine. Renaming the phase, or
   adding an automatic retry/kill, would hide the cause and would contradict
   `scripts/validate-iteration-25.py`, which forbids reintroducing an automatic timed terminal
   handoff.

## Consequences

- A temporary-directory purge no longer disables shell integration until the application restarts;
  the next tab rebuilds the directory and starts normally.
- Tabs that were already wedged in `ClassicFallbackReady` when the purge happened are not repaired
  in place — their shell was already launched against the dead path. They recover by being reopened,
  which now works. Automatic in-place recovery remains deliberately out of scope.
- One `metadata()` call per promised file is added to the session-spawn path. This is orders of
  magnitude cheaper than the shell spawn it precedes and does not reintroduce the per-tab file
  writes the cache was created to avoid.
- The cache holds no invariant an unwinding writer could break, so a poisoned lock is taken back
  rather than turned into a failed spawn.
- The same class of defect remains elsewhere: `nexus-ssh`'s `ConnectionBroker::socket_directory`
  and `AskpassBroker::_directory` are `TempDir`s held for long-lived owners and would break new
  ControlMaster connections the same way after a purge. Not changed here; recorded for a follow-up
  rather than expanded into this fix.
- No user-facing copy, phase name, label or contract marker changes, so every existing validator
  keeps its meaning.
