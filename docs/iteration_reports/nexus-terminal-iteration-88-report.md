# Nexus Terminal — Iteration 88 report

## Статус: PARTIAL

Iteration 88 repairs the complete native failure inventory supplied in `it87compile.md`: one blocking GPUI 0.2.2 type-inference error in tab `on_drop` plus four remaining Rust 1.97.1 Clippy findings in `nexus-context`. Dependency-free validation is green, but the packaging host still has no Rust toolchain/macOS runtime, so native compilation/Clippy/tests and live GPUI behavior remain release gates.

## Что найдено

- `nexus-ui/workspace.rs`: `on_drop::<TabDragPayload>(cx.listener(|this, dragged, ...|))` did not give `Context::listener` enough information to infer its event generic. GPUI's drop payload is `&T`, so the callback now explicitly receives `dragged: &TabDragPayload`.
- `nexus-context`: two redaction assignments allocated fresh `String`s even though the destination strings already existed; they now use `clone_into`.
- `nexus-context`: active workspace id assignment now uses `clone_from`.
- `nexus-context`: `ContextLimits` is a small policy snapshot made entirely of copy types, so it derives `Copy` and can remain an ergonomic by-value argument without triggering `needless_pass_by_value`.
- Adjacent path-redaction code now borrows the display-root `PathBuf` while deriving the relative cwd instead of cloning it.
- Because the supplied Clippy run aborted in `nexus-context` before it could lint `nexus-ui`, iteration 88 also performs a proactive UI pass over the same high-confidence Rust 1.97 pedantic patterns: direct assignment clones were converted to `clone_from`/`clone_into`, and non-default `map(...).unwrap_or(_else)` fallbacks were normalized to `map_or`/`map_or_else`. This does not relax the workspace lint policy.

## Перепроверка того же класса ошибок

The new iteration-88 validator scans the Rust tree for the exact nested generic GPUI listener inference hazard (`on_drop::<T>(cx.listener(...))` / `on_drag_move::<T>(cx.listener(...))` with an untyped event parameter), verifies the target-reported context assignment-clone spellings are absent, checks the proactive `nexus-ui` assignment-clone / non-default map-fallback cleanup, and confirms the workspace `all + pedantic` lint contract was not weakened.

Historical iteration-87 metadata validation was made forward-compatible with later candidate numbers.

## Изменённые/новые файлы

- `crates/nexus-ui/src/workspace.rs`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-context/src/lib.rs`
- `scripts/validate-iteration-87.py`
- `scripts/validate-iteration-88.py`
- `scripts/check.sh`
- `.llm/project.json`
- `.llm/decisions.md`
- `CHANGELOG.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `docs/IMPLEMENTATION_STATUS.md`
- `docs/ITERATION_88_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md`
- `docs/iteration_reports/nexus-terminal-iteration-88-report.md`
- `MANIFEST.sha256`

## Проверки

Packaging-host checks are dependency-free only because `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` and `zsh` are unavailable here.

Executed packaging-host checks:

- `python3 scripts/static-validate.py` → PASS (`537` files before final manifest regeneration).
- dependency-free iteration validators through 88 → PASS; iteration 87 `14/14`, iteration 88 `15/15`.
- router/action-router/TipGate/tip-policy/model-bundle gates invoked by `scripts/check.sh` → PASS before the native stage.
- Python compile, Bash syntax, JSON (`11`) and TOML (`40`) parsing → PASS.
- changed source/report files contain no trailing whitespace. Historical documentation whitespace was not rewritten as part of this repair.
- `bash scripts/check.sh` reaches the first native gate and stops with `cargo: command not found` (`127`).
- final `MANIFEST.sha256` and clean ZIP extraction are regenerated and verified during packaging.

The Cargo stop is an environment limitation, not a claimed native pass.

## Что обязательно проверить на target Mac

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

The previous Clippy run did not prove `nexus-ui` and every later target lint-clean because hard errors aborted the graph. `current` therefore must not be promoted until the target-Mac matrix is green.
