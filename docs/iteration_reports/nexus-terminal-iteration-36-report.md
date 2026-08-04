# nexus-terminal — iteration 36 report

## Статус: PARTIAL

Кандидат итерации 36 подготовлен на базе результата итерации 35. Исходное состояние `/workspace/projects/nexus-terminal/current` не заменялось: в рабочей среде отсутствует Rust toolchain и macOS/GPUI runtime, поэтому обязательные нативные проверки выполнить невозможно.

## Что сделано

### 1. Внутренние slash-команды

- Добавлен отдельный тип picker-overlay для внутренних команд приложения.
- Ввод первого символа `/` в пустом native prompt открывает список внутренних команд.
- В текущем реестре доступна `/skill`; архитектура допускает добавление следующих терминальных команд без участия shell completion и PATH-каталога.
- Выбор `/skill` вставляет `/skill ` в composer и открывает список установленных Skills/Mini-Apps.
- Внутренние команды исключены из проверки shell executable/binary availability.
- Абсолютные пути вида `/usr/bin/env` не ошибочно классифицируются как внутренние команды.
- Неизвестная внутренняя команда не передаётся в PTY и получает локальную диагностическую ошибку.

### 2. Mini-App runtime и вывод

- Исправлена причина `host-call budget exceeded` у Workspace Inventory: перехваченный Lua `print` больше не расходует лимит привилегированных Host API calls.
- `print` остаётся ограничен лимитом выходных байтов, а `max_host_calls` применяется к filesystem/process/network/context/UI переходам.
- Добавлен regression test: 40 строк `print` при `max_host_calls = 1` завершаются без исчерпания host-call budget.
- Многострочная runtime-ошибка больше не попадает в компактную подпись prompt; полный текст остаётся в Mini-App panel.
- Настройка результата переименована в `Mini-app completion blocks` и уточнено её действие для `/skill`.
- В footer каждого Mini-App panel показывается текущее состояние `Completion block: On/Off` и путь к настройке.
- При включённой настройке существующий bounded synthetic-block pipeline может добавлять stdout, headings, warnings, Markdown и logs после успешного завершения Mini-App.

### 3. Git Review — двухколоночный режим

- Добавлен переключатель `Unified / Split` в toolbar Git Review.
- Split mapper строит пары `left/right` из тех же `GitFileDiff`/hunk данных, не меняя Git service.
- Context/meta строки отображаются в обеих колонках.
- Удаления располагаются слева, добавления справа; отсутствующая сторона получает пустую ячейку для сохранения вертикального соответствия.
- Существующие changed spans отображаются внутри обеих колонок.
- Для MVP soft-wrap отключён: строки имеют фиксированную высоту, длинный текст доступен через горизонтальную прокрутку.
- Добавлено скрытие/восстановление списка файлов без потери выбранного файла и режима diff.
- Добавлен unit test для преобразования unified change block в split row.

### 4. Workspace Search / Quick Open — полноэкранный Search Review

- Enter на результате `Cmd+Shift+F` или `Cmd+P` открывает полноэкранный review surface вместо немедленного сброса picker.
- Сохраняются исходный `OverlayModel`, точный ranked-порядок, query, root и выбранный индекс.
- Escape возвращает в исходную модалку на текущий индекс, достигнутый во viewer.
- Слева отображаются результаты в том же порядке, что и в исходном picker; Up/Down меняют текущий результат.
- Список результатов можно скрыть и восстановить по той же UX-модели, что Git Review.
- Справа для text matches строятся bounded hunks с тремя строками контекста до и после совпадения.
- Совпавшая строка и точный byte range подсвечиваются синим.
- Preview готовится в background worker; проверяются workspace-root containment, regular-file status, configured size limit, binary NUL и UTF-8.
- Path/name matches и директории явно обозначаются и не получают искусственные content hunks.
- Добавлены действия `Open file/Open folder` и `Reveal folder` через существующий OpenTarget layer.
- Добавлен regression test для объединения ±3 строк контекста и точного range highlight.

### 5. Стабилизация существующего timeline UX

- Сохранён один scroll owner для block timeline.
- Короткая история продолжает использовать сжимающийся flex spacer перед блоками, чтобы блоки оставались привязаны к composer снизу.

## Изменённые и новые файлы

- `crates/nexus-picker/src/lib.rs` → новый `OverlayKind::Commands` для внутренних slash-команд.
- `crates/nexus-skills/src/runtime.rs` → корректный учёт `print` через output budget и regression test.
- `crates/nexus-ui/src/pane.rs` → slash-command picker/routing, compact Mini-App diagnostics, Git split layout, collapsible file list, Search Review state/worker/UI/tests, сохранение нижней привязки timeline.
- `crates/nexus-ui/src/workspace.rs` → понятная настройка `Mini-app completion blocks`.
- `assets/skills/workspace-inventory/README.md` → актуальный путь запуска через `/` → `/skill`.
- `docs/SKILLS_MINI_APPS_QUICKSTART.md` → slash-command flow и расположение completion-block setting.
- `docs/ITERATION_36_INTERNAL_COMMANDS_GIT_SPLIT_SEARCH_REVIEW_2026-08-02.md` → архитектура и manual acceptance итерации.
- `scripts/validate-iteration-36.py` → dependency-free source contracts итерации.
- `assets/mascot/nexus-mascot.toml` → восстановлен установленный animation hold contract для прохождения общего validator.
- `CHANGELOG.md` → запись версии 0.3.36.
- `BUILD_AND_VALIDATION_NOTE.md` → ограничения и команды проверки итерации.
- `MANIFEST.sha256` → пересобран после окончательной упаковки.

