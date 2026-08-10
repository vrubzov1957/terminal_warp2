# Nexus Terminal — Iteration 83 report

## Статус

**PARTIAL**

Исправлен точный первый-order compile blocker из target-Mac `it82run.md`: `nexus-ai` использовал новые `tracing::...` diagnostics iteration 82, но не объявлял `tracing` как прямую dependency. Manifest и локальная запись `Cargo.lock` синхронизированы. Добавлены dependency-free preflight checks, которые теперь ловят такой namespace/dependency mismatch и drift локальных package dependencies в lock-файле до native Cargo phase.

Статус не повышен до SUCCESS, потому что packaging environment не содержит Rust toolchain/`cargo`/`rustfmt`/`clippy`, поэтому после устранения первого блокера здесь невозможно доказать, что target compilation не откроет следующий ранее замаскированный native error. Полный target-Mac `fmt/check/clippy/test/run` остаётся обязательным.

## Что сделано

- Добавлена отсутствовавшая `tracing` dependency непосредственно в `nexus-ai`, где используется `tracing::info!`, `tracing::warn!` и `tracing::debug!`.
- Синхронизирована local-package dependency list `nexus-ai` в `Cargo.lock`, чтобы source result не содержал manifest/lock mismatch.
- Усилен `scripts/static-validate.py`:
  - проверяет однозначный direct namespace `tracing::` против dependency текущего crate;
  - проверяет, что dependencies локальных workspace packages из manifest присутствуют в соответствующей local package entry `Cargo.lock`.
- Добавлен `scripts/validate-iteration-83.py` с 12 source contracts на точный compile fix, lock consistency, preflight wiring, pinned toolchain/UI baseline и отсутствие случайного transitive fork.
- `scripts/check.sh` теперь запускает iteration-83 validator до Cargo gates.
- Historical iteration-82 validator сделан forward-compatible с текущим iteration candidate path, поэтому standard check pipeline не ломается только из-за перехода с iteration 82 на 83.
- Разобран `cargo report future-incompatibilities`: предупреждения `block 0.1.6` и `proc-macro-error2 2.0.1` зафиксированы как transitive dependency-stack debt. В эту compile-repair итерацию не добавлялся непроверенный `[patch.crates-io]` fork и не мигрировался pinned GPUI stack.
- Обновлены project metadata, engineering decisions, changelog, implementation/build notes и отдельная compile-preflight документация.

## Изменённые/новые файлы

- `crates/nexus-ai/Cargo.toml` → добавлена прямая workspace dependency `tracing`, требуемая уже существующей AI/Cactus diagnostics реализацией.
- `Cargo.lock` → local `nexus-ai` dependency list синхронизирован с manifest.
- `scripts/static-validate.py` → direct namespace/dependency guard и local manifest/Cargo.lock consistency guard.
- `scripts/validate-iteration-82.py` → metadata check сделан future-compatible для следующих candidate iterations.
- `scripts/validate-iteration-83.py` → новый dependency-free regression validator iteration 83.
- `scripts/check.sh` → iteration-83 validation добавлена перед native Cargo gates.
- `docs/ITERATION_83_COMPILE_PREFLIGHT_2026-08-10.md` → evidence, repair boundary, future-incompat handling и target rerun commands.
- `docs/iteration_reports/nexus-terminal-iteration-83-report.md` → этот отчёт.
- `docs/IMPLEMENTATION_STATUS.md` → зарегистрирован фактический compile-preflight статус iteration 83.
- `BUILD_AND_VALIDATION_NOTE.md` → добавлен target-Mac rerun/future-compat note.
- `CHANGELOG.md` → `0.3.83`.
- `.llm/project.json` → iteration 83, source lineage, candidate path, commands и known limitations.
- `.llm/decisions.md` → persistent dependency/preflight/future-compat decisions iteration 83.
- `MANIFEST.sha256` → пересобран после финализации source package.

## Архитектурные решения, важные для следующих итераций

