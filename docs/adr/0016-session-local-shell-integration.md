# ADR-0016: Session-local shell integration bootstrap

## Status

Accepted for the block-terminal release.

## Context

The native composer and semantic block lifecycle require trusted OSC 133/OSC 7 markers. A separately installed rc-file hook left a fresh Nexus installation in `ClassicTerminalFallback`, which made the application look like an ordinary terminal and kept the prompt inside the terminal grid.

Mutating `.zshrc` or `.bashrc` automatically is not acceptable. It is invasive, difficult to recover from, and can conflict with shell frameworks.

## Decision

Local zsh and Bash sessions use a temporary, session-scoped bootstrap directory:

- zsh receives a temporary `ZDOTDIR` containing `.zshenv`;
- the bootstrap sources the user's original `.zshenv`, restores the original `ZDOTDIR`, and sources the bundled Nexus integration before zsh continues its normal startup sequence;
- Bash receives a temporary `--rcfile` that sources the appropriate user startup files and then the bundled integration;
- the temporary directory is owned by the session handle and remains alive for the lifetime of the PTY;
- `persistent` installation remains an explicit user action;
- unsupported shells and disabled integration fail open to classic terminal mode.

## Consequences

A new local tab can reach `NativePrompt` without modifying user files. Existing shell startup behavior remains authoritative. Bootstrap failure is surfaced as a session spawn error instead of silently presenting a non-functional block UI.