## Архитектурные решения, важные для следующих итераций

1. `/` является bounded application-command grammar, а не общей заменой абсолютных shell paths.
2. Внутренние команды идут через собственный registry/picker/dispatcher и никогда не зависят от PATH/executable catalog.
3. Lua `print` — output operation, не privilege transition; его безопасность определяется output-byte quota.
4. Git Review и Search Review разделяют UX-конвенции, но не искусственную универсальную domain model.
5. Split Git diff является чистой presentation projection поверх существующих hunk data.
6. Split mode намеренно no-wrap до появления измеряемой необходимости в synchronized variable-height rows.
7. Search Review хранит оригинальную picker model, поэтому возврат не запускает новый search и не теряет индекс.
8. Search preview является bounded derived view; filesystem остаётся source of truth.
9. Mini-App completion block остаётся пользовательской opt-in projection и не становится процессным/PTY state.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Общий dependency-free validator: 263 файла. |
| `python3 scripts/validate-iteration-33.py` | passed | Skills manifest/runtime contracts. |
| `python3 scripts/validate-iteration-34.py` | passed | Skills discovery/dev/package-manager scaffold contracts. |
| `python3 scripts/validate-iteration-35.py` | passed | `/skill` picker, argument schema, mini-GUI, result-block and timeline contracts. |
| `python3 scripts/validate-iteration-36.py` | passed | Internal commands, output budget, Git split and Search Review contracts. |
| Python `compileall` для `scripts/` | passed | Python syntax. |
| TOML parse | passed | 34 TOML-файла. |
| JSON parse | passed | 3 JSON-файла. |
| plist parse | passed | 1 plist-файл. |
| `bash -n` для shell scripts | passed | Все найденные `.sh`/`.bash`. |
| Lexical delimiter scan изменённых Rust-файлов | passed | `pane.rs`, `workspace.rs`, `nexus-picker`, `nexus-skills/runtime.rs`. Это structural smoke check, не замена rustc. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`. |
| macOS GPUI manual test | not-run | Среда Linux, AppKit/macOS fullscreen, OpenTarget и native GPUI недоступны. |
| ZIP integrity + clean extraction + `MANIFEST.sha256` | passed | Выполнено после создания артефакта. |

## Как собрать и запустить

На macOS из корня репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Если Cargo сообщает, что lockfile не соответствует manifest, сначала на машине с доступом к crates.io:

```bash
cargo generate-lockfile
cargo check --workspace --all-targets --all-features
```

После успешного обновления `Cargo.lock` его необходимо сохранить в репозитории и повторить все четыре quality gates.

## Ручная проверка

1. В пустом native prompt ввести `/`: должен открыться список внутренних команд без shell `command not found` decoration.
2. Выбрать `/skill`: в composer остаётся `/skill `, открывается package picker.
3. Ввести `/usr/bin/env`: строка должна остаться обычной shell-командой/путём.
4. Запустить Workspace Inventory в каталоге с более чем 20 объектами: выполнение не должно завершаться `host-call budget exceeded`.
5. Проверить, что полный многострочный output/error находится в Mini-App panel, а не в нижней статусной подписи.
6. В `Settings → General → Mini-app completion blocks` включить/выключить output block и повторно запустить Mini-App.
7. Открыть Git Review, переключить `Unified/Split`, проверить удалённые/добавленные/заменённые строки, horizontal scroll и hide/show списка файлов.
8. Выполнить `Cmd+Shift+F`, выбрать не первый результат, нажать Enter; перейти Up/Down, проверить ±3 context и синюю подсветку, затем Escape и возврат на текущий индекс.
9. Повторить для `Cmd+P`, директории и name/path match; проверить Open/Reveal.
10. Проверить короткую и длинную историю блоков после resize: короткая история остаётся у composer снизу, длинная нормально прокручивается.

## Известные ограничения

- Кандидат не скомпилирован в этой среде; source validators не доказывают Rust type correctness.
- `Cargo.lock` из предыдущего среза всё ещё может не содержать полный `mlua`/Luau dependency graph; требуется штатная регенерация Cargo.
- Search Review показывает только regular UTF-8 text files в configured size limit; binary и non-UTF-8 содержимое получает diagnostic card.
- Split Git Review не поддерживает soft-wrap; это осознанный MVP-компромисс для синхронной высоты строк.
- Search Review хранит максимум materialized picker results, ограниченный существующим picker cap.
- Search preview читает текущий файл во время выбора; если файл изменился после поиска, viewer показывает актуальное содержимое, а устаревший range может быть пропущен с fallback exact-query search.
- Agent Skills по-прежнему требуют отдельного Agent Runtime adapter; Luau Mini-App runtime их не исполняет.
- Trusted-local Luau и разрешённые внешние binaries не являются kernel-enforced public-untrusted sandbox.

## Что важно для следующей итерации

1. Сначала получить полный `cargo fmt/check/clippy/test` log на целевом Mac и исправить все type/API/warning issues до расширения UX.
2. Приложить реальные скриншоты Unified/Split и Search Review на файлах с длинными строками и несколькими hunks.
3. Проверить сохранение/восстановление search index при streaming search и большой выдаче.
4. После стабилизации вынести общие review-surface controls/layout helpers без объединения Git/Search domain models.
5. Отдельно решить persistence preference для Git layout/sidebar и Search sidebar только после подтверждения UX.
