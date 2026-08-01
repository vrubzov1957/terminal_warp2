# Iteration 30 — Search activation, SSH lifecycle, semantic IP output and side-panel cleanup

**Date:** 2026-08-01  
**Baseline:** `archive_v29.zip`  
**Target:** macOS-first Rust/GPUI Nexus Terminal

## Scope

This iteration closes the remaining interaction defects around Workspace Search, managed SSH session truth, SFTP refresh, host/workspace destructive actions, terminal IP presentation and side-panel density. It does not introduce a new terminal core, SSH transport or UI dependency.

## Decisions

### Search results remain stable until the target is accepted

A selected Workspace Search/Quick Open row is already a stable result even while later batches are streaming. Activation now cancels the outstanding search, retains the overlay and its selection, performs the platform/editor handoff off the UI thread, and closes the overlay only after the opener accepts the target. Failure leaves the same row available for retry. Empty or left-edge Backspace returns to Shell and restores the separate Shell draft.

### SSH presence is derived from pane lifecycle, not only ControlMaster health

OpenSSH broker availability and a live terminal channel are distinct states. Critical PTY lifecycle events (`ReaderClosed`, `ChildExited`, fatal worker failures) use reliable delivery from worker threads. Pane state becomes `Exited`, `Disconnected` or `Failed` immediately, and the SSH panel renders `connected`, `session ended`, `archived`, `ready` or broker failure independently. Existing tabs are opened explicitly; `New` creates a separate session.

### Unread markers represent user-relevant background activity

The blue tab marker no longer hashes snapshot generations. It changes only when inactive panes receive new/changed output, reach a terminal completion/interruption/failure state, or disconnect. Paint-only generations and equivalent snapshots are ignored. Selecting the tab clears the marker.

### IPv4 color is a bounded presentation concern

The GPUI terminal reader is wrapped by a streaming ANSI-aware adapter. The block projection receives the original PTY bytes unchanged. The adapter:

- scans only newly read printable bytes, never retained scrollback;
- retains at most one bounded candidate across read boundaries;
- does not inspect OSC/DCS/APC/PM or CSI payloads;
- validates IPv4 octets with `std::net::Ipv4Addr`;
- temporarily applies the Nexus bright-magenta semantic target color;
- restores default, basic, indexed or RGB application foreground state after the address.

Completed block/transcript rendering applies the same palette token directly to exact IPv4 byte ranges, including output that already has an ANSI foreground.

### Deletion is scoped and recoverable

SSH host deletion coordinates the host TOML, device-local credential binding and runtime SQLite metadata. The file is moved to a same-directory tombstone first; failures trigger rollback from captured state. Project Workspace deletion removes only `.nexus/workspace.toml`, its now-empty `.nexus` directory when safe, and the local registry entry. The project root and unrelated files are never removed. Both edit forms use full-width red two-step confirmation controls and reject deletion while related tabs remain open.

### Side-panel geometry is shared

SSH, Workspaces and AI use the same fixed 320 px width. Toolbars use compact framework buttons with native tooltips. The AI panel retains only mode, preset/context, conversation and composer controls; provider setup stays in Settings. The redundant bottom Import/Upload host-list actions are removed, while top import and SFTP-directory upload workflows remain available.

## Validation contract

`python3 scripts/validate-iteration-30.py` checks the iteration-specific source boundaries and then runs the iteration-28 compatibility validator plus the repository static validator. Native Cargo formatting, checking, Clippy and tests remain mandatory on a machine with Rust 1.97.1 and the macOS/GPUI build prerequisites.

## Manual acceptance focus

1. Run a long Workspace Search, scroll, select a result and open it while search is still streaming; success must close the overlay, failure must preserve selection and position.
2. In an SSH tab run `exit`; the pane must end and the host card must show `session ended`, not `connected`.
3. Disconnect the network or terminate the OpenSSH master; the host card must leave the connected state without reopening the panel.
4. Verify the unread dot appears only for inactive output/completion/disconnect and clears on tab selection.
5. Confirm IPv4 addresses in colored login output use the semantic magenta foreground while surrounding green/default text is preserved.
6. Drag a file into the visible SFTP directory and confirm the listing refreshes after completion.
7. Delete a disposable host and Project Workspace definition; confirm runtime/binding/config records are gone and unrelated files remain.
8. Compare SSH, Workspaces and AI panel widths and verify icon tooltips.
