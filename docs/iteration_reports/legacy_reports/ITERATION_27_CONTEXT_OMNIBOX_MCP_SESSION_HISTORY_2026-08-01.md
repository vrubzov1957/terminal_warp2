# Iteration 27 — Context Omnibox, session history and read-only MCP foundation

## Source of truth

The iteration starts from `archive_v26.zip`. The Addendum F engineering specification is the primary implementation contract; the compact and Opus documents are product/architecture explanations.

## Implemented

### Explicit Context Omnibox search modes

- `Cmd+Shift+F` opens Workspace Search.
- `Cmd+P` opens path/name Quick Open.
- Shell and search drafts are stored independently.
- `Esc` returns to Shell and restores the shell draft.
- Search input cannot be submitted to PTY.
- Live requests are debounced, cancel stale work and update results in bounded batches.
- `Enter` opens the selected file/directory through the existing target-opening path.

### Workspace Search service

- System `rg --json` is the preferred live content provider.
- `ignore::WalkBuilder` supplies path candidates and a Rust fallback.
- Workspace, result, preview, file-size and timeout limits are explicit.
- `.gitignore`/`.ignore`, binary/large-file and sensitive-path policies are applied.
- Every request has cancellation and a generation.
- FTS5 is intentionally not represented as complete; the configuration flag remains off.

### Session identity, history and reopen

- Added `TabLineageId` alongside the existing per-process `SessionId`.
- History schema version 3 stores and filters both dimensions.
- Arrow history is strict to the current live session and user commands.
- `Ctrl+R` remains the explicit broad history surface.
- `Cmd+Shift+T` reopens local, Project Workspace and SSH tabs as new sessions.
- Reopened sessions preserve lineage and display a context marker; old processes are never represented as alive.
- Closed-tab metadata is bounded in memory and output persistence remains disabled.

### Shared activity/context contracts

- Added reference-based activity records and a bounded timeline window contract.
- Added `ContextGateway` for active context, history and workspace search.
- External workspace search is forced to the active Project Workspace root.
- Absolute paths are hidden by default while preserving a useful workspace-relative CWD.

### Generic capability policy

- Added shared actor, access-level, capability, scope, approval and action-digest types.
- AI permission classes map to this generic policy.
- Future platform plugins can use the same policy without importing AI-specific types.
- Execute access does not implicitly grant write access.

### Read-only MCP server foundation

- Added a disabled-by-default MCP server and `nexus-mcp-stdio` helper.
- Uses MCP `2025-11-25`, stdio and authenticated Unix-domain socket IPC.
- Exposes only bounded context/history/workspace-search/failure read operations.
- Tool input is validated locally and mutating tools are absent.
- Notifications do not emit protocol output.
- IPC and stdio lines are bounded before unbounded allocation.
- Secrets remain in the OS credential store.

## Deliberately deferred

- FTS5 workspace index and file-watcher invalidation;
- persistent closed-session archive database and output archive;
- pinned Search activity and a fully persisted heterogeneous timeline UI;
- inline AI Ask mode;
- complete MCP integration-profile/audit storage and peer-UID verification;
- MCP client and external tool registration;
- any MCP write, command, network, SSH or credential operation.

## Manual validation focus

1. Type a partial shell command, open Workspace Search, type a query, press `Esc`, and verify the exact shell draft returns.
2. Run searches rapidly and confirm stale results do not replace the latest query.
3. Open a result and verify no shell command is submitted.
4. Use `Up` in two tabs and verify each tab sees only its own current-session commands.
5. Close and reopen local, workspace and SSH tabs; verify a new process starts and the restored-context marker is visible.
6. Enable MCP explicitly, grant one data class at a time, and verify ungranted resources/tools are absent or denied.
7. Run Vim/tmux and verify omnibox shortcuts do not intercept PTY-owned keys in alternate-screen mode.
