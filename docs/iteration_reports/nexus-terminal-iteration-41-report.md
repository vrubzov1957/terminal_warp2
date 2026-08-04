# Nexus Terminal — iteration 41 report

**Date:** 2026-08-02  
**Project:** `nexus-terminal`  
**Iteration:** 41  
**Status:** **PARTIAL**

The requested corrections are present in the candidate repository and all available dependency-free checks pass. The status remains PARTIAL because this environment has no Rust/Cargo toolchain and cannot run the native macOS GPUI application. The candidate was therefore not promoted to `/workspace/projects/nexus-terminal/current`.

## Input roles and precedence

- `nexus-terminal-iteration-40-result.zip` — latest complete repository candidate and source code base for this iteration.
- `it40_work.md` — target-machine compile-fix report; its `pane.rs` corrections were reproduced in the candidate and its omitted test import issue was also fixed.
- `terminal_ssh2.md` — runtime diagnostic log. It proves the tested host was launched with `remote_mode: Classic`, so the Enhanced Bash rcfile branch was never requested.
- `current-40.png` — visual evidence of the tab-strip regression: session tabs, Settings and the plus control were occupying the same left origin.
- `archive_v39.zip` — older authoritative source for iteration 40. It was not used as a direct code base here because doing so would discard the iteration-40 functionality already under test.

No unrelated code archive was merged.

## What was done

### 1. Tab-strip geometry and missing plus

The root cause was the GPUI builder order. The tab-strip `Div` was converted into the scrollbar wrapper before the session tabs, Settings tab, plus button and free gap were attached. Those later children therefore no longer participated in the intended horizontal flex layout and could stack at the left edge.

The strip now:

- tracks the existing `ScrollHandle`;
- attaches all session tabs, Settings, the plus button and free gap as direct horizontal flex children;
- converts the completed `Div` through `overflow_x_scrollbar()` only afterwards;
- retains direct-child indexing, so existing `scroll_to_item()` calls remain valid;
- places `+` directly after the last visible tab;
- leaves fixed fullscreen, mascot, side-panel and profile controls outside the scroll budget.

The free gap no longer uses `WindowControlArea::Drag`, because that control consumed the double-click gesture. The dedicated left title-bar drag region remains available. Double-clicking the gap now invokes the same local-session creation path as the plus button.

### 2. Tab context menu and mouse reordering

The tab context menu now contains:

- `New session tab`;
- `Close session tab`;
- `Close other tabs`;
- `Close tabs to the right`;
- `Color`.

Batch close actions skip panes that require confirmation and report the number retained rather than silently terminating running or unsaved activity.

Session tabs can be reordered by holding the primary mouse button and dragging over another session tab. Reordering:

- uses stable `TabId` identity;
- preserves whichever tab was active;
- updates the existing persisted topology order;
- scrolls the moved tab into view;
- suppresses the synthetic click normally emitted after a drag.

Settings remains a persistent closable app tab and is not mixed into session-tab reordering.

### 3. SSH Enhanced mode activation

`terminal_ssh2.md` contains:

```text
Classic SSH mode selected; enhanced rcfile integration was not requested
remote_mode: Classic
interaction_mode=ClassicTerminalFallback
```

Therefore rcfile injection did not fail during that run; it was never selected.

To make the required host policy visible and testable:

- every SSH host card now has a short `Blocks on` / `Blocks off` action;
- the action persists `RemoteMode::Enhanced` or `RemoteMode::Classic` using the existing SSH host store;
- the status explicitly states that a new SSH session is required;
- opening a host reuses only a tab whose actual `PaneKind::Ssh.remote_mode` matches the currently saved host mode;
- after changing a host from Classic to Enhanced, normal `Open` creates a new Enhanced session instead of returning to a stale Classic tab;
- the Classic diagnostic now points to the visible `Blocks on` control.

Enhanced remains explicit per host. No remote dotfile is modified. The existing flow remains Bash probe → fixed inner-Bash ephemeral rcfile → session-bound OSC 633 plus OSC 133/7 → projection authorization → NativePrompt.

The extracted remote rcfile passes `bash -n`.

### 4. Command/path validity presentation

The red command underline was removed completely.

The composer now uses positive-only coloring:

- known executable, builtin, alias, function or executable path → success green;
- existing file, directory or symlink path when no direct command result overrides it → success green;
- missing, denied, non-executable, dynamic or unknown command → normal foreground color.

