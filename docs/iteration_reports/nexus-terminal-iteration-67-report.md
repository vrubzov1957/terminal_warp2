# nexus-terminal iteration 67 report

## Статус

**PARTIAL**

Кандидат следующей итерации подготовлен на основе **точно выданного `nexus-terminal-iteration-66-result.zip`**, а не промежуточной рабочей директории. Исправлена присланная ошибка компиляции `E0277`, просмотрено приложенное `upll.mov`, и доработан live-output path, вызывавший визуальное схлопывание/расширение Warp-style running block при анимированном Python/Rich-подобном выводе.

Все доступные dependency-free проверки проходят. Нативный Rust/GPUI gate на packaging-host выполнить невозможно: здесь отсутствуют Cargo/rustc/rustfmt/Clippy/zsh, а хост Linux. Поэтому `current` не заменён и итог остаётся `PARTIAL` до target-Mac проверки.

## Входные материалы и их роль

- `nexus-terminal-iteration-66-result.zip` → **основной источник истины** текущей итерации.
- `upll.mov` → **runtime-допматериал**: демонстрирует прыжки работающего блока при многострочном анимированном выводе.
- Текст ошибки target Mac → **компиляционный acceptance input**: `E0277` в `composer_selected_text`.
- Ранее приложенный roadmap и решения итераций 59-66 → архитектурный ориентир; они не заменяют текущий source slice.

## Что сделано

- Исправлен `E0277`: Nexus `ByteRange` больше не передаётся напрямую в `str::get`; после существующего UTF-16 → byte-range преобразования используется обычный диапазон `start..end`.
- Видео `upll.mov` просмотрено покадрово. Видно чередование полного многострочного live-region и временно сокращённого состояния в несколько строк, при этом статическая часть running block остаётся той же. Из-за bottom-aligned Warp-style layout изменение количества virtual rows двигает весь блок вверх/вниз.
- Найдена архитектурная точка, которая превращала промежуточный erase/redraw state в структурный скачок: `merge_timeline_output` немедленно уменьшал persistent live deque, если очередной **running** snapshot временно рекламировал меньше `output_total_lines`.
- Running output переведён на bounded high-water geometry: уже материализованные live rows не удаляются только из-за временного уменьшения advertised total. Перезаписанные/пустые строки по-прежнему патчатся in-place, новые строки по-прежнему добавляются, retention limit по-прежнему ограничивает память.
- Для live virtual block `output_total_lines` удерживается не ниже уже материализованного конца, чтобы metadata/geometry не противоречили сохранённому live storage.
- Completion оставлен строгой точкой синхронизации: как только block перестаёт быть running, прежний non-running path полностью заменяет live deque точным `Arc<Vec<StyledLine>>` из завершённого snapshot и может корректно уменьшить финальную высоту.
- ANSI/VT логику в GPUI не дублировали. `alacritty_terminal` остаётся authoritative terminal state; изменение сделано именно на presentation boundary semantic block projection.
- Расширен Rust regression test live merge: append/rewrite → erase row → transient shrink → redraw на той же геометрии → exact compaction после completion.
- Перепроверены и статически зафиксированы iteration-59 performance invariants: `TIMELINE_OUTPUT_CHUNK_LINES = 24`, `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`, display-first direct predicate и incremental bounded live merge сохранены.
- Historical validator iteration 66 сделан корректно пригодным для последующих candidate iterations, как ранее уже было сделано с validator 65.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → исправление `ByteRange` compile error; live high-water merge policy; regression test erase/redraw/completion.
- `crates/nexus-terminal/src/transcript.rs` → уточнён контракт dirty-range: live presentation может удерживать high-water geometry до lifecycle barrier, не меняя VT parser.
- `scripts/validate-iteration-66.py` → historical metadata guard допускает iteration > 66.
- `scripts/validate-iteration-67.py` → новые dependency-free контракты compile repair, live stability и iteration-59 performance invariants.
- `scripts/check.sh` → iteration-67 validator включён в стандартный pipeline.
- `docs/ITERATION_67_COMPILE_AND_LIVE_OUTPUT_STABILITY_2026-08-07.md` → root cause, архитектурное решение и target-Mac acceptance.
- `.llm/decisions.md` → зафиксирован live high-water invariant и completion barrier.
- `.llm/project.json` → iteration/source/candidate/tests/limitations обновлены на 67.
- `.llm/reports/nexus-terminal-iteration-67-report.md` → этот отчёт.
- `CHANGELOG.md` → запись `0.3.67`.
- `BUILD_AND_VALIDATION_NOTE.md` → validation/release note iteration 67.
- `MANIFEST.sha256` → пересчитан после окончательного формирования candidate tree.

## Архитектурные решения, важные для следующих итераций

