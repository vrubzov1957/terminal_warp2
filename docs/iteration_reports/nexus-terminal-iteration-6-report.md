# Nexus Terminal — отчёт по итерации 6

## Статус: PARTIAL

Кандидат репозитория подготовлен на основе основного архива `nexus-terminal-iteration-5-result.zip`. Целевые исправления ввода, истории, `Ctrl+R`, Git-контекста и работы мышью реализованы на уровне исходного кода и прошли доступные статические проверки. Полная нативная проверка Rust/GPUI и запуск на macOS не выполнены: в рабочем контейнере отсутствуют `cargo`, `rustc`, `rustfmt`, `just`, `zsh` и среда macOS. Из-за этого кандидат не повышен до постоянного `current`.

Широкий объём третьего этапа ТЗ — полноценный SSH Manager 1.0, SFTP/Smart Transfer, forwarding и reconnect — в этой итерации не заявляется завершённым. Сохранена и доработана существующая основа проекта без попытки подменить оставшиеся этапы поверхностными заглушками.

## Источники итерации

| Материал | Роль |
|---|---|
| `nexus-terminal-iteration-5-result.zip` | Основной архив и источник истины для кода итерации 6 |
| `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` | Базовые архитектурные инварианты терминала и native input |
| `TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1(2).md` | Требования к истории, completion, ghost text, overlays и Git-контексту |
| `TZ_Addendum_SSH_Manager_SmartSCP(1).md` | Исторический SSH-черновик; использован только как дополнительный контекст |
| `TZ_ADR_Nexus_Terminal_SSH_Manager_Smart_Transfer_v1(1).md` | Приоритетный документ этапа SSH Manager/Smart Transfer |
| `Nexus_Terminal_Product_Roadmap_5_TZ_Implementation_Guide_v1.md` | Продуктовая граница этапов и порядок реализации |
| `current-10.png`, `current-11.png` | Текущее проблемное состояние UI |
| `warp-screen-1.png` | Визуальный ориентир плотности и компоновки |

Все пять сопровождающих Markdown-документов побайтно совпадают с соответствующими копиями в `docs/specs/` основного архива. Они не были смешаны с альтернативным кодовым срезом.

## Что сделано

### Поле ввода и многострочный режим

- Начальная высота composer уменьшена до одной строки и приведена к более плотной компоновке.
- Высота composer теперь вычисляется из фактического числа строк и приблизительного soft-wrap, растёт до шести строк и далее оставляет прокрутку внутри редактора.
- Высота overlay рассчитывается от той же метрики composer, поэтому поиск и меню не должны перекрываться с увеличенным полем ввода.
- Добавлен явный `Shift+Enter` для secondary-enter в контексте native composer. Secondary-enter добавляет перевод строки, а обычный `Enter` остаётся действием выполнения команды.
- Подсказки в footer уточняют управление многострочным вводом и принятие suggestion.

### `Ctrl+R` и overlay

- `Escape` теперь перехватывается как в общем контексте overlay, так и внутри активного поля поиска, после чего исходный draft восстанавливается.
- Удалено локальное автоочищение query по `Escape`, которое обходило контроллер pane и мешало корректному восстановлению draft.
- History overlay ограничен четырьмя строками по 52 px; completion/file overlay — пятью строками по 42 px.
- Viewport строится через `PickerState::visible_window`, поэтому крайний нижний выбранный элемент остаётся внутри видимой области.
- Добавлен unit-тест сценария, где выделение доходит до последней строки короткого viewport.

### История в composer

- Стрелки `Up/Down` в однострочном native composer переходят по предыдущим и следующим командам.
- Сначала используется история текущего pane, затем bounded hot cache общей локальной истории.
- Команды дедуплицируются; пустые и многострочные записи исключаются из обычной навигации, чтобы стрелки не конфликтовали с перемещением по многострочному draft.
- При возврате ниже самой новой записи восстанавливается draft, который был введён до начала навигации.
- `Ctrl+C` и `Ctrl+Z` сбрасывают draft и состояние навигации по истории.

### Ghost suggestions и принятие completion

- Для актуального однострочного suggestion добавлен бледный inline suffix справа от введённого текста.
- `Tab` принимает актуальное suggestion либо открывает completion.
- `Right` принимает suggestion целиком только при курсоре в конце буфера; иначе выполняет обычное перемещение курсора вправо.
- `Alt+Right` принимает следующее слово suggestion; при отсутствии suggestion выполняет обычное перемещение к следующему слову.
- Suggestion скрывается при overlay, многострочном вводе и состояниях, где позиционирование нельзя считать надёжным.

### Мышь, выделение и контекстное меню блока

