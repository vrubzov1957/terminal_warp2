# Nexus Terminal — отчёт по итерации 50

## Статус: PARTIAL

Функциональность итерации реализована, а все доступные в текущей среде dependency-free проверки прошли. Статус не повышен до `SUCCESS`, потому что в среде отсутствует Rust toolchain: `cargo fmt`, `cargo check`, `cargo clippy`, `cargo test` и запуск GPUI-приложения завершились с `cargo: command not found` (exit 127). Производительность и визуальное поведение также требуют контрольного прогона на целевой macOS-машине.

## Что сделано

### Архитектура прокрутки

- Изучена телеметрия `report49log.md`: при 1 502 виртуальных элементах GPUI материализовал только 20–30 строк, но пять активных интервалов накапливали в среднем 2 028 новых cache misses каждые примерно пять секунд при нулевых `snapshot_updates` и `snapshot_repaints`.
- Установлена корневая причина оставшейся нагрузки: cache iteration 49 сохранял только окно вокруг текущего viewport и повторно готовил недавно просмотренные строки при обратной прокрутке; fast ANSI renderer дополнительно создавал отдельный GPUI-элемент для каждого ANSI-run.
- Оконный cache заменён на ограниченный resident recency cache на 4 096 подготовленных виртуальных элементов. Он сохраняет прогретые строки при прокрутке туда-обратно, но не материализует их UI-деревья вне viewport.
- Для cache-hit ниже лимита исключено обновление LRU-очереди; на больших историях используется ограниченная recency-очередь с компактацией и LRU-вытеснением.
- Fast ANSI row теперь формируется одним `StyledText` с `TextRun`, а не набором дочерних элементов. Сохранены foreground/background, inverse, bold, italic, faint, underline и strike-through.
- В performance sample добавлены `viewport_cache_preparations` и `viewport_cache_evictions` для проверки прогрева и вытеснений на целевой машине.

### Git UI

- `GitContext` расширен количеством изменённых файлов, добавленных и удалённых строк.
- Изменённые файлы считаются по porcelain-v2 без двойного учёта staged/worktree состояния одной записи.
- Статистика строк читается из `git diff --numstat HEAD --`; бинарные значения `-` считаются нулём.
- Git chrome полностью скрывается, если нет настоящего имени ветки, включая detached HEAD.
- Чистое состояние отображается бледно-серым `±0`.
- Изменённое состояние отображается сегментами: серое количество файлов, бледная точка, зелёное `+N`, красное `-N`.

### Цвета и composer

- Обычный ANSI green изменён на яркий `#5ee561` для более выразительного времени Loguru.
- Обычный ANSI cyan изменён на приглушённый зелёный `#7bad9b` для source/path сегментов; bright cyan оставлен ярко-бирюзовым.
- Одинаковые значения применены в terminal-grid и semantic transcript палитрах.
- Удалён постоянный badge найденных путей. Path completion, проверки, diagnostics и underline-механика сохранены.
- Composer оставлен на gpui-component `CodeEditor("bash")`, но его базовый цвет сделан нейтральным, чтобы он не перекрывал Tree-sitter spans.
- Добавлена явная глобальная тема `Nexus Shell` для Bash/Zsh Tree-sitter: отдельные цвета для функций/команд, строк, операторов, комментариев, переменных и специальных переменных.

## Изменённые/новые файлы

- `CHANGELOG.md` → добавлена запись версии 0.3.50.
- `crates/nexus-app/Cargo.toml` → включён уже существующий workspace dependency `serde_json` для безопасного построения highlight theme через сериализуемый публичный формат.
- `crates/nexus-app/src/main.rs` → установлена тема `Nexus Shell`; добавлен тест контрастности token colors.
- `crates/nexus-intelligence/src/git.rs` → добавлены file/line statistics, numstat parser и unit tests.
- `crates/nexus-terminal/src/transcript.rs` → скорректирована ANSI-палитра и ожидаемые значения теста.
- `crates/nexus-ui/src/pane.rs` → resident viewport cache, eviction/preparation telemetry, один `StyledText` на fast ANSI row, новый Git badge, branch gating, удаление path badge, нейтральный composer foreground и регрессионные тесты.
- `crates/nexus-ui/src/theme.rs` → синхронизированы normal green/cyan terminal colors.
- `docs/ITERATION_50_SCROLL_HOT_PATH_GIT_COMPOSER_COLORS_2026-08-04.md` → архитектура, диагностика, критерии ручной проверки и команды.
- `docs/superpowers/plans/2026-08-04-scroll-hot-path-git-composer-colors.md` → зафиксирован и отмечен выполненным implementation plan.
- `docs/iteration_reports/nexus-terminal-iteration-50-report.md` → копия этого отчёта внутри репозитория.
- `scripts/static-validate.py` → обновлён устаревший Git marker для текущего UI-контракта.
- `scripts/validate-iteration-47.py` → ожидаемый normal green синхронизирован с новой палитрой.
- `scripts/validate-iteration-48.py` → validator fast row адаптирован к одному `StyledText` и новой normal cyan.
- `scripts/validate-iteration-50.py` → новый dependency-free контракт итерации.
- `MANIFEST.sha256` → будет пересоздан по итоговому дереву перед упаковкой.

## Архитектурные решения, важные для следующих итераций