- Authoritative VT/grid остаётся в terminal core (`alacritty_terminal`). Semantic transcript и GPUI timeline не должны становиться вторым terminal emulator.
- PTY read boundary не является визуальным frame boundary. Для live semantic projection промежуточный erase перед redraw не обязан быть показан как структурное удаление timeline rows.
- Running block использует bounded monotonic materialized extent. Это presentation high-water, а не второй scrollback/source of truth.
- Completion/exit является lifecycle barrier, где exact final retained output снова полностью авторитетен и может компактировать high-water rows.
- `clear` через `CSI 2J/3J` и visual epoch остаётся отдельным явным semantic clear path; high-water stabilization не должна мешать этой интеграции.
- Не вводить full-transcript reconstruction или дополнительный list/scroll model ради устранения flicker. Большой вывод должен оставаться chunked/direct/incremental.
- `ByteRange` остаётся доменным value type. Для Rust slicing call site обязан явно использовать `start..end`; попытка делать `ByteRange` `SliceIndex` не нужна и технически неверна.

## Проверки

| Команда / проверка | Результат | Причина / результат |
|---|---|---|
| Просмотр `upll.mov` через `ffprobe` + frame sampling | passed | подтверждено чередование full/temporarily collapsed live-region при одном running block |
| `python3 scripts/static-validate.py` | passed | static repo contracts |
| `python3 scripts/validate-iteration-58.py` | passed | historical render contract |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12, performance baseline |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-65.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-66.py` | passed | 10/10 после historical guard |
| `python3 scripts/validate-iteration-67.py` | passed | 10/10 |
| `python3 -m py_compile ...validate-iteration-{58..67}.py` | passed | Python syntax |
| `bash -n scripts/check.sh` | passed | shell syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | все dependency-free validators 58-67 проходят; затем `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | cargo/rustfmt отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain отсутствует |
| `RUST_LOG=nexus=info cargo run -p nexus-app` | not-run | Rust toolchain + macOS GPUI runtime отсутствуют |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | zsh отсутствует |
| `sha256sum -c MANIFEST.sha256` | passed | 409/409 файлов candidate tree после финального пересчёта |
| Повторная распаковка итогового ZIP + сравнение `MANIFEST.sha256` | passed | полное состояние архива совпадает с candidate tree; build/cache/log-мусор отсутствует |

## Как собрать / запустить / проверить вручную

Из корня результата на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free suite:

```bash
python3 scripts/static-validate.py
for n in {58..67}; do python3 scripts/validate-iteration-$n.py; done
```

Manual acceptance:

1. Сначала убедиться, что присланный `E0277` исчез. Если компилятор идёт дальше и показывает следующую ошибку/warning, прислать **полный** новый вывод.
2. Запустить тот же Python/SSE/Rich-подобный workload, который записан в `upll.mov`, и дать ему поработать несколько десятков обновлений.
3. Во время clear/redraw animation многострочный live-region не должен каждые 100-300 мс структурно схлопываться до 1-2 строк и снова расширяться. Нижняя Warp-style привязка должна выглядеть стабильно.
4. При этом сами проценты/строки/прогресс должны продолжать обновляться.
5. После окончания команды block обязан сжаться до реального финального retained output, если временные high-water rows больше не нужны.
6. Во время running прокрутиться вверх. Новые тики не должны насильно возвращать viewport к tail, если пользователь уже ушёл от tail.
7. Повторить large-output fixture iteration 59 и сравнить `terminal_direct_frame_ratio_pct`, chunk/cache counters и отсутствие whole-transcript materialization.
8. Повторно проверить exact-bottom scrollbar/selection/menu и filter behavior, потому что они используют тот же `ListState`.

## Известные ограничения

- Packaging-host не способен подтвердить Rust compilation, Clippy `-D warnings`, dead-code/accessibility diagnostics или Rust tests.
- Исправлен именно присланный `E0277`; следующий compiler diagnostic, если он существует за этой точкой, можно увидеть только после target build.
- High-water policy намеренно предпочитает стабильность live animation. Если программа действительно навсегда уменьшила live-region, но продолжает долго работать без следующего redraw/completion, старые materialized rows могут сохраняться до следующего обновления или lifecycle barrier. Memory при этом остаётся ограниченной `max_live_lines`.
- Видео подтверждает визуальный симптом, но не содержит raw PTY byte trace; точная ANSI-комбинация конкретной Python-библиотеки не утверждается. Исправление не зависит от конкретного escape sequence.
- Performance architecture статически сохранена, но целевой Instruments/soak остаётся окончательным критерием.
- Candidate не заменяет `current`, пока не пройдены native Rust + macOS runtime gates.

## Что важно для следующей итерации

- Прислать полный вывод `cargo run`, `cargo check` и особенно `cargo clippy --workspace --all-targets --all-features -- -D warnings` после этого candidate.
- Для анимации прислать короткое новое видео после iteration 67, если остаётся хоть какой-либо вертикальный jump. Желательно вместе с `RUST_LOG=nexus=info` вокруг тех же 5-10 секунд.
- Если geometry стабилизировалась, но остаётся только визуальный blank-frame, следующая доработка должна быть cadence/coalescing-aware и не должна откатывать high-water invariant или увеличивать caches.
- При любом performance ухудшении сначала сравнить iteration-59 telemetry и `ListState::splice` frequency/viewport cache invalidation, а не расширять retention/cache вслепую.
