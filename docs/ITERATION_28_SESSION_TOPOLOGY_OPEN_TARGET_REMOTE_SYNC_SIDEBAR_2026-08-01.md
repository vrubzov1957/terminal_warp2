# Iteration 28 — durable tabs, actionable search, remote sync and compact resource panel

## Source of truth

This iteration continues from the complete iteration 27 repository. The consolidated 1–11 roadmap is used as the current product baseline; the earlier 1–5 roadmap remains the source for the terminal, SSH, Infrastructure Workspace and Project Workspace sequencing.

The implementation preserves the roadmap boundaries:

- terminal/PTY state remains authoritative only while a live session exists;
- restored application tabs are read-only archived projections until explicitly activated;
- reopening creates a new local shell, Project Workspace session or SSH connection;
- search and output targets use one local target-opening adapter;
- Remote Edit and Finder drag-and-drop continue through the structured SFTP service;
- the right panel remains an inventory/chat surface rather than a second settings screen.

## Implemented

### Search and Quick Open targets

- Workspace Search and Quick Open result rows now activate the selected local file or directory on click as well as `Enter`.
- Local targets are canonicalized before launch.
- Directories use the platform opener.
- Source locations try known Zed and VS Code CLI locations before falling back to the platform opener, avoiding the restricted `PATH` common to macOS GUI applications.
- Workspace configuration, Git/output locations and downloaded Remote Edit copies use the same target adapter.
- An empty Workspace Search or Quick Open composer returns to Shell on `Backspace`/`Delete`; `Esc` remains supported.

### Durable application topology and lazy session restore

- Open tab topology is written to a bounded, versioned, user-private local file with atomic replacement.
- Local, Project Workspace and SSH tabs restore on application start with tab title, lineage, color, pin state, draft and bounded completed block history.
- Restored tabs do not create a PTY, run workspace startup or connect to SSH during application startup.
- Explicit tab activation creates a new session and prepends the archived history as read-only context.
- A command that was still running when the persisted snapshot was taken is represented as interrupted, never as a live restored process.
- Explicitly closed tabs disappear from the durable topology; browser-style recent-close/reopen remains a separate bounded workflow.
- Persistence is rate-limited by a stable restorable-state signature instead of live PTY repaint generations.

The MVP topology store is JSON rather than the roadmap-preferred SQLite topology repository. It is deliberately bounded to 500 tabs, 500 blocks per tab and a 32 MiB aggregate output budget per saved workspace snapshot. Full raw terminal replay remains excluded.

### Remote Edit upload-back reliability

- Remote Edit now detects both in-place saves and the temporary-file-plus-atomic-rename save pattern used by macOS editors.
- A cheap metadata/file-identity stamp gates SHA-256 reads; content is hashed only after a possible save.
- Brief unlink/rename windows are tolerated before treating the local edit copy as closed.
- Remote metadata is checked again before upload, retaining conflict protection.
- Successful local saves update the remote fingerprint and publish a saved state.

### SFTP drag-and-drop

- The complete visible remote-browser card accepts Finder file drops instead of a narrow hint-only subarea.
- Drops are revalidated against the active SSH browser and its currently visible remote directory.
- Only regular files are queued in the MVP, with a bounded count and explicit skipped/error reporting.
- The ordinary Upload action remains the non-drag fallback.

### Realtime SSH host state

- The SSH worker periodically probes existing OpenSSH ControlMaster sockets off the UI thread.
- A dead master is removed from the broker and emits an `Offline` event with actionable detail.
- The SSH panel consumes the same event stream and updates the host card without waiting for the next user action.

### Right-panel UX

SSH and Project Workspaces now share the same compact inventory grammar:

- the search field is hidden until the magnifier is pressed;
- each host/workspace is a full-width block;
- a pencil inside the block opens editing without activating the item;
- creation is a full-width `+ SSH Server` or `+ Workspace` block;
- add/edit mode uses a back action at top-left and a green confirmation action at top-right;
- verbose explanatory copy was removed from the normal inventory state.

The AI section is chat-focused:

- Ask/Analyze preset selection;
- current provider/model label;
- context selection;
- messages and composer;
- Stop/Send actions.

Provider endpoint, model, API key and optional agent-system-prompt editing live in Settings. The custom prompt is appended to the immutable Nexus safety instruction and cannot replace it.

## Architectural decisions

1. **Archived UI is not a dormant live process.** A restored tab owns immutable history and metadata only. Activation always obtains a new `SessionInstanceId` and process/connection.
2. **Bounded snapshots, not raw terminal replay.** Persistence stores a product-level block projection under explicit byte/item limits.
3. **One OpenTarget path.** Search, output navigation, configuration editing and Remote Edit local copies do not each invent process-launch logic.
4. **SFTP remains the remote-file authority.** Editor save-back and Finder drops do not write through the terminal stream.
5. **Connection state comes from the broker.** UI cards consume status events and do not infer connectivity from stale inventory metadata.
6. **Provider configuration is settings, not conversation content.** The side panel is a work surface; long-lived provider/prompt configuration stays in Settings.

## Manual validation focus

1. Open `Cmd+P` and `Cmd+Shift+F`; click a file and a directory and verify the configured/default application opens them. Repeat with `Enter`.
2. Open either search mode with an empty field, press `Backspace`, and verify the exact Shell draft is restored.
3. Create several local, Project Workspace and SSH tabs, produce command history, close the application, relaunch, and verify all non-explicitly-closed tabs and bounded history appear without starting sessions.
4. Click each restored tab and verify only that tab creates a new process/connection and that archived blocks remain visibly read-only context.
5. Edit an SSH file in Zed/VS Code/TextEdit using both ordinary and atomic-save behavior; verify the new contents upload and a conflicting remote modification is rejected.
6. Drop regular files from Finder onto the visible remote-browser card and verify they enter the transfer queue for the shown destination.
7. Stop the SSH server or terminate its ControlMaster and verify the host card changes to Offline without another user action.
8. Verify SSH/Workspace search toggles, card edit buttons, add-mode back/check actions and the chat-only AI panel at narrow and wide window sizes.
