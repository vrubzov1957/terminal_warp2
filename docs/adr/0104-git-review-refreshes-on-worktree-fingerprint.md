# ADR-0104: Git Review refreshes from a working-tree fingerprint on the existing Git poll

**Status:** accepted
**Date:** 2026-12-21
**Iteration:** 179

## Context

Iteration 177 made Git Review refresh when `GitContext` or the `.git/HEAD` signature changed.
Editing an already modified file in place (for example fixing a typo) keeps every `GitContext`
counter equal and leaves HEAD unchanged. `git status --porcelain=v2` also prints the same lines
for the file. The open review therefore kept showing the old diff until a commit or a new file
appeared.

Zed refreshes its git repository from a debounced filesystem watcher and re-runs git work for the
changed paths. This workspace has no filesystem-watcher dependency.

## Decision

Add `GitContext.worktree_fingerprint: u64`. The existing Git worker computes it in `query_context`
from the `git status --porcelain=v2` lines it already has, the size and mtime of each dirty path,
and the `.git/index` mtime. No extra `git` process and no new dependency are added.

`PaneView::request_git_refresh` already compares the previous and new `GitContext`; a changed
fingerprint counts as `context_changed` and triggers the existing silent review refresh. The
existing 1.5 s poll cadence and worker-thread work stay unchanged.

## Alternatives

- Add a `notify` filesystem watcher: faster for huge repositories, but adds a dependency and a
  second event path. Rejected for this iteration; the fingerprint gives the same behavior for the
  reported case at one stat per dirty file per poll.
- Poll Git Review on a timer: rejected; it would recompute diffs when nothing changed.
- Compare file contents: rejected; reading every dirty file every poll is too expensive.

## Consequences

- In-place edits of dirty files refresh the open diff within one poll.
- Extra cost is one metadata stat per dirty file plus the index stat on the Git worker thread.
- A path that is dirty but missing from the snapshot (new dirty file) still changes the `GitContext`
  counters and refreshes the review the same way.
