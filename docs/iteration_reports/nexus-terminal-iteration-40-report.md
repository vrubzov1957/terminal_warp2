# Nexus Terminal — iteration 40 report

**Date:** 2026-08-02  
**Project:** `nexus-terminal`  
**Iteration:** 40  
**Status:** **PARTIAL**

The requested source changes are implemented on top of `archive_v39.zip`, and all available dependency-free repository contracts pass. The status remains PARTIAL because this execution environment has no Rust toolchain or macOS/GPUI runtime; therefore `cargo fmt`, compilation, Clippy, workspace tests and interactive macOS/SSH acceptance could not be executed here.

## Input roles and precedence

- `archive_v39.zip` — **main archive and source of truth** for iteration 40. It already contained the user’s formatting and compiler corrections after iteration 39.
- `terminal_ssh1.md` — runtime diagnostic log. It was used only to determine the effective SSH mode and terminal-projection transition.
- No alternative repository archive was merged.
- The persistent `/workspace/projects/nexus-terminal/current` tree was not used as a code source and was not replaced, because the mandatory native gates could not run.

## Root cause of the SSH result

The supplied log shows that the session was created as:

```text
remote_mode: Classic
interaction_mode=ClassicTerminalFallback
```

Therefore the Bash probe and rcfile launcher were not requested for that connection. Classic SSH cannot expose the bottom native composer because Nexus does not receive a trusted prompt lifecycle from the remote shell.

The audit also found a second defect that would have affected an explicitly Enhanced host: the remote rcfile emitted an old private marker format (`NEXUS_REMOTE`) that the terminal projection does not authorize. Standard OSC 133 alone is intentionally treated as advisory and cannot grant native-editor ownership. The remote bootstrap now emits the same session-bound and versioned OSC 633 protocol used by local integration, paired with OSC 133 A/B/C/D and OSC 7.

A separate bottom input for SSH is technically possible. The input editor remains local; the remote side only needs to provide trustworthy prompt/command boundaries, exit status and CWD. In this implementation that is supplied by an opt-in ephemeral interactive Bash rcfile. It does not modify remote dotfiles. It is limited to compatible Bash environments and degrades to Classic SSH when the probe fails or the verified handshake is absent.

## What was done

### 1. Enhanced SSH and native composer

- Replaced the obsolete remote private marker with the canonical, session-bound protocol:
  - `OSC 633;Nexus;session=<SessionInstanceId>;version=2;shell=bash;event=...`;
  - paired OSC 133 `A/B/C/D` markers;
  - OSC 7 remote CWD;
  - private bootstrap-ready marker.
- Preserved a fixed inner-Bash launcher so process substitution is parsed by Bash itself and the final shell is interactive.
- Continued to source system/user Bash rc files without writing remote files.
- Preserved existing `PROMPT_COMMAND`; a DEBUG trap is installed only when no existing DEBUG trap is present.
- Extended the Enhanced handshake budget to eight seconds; Classic retains the normal fast fallback.
- Reused OpenSSH ControlMaster connections only when the saved host’s effective `RemoteMode` matches. Changing Classic/Enhanced now restarts the stale master instead of silently retaining its prior mode.
- Added explicit tracing and SSH connection-log text for:
  - Classic selected;
  - Enhanced probe success;
  - Classic fallback and its reason.
- Host cards now show a `Classic` or `Enhanced` badge, and the host editor explains that Enhanced Bash blocks enable the native bottom composer.
- New-host form preselection follows `[ssh].default_remote_mode`, while every saved host still stores its own explicit mode.

### 2. Search Review and Git Review

- Removed the temporary plus/minus Search Review sidebar-width controls.
- Set the file sidebar to a compact fixed width of 168 px.
- Preserved the file-list scroll position when another result is selected; only the content preview scroll resets.
- Made every preview line wrappable, including context lines above/below matches and long strings without spaces.
- Added a centered Nexus-blue `File found by name` / `Directory found by name` badge for path/name-only results, with a bounded ellipsized path beneath it.
- Kept Unified Git Review wrapped and vertically scrollable.
- Kept Split Git Review fixed-row/no-wrap with horizontal scrolling, but routed vertical wheel deltas only to vertical diff scrolling so trackpads do not move diagonally.
- Restored the existing Git Review helper functions after source-audit detected they had been accidentally displaced during the wrapping edit.

