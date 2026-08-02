# Iteration 41 — tab-strip recovery, explicit SSH Enhanced activation and tab management

Date: 2026-08-02

## Scope

This iteration continues from the complete iteration-40 repository and reapplies the target-machine compiler corrections documented in `it40_work.md`. It fixes the title-bar regression that made multiple tabs occupy the same left-hand position, makes Enhanced SSH activation directly reachable from the host card, replaces command-error underlining with a quiet positive color signal, and adds resilient tab-management actions.

It does not change the PTY model, silently enable remote shell replacement, modify remote dotfiles, add `/lua`, add `/script`, or introduce an application updater.

## Root cause: stacked tabs and missing plus

The tab-strip `Div` was converted to the GPUI Component `Scrollable` wrapper before the tab, Settings, plus and gap children were attached. The wrapper can own the scrollbar, but it is not the horizontal flex owner expected by those later children. The result was visible in `current-40.png`: the children shared the same left origin, the Settings tab was hidden under a session tab, and the plus was inaccessible.

The corrected builder order is:

```text
horizontal flex Div
→ track ScrollHandle
→ attach session tabs / Settings / plus / free gap
→ convert the completed Div with overflow_x_scrollbar
→ attach wheel routing
```

Tabs remain direct children of the tracked flex container, so existing `scroll_to_item` calls continue to work. The plus is immediately after the final visible tab. The free gap follows the plus and is no longer registered as a macOS window-drag control, because that registration consumed the double-click gesture. The dedicated left title-bar drag region remains available.

## Tab lifecycle and management

The tab context menu now provides:

- New session tab;
- Close session tab;
- Close other tabs;
- Close tabs to the right;
- Color.

Batch close operations skip panes that require confirmation and report how many were retained instead of discarding running or unsaved state.

Session tabs can be reordered by holding the primary mouse button and dragging over another tab. Reordering preserves the active tab by stable `TabId`, updates the persisted topology order through the existing snapshot signature, scrolls the moved tab into view, and suppresses the synthetic click generated after a completed drag.

The Settings tab remains outside session reordering but participates in the same horizontal strip and remains open until explicitly closed.

## SSH Enhanced mode

The supplied `terminal_ssh2.md` log is unambiguous: the saved host was launched with `remote_mode: Classic`, and OpenSSH logged that Enhanced rcfile integration was not requested. Therefore the rcfile branch did not run and `ClassicTerminalFallback` was correct.

To make the required action visible without opening the full host editor, every SSH host card now contains a `Blocks on` / `Blocks off` control. It persists `RemoteMode::Enhanced` or `RemoteMode::Classic` through the existing SSH host store. The status notice explicitly says that a new session is required.

A mode change does not silently relabel an existing terminal. When opening a host, Nexus reuses only a tab whose actual `PaneKind::Ssh.remote_mode` matches the currently saved host mode. If the existing tab is Classic and the host has just been changed to Enhanced, the normal Open action creates a new Enhanced channel instead of returning to the stale Classic pane. The connection broker already rejects ControlMaster reuse across different saved remote modes.

Enhanced remains opt-in. When enabled, the flow remains:

```text
saved host mode Enhanced
→ fixed Bash capability probe
→ fixed inner-Bash ephemeral rcfile launcher
→ session-bound OSC 633 + OSC 133/7
→ projection authorization
→ NativePrompt and bottom composer
```

The rcfile syntax is checked with `bash -n`; no remote dotfile is written.

## Command and path validity presentation

The command-not-found underline has been removed entirely. The input uses a quiet positive signal only:

- known executable, builtin, alias, function or executable path: success green;
- an existing file/directory/symlink path when no direct command classification overrides it: success green;
- missing, non-executable, denied, dynamic or unknown command: normal foreground color.

Command validity is still excluded from GPUI input diagnostics, so no hover diagnostic card is created. Parse-incomplete and comment coloring from the existing shell analysis remains unchanged.

## Compiler recovery carried forward

The target-machine corrections from `it40_work.md` are included:

- local `clear_input` helper in `pane.rs`;
- `ScrollbarHandle` trait import;
- `uniform_list_max_offset` for `UniformListScrollHandle`;
- use of that helper in split Git Review wheel routing.

The pre-existing test import for `ellipsize_middle_text` is also repaired, and the duplicate `stderr` parameter accidentally present in the iteration-40 SSH source is removed.

## Validation

Dependency-free checks:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-33.py
python3 scripts/validate-iteration-34.py
python3 scripts/validate-iteration-35.py
python3 scripts/validate-iteration-36.py
python3 scripts/validate-iteration-37.py
python3 scripts/validate-iteration-38.py
python3 scripts/validate-iteration-39.py
python3 scripts/validate-iteration-40.py
python3 scripts/validate-iteration-41.py
bash -n /tmp/nexus-remote-rcfile.bash
```

Target macOS checks remain mandatory:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug,nexus_terminal=debug} cargo run -p nexus-app
```

## Manual acceptance

1. Restore/open at least ten session tabs and Settings. Confirm every tab has a separate position, Settings is visible, and horizontal scrolling works.
2. Confirm the plus is immediately after the last tab. Click it and verify a new focused local session is created.
3. Double-click the free area after the plus and verify the same new-session action occurs.
4. Right-click a session tab and exercise New, Close, Close others and Close right. Confirm running/unsaved panes are not silently closed.
5. Drag a session tab across several neighbors and restart the app; confirm the reordered topology is retained.
6. On the Ubuntu host card, click `Blocks off` so it becomes `Blocks on`, then click Open. Confirm a new session is created rather than reopening an old Classic tab.
7. Confirm logs contain the Enhanced Bash probe/activation message and the pane reaches NativePrompt. Toggle Blocks off and confirm a new session is explicitly Classic.
8. Type a known executable and an existing executable path; confirm green input. Type a missing command; confirm normal foreground with no underline or hover card.
