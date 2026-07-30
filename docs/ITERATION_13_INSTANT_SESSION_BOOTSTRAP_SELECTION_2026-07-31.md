# Iteration 13 — instant session bootstrap and reliable transcript copy

**Date:** 2026-07-31  
**Authoritative source:** the iteration-12 candidate derived from `archive_v10.zip`  
**Status:** candidate pending native Rust/macOS gates

## Scope

This iteration addresses two remaining product-level defects:

- opening a local terminal tab showed an empty or classic-terminal surface while PTY/shell integration was still starting;
- pane-owned block-range selection was visible, but clipboard shortcuts could still be consumed by the focused `Input` or `TextView` child.

It also repeats the stable dependency audit requested for GPUI and the terminal stack.

## Implementation decisions

### 1. First paint no longer waits for the shell

`PaneView` now creates a lightweight multiline `InputState` immediately, inserts the tab, and reports an explicit bootstrap phase:

```text
Spawning → Attaching → WaitingForPrompt → Ready
                                      ↘ Failed
```

PTY creation, shell process spawn, and worker startup remain on the dedicated `nexus-session-bootstrap` thread. While that work is pending, the local pane stays on the native prompt layout and shows the real composer plus a cycling spinner/status label. The user therefore receives an immediate, stable surface instead of a blank terminal.

A confirmed alternate-screen transition remains authoritative. Vim, htop, tmux, and other TUI applications can still replace the provisional prompt as soon as the terminal core reports alternate-screen capture.

### 2. Syntax highlighting is deferred, not removed

The first-paint composer uses the lighter textarea path. The Bash Tree-sitter editor is created only after a verified native prompt is ready. Draft text and cursor position are transferred to the enhanced `InputState`, subscriptions are reattached, and focus is restored.

This preserves the existing conservative Bash/Zsh-common syntax highlighting while keeping parser/editor setup out of tab insertion, PTY attachment, and the shell handshake path. `InputState` remains the single draft owner throughout the transition.

### 3. Repeated wrapper filesystem work is eliminated

The bundled zsh and bash integration scripts and their wrapper rc files are immutable for the GUI process. They are now prepared once through `std::sync::OnceLock` and shared by subsequent local sessions through `Arc<TempDir>`.

This removes repeated temporary-directory creation and duplicate file writes from every new-tab bootstrap without adding a dependency. Initialization is race-safe: concurrent tabs either publish the first fully initialized directory or discard their unused private candidate.

### 4. Startup timing is observable

The session runtime records and logs:

- shell profile resolution;
- PTY open latency;
- child process spawn latency;
- worker/runtime readiness;
- UI attachment latency;
- first projection snapshot latency.

These timings contain no command text or terminal output. They are intended for `RUST_LOG=nexus=debug` profiling on the target Mac and distinguish Nexus overhead from user zsh/Oh My Zsh startup time.

### 5. Transcript selection owns clipboard shortcuts

When a timeline range exists, the root key context keeps both `NexusPane` and `NexusTimelineSelection`. Selection-specific bindings now cover focused `Input` and `TextView` descendants. The pane also retains action and raw-key capture fallbacks.

`Cmd+C`, `Ctrl+C`, or `Ctrl+Shift+C` therefore serialize the selected chronological range as:

```text
$ command
plain output

$ next command
plain output
```

The right-click action **Copy selected blocks** uses the same serializer. `Cmd/Ctrl+A` selects every non-hidden terminal block.

### 6. Honest boundary for character-continuous cross-block selection

Completed blocks are still rendered as independent `gpui-component::TextView` instances. Their exact character selection endpoints are private to each child. Nexus can preserve and copy a pane-owned whole-block range once the pointer crosses a block boundary, but it cannot safely obtain exact start/end character offsets from two sibling views using the published API.

A truly continuous character selection requires one of these explicit follow-ups:

1. one unified transcript selection surface mapping pointer coordinates to global text offsets; or
2. a reviewed upstream contribution/maintained fork exposing programmatic `TextView` selection ranges.

No additional coordinate heuristic or approximate glyph calculation was added in this iteration.

## Dependency/API audit

Audit date: 2026-07-31.

| Dependency | Repository pin | Audit decision |
|---|---:|---|
| `gpui` | `0.2.2` | Keep; current stable crates.io release used by the component stack |
| `gpui-component` | `0.5.1` | Keep; current stable release and compatible with `gpui 0.2.2` |
| `gpui-terminal` | `0.1.0` | Keep; current published terminal widget release |
| `portable-pty` | `0.9.0` | Keep; current stable release |
| `alacritty_terminal` | `0.25.1` | Keep for this candidate; `0.26.0` exists, but the direct core is coupled to `gpui-terminal 0.1.0` and must not be upgraded without Cargo/macOS compatibility gates |

`Cargo.lock` resolves one `alacritty_terminal` line, version `0.25.1`, and `gpui-terminal 0.1.0` depends on it. No dependency was added or upgraded.

## Validation performed in the packaging environment

Passed:

```bash
python3 scripts/static-validate.py
python3 -m compileall -q scripts
find scripts packaging -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n
```

The packaging environment is Linux and does not contain Cargo, rustc, rustfmt, zsh, AppKit, or Metal. The following remain mandatory on the target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus=debug cargo run -p nexus-app
```

## Manual acceptance matrix

1. Open five local tabs in succession. Each tab must show the composer and startup spinner immediately; no blank full-terminal frame should appear.
2. Confirm the status progresses from starting/attaching to waiting/ready without resizing or replacing the whole pane.
3. Type a draft before the shell becomes ready. After syntax highlighting activates, text, cursor position, and focus must be unchanged.
4. Run ordinary commands such as `ls`, `git status`, and `cargo check`. They must remain in the block timeline while running.
5. Run Vim/htop/tmux. A confirmed alternate-screen mode must still switch to terminal capture.
6. Start with `RUST_LOG=nexus=debug`; compare profile, PTY, spawn, runtime, attachment, and first-snapshot timing fields.
7. Drag across multiple completed blocks. The crossed block range must remain visibly selected.
8. Press `Cmd/Ctrl+A`, then `Cmd+C` (or `Ctrl+Shift+C`) and paste into TextEdit. The clipboard must contain all chronological command/output transcripts.
9. Use the right-click **Copy selected blocks** action and verify identical clipboard content.
10. Verify exact character selection and native copy remain intact inside a single completed block.

## Remaining release risk

- Native compilation, Clippy, tests, rustfmt, and macOS runtime behavior are not verified in this packaging environment.
- The startup change guarantees an immediate provisional UI path by architecture, but actual frame timing and any post-paint hitch must be measured on the target Mac.
- Exact per-character selection across independent block views remains an architectural follow-up rather than a completed claim.
