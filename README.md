# Nexus Terminal

Nexus Terminal is a macOS-first terminal emulator written in Rust. It combines a persistent UNIX PTY, an authoritative terminal surface, semantic command blocks, and a native command editor with local-first ergonomics.



## Implemented scope

The workspace contains:

- a GPUI desktop application and Warp-inspired dark UI;
- independent tabs and PTY-backed shell sessions;
- bounded PTY read/write/resize/control paths;
- a continuous terminal surface backed by `gpui-terminal`/`alacritty_terminal`;
- OSC 7, OSC 133 and versioned OSC 633 semantic projection;
- native multiline input, command submission through the real shell line editor, CR enter encoding and bracketed paste;
- semantic command blocks with CWD before/after, source, status, duration, exit code, truncation and interaction metadata;
- automatic `NativePrompt`, `InlinePassthrough`, `AlternateScreenCapture` and classic fallback routing;
- reversible, preview-before-write zsh and Bash shell integration;
- SQLite/WAL/FTS5 command history with privacy redaction, incognito mode, scoped clearing and corruption recovery;
- native `Ctrl+R` history, `Ctrl+T` filesystem navigation and `Ctrl+Space` completion overlays;
- typed completion providers, replacement ranges, deterministic merge/dedup/ranking, generation checks and cancellation;
- ghost suggestions, conservative syntax decoration, safe path validation and Git context;
- tab draft/overlay isolation, pin/reorder/duplicate/reopen metadata and running/failure/unread indicators;
- configuration, theme tokens, accessibility roles, CI, packaging, fuzz targets and stress fixtures.

The optional shell-completion sidecar is deliberately disabled and not required for the enhanced release. Deep remote-shell semantics, output persistence, AI, split panes, image protocols and plugin runtimes remain outside the approved scope.

## Platform and toolchain

Primary target:

- macOS 14 or later;
- Apple Silicon required for the blocking release target; Intel macOS is best effort;
- Rust 1.90.0;
- Xcode command-line tools;
- Python 3 with Pillow only when regenerating icons.

## Run

```bash
./scripts/bootstrap-macos.sh
cargo run -p nexus-app
```

Or with `just`:

```bash
just bootstrap
just run
```

## Validation

```bash
./scripts/check.sh
python3 scripts/static-validate.py
```

The full release gate additionally requires the manual macOS compatibility matrix and performance measurements described in `docs/VALIDATION_REPORT.md` and `docs/COMPATIBILITY.md`.

## Packaging

```bash
./scripts/package-macos.sh
```

This creates an ad-hoc signed, unsigned-distribution ZIP under `dist/`. Production notarization and signing credentials are intentionally not embedded in the repository.

## Project structure

```text
crates/
  nexus-app/            composition root
  nexus-domain/         framework-independent domain/config types
  nexus-session/        PTY and shell lifecycle
  nexus-terminal/       semantic projection and transcript
  nexus-ui/             GPUI presentation and input routing
  nexus-ergonomics/     per-pane controller and completion broker
  nexus-history/        SQLite/FTS5 history and privacy
  nexus-intelligence/   filesystem, path, syntax, Git and shell catalog
  nexus-picker/         generic virtualized picker state
  nexus-testkit/        deterministic protocol fixtures
```

See `docs/ARCHITECTURE.md`, `docs/REQUIREMENTS_TRACEABILITY.md` and `docs/DEVELOPMENT.md` before changing cross-crate boundaries.

## License

Apache-2.0. See `LICENSE`.
