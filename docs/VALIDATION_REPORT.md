# Validation report

**Date:** 2026-07-29  
**Artifact:** Nexus Terminal source alpha 0.1.0  
**Primary target:** macOS / Apple Silicon

## Checks completed in the artifact-generation environment

The following repository-level checks completed successfully:

- every TOML file parses successfully, including the workspace manifests, toolchain file, example configuration and theme;
- `packaging/macos/Info.plist` parses successfully;
- every Python helper compiles successfully;
- every Bash-compatible shell script passes `bash -n`;
- icon generation completes and produces the SVG, PNG icon set and `.icns` artifact;
- all three supplied visual references are present under `docs/reference-design/`;
- the source tree contains no generated `target/` directory, credentials, private keys or local runtime state.

## Checks that require a macOS development host

A Rust toolchain and macOS GUI runtime were not available in the artifact-generation environment. Therefore the following gates are intentionally not represented as completed:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p nexus-app
```

The first macOS validation run must also exercise:

- PTY spawning, resize and process-group shutdown;
- native composer submission and bracketed-paste behavior;
- OSC 7 and OSC 133 integration for zsh and Bash;
- `vim`, `nvim`, `htop`, `less`, `tmux`, `ssh`, `sudo`, REPLs and interactive installers;
- rapid output, resize storms and window/tab lifecycle;
- `.app` packaging, code signing and notarization.

The GitHub Actions workflows and local `Justfile`, `Makefile` and scripts encode these gates. Until those macOS checks pass, this repository must be treated as an implementation-grade alpha rather than a production release.
