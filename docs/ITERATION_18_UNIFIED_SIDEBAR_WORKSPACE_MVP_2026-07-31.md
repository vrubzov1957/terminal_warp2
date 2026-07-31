# Iteration 18 — Unified resource sidebar and workspace MVP polish

This iteration uses `archive_v17.zip` as its source of truth and narrows the fourth and fifth specification layers to the daily MVP workflow: file-owned SSH hosts, project-owned workspace rules, and one predictable navigation surface.

## Unified side panel

- The previous SSH-only panel is now a generic right-side resource panel.
- Its header contains two mutually exclusive sections: **Workspaces** and **SSH**.
- The top-bar trigger uses a neutral sidebar glyph; the lightning glyph now identifies the SSH section itself.
- `Cmd+Shift+S` toggles the generic side panel. The existing `Cmd+Shift+N` compatibility shortcut opens the Workspaces section and focuses its search field instead of presenting a separate modal launcher.
- Switching sections does not close terminal tabs, discard SFTP navigation, cancel transfers, or clear either search query.

## Project Workspace workflow

The Workspaces section is now the ordinary place to:

- search the device-local registry;
- open an existing project-owned `.nexus/workspace.toml`;
- create a minimal configuration explicitly in a selected project folder;
- focus an already-open workspace instead of spawning a duplicate process;
- open the authoritative configuration in the system editor;
- forget only the device-local registry row.

A workspace cannot be forgotten while its session tab is still open. Forgetting never deletes or rewrites the project-owned configuration. Invalid registry entries remain visible and are marked instead of being silently discarded.

The execution-trust review remains a modal. It is a security boundary rather than a navigation workflow: executable environment, startup, task, or remote rules still require an explicit trusted or restricted decision.

## SSH host workflow

- Host creation, selection, connection, file browsing, and editing remain in the SSH section.
- Editing starts from the existing resolved host and preserves fields not exposed by the compact MVP form, including authentication mode, identity reference, tags, folder, proxy jump, remote defaults, safety policy, and UI metadata.
- Saving continues through the file-backed host store, so the authoritative `*.host.toml` remains externally readable and editable.

## SFTP drag and drop isolation

External file drops are accepted only by the visible drop target inside an opened SFTP directory in the SSH section.

- The Workspaces section has no drop handler and never interprets a dropped folder as a workspace create/open request.
- The handler verifies that SSH is still the active section at drop time.
- The destination is the currently rendered remote directory and host.
- The MVP accepts at most 32 regular files per drop, rejects folders and non-UTF-8 file names, and reports queued/skipped counts.
- Transfer state remains in the existing bounded SFTP queue and is visible even after switching sections.

The drag-hover predicate performs only type/non-empty inspection. File-system classification occurs once after the actual drop rather than repeatedly while the pointer moves over the target.

## Deliberate MVP boundaries

This iteration does not add the full two-level Workspace Strip, task/session template UI, persistent workspace layouts, project secret binding UI, fleet execution, snippets/runbooks, Remote Edit, or a general folder-drop workspace importer. It preserves the existing environment/trust/startup implementation and makes that foundation usable from the primary navigation surface.

## Manual acceptance on macOS

1. Launch Nexus and open the side panel from the top bar; verify the neutral sidebar icon.
2. Switch between Workspaces and SSH; verify that the lightning icon belongs to SSH.
3. Create a minimal workspace, close/reopen the panel, search it, open it, and confirm a second Open focuses the existing tab.
4. Choose Edit config and confirm `.nexus/workspace.toml` opens in the configured system editor.
5. Attempt Forget while the workspace tab is open; verify the file is not deleted and the operation is rejected.
6. Close the workspace tab, Forget it, and confirm only the recent-list entry disappears.
7. Edit an SSH host and confirm advanced fields not shown in the compact form remain present in its TOML file.
8. Open SFTP, drag several files onto the drop target, and verify transfer queue/progress.
9. Switch to Workspaces and drop the same files/folder; verify no workspace is created and no transfer is queued.
10. Return to SSH and verify the SFTP path and transfer state were preserved.