### 3. Tabs and Settings

- Returned the new-tab `+` to the tab strip immediately after the rightmost terminal/Settings tab.
- Made the tab strip consume the available flexible width instead of assigning a separate fixed strip width, preventing tabs from stacking at the left edge.
- Kept fullscreen, mascot and global controls outside the scrollable tab area.
- Added an unused title-bar gap after the plus; double left click within 420 ms creates a new local terminal session.
- Routed the AI-panel Settings action through the existing canonical `open_settings` lifecycle, so it creates/preserves the Settings tab rather than only switching the rendered screen.

### 4. SSH/Workspace sidebar controls and presence

- Replaced black component icon buttons/tooltips with native Nexus-themed icon-and-short-label controls (`Config`, `Search`, `Import`, `Refresh`).
- A host is shown as `connected` only when both:
  - a live SSH pane exists;
  - the broker connection is connected.
- After the remote shell exits, an ended pane is shown as `disconnected`, even if the reusable OpenSSH ControlMaster remains available for another channel.
- The detail text distinguishes the ended interactive session from the reusable master.

### 5. Command validity, Tab completion and ghost suggestions

- Removed command-validity diagnostics from GPUI `InputState`; this prevents its hover diagnostic popover.
- Kept command-not-found, non-executable and permission problems as a lightweight colored underline in the composer.
- Tab no longer commits ghost text.
- Right Arrow at the end of the draft remains the full ghost-suggestion commit gesture.
- Tab opens the native completion popup and commits its selected item when already open.
- If an explicit local Tab completion finishes with no candidates, Nexus opens the existing current-directory path/file picker (the same core surface used by Ctrl+T).
- Remote completion does not incorrectly open a local picker when no remote candidates are available.
- Updated the composer footer hint to show the new Tab/Right-Arrow roles.

### 6. Prefix-aware Up/Down history

- Up now starts live-session history navigation even when the composer is nonempty.
- The starting draft is frozen as the prefix and restore value.
- Candidates are newest-first, unique, live-session commands whose text starts with that prefix.
- Down walks toward newer matches and then restores the exact draft that existed before the first Up.
- Wider project/host/global history remains in explicit Ctrl+R and is not silently mixed into Up/Down.

### 7. Current-directory browser

- Made the CWD chip above the composer clickable for local/project NativePrompt sessions.
- Reused the bounded file-picker worker and overlay instead of adding a second file manager.
- The browser lists directories only, includes `..` when a parent exists, supports filtering, mouse, arrows and Enter.
- Selection submits a visible, shell-quoted command through the normal terminal path:
  - POSIX shells: `cd -- <path>`;
  - PowerShell: `Set-Location <path>`.
- Nexus does not mutate the process working directory behind the shell.

## Changed and new files

| Path | Change and reason |
|---|---|
| `crates/nexus-ssh/src/openssh.rs` | Canonical remote OSC protocol, fixed rcfile lifecycle, mode-aware ControlMaster reuse, Enhanced handshake timeout, diagnostics and protocol regression test. |
| `crates/nexus-ui/src/pane.rs` | Search/Git review corrections, command underline-only diagnostics, Tab/file fallback, prefix history, CWD browser and regression tests. |
| `crates/nexus-ui/src/workspace.rs` | Persistent Settings routing, tab-strip/plus/double-click geometry, themed labeled sidebar controls, SSH mode badge and accurate ended-session status. |
| `config/nexus.example.toml` | Clarified that `default_remote_mode` only preselects the new-host editor and each saved host keeps an explicit mode. |
| `scripts/validate-iteration-39.py` | Updated the iteration-39 contract to accept the intentionally fixed Search Review width and formatted static completion specs. |
| `scripts/validate-iteration-40.py` | New dependency-free contracts for SSH handshake, viewer, tabs, sidebar, completion, history and CWD navigation. |
| `docs/ITERATION_40_SSH_COMPOSER_VIEWER_TABS_HISTORY_NAVIGATION_2026-08-02.md` | Architecture, behavior, validation and manual acceptance for iteration 40. |
| `CHANGELOG.md` | Added version 0.3.40 summary. |
| `MANIFEST.sha256` | Regenerated complete repository integrity manifest. |

