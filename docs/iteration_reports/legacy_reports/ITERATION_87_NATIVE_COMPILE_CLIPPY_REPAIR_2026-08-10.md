# Iteration 87 — native compile/Clippy follow-up

`it86compile.md` is the target-Mac evidence for this iteration. The run reached the iteration-86 candidate and exposed one real Rust compile blocker plus a small second Clippy layer that was hidden by the previous failing crates.

## Compile blocker

`redact_context_path` accepts `Option<&Path>`. The prior repair used `.cloned()` on that value when building the display path. `Path` is unsized and is not the owned clone target here, so the target compiler rejected the method call. The path is now materialized explicitly with `Path::to_path_buf` before joining the relative suffix.

## Clippy follow-up

The environment-specific executable cache now has a named `EnvironmentPathCaches` alias, and `refresh_environment_path_cache` borrows its digest as `&str` instead of taking an owned `String`. The pane call site therefore no longer clones the digest just to refresh the cache.

The four SFTP POSIX mode masks preserve the exact octal values but use digit separators (`0o170_000`, etc.), satisfying the Rust 1.97.1 readability lint without changing protocol behavior.

## Scope audit

Iteration 87 also scans Rust sources for unseparated long octal literals and keeps a dedicated source-contract check for the invalid context path-clone spelling. Historical iteration-86 validation was made forward-compatible with the named cache alias.

No LLM/Cactus behavior, SSH protocol semantics, GPUI gesture ownership, or lint policy was loosened in this repair.

## Native acceptance

Run on the target Mac, in order:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

A clean full Clippy run is still mandatory because earlier runs stopped as soon as hard errors were encountered and therefore cannot establish that every downstream crate was reached.
