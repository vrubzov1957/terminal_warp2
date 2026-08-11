# Nexus Terminal — iteration 98 report

## Status

**PARTIAL** — all packaging-host source/contracts and non-Rust gates pass, but this environment has no Cargo/Rust/zsh/macOS runtime. The target-Mac compile/Clippy log was used as repair evidence; post-fix native gates must still be run on macOS before promotion.

## Source of truth

- `nexus-terminal-iteration-97-result.zip` — SHA-256 `e4e51fdbfdd96429d5d68dc8d8eea2a85d3a435b313061a8154f8edc213bba3b`.
- `it97compile.md` — SHA-256 `427e41d684eb0a180ce545ba9d0f63fda9bba55bc7b81e7488b5f7d522ab6aed`.

No older archive was mixed into the working tree.

## What was fixed

### Native compile blocker

The target-Mac `just run-semantic-paint-trace` build selected the correct prepared dependency and then failed on five `Pixels::as_f32()` calls because the implementing `gpui_component::PixelsExt` trait was not imported. Iteration 98 imports that trait explicitly and removes the accompanying unused `DispatchPhase` import.

### Clippy `-D warnings`

All source findings present in the supplied log were repaired without broad `allow` attributes:

- unused imports;
- `similar_names` locals;
- `unreadable_literal` long hex values;
- unnested or-pattern;
- nested test-module missing imports for semantic snapshot/span/kind types and AutoGrow helper.

A repository-wide scan also grouped the remaining analogous long literal in `nexus-app` so the next Clippy pass does not stop immediately on the same lint class.

### Raw Cargo vs patched Cargo mismatch

The supplied log proves two dependency graphs were being used: `just run-semantic-paint-trace` referenced `target/nexus-third-party/gpui-component-0.5.1`, while direct `cargo clippy` referenced Cargo's registry source. The registry crate naturally lacks Nexus' `set_custom_highlights` and `nexus_*` methods.

Iteration 98 removes that split after preparation:

- checked-in `.cargo/config.toml` owns the exact path patch and target-local lockfile;
- bootstrap prepares the patch eagerly;
- first pristine fetch bypasses workspace config until the generated path exists;
- wrapper prepares/verifies the same path and then executes Cargo directly;
- ordinary Cargo commands from the repository root use the same prepared graph after bootstrap.

### Workflow cleanup

- added `scripts/native-rust-gates.sh` and `just native-rust`;
- `scripts/check.sh` runs iteration-98 validation and prepares the dependency before `cargo fmt`;
- repaired the truncated iteration-97 README and documented bootstrap/run/trace/native-gate/release commands.

## Changed/new files

Changed:

- `.cargo/config.toml`
- `.llm/project.json`
- `.llm/decisions.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `CHANGELOG.md`
- `Justfile`
- `README.md`
- `crates/nexus-app/src/main.rs`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-ui/src/theme.rs`
- `crates/nexus-ui/src/workspace.rs`
- `docs/IMPLEMENTATION_STATUS.md`
- `scripts/bootstrap-macos.sh`
- `scripts/cargo-nexus.sh`
- `scripts/check.sh`
- `scripts/prepare-gpui-component-semantic-patch.sh`
- forward-compatible historical source contracts: `validate-iteration-73.py`, `91.py`, `92.py`, `95.py`, `96.py`, `97.py`.

New:

- `scripts/native-rust-gates.sh`
- `scripts/validate-iteration-98.py`
- `docs/ITERATION_98_NATIVE_COMPILE_CLIPPY_CARGO_GRAPH_2026-08-11.md`
- `docs/iteration_reports/nexus-terminal-iteration-98-report.md`

## Architectural decisions

1. Keep exact `gpui-component 0.5.1`; no dependency upgrade was introduced.
2. Keep the custom semantic/AutoGrow seam; do not delete working iteration-95/97 behavior to make registry builds compile.
3. Use one checked-in Cargo resolution policy after preparation instead of wrapper-only hidden graph selection.
4. Keep generated third-party source and path-specific lock metadata under `target/`; keep repository `Cargo.lock` as the registry baseline.
5. Fix Clippy at source, not through broad warning suppression.
6. Preserve iteration-97 semantic, multiline, latency and UTF-8 behavior unchanged except for compile/lint/workflow repairs.

## Checks run on packaging host

Passed:

- `python3 scripts/static-validate.py`.
- accumulated dependency-free validators 58–98 (iteration 98: 18/18).
- `python3 tools/intent-training/evaluate_router.py`:
  - all accuracy `0.8848920863309353`, top-3 `0.9928057553956835`;
  - EN accuracy `0.9`, top-3 `1.0`;
  - RU accuracy `0.9333333333333333`, top-3 `0.9777777777777777`;
  - Multi accuracy `0.8333333333333334`, top-3 `1.0`.
- Action Router: top-1 `0.8947368421052632`, top-3 `1.0`, critical `16/16`, leakage `0`.
- TipGate: accuracy `0.8696`, visible precision `1.0`, leakage `0`.
- Tip policy: failures `0`, reviewed visible precision `1.0`.
- model bundle `1,148,499` bytes / `1.095 MiB`, below `4 MiB` budget.
- `python3 -m compileall -q scripts tools/intent-training`.
- Python compile for iteration-98 validator and patcher.
- Bash syntax for repository shell scripts and Bash integration.

Unavailable and explicitly attempted:

- `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh`: not installed on packaging host.
- `./scripts/native-rust-gates.sh`: exit `127`, `cargo: command not found`.
- `zsh -n assets/shell-integration/nexus-zsh-integration.zsh`: exit `127`, `zsh: command not found`.

## Exact target-Mac verification

From a clean extraction:

```bash
./scripts/bootstrap-macos.sh
just native-rust
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Then verify the exact command the supplied log used:

```bash
cargo clippy --workspace --all-targets --all-features -- -D warnings
just run-semantic-paint-trace
```

Expected dependency evidence for both direct and wrapped commands: `gpui-component v0.5.1` resolves from the prepared repository `target/nexus-third-party/gpui-component-0.5.1`, not `$HOME/.cargo/registry/src/...`.

After launch, repeat iteration-97 acceptance: semantic colors, existing-path color, multiline AutoGrow up to 50% window, internal wheel/cursor scrolling, history Up/Down routing, and exact Cyrillic/emoji preservation through execution + Nexus history + zsh history.

## Known limitations

- Post-fix Rust compile/Clippy/test success cannot be proven on this Linux packaging host because no Rust toolchain is installed.
- macOS GPUI runtime behavior cannot be exercised here.
- Generated path patch requires preparation before raw Cargo is run on a fresh extraction; `bootstrap-macos.sh`, `cargo-nexus.sh`, `native-rust-gates.sh`, and `run-dev.sh` perform that preparation.
- The historical one-off `Валом` corruption still has no proven old root cause; iteration-97 byte-preservation coverage remains intact.

## Next iteration notes

If target Mac returns another compiler/Clippy error, use the complete new output from the iteration-98 archive. Do not revert to registry `gpui-component` or remove semantic/AutoGrow APIs as a workaround. If native gates pass, focus subsequent work only on live AutoGrow/scroll/latency/UTF-8 behavior observed at runtime.
