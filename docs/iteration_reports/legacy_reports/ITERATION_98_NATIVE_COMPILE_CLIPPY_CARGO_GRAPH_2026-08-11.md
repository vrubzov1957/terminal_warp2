# Iteration 98 — native compile, Clippy and Cargo-graph repair

Date: 2026-08-11  
Status: **PARTIAL pending post-fix target-Mac Rust/macOS execution**

## Input evidence

Authoritative repository state: `nexus-terminal-iteration-97-result.zip`.

Target-Mac evidence: `it97compile.md`.

The log contains two materially different failure classes and they must not be conflated.

### 1. Real iteration-97 Rust compile failure

`just run-semantic-paint-trace` successfully prepared and selected Nexus' patched `gpui-component 0.5.1`, then failed in `nexus-ui` because `gpui::Pixels::as_f32()` is a trait method and `gpui_component::PixelsExt` was not in scope. The same build also reported an unused `DispatchPhase` import.

This is a normal source compile defect. Iteration 98 imports `PixelsExt` explicitly and removes the stale import. The viewport/AutoGrow math is otherwise unchanged.

### 2. Real Clippy findings plus a false dependency-graph mismatch

The subsequent direct command:

```bash
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

reported real source findings:

- unused `DispatchPhase`;
- `similar_names` for `quoter`/`quoted` and `context`/`content`;
- `unreadable_literal` for long UI color literals;
- `unnested_or_patterns` for `SyntaxKind` matching;
- an unused `SharedString` test import;
- missing nested-test imports for `SemanticDecorationSnapshot`, `InputSemanticSpan`, `InputSemanticKind`, and `composer_auto_grow_max_rows`.

Those are repaired directly in source. No broad Clippy suppression is added. Hex literals are only regrouped with `_`; numeric/color values do not change.

The same raw Clippy run also reported missing methods such as `set_custom_highlights`, `nexus_visual_rows`, `nexus_wrapped_visual_rows`, and `nexus_set_auto_grow_max_rows`. Those methods were not absent from the iteration-97 patch. The log paths show that the earlier `just run-semantic-paint-trace` compiled the target-local prepared crate, while raw Clippy selected the crates.io registry source. That was a developer-workflow/source-graph split.

## Cargo graph repair

Iteration 98 keeps the exact `gpui-component 0.5.1` patch architecture but gives the repository one post-bootstrap dependency graph:

- `.cargo/config.toml` contains the crates.io patch pointing to `../target/nexus-third-party/gpui-component-0.5.1`;
- Cargo 1.97's `resolver.lockfile-path` points to `../target/nexus-third-party/Cargo.lock`;
- `scripts/prepare-gpui-component-semantic-patch.sh` still obtains the pristine exact crate from Cargo's registry cache, copies it under `target/`, applies the narrow idempotent patch, and never mutates the global registry source;
- if the registry cache is empty, first fetch is deliberately executed from outside the workspace configuration search path using `--manifest-path`, because the generated patch directory cannot exist before that first fetch;
- the generated lockfile is refreshed only when the root `Cargo.lock` fingerprint changes;
- `scripts/cargo-nexus.sh` now prepares/verifies that state and then executes ordinary Cargo. It no longer injects a second generated Cargo config;
- after bootstrap/preparation, direct `cargo check`, `cargo clippy`, `cargo test`, `cargo run`, and `cargo build` from the workspace root resolve the same prepared dependency graph.

The root `Cargo.lock` remains the registry baseline, preserving the existing source archive policy.

## Clippy repair inventory

### `crates/nexus-ui/src/pane.rs`

- import `gpui_component::PixelsExt`;
- remove unused `DispatchPhase`;
- rename dropped-path collection `quoted` → `quoted_paths`;
- use nested `Some(SyntaxKind::Command | SyntaxKind::AliasOrFunction)`;
- remove unused test `SharedString` import;
- explicitly import semantic snapshot/span/kind types in the nested test module;
- explicitly import `composer_auto_grow_max_rows` in tests;
- group long hex literals using Rust digit separators.

### `crates/nexus-ui/src/workspace.rs`

- rename AI message-local `content` → `message_body` to avoid the `context`/`content` Clippy collision;
- group reported long hex literals.

### `crates/nexus-ui/src/theme.rs`

- group all reported long color literals. Values are unchanged.

### `crates/nexus-app/src/main.rs`

- group the remaining long UI literal found by the same repository-wide source scan, preventing the next Clippy pass from stopping immediately after the supplied findings are cleared.

## Developer workflow

Preferred full native Rust gate:

```bash
just native-rust
```

Equivalent:

```bash
./scripts/native-rust-gates.sh
```

The helper prepares the exact patch before formatting and then runs:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
```

The README was also repaired: iteration 97 ended inside an unclosed Run code fence and recommended raw `cargo run` without explaining the patch lifecycle. Iteration 98 documents bootstrap, direct/wrapped Cargo equivalence after preparation, semantic trace modes, native gates and release build.

## Preserved iteration-97 behavior

This repair intentionally does **not** redesign or remove:

- direct semantic byte-range foreground rendering;
- semantic path cache/generation checks;
- AutoGrow + soft wrap;
- dynamic half-window `max_rows` cap;
- native internal composer scroll/cursor reveal;
- UTF-8 command → PTY → projection/history behavior.

Compilation is not fixed by deleting the custom `gpui-component` seam.

## Validation available on packaging host

Passed:

- dependency-free source contract `validate-iteration-98.py`;
- accumulated iteration contracts 58–98;
- `scripts/static-validate.py`;
- Python compile checks;
- Bash syntax checks;
- Family/Action router, TipGate/Tip policy, model bundle validation.

Unavailable on this host:

- Cargo/Rust/rustfmt/Clippy;
- `zsh`;
- macOS GPUI runtime.

Therefore native compilation cannot be claimed until the target Mac reruns the post-fix archive.
