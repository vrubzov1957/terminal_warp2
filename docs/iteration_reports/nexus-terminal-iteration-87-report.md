# Nexus Terminal — Iteration 87 report

## Статус: PARTIAL

Iteration 87 repairs the complete native failure inventory supplied in `it86compile.md`. The target run exposed one Rust compile blocker in `nexus-context` and six actionable Clippy diagnostics: four unreadable SFTP octal literals plus `needless_pass_by_value` and `type_complexity` in the environment-specific PATH cache. All supplied findings are repaired. Dependency-free validation is green, but the packaging host has no Rust toolchain/macOS runtime, so native compilation/Clippy/tests and live GPUI behavior are still release gates.

## Что найдено по логам

- `nexus-context`: `display_root` has type `Option<&Path>`. Calling `.cloned()` here tries to produce an owned `Path`, which is not the correct owned path type and fails on the target compiler. The code now uses `Path::to_path_buf` explicitly.
- `nexus-ergonomics`: `refresh_environment_path_cache` unnecessarily owned a `String`; it now borrows `&str`. The nested `Arc<RwLock<HashMap<String, Option<Vec<String>>>>>` cache type is named once as `EnvironmentPathCaches`.
- `nexus-ui`: the workspace environment digest is passed as `as_str()` and is no longer cloned just to refresh the executable cache.
- `nexus-ssh`: the four POSIX mode masks retain exactly the same octal values but use readable digit separators required by the active pedantic lint set.

## Дополнительная перепроверка

The iteration-87 validator scans all Rust sources under `crates/` and `tools/` for long unseparated octal literals of the same class, not only the four reported lines. The exact invalid `display_root.cloned()` spelling is also guarded. Historical iteration-86 validation was made forward-compatible with the named cache alias instead of freezing the old nested type spelling.

No Cactus/LLM behavior, SSH protocol semantics, GPUI tab DnD behavior, Cargo dependency versions, or workspace `clippy::all + clippy::pedantic` policy was loosened.

## Изменённые/новые файлы

- `crates/nexus-context/src/lib.rs`
- `crates/nexus-ergonomics/src/lib.rs`
- `crates/nexus-ui/src/pane.rs`
- `crates/nexus-ssh/src/sftp.rs`
- `scripts/validate-iteration-86.py`
- `scripts/validate-iteration-87.py`
- `scripts/check.sh`
- `.llm/project.json`
- `.llm/decisions.md`
- `CHANGELOG.md`
- `BUILD_AND_VALIDATION_NOTE.md`
- `docs/IMPLEMENTATION_STATUS.md`
- `docs/ITERATION_87_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md`
- `docs/iteration_reports/nexus-terminal-iteration-87-report.md`
- `MANIFEST.sha256`

## Проверки

- `python3 scripts/static-validate.py` → PASS.
- historical iteration validators through 86 → PASS.
- `python3 scripts/validate-iteration-87.py` → **14/14 PASS**.
- Family Router / Action Router / TipGate / tip-policy / model-bundle gates through `scripts/check.sh` → PASS before native stage.
- `bash scripts/check.sh` → reaches the native gate and stops only because `cargo` is unavailable on the packaging host (`exit 127`).
- Python/Bash/JSON/TOML/source-whitespace checks → PASS in the packaging pass.
- `MANIFEST.sha256` and clean-extraction ZIP verification → regenerated and verified during final packaging.

## Что ещё обязательно проверить на target Mac

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

The previous Clippy run stopped while hard errors still existed, so only a fresh complete run can prove that no additional downstream diagnostics were hidden behind them.

## Известные ограничения

- No Rust/Cargo/Clippy/rustfmt or macOS GPUI runtime is available on the packaging host.
- Transitive future-Rust warnings for `block 0.1.6` and `proc-macro-error2 2.0.1` remain tracked dependency debt and are intentionally not patched in this narrow repair iteration.
- `current` must not be promoted until the target-Mac native matrix is green.