## Architectural decisions important for following iterations

1. **Classic and Enhanced SSH are explicit different products states.** Classic is a real terminal fallback; it cannot claim a native composer without verified integration.
2. **Native SSH input remains local.** Remote integration supplies semantic lifecycle only; it never owns GPUI input and does not require a remote GUI.
3. **Standard OSC 133 is insufficient authority.** NativePrompt requires a matching session-bound private marker followed by its paired standard event.
4. **A reusable SSH master must include effective terminal mode in reuse policy.** Connection identity alone is insufficient when terminal bootstrap behavior changes.
5. **Remote integration is fail-soft, not universal.** Bash-only ephemeral injection cannot guarantee compatibility with restricted shells, `.bashrc` that exits/execs another shell, conflicting prompt frameworks or missing Bash.
6. **Tab and ghost acceptance are separate.** Tab owns structured completion; Right Arrow owns the inline ghost.
7. **Up/Down history is session-local and prefix-scoped.** Ctrl+R remains the explicit wider history surface.
8. **Directory navigation is a visible shell command.** The UI assists selection but does not create a second hidden CWD authority.
9. **Settings existence is separate from active screen.** All Settings entry points must use the persistent tab lifecycle.
10. **SSH broker presence is not an interactive-session presence.** UI status must distinguish reusable transport from a live PTY channel.

## Checks

| Command / check | Result | Details |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Repository structural validator passed; workspace manifest `71d84d77ca9f`. |
| `python3 scripts/validate-iteration-33.py` | **passed** | Generic Luau runtime/security contracts retained. |
| `python3 scripts/validate-iteration-34.py` | **passed** | Package manager/developer workflow contracts retained. |
| `python3 scripts/validate-iteration-35.py` | **passed** | Skill launcher, host GUI and timeline contracts retained. |
| `python3 scripts/validate-iteration-36.py` | **passed** | Internal commands, Git/Search Review contracts retained. |
| `python3 scripts/validate-iteration-37.py` | **passed** | Input/search/settings/mini-app UX contracts retained. |
| `python3 scripts/validate-iteration-38.py` | **passed** | Skills hardening contracts retained. |
| `python3 scripts/validate-iteration-39.py` | **passed** | H-upgrade contracts retained with the new fixed Search Review sidebar contract. |
| `python3 scripts/validate-iteration-40.py` | **passed** | New SSH/composer/viewer/tabs/history/navigation contracts present. |
| Python `compileall` for `scripts/` | **passed** | Python syntax; generated cache removed afterwards. |
| All TOML/JSON/plist parse | **passed** | Structured repository files parse successfully. |
| `bash -n` for repository shell files | **passed** | Shell syntax. |
| Extracted `REMOTE_BASH_RCFILE` + `bash -n` | **passed** | The exact Rust raw rcfile payload parses as Bash. |
| Changed-source whitespace/conflict scan | **passed** | No new trailing whitespace or conflict markers in changed files. Existing unrelated historical documentation whitespace was not rewritten. |
| `MANIFEST.sha256` verification | **passed** | 270 repository entries match their SHA-256 digests. |
| `cargo fmt --all -- --check` | **failed** | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `RUST_LOG=... cargo run -p nexus-app` | **failed** | `cargo: command not found`, exit 127; target macOS/GPUI runtime is also unavailable. |
| Manual Ubuntu/macOS SSH and GPUI acceptance | **not run** | Requires the user’s macOS build and an authenticated Ubuntu host. |

## How to build and run

On the target macOS development machine:

```bash
cd /path/to/nexus-terminal
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=info,nexus_ssh=debug,nexus_terminal=debug,nexus_session=debug cargo run -p nexus-app
```

Dependency-free checks:

