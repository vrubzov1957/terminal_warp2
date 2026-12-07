# Iteration 2 — timeline anchoring, SFTP browser, Git/path feedback and tab polish

## Scope

This iteration follows the `current-5` and `current-6` runtime screenshots and remains inside roadmap stages 1–3. It does not start Infra-as-Files or Project Workspaces.

## Timeline

The scrollable block timeline now has a full-height inner flex column with `justify_end`. Short histories are anchored immediately above the bottom composer, while histories taller than the viewport keep normal top-to-bottom scrolling. The composer remains outside the scroll container and cannot be pushed away by blocks.

## Remote file browser

The SSH sidebar now presents remote files inside a visually nested SFTP browser surface. The surface identifies the selected host and address, presents the remote home as `~`, shows a middle-ellipsized current path, and provides bounded browser-style Back, Forward, Up and Refresh actions. Navigation history is capped, each request has a view generation, and directory contents are applied from the request/reply channel rather than a lossy broadcast, so a slow response cannot replace a newer directory. File rows expose type, size and a dedicated download action. Non-UTF-8 or unsafe path components remain visible but read-only so the UI cannot accidentally target the parent path.

A server-side “zip then download” action was deliberately not added. Executing archive shell commands would bypass the structured SFTP boundary, introduce shell quoting/injection concerns, and create difficult remote disk/quota/timeout failure modes. A future folder-download feature should recursively enumerate through SFTP, preflight item count and estimated size, require confirmation above configured limits, stream into a restricted local temporary archive, expose cancellation/progress, and clean partial data after failure.

## Git context

Git refresh state is no longer marked successful before a worker response. Transient timeout/busy failures remain retryable, stale results from an earlier CWD are rejected, and a changed CWD triggers an immediate replacement request. The composer shows an explicit detecting state, branch/detached state, staged/modified/untracked/conflicted counts, optional ahead/behind data, operation state and stale state. The default timeout was increased to one second while all Git I/O remains off the UI thread. A safe fallback PATH covers GUI-launched macOS applications that do not inherit an interactive shell PATH.

## Existing-path feedback

Safe path validation results are projected into the native command editor as informational diagnostics over the exact existing path token. Invalid UTF-8 byte boundaries are rejected before conversion to editor positions. The current `gpui-component` input does not expose arbitrary per-range foreground colors, so this iteration uses a visible inline diagnostic underline plus the existing path summary rather than replacing the editor or forking the component.

## Tabs

Each terminal tab is now one hover group. Its close button is inside that group, takes layout space inside the tab, is hidden at rest and becomes visible only while the tab is hovered. The new-tab target fills the complete tab-bar height.

## Authoritative terminal core

No migration from a custom VTE grid was required. The active terminal surface is already `gpui_terminal::TerminalView`, and `gpui-terminal 0.1.0` is backed by `alacritty_terminal 0.25.1`. The `nexus-terminal` crate uses `vte` only as a parallel semantic projection tap for OSC/block metadata; it does not own the terminal screen, cursor, alternate screen or input rendering. A static architecture guard now checks this dependency and adapter contract.
