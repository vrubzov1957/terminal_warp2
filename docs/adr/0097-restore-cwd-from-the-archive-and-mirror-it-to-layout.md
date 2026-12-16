# ADR-0097: Restore cwd from the archive and mirror it into the daemon layout

**Status:** accepted
**Date:** 2026-12-15
**Iteration:** 175
**Working document:** `docs/working/nexus-terminal-175-working.md`

## Context

A tab's shell sometimes restarted in a folder the tab used earlier, usually after an application
restart. The daemon layout mirrors tabs and panes, but its `LayoutPane.cwd` was only written when a
pane was created or imported: `diff_layouts` never compared `cwd`. The GUI archive (`open-sessions`
/ `PersistedPaneState`) is saved on topology changes, which include `persistence_generation` and
therefore the effective cwd. Restoring a local tab spawned the new shell from the persisted pane
kind's cwd, which came from the stale layout cwd, while the archive snapshot still had the newer
folder. The result depended on which file was last written, hence the flaky “wrong folder after
restart” report.

## Decision

1. **The archive snapshot cwd wins when hydrating a legacy layout.** `persisted_kind` for a shell
   pane takes `archived_local_cwd` (the archive pane kind / snapshot cwd) before falling back to
   the layout pane cwd. Restored local panes spawn from that folder and `seed_restored_snapshot`
   prefers the restored local session cwd over a stale snapshot value.
2. **The daemon layout now tracks cwd changes.** `LayoutCommand::SetPaneCwd { pane_key, cwd }`
   updates `LayoutPane.cwd`; `diff_layouts::diff_panes` emits it whenever the live pane cwd differs
   from the layout mirror. New sessions therefore keep both stores consistent.
3. **Remote and project semantics are unchanged.** SSH panes keep their remote snapshot cwd;
   project panes keep their workspace root semantics and only seed from the archive when the
   archive carries a project root.

## Consequences

- Existing stale layouts no longer override a fresh archive cwd on the first restart after update.
- Future CLI/layout readers see the current cwd because the GUI mirror updates it through the same
  guarded command batch as other topology changes.
- Tests cover the legacy mismatch and the `SetPaneCwd` diff/apply path.
