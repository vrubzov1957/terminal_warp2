# Implementation status

## Implemented in this archive

- Rust workspace and stable framework-independent domain model.
- macOS-first GPUI application shell with custom title bar, tab strip, settings screen and reference-derived Eva Dim palette.
- Persistent zsh/Bash PTY sessions through `portable-pty`.
- Dedicated bounded reader, writer, resize, projection and child-wait workers.
- Real terminal capture surface using `gpui-terminal`, backed by Alacritty's terminal implementation.
- Native multiline command composer; one-shot command submission with CR and bracketed-paste support.
- OSC 133 A/B/C/D, OSC 7, title OSC and alternate-screen semantic projection.
- Block states, command/output metadata, exit code, duration, CWD, collapse, copy and rerun.
- Automatic direct capture when terminal mode cannot be represented as native block input.
- Classic-terminal fallback.
- Explicit shell-integration planner/installer/uninstaller with backup and atomic replacement.
- Local TOML settings, configuration UI and theme asset.
- Deterministic parser fixtures, unit tests, stress helpers and CI definitions.
- macOS `.app` packaging and icon-generation scripts.

## Deliberate alpha limitations

- The visible block list uses bounded line rendering rather than a full measured virtual list.
- Command history persistence schema is reserved in configuration but not written to disk yet.
- Git branch chips are visual placeholders; no repository watcher is started in MVP code.
- Settings categories beyond Appearance and Shell Integration are navigation placeholders.
- No split panes, AI assistant, cloud account, collaboration or plugin runtime.
- Bash does not replace an existing DEBUG trap. In that case the app's provisional block is used and command completion still comes from `PROMPT_COMMAND`.
- Shell integration for fish and Nushell is not included.
- Packaging is unsigned and not notarized.

## Validation required on a macOS development machine

This source archive must be built and exercised on Apple Silicon with Xcode command-line tools. Required release gates:

1. `cargo fmt --all -- --check`
2. `cargo check --workspace --all-targets`
3. `cargo test --workspace`
4. `cargo clippy --workspace --all-targets -- -D warnings`
5. manual matrix in `docs/COMPATIBILITY.md`
6. Instruments run for input latency, large output and resize storms
7. signed/notarized packaging before external distribution
