# Nexus Terminal

Nexus Terminal is a macOS-first terminal emulator written in Rust. It combines a real UNIX PTY and a production terminal core with a semantic block timeline and a native command composer.

The repository implements the architecture from `docs/TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md`:

- GPUI-based native desktop UI;
- `portable-pty` session lifecycle;
- `gpui-terminal`/`alacritty_terminal` for the authoritative terminal surface;
- a separate semantic projection parser for OSC 133, OSC 7 and block metadata;
- native multiline command input;
- automatic alternate-screen capture for `vim`, `htop`, `less`, `tmux` and similar applications;
- classic terminal fallback when shell integration is unavailable;
- explicit and reversible zsh/bash shell-integration installation;
- bounded channels and dedicated PTY reader/writer paths;
- local TOML configuration and optional command-history persistence.

## Status

This archive is an implementation-grade alpha, not a claim of complete terminal conformance. The core architecture, PTY lifecycle, semantic protocol, block model, settings, shell integration, tests and application UI are present. The remaining release-hardening work is tracked in `docs/IMPLEMENTATION_STATUS.md`.

## Requirements

- macOS 15 or later for the primary target;
- Xcode command-line tools;
- Rust 1.90 or later;
- CMake and pkg-config as required by GPUI dependencies.

## Run

```bash
./scripts/bootstrap-macos.sh
cargo run -p nexus-app
```

For the block experience, open **Settings → Shell Integration**, review the planned `.zshrc` or `.bashrc` change and install it. Existing shell configuration is not changed silently.

## Useful commands

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Architecture

The code is split into six crates:

- `nexus-domain`: stable domain records, IDs, configuration and events;
- `nexus-terminal`: VT semantic projection and OSC protocol parser;
- `nexus-session`: PTY process lifecycle, bounded I/O and shell integration installer;
- `nexus-ui`: GPUI workspace, block timeline, terminal capture and settings;
- `nexus-app`: composition root;
- `nexus-testkit`: deterministic fixtures and stress generators.

See `docs/ARCHITECTURE.md`, `docs/IMPLEMENTATION_STATUS.md`, `docs/VALIDATION_REPORT.md` and the ADR files for details.