1. **Direct dependency ownership обязателен.** Наличие crate в `[workspace.dependencies]` или в dependency другого crate не делает namespace доступным в `nexus-ai`; каждый first-party crate объявляет то, что использует.
2. **Source-package preflight должен ловить manifest-level ошибки до Cargo.** Dependency-free validator не заменяет Cargo, но должен ловить дешёвые и однозначные классы archive defects.
3. **Cargo.lock для result archive является частью воспроизводимого состояния.** Изменение local manifest dependency сопровождается lock synchronization; target может проверять `--locked` без скрытого локального rewrite.
4. **Первый compiler error не является полным inventory.** `it82run.md` останавливается на `nexus-ai`; после repair нужно обязательно повторить весь workspace check, Clippy и tests, потому что следующие failures могли быть замаскированы.
5. **Future-incompat warnings не лечатся случайным UI dependency fork.** `block`/`proc-macro-error2` находятся в transitive stack и требуют отдельной dependency-maintenance итерации с native regression coverage. Pinned Rust 1.97.1 и GPUI 0.2.2 в iteration 83 не менялись.
6. **Iteration-82 runtime/UX fixes не переписаны.** Cactus tracing/provider routing/local credential storage/tab interaction остаются тем candidate implementation, который должен стать доступен для реального тестирования после прохождения compilation gate.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | После изменений проходит; direct namespace и local lock guards активны. |
| `python3 scripts/validate-iteration-83.py` | passed | `12/12 PASS`. |
| `scripts/validate-iteration-58.py` … `scripts/validate-iteration-83.py` | passed | Все dependency-free historical validators 58–83 прошли последовательно. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Holdout accuracy ≈ `0.8849`, top-3 ≈ `0.9928`. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | `76` rows; top-1 ≈ `0.8947`, top-3 `1.0`, critical `16/16`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | `46` rows; accuracy ≈ `0.8696`, visible precision `1.0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | Reviewed visible precision `1.0`, failures `0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Pre-Cactus bundle `1.095 MiB`, budget `4 MiB`. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python tooling compiles; generated `__pycache__` removed. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/run-dev.sh` | passed | Shell syntax. |
| `bash -n scripts/dev-macos.sh` | passed | Shell syntax. |
| `bash -n scripts/package-macos.sh` | passed | Shell syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| TOML/JSON parse (`Cargo.toml`, `nexus-ai/Cargo.toml`, `rust-toolchain.toml`, example config, `.llm/project.json`) | passed | Metadata/config syntax valid. |
| `bash scripts/check.sh` | failed | Все source/history/intent validation gates дошли до native phase; затем `scripts/check.sh: line 36: cargo: command not found`. |
| `cargo fmt --all -- --check` | not-run | Packaging host: `cargo`/`rustfmt` отсутствуют. |
| `cargo check --workspace --all-targets --all-features` | not-run | Packaging host: `cargo`/`rustc` отсутствуют. Это главный target gate для подтверждения repair. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Packaging host: `cargo`/`clippy` отсутствуют. |
| `cargo test --workspace --all-features` | not-run | Packaging host: `cargo`/`rustc` отсутствуют. |
| `cargo build -p nexus-app --release` | not-run | Packaging host: `cargo`/`rustc` отсутствуют. |
| `just run` / `just run-ai-trace` | not-run | Packaging host: `just` и macOS runtime отсутствуют. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | Packaging host: `zsh` отсутствует. |
| `cargo report future-incompatibilities --id 1` | not-run locally | Target evidence уже содержит warnings для `block 0.1.6` и `proc-macro-error2 2.0.1`; после следующего build повторить report, используя актуальный report id Cargo. |

## Как собрать / запустить / проверить вручную

Из корня iteration-83 repository на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

После зелёных native gates:

```bash
just run
```

Для Cactus/provider diagnostics iteration 82 после успешного launch:

```bash
just run-ai-trace
```

Для полного repository check:

```bash
bash scripts/check.sh
```

Для future-incompatibility inventory после native build:

```bash
cargo report future-incompatibilities --id 1
```

Если Cargo напечатает другой report id — использовать именно его.

### Минимальная ручная acceptance после запуска

1. Приложение действительно стартует, а не останавливается в `nexus-ai` compilation.
2. Можно выбрать tab обычным кликом.
3. Tab можно перетащить/reorder; окно двигается только за пустую область header.
4. `Ctrl+Y` при local Cactus abstain с включённым online fallback показывает `Cactusing...`, затем command либо понятный failure tip.
5. В `just run-ai-trace` видны platform/shell/CWD, provider request/HTTP/parse outcome, но API key не попадает в log.
6. AI provider key сохраняется/читается из local encrypted store без macOS Keychain prompt.

## Известные ограничения

- В packaging environment нет Rust/native macOS toolchain, поэтому точный compile repair подтверждён source/manifest/lock contracts, но не native compiler execution.
- `it82run.md` остановился на первом `nexus-ai` blocker; следующие target-only compiler/Clippy/test failures, если они есть, станут видны только после этого repair.
- Transitive future-incompat warnings `block 0.1.6` и `proc-macro-error2 2.0.1` не устранены ad-hoc patch. Это отдельный dependency-stack maintenance risk до будущего Rust upgrade.
- Live tab/Cactus/provider/credential UX iteration 82 остаётся непроверенным до успешного target launch.
- `current` не продвигается: по project rule candidate становится current только после успешных обязательных native checks.

## Что важно для следующей итерации

- Первым материалом прислать полный вывод **всех четырёх** native gates после iteration 83, даже если первый из них откроет новую ошибку.
- Если `cargo check` зелёный, не прекращать проверку: отдельно выполнить Clippy и tests — iteration 81 уже показал, что test targets могут иметь собственные compile failures.
- После успешного запуска приложить `just run-ai-trace` только для одного-двух воспроизводимых `Ctrl+Y` запросов и отдельно описать tab click/reorder behavior.
- Сохранить новый `cargo report future-incompatibilities` после build. Если warning ownership/version изменился, dependency maintenance планировать отдельно от runtime UX fixes.
