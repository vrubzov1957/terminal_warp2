# Iteration 29 — title-bar budget, checked target opening and SSH presence

**Date:** 2026-08-01  
**Source baseline:** `archive_v28.zip`  
**Status:** source candidate; native macOS validation remains required.

## Scope

This iteration corrects user-visible regressions around crowded title bars, Workspace Search / Quick Open activation, SSH session presence, SFTP refresh and the compact right-side inventory UX. It follows the central roadmap boundaries: terminal state remains pane-owned, SSH transport remains system OpenSSH/SFTP, search targets go through the shared local target adapter, and Project Workspace removal only affects the device registry.

## Decisions

### Fixed controls own a reserved title-bar budget

The title bar now reserves the exact width of window drag area, new-tab control, fullscreen control, mascot, side-panel toggle and profile/settings menu. Normal tabs and the Settings tab share the remaining horizontal budget and overflow inside the tab scroller. Required controls therefore cannot be pushed outside the viewport by a large tab count.

### Unread means unseen output

A pane now knows whether its tab is active. Only meaningful block/startup activity marks the pane unread while the tab is inactive; cursor-only repaints do not. Activating the tab clears unread state, and the title bar renders the blue dot only for an inactive unread tab. Running, failed and connection states retain their separate indicators.

### Search activation is acknowledged before the picker closes

Search/Quick Open keeps its selected row and result set while a worker invokes the local target adapter. Editor/platform launchers are checked for an immediate non-zero exit during a bounded verification window. A still-running launcher is left untouched and treated as accepted. The picker closes and restores the Shell draft only on success; failures remain visible without resetting selection or scroll window.

Backspace returns to Shell when the search query is empty or when the caret is already at byte position zero. Escape behavior is unchanged.

### SSH master and SSH session are different states

`ConnectionStatus::Connected` describes a reusable OpenSSH master. It no longer alone produces a green “connected” host card. The UI projects both broker and pane state:

- **connected** — at least one live SSH terminal pane;
- **session ended** — an opened pane exited/disconnected/failed and no live pane remains;
- **archived** — only dormant restored tabs exist;
- **ready** — the managed OpenSSH master is available without a live terminal pane;
- broker resolving/auth/failure/offline states otherwise.

Host cards expose **Open** for an existing tab and **New** for an additional terminal channel. When no tab exists, **Open** creates one. Files and Disconnect remain tied to the managed OpenSSH connection.

### IP highlighting is typed host rendering

The SSH inventory already owns structured `hostname`, `username`, `port` and optional alias fields. IPv4/IPv6 highlighting therefore uses `hostname.parse::<IpAddr>()` once while building the small host card. It does not add viewport regex scanning, per-cell styling or terminal-renderer work. Non-IP hostnames keep the muted address color.

### Remote directory state follows completed writes

Completed SFTP uploads and successful Remote Edit save-back refresh the currently visible parent directory when it matches the changed remote path. Refresh still uses the generation-bound remote browser request path, preserving stale-response protection.

### Sidebar actions are compact but remain explicit

SSH top-right actions are configuration folder, search and SSH-config import. Project Workspace top-right actions are search and refresh. Full-width add cards center their labels. A minus action appears only for a Project Workspace that has no open/dormant tab and invokes the existing local-registry-only forget service; project files are not changed.

## Files changed

- `crates/nexus-intelligence/src/open_target.rs` — checked, bounded target launcher.
- `crates/nexus-intelligence/src/lib.rs` — exports checked activation.
- `crates/nexus-ssh/src/store.rs` and `src/lib.rs` — shared SSH configuration-folder resolver.
- `crates/nexus-ui/src/pane.rs` — acknowledged search activation, left-edge Backspace, active/unread state.
- `crates/nexus-ui/src/workspace.rs` — fixed title budget, SSH presence/actions, remote refresh, address styling and sidebar toolbar changes.
- `assets/mascot/nexus-mascot.toml` — slower idle frame hold.
- `scripts/validate-iteration-29.py` — source-level regression contracts.

## Native acceptance checklist

1. Open enough tabs to force horizontal tab scrolling and verify mascot, side-panel and profile/settings controls remain visible.
2. Produce output in an inactive tab and verify one blue dot appears; activate the tab and verify it clears; output observed in the active tab must not create a later false dot.
3. Test `Cmd+P` on a directory and file and `Cmd+Shift+F` on a file match. Verify Finder/editor activation and exact source line where supported.
4. Force a launcher failure and verify the search picker and selected row remain in place.
5. In Search/Quick Open, verify Escape, empty Backspace and left-edge Backspace restore the original Shell draft.
6. Connect to SSH, run `exit`, and verify the card changes from connected to session ended within the topology refresh interval. Verify Open and New semantics.
7. Interrupt connectivity and verify broker health changes to offline/degraded without affecting unrelated tabs.
8. Drag a file into the active SFTP directory and verify it appears automatically after transfer completion.
9. Save a Remote Edit file and verify the matching remote directory refreshes.
10. Verify SSH folder/search/import and Workspace search/refresh icons, centered add cards and local forget action.
