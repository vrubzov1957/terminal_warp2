# ADR 0061 — Git status refresh by signature polling, not a watcher

- **Status:** accepted (iteration 159)
- **Date:** 2026-12-09
- **Related:** `crates/nexus-ui/src/pane.rs`, `crates/nexus-intelligence/src/git.rs`,
  `docs/working/nexus-terminal-iteration-159-working.md`

## Context

The pane header refreshes git status on a completed block and when the cwd changes, behind a 1.5 s
cache. A `git checkout` run from the shell produces no block boundary until the next command, so
the badge kept showing the old branch. Creating or removing `.git` had the same problem. A
filesystem watcher would add a dependency and platform-specific event semantics; running `git`
every tick would spawn a process per pane per interval.

## Decision

1. **Poll a cheap signature, not git.** `git_watch_signature(cwd)` walks up to the repository root,
   reads `.git/HEAD`, resolves the `ref:` target file and follows a `gitdir:` pointer for worktrees
   and submodules. The signature is `root|HEAD|ref-value`.
2. **Two-second cadence, per pane, only when active.** A spawned timer skips inactive panes and
   disabled git integration. When the signature changes it clears `last_git_refresh_at` and calls
   the existing `request_git_refresh`, so the normal 1.5 s cache and async git service still own
   the actual status read.
3. **No process spawn on the poll path.** A branch switch costs one small file read per tick. A
   full `git status` still runs only through the existing service and cache.
4. **The header badge has a fixed contract.** No repository → hidden; clean → branch name
   (shortened, detached head shows the hash); dirty → files/additions/deletions. Clean and dirty
   both open Git Review on click.

## Consequences

- A `git checkout` in the pane or in another terminal updates the badge within roughly 2–3.5 s
  (poll plus cache), without waiting for the next command.
- `.git` creation/removal is detected because the walk starts at the cwd every tick.
- Network or very large worktrees only pay for small reads; there is no watcher to leak or
  overflow.
- The signature ignores index/worktree changes; dirty counts still refresh on block completion and
  cwd change, which is the existing contract. A future file-watch layer can replace the poll
  without changing the badge API.

## Alternatives considered

- **Filesystem watcher (`notify`).** Rejected for 159: new dependency, platform differences,
  rename/overflow handling, and a lifecycle to manage per pane.
- **Run `git rev-parse --abbrev-ref HEAD` every two seconds.** Rejected: process spawn cost and
  timeout handling for a value that is a file read.
- **Refresh only on block completion.** Rejected: it is the bug this ADR fixes.
