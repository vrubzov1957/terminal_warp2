# Validation report

## Environment limitation

The source package was prepared in a Linux container that did not contain `cargo`, `rustc`, `rustup`, zsh or a macOS graphics/runtime environment. It is not technically possible in that environment to claim a successful Rust build, GPUI launch, macOS PTY integration, IME verification or performance measurement.

## Completed static checks

The packaging procedure performs and records:

- source-tree and local path-dependency checks;
- TOML parsing for workspace, crates, config and themes;
- XML/plist parsing;
- Bash syntax checks for Bash-compatible scripts;
- Python byte-compilation;
- shell integration marker and asset presence checks;
- Rust lexical delimiter/string/comment scan;
- checks for unfinished implementation macros;
- generated-file SHA-256 manifest;
- `git diff --check` on the baseline-to-current patch;
- ZIP integrity test.

## Mandatory macOS release gate

Run on Apple Silicon macOS 14+:

```bash
./scripts/bootstrap-macos.sh
./scripts/check.sh
python3 scripts/static-validate.py
cargo run -p nexus-app
```

Then execute `docs/COMPATIBILITY.md`, including:

- zsh, Bash, Oh My Zsh, Starship and Powerlevel10k prompt lifecycle;
- Vim/Neovim, tmux, less, fzf, htop/btop, lazygit, SSH, Python/Node REPL and sudo;
- UTF-8, emoji, combining marks, multiline, heredoc, undo/redo and macOS IME;
- large output, progress rewrite, resize storms, shell kill, disk-full/read-only history and slow filesystem;
- 10,000 prompt cycles, 10,000 overlay cycles and 24-hour soak;
- Instruments input, frame, startup, CPU and memory budgets.

A production release must not be tagged until these gates pass without P0/P1 terminal defects.