Command validity is still not attached to GPUI input diagnostics, so no command-not-found hover card is created. Existing parse-incomplete/comment coloring remains unchanged.

### 5. Target-machine compile corrections carried forward

The changes described in `it40_work.md` were reproduced:

- imported `ScrollbarHandle`;
- added `uniform_list_max_offset` for `UniformListScrollHandle`;
- replaced the unsupported virtual-list `max_offset()` call;
- added a pane-local `clear_input` helper.

Additional source corrections:

- imported `ellipsize_middle_text` into the test module, fixing the test compile issue noted by the executor;
- removed an accidental duplicate `stderr` parameter in the SSH source;
- updated historical validators 38 and 40 so they check the corrected GPUI builder order and the current positive-color command UX rather than obsolete literal code.

## Changed and new files

| Path | Change and reason |
|---|---|
| `crates/nexus-ui/src/workspace.rs` | Corrected scrollbar/flex builder order; restored Settings/plus visibility; enabled double-click new tab; added tab context actions, confirmation-safe batch close, mouse reorder, SSH Blocks toggle and mode-aware tab reuse. |
| `crates/nexus-ui/src/pane.rs` | Applied target compile fixes, removed command underline, added positive command/path coloring, repaired ellipsis test import and added color regression coverage. |
| `crates/nexus-ssh/src/openssh.rs` | Improved Classic-mode guidance and removed duplicate `stderr` parameter while retaining the fixed Enhanced Bash bootstrap. |
| `scripts/validate-iteration-38.py` | Replaced obsolete adjacency check with an order check that permits direct children before scrollbar conversion. |
| `scripts/validate-iteration-40.py` | Updated command-validity acceptance from underline-only to positive-only text color. |
| `scripts/validate-iteration-41.py` | Added dependency-free contracts for compile recovery, tab geometry, plus/gap behavior, context actions, drag reorder, SSH activation and command coloring. |
| `docs/ITERATION_40_SSH_COMPOSER_VIEWER_TABS_HISTORY_NAVIGATION_2026-08-02.md` | Added a supersession note for iteration-41 tab and command-validity behavior. |
| `docs/ITERATION_41_TAB_STRIP_SSH_MODE_AND_TAB_MANAGEMENT_2026-08-02.md` | New architecture, root-cause analysis, validation and manual acceptance document. |
| `CHANGELOG.md` | Added the 0.3.41 entry. |
| `MANIFEST.sha256` | Regenerated complete repository integrity manifest. |

## Architectural decisions important for following iterations

1. **The flex owner must be complete before Scrollable conversion.** GPUI Component scrollbar wrappers are decorators, not substitutes for the horizontal tab flex container.
2. **Session tabs remain direct scroll children.** This preserves existing `ScrollHandle::scroll_to_item()` semantics.
3. **The plus belongs to the scrollable tab sequence.** It follows the final session/Settings tab; fixed global controls remain outside the sequence.
4. **The free tab gap owns the double-click gesture, not window dragging.** A separate left drag region handles window movement.
5. **Tab order is stable-ID state.** Reordering preserves the active tab by `TabId` and persists through the existing topology snapshot.
6. **Batch close is fail-safe.** Tabs requiring confirmation are skipped rather than force-closed.
7. **SSH host policy and live pane mode are distinct.** A saved Enhanced host cannot reuse a Classic terminal pane and pretend integration is active.
8. **Enhanced SSH remains opt-in.** The new quick action improves discoverability without silently replacing a user’s remote shell.
9. **Command validation is positive-only.** Known commands/paths gain color; missing commands remain neutral and do not produce intrusive diagnostics.

## Checks