- `ListState` остаётся владельцем viewport layout и materialization. Resident cache хранит только подготовленные модели строк; это не полный pre-render всей истории.
- Лимит 4 096 выбран как bounded working set: он полностью покрывает тестовый transcript на 1 502 элемента и ограничивает память на больших историях.
- Cache hit ниже лимита не пишет в recency queue. Это важно не отменять: обратное действие снова создаст bookkeeping на каждом scroll frame.
- Инвалидация остаётся индексной: splice очищает cache от первого изменённого virtual item, typography/structure reset очищает всё.
- Fast ANSI renderer должен оставаться capability-gated. Selection, search, semantic targets, wrapping и block syntax используют rich path.
- Git badge отображается только при `git.branch.is_some()`. Detached HEAD сознательно не считается найденной веткой для composer chrome.
- Untracked-файлы входят в file count, но не в additions/deletions до попадания в index; это соответствует источнику `git diff HEAD`.
- Composer syntax coloring реализован через gpui-component Tree-sitter и глобальный `HighlightTheme`, а не самодельный shell lexer. Command/path validity не должна снова окрашивать весь input целиком.
- Код Warp использовался только как архитектурный ориентир; AGPL-код не переносился.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Статическая проверка workspace прошла. |
| `for n in $(seq 43 50); do python3 "scripts/validate-iteration-$n.py"; done` | passed | Все актуальные контракты итераций 43–50 прошли. |
| `python3 -m py_compile scripts/*.py` | passed | Все Python validators компилируются. |
| Python `tomllib` для всех `Cargo.toml`, `rust-toolchain.toml`, `.cargo/config.toml` | passed | Успешно разобрано 26 TOML-файлов. |
| Лексическая проверка скобок изменённых Rust-файлов | passed | Незакрытых строк/комментариев/скобок не найдено; это не замена компилятору. |
| `cargo fmt --all -- --check` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | failed | `bash: cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | failed | `bash: cargo: command not found`, exit 127. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | failed | `bash: cargo: command not found`, exit 127. |
| Проверка `MANIFEST.sha256` | passed | Проверены SHA-256 для 334 файлов репозитория; сам manifest по принятому формату не хеширует себя. |
| Проверка ZIP | not-run in repository copy | Package-level проверка выполняется после фиксации этого файла; итог указан во внешнем отчёте артефакта. |

## Как собрать / запустить / проверить вручную

На macOS из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
for n in $(seq 43 50); do
  python3 "scripts/validate-iteration-$n.py"
done
```

Ручная performance-проверка:

```bash
RUST_LOG=nexus_ui::pane=info,nexus_terminal::projection=info cargo run -p nexus-app
```

1. Открыть тот же длинный transcript (~1 500 virtual items), полностью пролистать его один раз, затем интенсивно листать туда-обратно.
2. После прогрева проверить: `viewport_cache_preparations` должен стать нулевым или близким к нулю; `viewport_cache_hits` продолжает расти; `viewport_cache_items` может быть больше `materialized_items`, но не больше resident limit для стабильной модели.
3. Сравнить CPU с iteration 49 при одинаковом размере окна, содержимом и жесте прокрутки. Записать вместе CPU, `render_samples`, preparations и evictions.
4. Проверить transcript больше 4 096 items: cache остаётся ограниченным, evictions растут, строки не исчезают и не меняют порядок.
5. Повторить Loguru пример: время ярче зелёное, source/path приглушённо-зелёный, сообщение bright cyan.
6. Проверить обычную ветку, detached HEAD и не-Git каталог. В последних двух случаях Git badges отсутствуют.
7. В чистой ветке проверить `±0`; после изменения одного файла проверить сегментированный `1 • +1 -1`.
8. Ввести `FOO=bar printf '%s\n' "$FOO" && git status # note` и убедиться, что Bash/Zsh token colors различимы.
9. Повторить path completion/invalid path: диагностика остаётся, summary badge отсутствует.
10. Smoke test: selection, search, ANSI background/inverse, SSH, alternate screen и legacy fallback.

## Известные ограничения

- Rust compiler, formatter, Clippy и tests не запускались из-за отсутствия `cargo` в среде. Статические validators не доказывают компилируемость.
- GPUI/macOS runtime и Activity Monitor недоступны, поэтому заявлять конкретное снижение scrolling CPU до уровня Warp нельзя до целевого замера.
- Первое полное прохождение ранее не посещённых строк закономерно заполняет resident cache; улучшение направлено на повторную и обратную прокрутку.
- Истории больше 4 096 prepared items будут вытеснять старые строки и повторно готовить их при достаточно далёком возврате.
- Numstat не включает строки untracked-файлов, пока они не добавлены в index.
- Цветовое совпадение с Warp оценивается по предоставленным скриншотам и требует визуальной проверки на том же дисплее/профиле.

## Что важно для следующей итерации

- Сначала выполнить полный Rust gate на целевой macOS-машине и устранить любые compile/clippy/test ошибки до дальнейшей оптимизации.
- Снять новый лог iteration 50 с preparations/evictions и отдельно зафиксировать CPU idle, односторонней прокрутки и повторной прокрутки туда-обратно.
- Если preparations после прогрева равны нулю, но CPU всё ещё существенно выше Warp, следующий profiler focus должен быть на GPUI text shaping/layout/paint одного `StyledText` на строку, а не на model cache или PTY snapshot cadence.
- Если нагрузка остаётся высокой, снять Instruments Time Profiler/Core Animation trace: различить shaping, list layout, display-list construction и compositor work.
- Не снижать FPS, snapshot cadence или retention как способ скрыть оставшийся paint cost.