```bash
python3 scripts/static-validate.py
for n in 33 34 35 36 37 38 39 40; do
  python3 scripts/validate-iteration-$n.py
done
```

Release build after all checks pass:

```bash
cargo build -p nexus-app --release
```

## Manual verification

1. Open the saved Ubuntu host editor and enable `Enhanced Bash blocks`; save it.
2. Reconnect. Confirm the host card says `Enhanced`, logs show the Bash probe and `Enhanced Bash integration active`, and the pane reaches NativePrompt with the bottom composer.
3. Confirm `remote_mode: Enhanced` appears in the prepared session log. If it still says Classic, the saved host flag was not enabled/persisted.
4. Disable Enhanced and reconnect. Confirm the log explicitly says Classic was selected and no native-composer claim is made.
5. Test Bash absent/probe failure: confirm a readable Classic fallback reason and a usable terminal.
6. Execute `pwd`, `cd`, a successful command and a failing command. Confirm blocks, remote CWD and exit statuses update.
7. Type `exit`; confirm the host card becomes `disconnected` even if a new connection can reuse/recreate the master.
8. Search a file with several long context lines and multiple hits. Confirm every line wraps, vertical wheel movement stays vertical and the left result list does not jump when clicking another row.
9. Open a filename-only match. Confirm the centered blue badge and bounded filename/path.
10. Open enough tabs to overflow. Confirm no overlap, plus follows the last tab and fixed controls remain visible. Double-click the free gap to create a local session.
11. Open AI and press Settings. Confirm a persistent Settings tab appears.
12. Type a missing command and hover it. Confirm only the underline is present.
13. Type a draft with ghost text. Confirm Right Arrow accepts it; Tab opens completion instead. For an unknown local command/context with no candidates, confirm the path picker opens.
14. With `uv list` and `uv sync` in live-session history, type `uv`, then Up/Up/Down/Down. Confirm `uv sync`, `uv list`, `uv sync`, then the original `uv`.
15. Click the CWD chip, choose a child folder and parent folder. Confirm a visible `cd`/`Set-Location` block changes the shell directory.

## Known limitations

- Native Rust type checking, formatting, Clippy and tests are unverified in this environment. Dependency-free validators cannot prove GPUI method/type correctness.
- Enhanced SSH must be explicitly enabled for the saved host. The supplied log tested Classic mode.
- Ephemeral integration currently targets interactive Bash. Hosts without Bash, restricted/forced commands, `.bashrc` that exits or replaces Bash, or incompatible prompt/trap frameworks may remain Classic or degraded.
- A missing handshake degrades presentation to ClassicTerminalFallback; it does not automatically kill the live remote shell and reconnect a second time, avoiding a reconnect loop and duplicate authentication prompts.
- Existing DEBUG traps are preserved; when one is present, pre-command `C` markers may be unavailable while prompt/CWD/exit lifecycle remains partially usable.
- Search Review uses a fixed compact sidebar in this iteration; mouse drag resizing is intentionally not implemented.
- Split Git Review remains no-wrap to preserve deterministic left/right row alignment.
- The CWD browser is local/project-only. Remote folder navigation requires the existing SFTP path surface and is not guessed from a Classic SSH prompt.
- The custom title-bar double-click gesture requires target-macOS verification alongside native window dragging/fullscreen behavior.

## Important for the next iteration

1. Run the full Cargo suite first and fix every compiler/Clippy diagnostic before adding scope.
2. Attach a new SSH log from a host whose saved card clearly shows `Enhanced`; verify the private/standard marker transition and native composer.
3. Test Ubuntu Bash 4/5, macOS Bash 3.2 if supported, no-Bash Alpine, an existing DEBUG trap and a complex `PROMPT_COMMAND`.
4. Add a user-visible integration state badge (`Probing`, `Active`, `Degraded`, `Classic fallback`) if logs show that the current Classic/Enhanced host badge is insufficient.
5. Consider a bounded draggable Search Review divider only after the fixed compact width is accepted and GPUI pointer-capture behavior is tested.
6. Verify title-bar double-click does not interfere with native drag/fullscreen behavior on target macOS.
