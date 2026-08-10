# Iteration 83 — target-Mac compile preflight repair

**Date:** 2026-08-10  
**Scope:** repair the native compilation blocker reported while testing iteration 82, then strengthen source-package validation so this class of defect is detected before a target-Mac build.

## Evidence from the target run

`it82run.md` shows the same first failure for `just run`, `cargo check --workspace --all-targets --all-features`, and `cargo clippy --workspace --all-targets --all-features -- -D warnings`: `nexus-ai` uses the `tracing::info!`, `tracing::warn!`, and `tracing::debug!` namespaces added for iteration-82 Cactus/provider diagnostics, but `crates/nexus-ai/Cargo.toml` did not declare `tracing`.

Because compilation stops in `nexus-ai`, the supplied log does not prove whether later crates or tests have additional native failures. The next target-Mac run must therefore execute the complete native gate sequence rather than treating this source-level repair as proof of a green workspace.

## Repair

- `nexus-ai` now declares the existing workspace `tracing` dependency directly.
- The local `nexus-ai` package entry in `Cargo.lock` is synchronized with that manifest so the result archive is suitable for locked/reproducible verification.
- `scripts/static-validate.py` now has an early guard for unambiguous direct namespace use (`tracing::`) without the matching crate dependency.
- The same static validator checks local workspace package dependency lists in `Cargo.lock` against local manifests, catching source-archive lock drift before Cargo is available.
- `scripts/validate-iteration-83.py` pins these contracts and is wired into `scripts/check.sh` before native Cargo gates.

## Future-incompatibility report

The target log also reports future-compatibility warnings for transitive `block 0.1.6` and `proc-macro-error2 2.0.1`. They are not the iteration-82 compilation failure. No source in Nexus directly imports those packages, and this repair does not add a `[patch.crates-io]` fork or migrate the pinned GPUI dependency stack just to suppress warnings.

That is deliberate: a transitive dependency migration/fork changes a substantially wider native/UI dependency surface and requires its own native regression pass. Keep the exact `cargo report future-incompatibilities --id ...` output with target test evidence and address it through an intentional dependency-stack maintenance iteration before upgrading to a Rust release that turns those warnings into errors.

## Required target-Mac rerun

Run from repository root:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run
cargo report future-incompatibilities --id 1
```

If Cargo assigns a new future-incompatibility report id, use the id printed by that build. Do not infer success from `cargo check` alone: tests and Clippy cover targets/configurations that ordinary application launch may not compile.
