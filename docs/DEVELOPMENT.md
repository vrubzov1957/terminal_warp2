# Development

## Setup

```bash
./scripts/bootstrap-macos.sh
just check
just test
just dev
```

`just dev` builds a temporary macOS `.app` bundle under `target/dev/` and launches its executable, so the development process uses the repository icon in the Dock. `just run` remains the raw `cargo run` path for debugging bundle-independent startup.

## Quality commands

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
```

## Design constraints

- Never write to PTY from GPUI callbacks.
- Preserve FIFO between command submission, terminal replies and raw input.
- Never drop PTY bytes; only UI snapshots may be coalesced.
- Keep native draft state per pane.
- Use generation/cancellation/deadline for every async prompt service.
- Reject control characters in completion candidates and NUL in submitted commands.
- Never call a shell to perform Git, path validation or completion.
- Add a deterministic test before changing a semantic marker transition.

## Release

The GitHub release workflow is manual. It builds an ad-hoc signed `.app` archive. Production signing/notarization must be supplied by the release operator and is not automated by repository secrets in this source package.
