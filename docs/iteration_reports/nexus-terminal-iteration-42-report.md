# Nexus Terminal — iteration 42 report

**Date:** 2026-08-02  
**Project:** `nexus-terminal`  
**Iteration:** 42  
**Status:** **PARTIAL**

The implementation is complete at source/static-validation level. The status remains PARTIAL because the execution environment has no Rust toolchain or macOS GPUI runtime, so `cargo fmt/check/clippy/test`, the native application launch and a real Ubuntu Enhanced SSH session could not be executed here.

## Input roles and precedence

- `nexus-terminal-iteration-41-result.zip` — main repository slice and source of truth for iteration 42.
- `current-41.png` — visual evidence for the overlapping title-bar tabs and side-panel overlap.
- The user observations — iteration acceptance contract.
- Earlier iteration reports and H/SSH design documents — architecture context only; they do not override the current repository.

No alternate repository slice was merged.

## What was done

### 1. Tab strip repaired at the layout-owner level

The previous implementation converted the tab flex owner into a GPUI scrollbar wrapper. On the pinned GPUI revision that surface placed direct children at the same origin: widths changed correctly, but tabs visually overlapped.

Iteration 42 removes that conversion. The following are now direct sequential children of one ordinary flex row:

1. terminal tabs;
2. the persistent Settings tab;
3. the `+` button;
4. the free double-click area.

The title bar explicitly reserves the traffic-light drag area, fullscreen control, mascot, side-panel control, profile/menu control, new-tab button and a minimum free gap. Remaining width is divided across visible tabs and bounded. Existing right-click actions and drag-reorder logic are retained, but are now reachable because tabs no longer occupy the same coordinates.

### 2. Enhanced SSH ordinary commands stay in block mode

The remote shell integration was already producing trusted OSC lifecycle markers. The remaining full-screen behavior was in presentation routing: every SSH `InlinePassthrough` was treated as classic capture regardless of `RemoteInteractionMode`.

The new rule is:

- local integrated shell + ordinary foreground command → pinned/Warp-style block presentation;
- Enhanced SSH + ordinary foreground command → the same pinned/Warp-style block presentation;
- Classic SSH → full terminal capture;
- alternate-screen application (`vim`, `htop`, `less` in alternate mode, etc.) → full terminal capture;
- explicit user expansion → full terminal capture.

A regression test distinguishes Enhanced and Classic SSH for `InlinePassthrough`.

### 3. Remote platform, welcome output and history privacy

The ephemeral Bash rcfile now derives a bounded platform ID from `/etc/os-release`, falling back to `uname`. The ID is carried only inside the existing session-bound OSC 633 marker. The projection validates length and character set before storing it.

This enables:

- `Ubuntu remote prompt`, `Debian remote prompt`, etc. in the composer footer;
- a `Remote server welcome`/`Ubuntu server welcome` card for bounded startup output received before the first trusted prompt.

Private mode already submits a leading-space command while excluding the command from Nexus history. The remote Bash rcfile now also guarantees `HISTCONTROL=ignorespace`, so the same private submission is omitted from ordinary remote Bash history.

### 4. Mascot activity corrected

The long-lived `ssh` client process is no longer interpreted as a continuously running user command.

- Classic SSH contributes no working activity to the mascot.
- Enhanced SSH contributes working activity only when trusted integration is detected and an actual block is running.
- Local shell behavior is unchanged.

### 5. SSH host cards follow live interactive channels

The sidebar now distinguishes a reusable authenticated OpenSSH master from a live terminal channel.

- `Open` is shown only when a live SSH tab exists.
- `New` creates a new interactive channel and remains available for offline, archived and disconnected hosts.
- `Files` and `Disconnect` are shown only while a live interactive session is connected.
- An ended session is rendered as neutral gray `disconnected`, not warning yellow.
- The disconnect/error reason is no longer printed as a persistent yellow line.
- A blue outlined `!` control appears beside the disconnected/error status. Hover reveals the bounded detail; click copies the full detail to the clipboard.

