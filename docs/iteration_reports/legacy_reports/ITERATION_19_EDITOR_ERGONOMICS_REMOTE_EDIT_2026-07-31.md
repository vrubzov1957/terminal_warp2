# Iteration 19 — side-panel polish, command semantics and Remote Edit Phase A

## Implemented

### Side panel

- SSH is the first/default section.
- The SSH and Workspaces tabs use GPUI-drawn icons rather than emoji glyphs.
- The panel and both inventories own a bounded flex height and vertical scrollbar.
- SFTP file-drop handling remains scoped to the visible SSH remote-directory surface; the Workspaces section has no drop target.

### Command validity

- A conservative command-position resolver covers pipelines, control operators, assignments and common wrappers such as `sudo`, `env`, `command`, `time`, `nohup`, `nice` and `ionice`.
- Dynamic commands remain neutral.
- Builtins, aliases, functions and cached PATH executables are classified without per-keystroke process execution.
- Project Workspace PATH catalogs are keyed by the immutable environment digest and built off the UI thread.
- Explicit command paths reuse the existing asynchronous path-validation service for existence and executable-bit diagnostics.

### Output targets

- Exact OSC 8 targets are retained with styled output.
- Bounded fallback recognition covers allowed HTTP/HTTPS/mailto links and common file/line/column forms.
- Cmd+Hover adds an affordance; Cmd+Click opens the target.
- Right-click on a target exposes Open and Copy actions in the existing block menu.
- Existing transcript selection takes priority and ordinary click does not activate a target.
- Relative paths resolve from the block's recorded command CWD rather than the pane's current CWD.

### Remote Edit Phase A

- SFTP browser files and remote output paths enter the same `SshService::start_remote_edit` path.
- The service creates private temporary storage, rejects binary and oversized files, downloads through SFTP and opens the local copy in the system editor.
- Stable local saves are uploaded through the existing SFTP implementation.
- Remote metadata is checked before each upload; a mismatch stops synchronization and preserves the local copy.
- Reopening the same host/path focuses the existing local copy instead of creating an independent writer.

## Deliberately deferred

- Native embedded editor (Remote Edit Phase B).
- Full diff/recovery-center workflow for remote conflicts.
- Full logical-line target indexing for every off-screen wrapped row.
- Windows/ConPTY, PowerShell integration and WSL path handling.

## Validation boundary

The dependency-free validator covers source delimiters, manifests, side-panel contracts, target activation invariants, environment-scoped command catalogs and SFTP-only Remote Edit. Cargo and live GPUI/AppKit/SFTP checks remain mandatory on macOS.
