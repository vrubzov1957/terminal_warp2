# Nexus Terminal — отчёт по итерации 87

## Статус: PARTIAL

Итерация 87 устраняет полный набор нативных ошибок, зафиксированных в `it86compile.md`. На целевом Mac был обнаружен один блокирующий compile-error в `nexus-context` и шесть новых замечаний Clippy: четыре нечитаемых восьмеричных литерала SFTP, а также `needless_pass_by_value` и `type_complexity` в кэше `PATH`. Все замечания из предоставленного запуска исправлены. Проверки, не требующие Rust toolchain, проходят, однако на упаковочной машине нет `cargo`/`rustc` и macOS/GPUI runtime, поэтому нативная сборка, Clippy, тесты и интерактивная проверка интерфейса остаются обязательными release gates.

## Что было исправлено

- В `nexus-context` значение `display_root` имеет тип `Option<&Path>`. Некорректный вызов `.cloned()` заменён на явное создание `PathBuf` через `Path::to_path_buf`.
- В `nexus-ergonomics` `refresh_environment_path_cache` больше не забирает `String` без необходимости: digest передаётся как `&str`. Сложный тип кэша `Arc<RwLock<HashMap<String, Option<Vec<String>>>>>` вынесен в именованный alias `EnvironmentPathCaches`.
- В `nexus-ui` digest окружения передаётся через `as_str()` и не клонируется только ради обновления кэша исполняемых файлов.
- В `nexus-ssh` четыре POSIX-маски файлов сохраняют прежние численные значения, но записаны с разделителями разрядов, требуемыми текущим pedantic-набором Clippy.

## Дополнительная перепроверка

Валидатор итерации 87 сканирует все Rust-файлы в `crates/` и `tools/` на тот же класс длинных восьмеричных литералов без разделителей, а не только четыре строки из лога. Отдельно запрещён возврат точного ошибочного шаблона `display_root.cloned()`. Исторический валидатор итерации 86 сделан совместимым с последующими эквивалентными рефакторингами, чтобы именованный alias кэша не считался регрессией.

Поведение Cactus/LLM, SSH-протокол, UX вкладок GPUI, версии Cargo-зависимостей и политика `clippy::all + clippy::pedantic` в этой итерации не ослаблялись и не менялись.

## Основные изменённые файлы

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

## Проверки на упаковочной машине

- `python3 scripts/static-validate.py` — PASS.
- Исторические валидаторы до итерации 86 включительно — PASS.
- `python3 scripts/validate-iteration-87.py` — **14/14 PASS**.
- Family Router, Action Router, TipGate, tip-policy и model-bundle gates через `scripts/check.sh` — PASS до нативной стадии.
- `bash scripts/check.sh` доходит до нативного этапа и останавливается только из-за отсутствия `cargo` на упаковочной машине (`exit 127`).
- Python/Bash/JSON/TOML и проверки пробелов в изменённых исходниках — PASS.
- `MANIFEST.sha256` и чистая распаковка ZIP были перепроверены при финальной упаковке.

## Что оставалось проверить на целевом Mac

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

Предыдущий запуск Clippy завершился на hard errors, поэтому только новый полный запуск мог показать, не скрывались ли дополнительные diagnostics в более поздних crate.

## Известные ограничения

- На упаковочной машине отсутствуют Rust/Cargo/Clippy/rustfmt и macOS GPUI runtime.
- Транзитивные future-Rust предупреждения для `block 0.1.6` и `proc-macro-error2 2.0.1` остаются отдельно отслеживаемым dependency debt и намеренно не маскируются локальными fork/patch в узкой compile-repair итерации.
- `current` не должен продвигаться до зелёной нативной матрицы на целевом Mac.
