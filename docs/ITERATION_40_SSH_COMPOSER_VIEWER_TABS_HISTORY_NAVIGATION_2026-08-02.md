# Iteration 40 — SSH native composer handshake and terminal UX corrections

Date: 2026-08-02

> Superseded UX note: iteration 41 changes the command-not-found underline to positive-only text coloring and corrects the tab-strip scrollbar builder order, tab-gap gesture ownership and tab management.

## Scope

This iteration starts from the formatted and compile-corrected `archive_v39.zip`. It repairs the SSH enhanced-mode handshake and the connected terminal UX regressions reported during target-macOS testing. It does not add `/lua`, `/script`, an application updater, a new SSH transport, or a second terminal/session model.

## SSH enhanced Bash integration

The supplied runtime log showed that the tested host was launched with `remote_mode: Classic`; therefore the ephemeral rcfile branch was never selected and the projection correctly stayed in `ClassicTerminalFallback`.

A second code defect would also have prevented a reliable native composer after selecting Enhanced mode: the remote rcfile emitted a private marker format that the terminal projection does not authorize. The remote bootstrap now uses the same session-bound, versioned private OSC 633 protocol as the local Bash integration, paired with OSC 133 A/B/C/D and OSC 7 CWD markers.

The effective flow is now:

```text
saved host mode = Enhanced
→ reuse/restart OpenSSH ControlMaster for the same effective mode
→ bounded Bash capability probe
→ fixed inner-Bash launcher
→ interactive Bash with process-substitution rcfile
→ system/user Bash rc loading
→ session-bound private OSC + standard OSC lifecycle
→ projection verifies the exact SessionInstanceId
→ NativePrompt and the bottom composer
```

Classic remains the explicit default. The host card and editor show `Classic` or `Enhanced`; the host editor explains that Enhanced Bash blocks enable the native bottom composer. If the fixed Bash probe fails, the connection remains Classic and the reason is written to tracing and the SSH connection log.

Changing a saved host between Classic and Enhanced invalidates the reused ControlMaster instance so a stale connection cannot keep the previous terminal mode. Enhanced sessions use an eight-second shell-integration handshake budget; Classic retains the normal fast fallback.

No remote dotfile is modified, no host/profile string is interpolated into the fixed bootstrap code, and a private OSC marker remains advisory terminal metadata rather than a security authority.

## Search Review and Git Review

- Search Review file navigation has a fixed compact 168 px sidebar.
- The temporary plus/minus width controls were removed.
- Selecting a file resets only the content preview scroll; the file-list scroll position is preserved.
- Every preview line, including nonmatching context lines, is split into bounded Unicode-safe chunks and may wrap.
- Path/name-only results render a centered Nexus-blue `File found by name` or `Directory found by name` badge, with a bounded ellipsized path beneath it.
- Unified Git Review remains wrapped and vertically scrollable.
- Split Git Review retains deterministic paired rows and horizontal scrolling; a vertical wheel delta is not converted into horizontal movement.

## Tabs and Settings

- The new-tab `+` is part of the tab strip immediately after the rightmost session/Settings tab.
- The remaining title-bar gap is a native drag region; a double left click in that gap creates a new local terminal session.
- The tab strip owns the available flexible width and fixed title controls remain outside it, preventing tabs from stacking at the left edge.
- The AI-panel Settings action now uses the canonical persistent Settings-tab lifecycle instead of directly switching an app screen.

## SSH sidebar

- SSH/Workspace toolbar controls are native Nexus-themed icon-and-short-label buttons rather than black component buttons/tooltips.
- Host cards display a Classic/Enhanced mode badge.
- A live interactive channel is required for a `connected` status. After `exit`, an ended pane is shown as `disconnected`, even when the reusable OpenSSH master remains ready for another channel.

## Composer behavior

- Command-not-found and non-executable-command states are represented by a lightweight underline only. Command diagnostics are not attached to the GPUI input component, so no hover diagnostic card appears.
- Right Arrow at the end of the draft is the only full ghost-suggestion commit gesture.
- Tab opens/commits the native completion popup. If an explicit local completion request finishes with no candidates, Nexus opens the existing current-directory file/path picker instead of committing ghost text.
- Up/Down history navigation works with a nonempty draft. The first Up freezes that draft as a prefix, navigates newest-first unique commands starting with it, and Down past the newest match restores the frozen draft.

## Current-directory browser

The CWD chip above the composer is now actionable for local/project prompts. It opens the existing bounded file-picker surface in folder-only mode, includes `..` when a parent exists, and supports filtering, mouse selection, arrows and Enter. Choosing a directory submits a visible, shell-quoted `cd -- <path>` or PowerShell `Set-Location <path>` through the normal terminal command path. It does not mutate the process CWD behind the shell.

## Validation

Dependency-free validation:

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
```

Target macOS validation remains mandatory:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug,nexus_terminal=debug} cargo run -p nexus-app
```

## Manual acceptance

1. Edit the Ubuntu host, enable `Enhanced Bash blocks`, save it, reconnect, and confirm the host card says Enhanced.
2. Confirm logs show the Bash probe and `Enhanced Bash integration active`, then confirm the session transitions to NativePrompt with the bottom composer.
3. Disable the option and reconnect; confirm Classic mode is explicit and no enhanced claim is made.
4. Run `exit`; confirm the host card becomes disconnected while reconnect remains available.
5. Search a file with several context lines and long unbroken strings; verify all lines wrap and the left list does not jump to the top when another row is clicked.
6. Open a path/name result; verify the centered blue badge and bounded path.
7. Open many tabs; verify no overlap, the plus follows the last tab, and fixed controls/mascot remain visible. Double-click the unused title-bar gap and confirm a new local session opens.
8. Type an unavailable command; verify only an underline appears and no hover card is shown.
9. Type a partial command with ghost text; Tab must open completion, Right Arrow must accept the ghost, and an empty local completion must open the path picker.
10. With history containing `uv list` and `uv sync`, type `uv`, press Up/Up/Down/Down, and confirm `uv sync`, `uv list`, `uv sync`, then the original `uv` draft.
11. Click the CWD chip, enter a folder with mouse or Enter, and confirm a visible `cd` block changes the shell CWD.
