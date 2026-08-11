# Nexus Terminal

Nexus Terminal is a macOS-first terminal emulator written in Rust. It combines a persistent UNIX PTY, an authoritative terminal surface, semantic command blocks, and a native command editor with local-first ergonomics.

<p align="center">
  <img src="assets/screenshot.webp" alt="Nexus screenshot" width="720">
</p>

## Implemented scope

The workspace contains:

- a GPUI desktop application and Warp-inspired dark UI;
- independent tabs and PTY-backed shell sessions;
- bounded PTY read/write/resize/control paths;
- a continuous terminal surface backed by `gpui-terminal`/`alacritty_terminal`;
- OSC 7, OSC 133 and versioned OSC 633 semantic projection;
- native multiline input, command submission through the real shell line editor, CR enter encoding and bracketed paste, plus two persisted running-command layouts: a pinned locked command bar or a Warp-style flow where the complete footer is replaced by the running block at an equivalent initial height; a pane-owned focus target routes text, navigation, function and control keys to the foreground PTY without timed full-surface handoff;
- semantic command blocks with CWD before/after, source, status, duration, exit code, truncation and interaction metadata;
- automatic `NativePrompt`, `InlinePassthrough`, `AlternateScreenCapture` and classic fallback routing;
- reversible, preview-before-write zsh and Bash shell integration;
- SQLite/WAL/FTS5 command history with privacy redaction, incognito mode, scoped clearing and corruption recovery;
- native `Ctrl+R` history, `Ctrl+T` filesystem navigation and `Ctrl+Space` completion overlays;
- typed completion providers, replacement ranges, deterministic merge/dedup/ranking, generation checks and cancellation;
- ghost suggestions, conservative syntax decoration, safe path validation and Git context;
- a read-only Git Review surface opened from the explicit `+−` changes chip, with staged/unstaged/all-local modes, untracked files, rename/binary handling, bounded parsing, word-level change emphasis and fixed-row GPUI virtualization and native wheel/trackpad scrolling for large patches;
- an optional fixed-width compact mascot in the top bar with TOML-authored breathing/emotion frames that projects terminal and AI activity without owning business state or shifting adjacent controls;
- an opt-in native Rust AI Ask/Analyze foundation with OpenAI Responses, OpenAI-compatible and Anthropic adapters, streaming cancellation, app-local encrypted AI credentials, bounded/redacted context, opt-in latest-block inclusion and no hidden shell or file writes;
- an explicit Context Omnibox foundation with separate Shell and Workspace Search drafts, `Cmd+Shift+F` live content search, `Cmd+P` quick open, bounded `ripgrep`/`ignore` providers and no heuristic intent guessing;
- actionable Workspace Search/Quick Open results that open files, source locations and directories through one platform-aware adapter, plus empty-Backspace return to the preserved Shell draft;
- bounded durable open-tab topology: local and Project Workspace tabs restore drafts/history and automatically create a new process when active/selected; SSH placeholders remain policy-gated and no old process is represented as live;
- session-instance-local arrow history plus tab lineage and bounded `Cmd+Shift+T` context recreation for local, Project Workspace and SSH tabs as new processes;
- reference-based activity and bounded Context Gateway contracts used by UI, AI, MCP and future platform plugins without exposing PTY or SQLite internals;
- a disabled-by-default read-only MCP `2025-11-25` server over stdio plus authenticated local IPC, with granular data-class grants, Keychain capability storage and no command/file/Git/SSH mutations;
- actor-neutral capability policy contracts for user actions, AI agents, MCP integrations and future platform plugins, separating read, write, execute and administrative access;
- a trusted-local Luau mini-app foundation opened by typing `/`, with validated `skill.toml` packages, mandatory entrypoint SHA-256 verification, fresh bounded VMs, the product-neutral `host.*` API (`nexus.*` compatibility alias), manifest-only binary declarations, generic version/capability probes, action-scoped filesystem/network permission prompts and no Rust-owned utility profiles; `/skill` resolves explicit/CWD packages before an indexed managed catalog, while `/skill-dev-init`, `/skill-dev`, `/skill-dev-hash`, local install/uninstall/update/upgrade and tap registration provide the first directory-based package-manager workflow;
- tab draft/overlay isolation, pin/reorder/duplicate/reopen metadata, explicit close controls and running/failure/unread indicators;
- clickable General/settings navigation with persisted mascot, motion, running-command layout and Git Review controls, plus normal macOS close-and-Dock-reopen window behavior;
- session-local zsh/Bash integration bootstrap, so native prompt and semantic blocks work without modifying the user's rc files;
- system-OpenSSH connection broker with reusable ControlMaster sessions, native askpass routing and host-key confirmation;
- file-backed SSH hosts in a user-owned Infrastructure Workspace, with device-local credential bindings, external-edit refresh and non-destructive legacy migration;
- project-owned `.nexus/workspace.toml` definitions with stable IDs, immutable spawn environments, trust/restricted opening, startup through the normal block lifecycle and workspace-scoped history;
- a unified compact Workspaces/SSH side panel with on-demand search, full-width inventory cards, inline edit controls and back/check creation flows;
- SFTP Remote Edit upload-back hardened for atomic editor saves, full-card Finder drops into the visible remote directory, and broker-driven realtime connection status;
- classic/enhanced remote pane metadata, bounded transfer queues and port forwarding;
- configuration, theme tokens, accessibility roles, CI, packaging, fuzz targets and stress fixtures.