| Command / check | Result | Details |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 273 files; workspace manifest 71d84d77ca9f` |
| `python3 scripts/validate-iteration-33.py` | **passed** | Generic Luau runtime/security contracts retained. |
| `python3 scripts/validate-iteration-34.py` | **passed** | Skill package-manager contracts retained. |
| `python3 scripts/validate-iteration-35.py` | **passed** | Skill launcher/GUI/block contracts retained. |
| `python3 scripts/validate-iteration-36.py` | **passed** | Internal command/Git/Search Review contracts retained. |
| `python3 scripts/validate-iteration-37.py` | **passed** | Routing/search/settings/mini-app UX contracts retained. |
| `python3 scripts/validate-iteration-38.py` | **passed** | Compile recovery and Skills hardening contracts retained with corrected tab-scroll order check. |
| `python3 scripts/validate-iteration-39.py` | **passed** | H-upgrade contracts retained. |
| `python3 scripts/validate-iteration-40.py` | **passed** | SSH/viewer/history contracts retained with updated command-color UX. |
| `python3 scripts/validate-iteration-41.py` | **passed** | New tab/SSH/color/compiler contracts present. |
| `python3 -m compileall -q scripts tools` | **passed** | Python syntax checked; generated caches removed before packaging. |
| `bash -n` for repository shell/Bash/Zsh scripts | **passed** | Shell syntax accepted. |
| Extracted `REMOTE_BASH_RCFILE` + `bash -n` | **passed** | Ephemeral remote Bash rcfile syntax accepted. |
| Parse all TOML/JSON/plist files | **passed** | All configuration/assets parse. |
| `git diff --no-index --check` | **passed** | No whitespace-error diagnostics. |
| `sha256sum -c MANIFEST.sha256` | **passed** | All 272 manifest entries match. |
| `cargo fmt --all -- --check` | **failed** | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo run -p nexus-app` | **failed** | `cargo: command not found`, exit 127; target macOS GPUI runtime unavailable. |
| Manual macOS UI/SSH acceptance | **not run** | Requires the user’s target Mac and Ubuntu host. |

## How to build and run

On the target macOS development machine:

```bash
cd /path/to/nexus-terminal
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug,nexus_terminal=debug} cargo run -p nexus-app
```

Dependency-free checks:

```bash
python3 scripts/static-validate.py
for n in 33 34 35 36 37 38 39 40 41; do
  python3 scripts/validate-iteration-$n.py
done
sha256sum -c MANIFEST.sha256
```

Release build after all gates pass:

```bash
cargo build -p nexus-app --release
```

## Manual verification

1. Start with roughly ten restored/open session tabs and open Settings. Confirm all tabs have separate horizontal positions and Settings has its own visible tab.
2. Confirm the plus follows the rightmost tab. Click it and verify a focused local terminal session appears.
3. Double-click the free area after the plus; verify it performs the same action.
4. Right-click a session tab. Test New, Close, Close others and Close right. Verify tabs with running/unsaved state are retained for explicit confirmation.
5. Drag a session tab across several neighbors. Confirm the active tab remains active and the order survives restart.
6. On the Ubuntu host card, click `Blocks off` so the control becomes `Blocks on`. Click Open. Confirm a new Enhanced session is created rather than reopening the previous Classic pane.
7. Confirm logs contain `SSH enhanced Bash integration selected` and `Enhanced Bash integration active`, followed by shell bootstrap stages and NativePrompt. If Bash probe/handshake fails, confirm a specific Classic fallback reason is shown.
8. Type a known executable such as `git` or `cargo`; confirm green text. Type an unavailable command; confirm ordinary foreground with no line through/under the text and no hover card.
9. Recheck the Search Review, completion, history and CWD browser functions once tabs are usable again.

## Known limitations

- Native Rust type checking, formatting, Clippy and tests are not verified in this environment.
- Mouse drag ordering and title-bar event precedence require target GPUI/AppKit testing.
- Enhanced SSH remains Bash-only and depends on the host being explicitly set to `Blocks on`; Classic remains a valid fallback.
- Existing Classic SSH tabs are not mutated into Enhanced sessions. A new channel is created, preserving honest process/session identity.
- Batch close intentionally leaves confirmation-requiring tabs open; there is no multi-tab confirmation queue in this iteration.
- Settings is not draggable among terminal sessions; it remains an app-owned tab after the session sequence.

## Important for the next iteration

1. Run the complete Cargo suite first and fix every type/API/warning issue before adding new scope.
2. Capture a screenshot with 10+ tabs, Settings and the plus visible after the corrected builder order.
3. Capture an Enhanced SSH log beginning with the host-card `Blocks on` action and verify the full probe/bootstrap/NativePrompt sequence.
4. Exercise drag reordering with overflowed tabs and verify topology persistence after force quit/restart.
5. Decide whether a separate compact one-time Enhanced explanation should appear on the first `Blocks on` action; do not silently default existing hosts to Enhanced.