Clicking a disconnected/offline card creates a new session instead of pretending that the ended tab is live.

### 6. Block context menu no longer sits under the right panel

The block menu remains pane-owned, but the workspace supplies the current 320-pixel side-panel inset. Menu horizontal placement is clamped to the actual terminal pane rather than the entire window. This preserves one block-menu implementation while preventing the SSH/Workspace/AI sidebar from covering it.

### 7. CWD browser produces compact, readable commands

The former `cd -- /absolute/path` form was maximally explicit but visually noisy. The browser now uses a hybrid policy:

- direct child: `cd 'config'`;
- parent: `cd '..'`;
- unrelated location: quoted absolute path;
- leading-dash path: retains `cd --` for option safety;
- PowerShell: keeps `Set-Location` and the existing shell-family quoter.

Every navigation remains a visible normal terminal command and therefore preserves block history, auditability and shell semantics.

### 8. Known commands and paths use positive text color

The previous positive-color selector recognized only command tokens containing `/` or `~`. Ordinary known commands such as `cargo`, `git` and `docker` therefore stayed neutral.

The primary command is now selected using its parsed source range. Known executables, executable paths, builtins, aliases and functions use the success color. Missing, dynamic and unknown commands remain the normal foreground color. No error underline or command hover diagnostic is reintroduced.

The current GPUI input component exposes one foreground color for the editor value in this implementation, so the positive state colors the active input value rather than independently styling only one token. Range-specific syntax coloring remains a separate editor-highlighter refinement and is not simulated with diagnostics because that would reintroduce underlines/popovers.

## Changed and new files

| Path | Change and reason |
|---|---|
| `crates/nexus-ui/src/workspace.rs` | Direct-flex tab geometry; reachable plus/gap/context/drag controls; live-channel SSH card actions; neutral disconnected state; copyable detail indicator; mascot command-state projection; pane overlay inset. |
| `crates/nexus-ui/src/pane.rs` | Enhanced-vs-Classic foreground routing; remote prompt/welcome labels; mascot activity helper; right-panel-aware block menu; relative quoted CWD navigation; primary-command positive color; regression tests. |
| `crates/nexus-domain/src/session.rs` | Backward-compatible optional `remote_platform` field in shell-integration snapshot state. |
| `crates/nexus-terminal/src/projection.rs` | Bounded remote-platform parsing/preservation and regression test. |
| `crates/nexus-ssh/src/openssh.rs` | Remote platform emission, Bash history privacy setup, updated bootstrap regression contract. |
| `scripts/validate-iteration-40.py` | Updated stale disconnected/CWD expectations to the current accepted behavior. |
| `scripts/validate-iteration-41.py` | Updated the stale scrollbar-order contract to the corrected direct-flex title-bar model. |
| `scripts/validate-iteration-42.py` | New dependency-free iteration contract. |
| `docs/ITERATION_42_TAB_GEOMETRY_ENHANCED_SSH_RUNTIME_2026-08-02.md` | Architecture, invariants and validation procedure. |
| `CHANGELOG.md` | Iteration 42 release notes. |
| `MANIFEST.sha256` | Regenerated full repository content manifest. |

## Architectural decisions important for later iterations

1. The title-bar tab owner is an ordinary flex sequence, not a scrollbar adapter. If a future release requires hundreds of tabs, add a purpose-built virtual tab strip rather than reusing the GPUI block scrollbar wrapper.
2. `RemoteInteractionMode`, terminal `InteractionMode` and presentation mode remain separate. Enhanced SSH does not imply full capture; alternate-screen state does.
3. An OpenSSH master connection is transport infrastructure, not proof of a live interactive session.
4. Remote platform data is advisory display metadata from a trusted-session marker, not a local security identity.
5. Private mode must suppress both Nexus history and the integrated remote shell history.
6. Mascot state is a projection of domain activity, never the lifetime of a transport process.
7. Overlay placement must use the visible pane geometry when sibling panels reserve screen space.
8. Folder navigation remains a visible shell command; compact relative display is used only when its semantics are unambiguous.

