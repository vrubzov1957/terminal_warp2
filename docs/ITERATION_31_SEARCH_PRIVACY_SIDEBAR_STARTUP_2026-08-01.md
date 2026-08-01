# Iteration 31 — Search activation, privacy, side panel and startup diagnostics

Date: 2026-08-01

## Scope

This iteration follows the runtime review of iteration 30 and keeps the existing Rust/GPUI architecture. It changes UI composition and service routing only where required; no new background runtime, shell string execution or alternate terminal state was introduced.

## Implemented behavior

### Right panel

- SSH, Workspaces and AI are compact icon-and-label tabs using the Nexus accent/surface palette instead of default dark button rendering.
- The side panel remains fixed at 320 px to prevent the Assistant tab from widening the panel.
- A new Project Workspace form receives the CWD of the active local-shell pane. SSH, restored and Project Workspace panes do not silently substitute a different root.
- The SFTP browser owns a dedicated header with an explicit `Hosts` return action. Host-list search, configuration-folder and import actions are absent while browsing remote files.
- An unconfigured AI provider is represented by a red exclamation badge on the settings control; the former `Setup required` text was removed.

### Workspace Search and Quick Open

- File and directory activation uses the operating system's associated application rather than relying on editor CLI discovery.
- Search root, materialized results, selection and scroll position remain stable while the opener is verified.
- Successful activation closes the mode; immediate opener failure keeps the selected result visible and reports the error.
- Backspace exits at an empty query or at byte position zero, matching Escape and restoring the independent Shell draft.

### CWD presentation and encoding

- OSC 7 `file://` paths are percent-decoded at the terminal projection boundary, including remote-looking host URIs for which `Url::to_file_path` is unavailable.
- The CWD chip is width-bounded and uses a Unicode-safe middle ellipsis. It therefore preserves both the beginning and project-relevant tail of long paths without displacing Git and composer controls.

### Private mode

- Private mode continues to bypass Nexus command-history persistence.
- The semantic command text remains unchanged, but the PTY transport receives one leading ASCII space.
- Bundled zsh integration enables `HIST_IGNORE_SPACE`.
- Bundled Bash integration preserves the user's existing `HISTCONTROL` tokens and adds `ignorespace` only when neither `ignorespace` nor `ignoreboth` is present.
- The private composer uses a separate neutral gray surface.
- Workspace bootstrap commands are excluded from private rewriting because they are product-owned startup actions, not user private drafts.

### Startup and fullscreen diagnostics

- Startup copy now uses two neutral phases: `Connecting to terminal` and `Warming up terminal`.
- Structured `tracing` events measure request-to-worker completion, backend startup, UI attachment, first snapshot, phase changes, shell-profile resolution, PTY open/spawn, runtime-worker readiness and shell-integration fallback timeout.
- Fullscreen still calls GPUI's native `Window::toggle_fullscreen`, and the custom Exit fullscreen action remains available. The pinned GPUI API exposes no supported menu-bar presentation override, so no unsafe AppKit global-presentation workaround was added. Native menu-bar/titlebar reveal remains a target-macOS acceptance item.

## Dependency-free validation

Run from the repository root:

```bash
python3 scripts/validate-iteration-31.py
python3 -m py_compile scripts/*.py
bash -n assets/shell-integration/nexus-bash-integration.bash
bash -n assets/shell-integration/nexus-zsh-integration.zsh
```

## Native validation required on macOS

```bash
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus_ui=info,nexus_session=info,nexus_ssh=info cargo run -p nexus-app
```

Manual acceptance should cover:

1. Enter and mouse activation in both Quick Open and content search for a file and a directory.
2. Backspace at an empty query and at the leftmost cursor position.
3. A long path containing Cyrillic directory names.
4. SFTP entry and return to Hosts without host-list controls leaking into the browser.
5. Private zsh and Bash commands followed by direct inspection of the shell history file/session history.
6. Native fullscreen entry, top-edge hover and exit using both macOS UI and the retained application control.
7. New-tab startup while capturing structured timing logs to identify the slow phase rather than inferring it from UI text.
