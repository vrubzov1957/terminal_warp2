# Build and validation note

This project tree was reconstructed from the supplied `tw2_a3.txt` code snapshot and then the complete Stage 3 unified diff was applied.

Applied scope:

- block timeline and bottom native composer corrections;
- command/block lifecycle fixes and session-local shell integration;
- explicit tab close controls and block actions;
- SSH domain/configuration, system OpenSSH connection broker and native askpass routing;
- SFTP directory operations, bounded transfer service and forwarding models;
- GPUI SSH manager/sidebar/dialog integration;
- ADR and source specification documents.

The textual source snapshot represented binary icon files as placeholders. They were deterministically regenerated with `scripts/generate-icons.py`.

The environment used to produce this archive does not contain Rust/Cargo, so `Cargo.lock` could not be regenerated and Rust compilation, tests, Clippy and rustfmt were not executed. Before building, run:

```bash
cargo generate-lockfile
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

On macOS, then run the manual SSH/PTY compatibility checks documented in `docs/PATCH_STAGE3_APPLIED.md`.