## Checks

| Command/check | Result | Detail |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Repository structural contracts passed. |
| `python3 scripts/validate-iteration-33.py` … `validate-iteration-42.py` | **passed** | Skills/runtime and iterations 33–42 contracts passed. |
| `python3 -m compileall -q scripts tools` | **passed** | Python syntax passed; generated caches were deleted before packaging. |
| `bash -n` for repository shell/Bash/Zsh scripts | **passed** | All discovered shell files parsed. |
| Extracted `REMOTE_BASH_RCFILE` → `bash -n` | **passed** | Actual embedded remote rcfile syntax parsed successfully. |
| TOML parse | **passed** | 34 files. |
| JSON parse | **passed** | 3 files. |
| plist parse | **passed** | 1 file. |
| `git diff --no-index --check` for changed Rust files | **passed** | No whitespace-error diagnostics. |
| `MANIFEST.sha256` verification | **passed** | Completed after final repository generation. |
| clean ZIP extraction and repeated validators | **passed** | Completed after packaging. |
| `cargo fmt --all -- --check` | **not run** | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | **not run** | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not run** | `cargo: command not found`. |
| `cargo test --workspace --all-features` | **not run** | `cargo: command not found`. |
| macOS GPUI interaction test | **not run** | Current environment is not macOS. |
| real Ubuntu Enhanced SSH test | **not run** | No target host/credentials are available in this environment. |

## How to build and run on the target Mac

```bash
cd /path/to/nexus-terminal
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info,nexus_ssh=debug,nexus_terminal=debug} cargo run -p nexus-app
```

## Manual acceptance

1. Restore/open at least ten tabs. Verify each tab occupies a distinct sequential position, Settings is distinct, `+` follows the final tab and all fixed controls remain visible.
2. Right-click several different tabs and use every close/new action. Drag tabs left/right and verify active identity and order persist after restart.
3. Double-click the free area after `+`; verify one new local session is created.
4. Enable `Blocks on` for an Ubuntu host. Run `pwd`, `ls`, `sleep 2`, a command with streaming output and an interactive non-alternate command. Verify the native composer/pinned or Warp-style layout remains.
5. Run `vim`/`htop` or another alternate-screen application. Verify only that state takes over the full terminal and the block surface returns afterward.
6. Verify the footer says `Ubuntu remote prompt` when platform metadata arrives and startup/MOTD output appears in the welcome card.
7. Enable Private, submit an Enhanced SSH command and verify it is absent from Nexus Up/Down/Ctrl+R history and remote Bash `history`.
8. Observe the mascot while the SSH connection is idle, while a block runs and after completion. Classic SSH must remain idle.
9. Run `exit`. Verify the card becomes gray `disconnected`, only Blocks/New remain, the inline reason is absent, hover on `!` shows the reason and click copies it.
10. Open the right panel, then open a block context menu near the right edge. Verify the menu is fully visible to the left of the panel.
11. Use the CWD browser: child and parent selections should submit `cd 'name'` / `cd '..'` as visible blocks.
12. Type known commands (`cargo`, `git`, `docker`) and existing paths; verify positive green text. Type an unknown command and verify ordinary foreground without underline/popover.

## Known limitations

- Native Rust type checking and GPUI runtime verification still require the target Mac.
- Enhanced SSH 1.0 remains Bash-specific and opt-in; unsupported environments degrade to Classic SSH.
- Remote platform is display metadata and may be absent or generic on unusual systems.
- Startup output is bounded by the existing transcript limits and is not duplicated as permanent raw terminal storage.
- The command validity color is currently editor-value-wide, not a separate rich-text run for each token.
- The tab strip intentionally compresses tabs rather than providing horizontal scrolling; a dedicated virtual tab strip is future work only if real usage demands substantially more tabs.