- Secondary click перехватывается на capture-фазе до selectable `TextView`, поэтому правая кнопка больше не должна запускать или расширять выделение текста.
- Блок, для которого открыто меню, получает focus/highlight.
- Контекстное меню, открытое правой кнопкой, получает координату указателя и появляется рядом с ним; меню кнопки `⋮` сохраняет прежнее отдельное позиционирование.
- Обычный selectable output оставлен нативному `TextView`; отдельный клик по header только фокусирует блок.

### Git-контекст

- Добавлен явный стартовый CWD через `NEXUS_INITIAL_CWD`.
- `scripts/dev-macos.sh` устанавливает его в корень репозитория перед сборкой и запуском `.app`.
- `ShellProfile` использует порядок: `initial_cwd` из конфигурации → `NEXUS_INITIAL_CWD` → текущая директория процесса → `/`.
- Это устраняет типичный случай, когда запущенный bundle наследует постороннюю директорию и Git-сервис корректно сообщает `no .git`, хотя пользователь запускал `just dev` из репозитория.

### Документация и сопровождаемость

- Добавлена техническая запись итерации 6 с границами решения и ручной матрицей проверки.
- Обновлены changelog, implementation status, build/validation note и validation report.
- Перегенерирован SHA-256 manifest полного дерева.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/actions.rs` | Новые bindings для `Right`, `Escape` в overlay и явного `Shift+Enter` |
| `crates/nexus-ui/src/pane.rs` | Динамический composer, inline ghost, история `Up/Down`, корректный viewport overlay, pointer-anchored block menu и блокировка right-click selection |
| `crates/nexus-picker/src/lib.rs` | Тест видимости крайнего выбранного элемента при прокрутке picker |
| `crates/nexus-session/src/profile.rs` | Поддержка `NEXUS_INITIAL_CWD` при создании локального shell profile |
| `scripts/dev-macos.sh` | Передача корня репозитория как начального CWD при `just dev` |
| `docs/ITERATION_6_INPUT_HISTORY_MOUSE_GIT_2026-07-30.md` | Новая запись решений и ручной приёмки итерации |
| `docs/IMPLEMENTATION_STATUS.md` | Обновлён фактический статус ergonomics/UI |
| `docs/VALIDATION_REPORT.md` | Зафиксированы выполненные и недоступные проверки итерации 6 |
| `BUILD_AND_VALIDATION_NOTE.md` | Добавлено ограничение окружения и порядок проверки кандидата |
| `CHANGELOG.md` | Описаны пользовательские изменения итерации 6 |
| `MANIFEST.sha256` | Перегенерирован manifest полного состояния репозитория |

## Архитектурные решения, важные для следующих итераций

1. `NativeInputEditor` остаётся единственным владельцем draft. History, suggestions и overlays изменяют его только через существующий pane/controller path.
2. `Shift+Enter` реализован как secondary action компонента ввода, а не как ручное редактирование строки в pane. Это сохраняет IME, undo/redo и grapheme-aware поведение редактора.
3. Обычная history navigation не делает SQLite или shell I/O на key event. Используются уже материализованные blocks и bounded hot cache.
4. Overlay не получает отдельную scroll-модель, расходящуюся с picker selection. Видимый диапазон вычисляет сам `PickerState`.
5. Right-click menu отделён от selectable output на capture-фазе. Текстовый renderer не заменён собственной логикой выделения.
6. Git detection не маскируется эвристикой. Исправлена директория запуска session, после чего существующий background Git service работает в правильном контексте.
7. SSH-этап остаётся отдельным доменом. В этой итерации не добавлялись новые transport зависимости и не расширялся SSH scope поверх нестабильной ergonomics-базы.

## Проверки

| Команда | Результат | Причина/детали |
|---|---|---|
| `TERM=xterm python3 scripts/static-validate.py` | passed | Проверено 163 файла; локальные зависимости, TOML/plist, assets, Rust lexical structure и unfinished macros |
| `bash -n scripts/*.sh` | passed | Ошибок синтаксиса Bash нет |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration синтаксически корректна |
| Компиляция Python-исходников через `compile(...)` | passed | Проверены 2 Python-файла без создания `__pycache__` |
| Парсинг всех `*.toml` и `*.plist` | passed | TOML и macOS plist читаются штатными парсерами Python |
| Проверка whitespace изменённых исходников | passed | В 10 изменённых текстовых файлах нет trailing whitespace |
| `sha256sum -c MANIFEST.sha256` | passed | Все 162 записи manifest подтверждены |
| `cargo fmt --all -- --check` | not-run | Попытка завершилась exit 127: `cargo: command not found` |
| `cargo check --workspace --all-features` | not-run | Попытка завершилась exit 127: `cargo: command not found` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Попытка завершилась exit 127: `cargo: command not found` |
| `cargo test --workspace --all-features` | not-run | Попытка завершилась exit 127: `cargo: command not found` |
| `just qa` | not-run | Попытка завершилась exit 127: `just: command not found` |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | Попытка завершилась exit 127: `zsh: command not found` |
| Rust bootstrap через `curl https://sh.rustup.rs` | failed | DNS: `Could not resolve host: sh.rustup.rs` |
| GPUI/macOS запуск и ручная UI-проверка | not-run | Контейнер Linux, macOS runtime отсутствует |

ZIP integrity проверена после упаковки отдельной командой `unzip -t`.

## Как собрать и запустить

На Apple Silicon macOS из корня распакованного репозитория:

```bash
./scripts/bootstrap-macos.sh
./scripts/check.sh
just dev
```

Эквивалентные проверки вручную:

```bash
python3 scripts/static-validate.py
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Release build:

```bash
cargo build -p nexus-app --release
```

## Как проверить вручную

1. Запустить `just dev` из реального Git clone. В composer должны появиться ветка и dirty counters; изменить файл и дождаться обновления статуса.
2. Проверить однострочный composer, затем ввести 2–6 строк через `Shift+Enter`. Поле должно расти; после шестой визуальной строки — прокручиваться внутри, не выталкивая timeline.
3. Проверить обычный `Enter`: весь буфер выполняется как одна команда.
4. Открыть `Ctrl+R`, пройти `Down` до последнего результата и убедиться, что highlight всегда видим. Нажать `Escape` и проверить точное восстановление draft.
5. В пустом overlay проверить `Escape`, затем `Ctrl+C`/`Ctrl+Z` с открытым overlay и без него.
6. В composer нажимать `Up/Down`: пройти старые команды, вернуться вниз и проверить восстановление первоначального draft.
7. Набрать prefix команды из истории. Проверить бледный suffix и принятие через `Tab`, `Right`, а одного слова — через `Alt+Right`. В середине строки `Right` должен только двигать курсор.
8. Выполнить команду с несколькими строками output. Простое нажатие левой кнопкой не должно создавать заметное выделение; drag должен выделять текст.
9. Нажать правой кнопкой по output. Выделение не должно стартовать, блок должен подсветиться, меню — открыться рядом с указателем.
10. Открыть то же меню кнопкой `⋮` и проверить независимое позиционирование.
11. Проверить меню у правого и нижнего края окна, resize и fullscreen. При необходимости следующей итерацией добавить edge-clamping по фактическим bounds GPUI.

## Известные ограничения

- Rust-код не прошёл компиляцию, rustfmt, clippy и unit tests в текущем окружении. Статические проверки не заменяют эти этапы.
- Нельзя подтвердить реальную работу GPUI key contexts, IME, soft-wrap, scroll и pointer coordinates без запуска на macOS.
- Inline ghost позиционируется приближённо по monospace-метрике. Для Unicode, лигатур, горизонтального scroll и сложного shaping потребуется caret-anchored API компонента ввода.
- Pointer menu получает координату mouse event; корректность у краёв и при смещённом pane должна быть подтверждена runtime-тестом. Edge-clamping не заявляется завершённым.
- Исходный ZIP не содержит `.git`; Git-контекст можно проверить только после распаковки в реальный clone либо `git init`.
- Completion остаётся полезным native provider layer, но не является полной эмуляцией Oh My Zsh/ZLE plugins.
- Полный SSH Manager 1.0 не завершён. В частности, остаются Quick Connect, полный folders/tags/favorites CRUD, отдельные unknown/changed host-key dialogs, drag-and-drop upload, завершённый transfer queue/retry/resume UX, forwarding UI, reconnect/sleep-wake и Enhanced Remote.
- `current` в постоянной ФС не обновлён, поскольку обязательные нативные проверки не были выполнены.

## Что важно для следующей итерации

1. Сначала выполнить `fmt`, `check`, `clippy` и `test` на macOS с Rust 1.90; исправить любые API/formatting расхождения без расширения scope.
2. Пройти ручную матрицу composer/overlay/mouse/Git на `current-10/current-11` сценариях и снять новые скриншоты.
3. Проверить фактическую систему координат `MouseDownEvent.position` относительно pane; при необходимости добавить перевод в local bounds и edge-clamping меню.
4. Заменить приблизительное позиционирование ghost на caret/layout anchor, если API GPUI Component позволяет это без форка.
5. После стабилизации Gate B продолжить Stage 3 по приоритетному SSH ADR: broker/host trust/auth lifecycle прежде SFTP и transfer UI.
