<p align="center">
  <img src="assets/icons/nexus-terminal-256.png" alt="Nexus Terminal" width="96">
</p>

<h1 align="center">Nexus Terminal</h1>

<p align="center">
  <strong>A native terminal and multiplexer for people who live in the shell.</strong><br>
  Warp-style command blocks and a native composer on a real PTY, with a persistent local daemon so sessions survive the window.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License: GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey.svg" alt="Platforms: macOS and Windows">
  <img src="https://img.shields.io/badge/rust-1.100-000.svg?logo=rust" alt="Rust 1.100">
</p>

<p align="center">
  <img src="assets/screenshot.webp" alt="Nexus Terminal" width="920">
</p>

Nexus Terminal is a native desktop app for macOS and Windows. It keeps the shell you already
use — zsh, bash, aliases, `.zshrc`, Git, ssh, tmux, Claude Code, Codex CLI — and rebuilds the
surface around it: semantic command blocks, a native composer, persistent sessions and a
scriptable CLI.

It is local-first by design. The terminal, input, history, highlighting and local services do
not depend on an account or a cloud. AI, MCP and Skills are optional layers, not the critical
path.

## Why Nexus

- **Command blocks.** Every command has output, exit code, duration, CWD and lifecycle
  metadata, projected from the same PTY session rather than from a second terminal truth.
- **A real composer.** Multiline input, session history, fuzzy `Ctrl+R`, a path picker,
  completion and ghost suggestions live in a native editor until you press `Enter`.
- **Persistent sessions.** A local daemon owns PTYs and the terminal model. Close the window,
  reopen it, and the shells are still there. The same protocol powers the `nexus` CLI.
- **A terminal you can script.** `nexus` can list, attach, capture, send and wait on sessions,
  and remote sessions run through your existing OpenSSH setup.
- **Optional intelligence.** Cactus command tips, MCP and Luau Skills are off by default and
  fail independently of the terminal core.

## What it does

| Area | Details |
|---|---|
| Terminal | Real PTY; `alacritty_terminal` behind a Nexus VT seam; optional Ghostty backend; OSC 7/133/633; bounded scrollback and event-driven rendering |
| Blocks | Command, output, exit code, duration, CWD and lifecycle, with OSC-based boundaries |
| Composer | Multiline, AutoGrow, history, fuzzy `Ctrl+R`, `Ctrl+T` path picker, `Ctrl+Space` completion, ghost suggestions, command/path highlighting |
| Sessions | `nexus-daemon` owns PTYs and the VT model; GUI and CLI attach by stable pane key; detach and reattach without killing shells |
| Search | SQLite/WAL/FTS5 history, Quick Open (`Cmd+P`), workspace search, ripgrep-style local paths |
| Git | Read-only review of staged, unstaged and untracked changes |
| SSH | System OpenSSH + ControlMaster; saved hosts, SFTP, Remote Edit, forwarding |
| Workspaces | `.nexus/workspace.toml`; stable identity, tabs, drafts and a deterministic startup environment |
| Optional | Cactus tips, MCP, Luau Skills — typed boundaries and permissions, never required for the terminal |

## Architecture

```text
GPUI app ── nexus-client ── nexus-ipc (CBOR) ── nexus-daemon
   │                                              ├─ PTY + authoritative VT model
   └── nexus CLI (same protocol)                   ├─ projection / command blocks
                                                   └─ output store (SQLite, paged)

SSH: system OpenSSH + ControlMaster; remote daemon over `ssh -L` + static helper.
```

The workspace is split by responsibility rather than by UI screen: terminal, session, domain,
UI, history, ergonomics, SSH, search, Git, AI, MCP and Skills are separate crates. Domain and
terminal crates do not depend on GPUI; persistence and projection live in their own crates.

More: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/adr/`](docs/adr/).

## Platforms

| Platform | Status |
|---|---|
| **macOS 14+** (Apple Silicon) | Reference platform; built and used daily |
| **Windows 10/11** | Real builds, packaging and a test bench; some daemon/transport paths are still in progress |
| **Linux** | Packaging draft (`just package-linux`); not yet a supported daily driver |

Windows builds are also exercised on a real bench machine through
`scripts/windows-check.sh --mode all` (corpus, app build and package verification).

## Build and run

### macOS

```bash
xcode-select --install          # once
./scripts/bootstrap-macos.sh    # pins Rust 1.100.0, prepares the gpui-base patch
just run                        # or ./scripts/run-dev.sh
just dev                        # temporary .app bundle with Dock integration
just package-macos              # distributable .app/.zip
```

Requirements: macOS 14+, Apple Silicon, Xcode Command Line Tools, `rustup`, `cmake`,
`pkg-config`, Python 3 with Pillow. `just` is convenient but not required.

### Windows

```bash
just windows-prepare
just windows-ci
just windows-package
```

The Windows bench is described in [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

### Linux (draft)

```bash
just package-linux
just linux-helper
```

### Quality gates

```bash
just static          # repository contracts
just native-rust     # fmt, check, clippy, tests
just qa              # static + native gates
```

The canonical Rust commands go through `./scripts/cargo-nexus.sh`, which keeps Cargo on the
prepared `gpui-base` patch instead of silently resolving the registry copy.

### Publishing a release

The manual GitHub Action **Build unsigned desktop releases** (`.github/workflows/release.yml`)
builds macOS, Windows and Linux portable archives plus the static Linux helper, attaches them
with a SHA-256 manifest to a GitHub Release page `v<version>`, and uses the top section of
`CHANGELOG.md` as release notes. Actions artifacts are short-lived (3 days); the Release page
is the permanent download location.

```bash
just release-publish 0.1.178
# or directly:
gh workflow run release.yml --ref main -f version=0.1.178
```

You can also run it from **Actions → Build unsigned desktop releases → Run workflow** in the
browser. Pass `-f publish=false` to build artifacts without creating a Release page.
Re-running the same version replaces the assets on the existing `v<version>` page.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Project history](docs/HISTORY.md)
- [Implementation status](docs/IMPLEMENTATION_STATUS.md)
- [Development](docs/DEVELOPMENT.md)
- [Compatibility](docs/COMPATIBILITY.md)
- [Security and privacy](docs/SECURITY_PRIVACY.md)
- [Lua configuration](docs/CONFIG_LUA.md)

## Contributing

Nexus is under active development. Read [`CONTRIBUTING.md`](CONTRIBUTING.md) and
[`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) before a large change.

Non-negotiables:

- do not block the UI thread on I/O;
- do not write to the PTY from GPUI callbacks;
- do not run a shell or subprocess lookup on every keystroke;
- async prompt services need generation, cancellation and stale-result protection;
- optional features must be able to fail without taking the terminal down.

## License

Nexus Terminal is free software: you can redistribute it and/or modify it under the terms of the
**GNU General Public License, version 3 or later** (SPDX: `GPL-3.0-or-later`), as published by the
Free Software Foundation.

Nexus Terminal is distributed in the hope that it will be useful, but **WITHOUT ANY WARRANTY**;
without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See
[`LICENSE`](LICENSE) for the complete licence text.

Third-party components keep their own licences and are **not** relicensed by this project. The
optional Cactus Engine in particular is distributed under a separate, restricted licence and is not
present in a default build. See [`THIRD_PARTY_NOTICES`](THIRD_PARTY_NOTICES) before redistributing a
bundle.

Source code: <https://github.com/vrubzov1957/terminal_warp2>.

<p align="center">
  <strong>Nexus Terminal</strong><br>
  The shell stays the shell.<br>
  🌵
</p>