The optional shell-completion sidecar remains disabled. Cloud sync, team vaults, proprietary SSH cryptography, transparent restoration of remote processes, full raw terminal replay/output persistence, FTS5 workspace indexing, MCP client/mutating tools, AI file edits/command execution and autonomous agent loops, split panes, image protocols and public untrusted plugin runtimes/marketplaces remain outside this iteration's approved scope.

## Platform and toolchain

Primary target:

- macOS 14 or later;
- Apple Silicon required for the blocking release target; Intel macOS is best effort;
- Rust 1.97.1;
- Xcode command-line tools;
- Python 3 with Pillow only when regenerating icons.

## Bootstrap

```bash
./scripts/bootstrap-macos.sh
```

Bootstrap installs/pins the Rust toolchain, fetches locked dependencies, and prepares Nexus' exact repo-local `gpui-component 0.5.1` source patch. The application depends on that presentation-only patch for semantic input ranges and multiline composer metrics. Checked-in Cargo configuration points both ordinary Cargo commands and the Nexus wrapper at the same prepared copy and a target-local lockfile.

## Run

Preferred:

```bash
just run
```

Equivalent without `just`:

```bash
./scripts/cargo-nexus.sh run -p nexus-app
```

After bootstrap/preparation, ordinary commands such as `cargo run`, `cargo check`, `cargo clippy`, `cargo test`, and `cargo build` resolve the same prepared `gpui-component` source graph. `scripts/cargo-nexus.sh` remains the preferred entry point because it materializes or refreshes that prepared source before invoking Cargo.

For semantic diagnostics:

```bash
just run-semantic-trace
just run-semantic-paint-trace   # deep per-frame renderer evidence; not for latency measurements
```

## Native Rust gates

Run the complete Rust gate set with one command:

```bash
just native-rust
```

Equivalent without `just`:

```bash
./scripts/native-rust-gates.sh
```

It runs `cargo fmt --all -- --check`, then check, Clippy (`-D warnings`), and tests through `scripts/cargo-nexus.sh`, so every dependency-resolving gate sees the same patched source graph as runtime.

The broader repository QA suite is:

```bash
just qa
```

## Release build

```bash
just release
```

Equivalent:

```bash
./scripts/cargo-nexus.sh build -p nexus-app --release
```
