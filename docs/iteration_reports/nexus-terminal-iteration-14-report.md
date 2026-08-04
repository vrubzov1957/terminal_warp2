# nexus-terminal — отчёт по итерации 14

**Статус: PARTIAL**

Основным срезом для итерации принят `archive_v13.zip`. Скриншоты `current-20(1).png` и `current-21(1).png` использованы как визуальные материалы для воспроизведения дефектов. Базовое ТЗ определяло контракт терминального ядра и блочной проекции; продуктовая карта использована только для соблюдения границ этапов. Реализация последующих этапов roadmap в этой итерации не заявляется.

Кандидат подготовлен в `/workspace/projects/nexus-terminal/work/iteration-14`. В постоянный путь `current` он не продвинут: обязательные Rust- и macOS-проверки в доступной среде выполнить невозможно.

## Что сделано

### 1. Непрерывное выделение и копирование текста блоков

- Блочное выделение по идентификаторам заменено единым логическим transcript-range с UTF-8 byte offsets.
- Один drag мышью сохраняет anchor/focus при переходе из команды или вывода одного блока в другой без отпускания кнопки.
- Для обычных завершённых блоков подсвечивается точный выбранный фрагмент строки, а не только целые карточки.
- `Ctrl+A` и `Cmd+A` выбирают полный текст терминальной ленты во всех доступных блоках, включая старые виртуализированные блоки.
- `Ctrl+C`, `Cmd+C` и пункт контекстного меню копируют точный выбранный диапазон команд и вывода в порядке timeline.
- При активном draft без terminal-selection штатное копирование поля ввода не перехватывается.
- Добавлено преобразование координаты указателя в текстовый offset с учётом UTF-8, широких Unicode-символов и табуляции.
- Выделение сохраняет корректные границы при collapsed-блоках и не зависит от materialization только текущего viewport.

### 2. Устранение пустой фазы при открытии локальной вкладки

- Лёгкий native composer остаётся видимым, пока PTY подключается и shell integration подтверждает prompt.
- Временные startup-состояния `ClassicTerminalFallback`/`InlinePassthrough` не заменяют composer пустой terminal-surface в пределах ограниченного bootstrap window.
- Подтверждённый alternate screen остаётся авторитетным и не маскируется native composer.
- Startup output не показывается до стабильного состояния, что убирает промежуточное мигание служебного terminal-блока.
- Через шесть секунд выполняется generation-safe запрос нового snapshot: shell без integration получает реальный classic fallback вместо бесконечного ожидания.
- Нажатие Enter до готовности prompt не отправляет команду в PTY; draft сохраняется и пользователь получает статус ожидания.

### 3. Переработка вкладок

- В заголовке вкладки оставлено только имя текущей директории; Git branch удалён.
- Вкладки получают одинаковую вычисляемую ширину и пропорционально сужаются до минимального размера.
- При переполнении минимальной суммарной ширины tab strip становится горизонтально прокручиваемым трекпадом или колесом мыши.
- При создании, переключении и перемещении вкладки активный tab автоматически прокручивается в видимую область.
- Короткий заголовок центрируется по горизонтали и вертикали.
- Длинный заголовок сохраняет правый хвост, ограничивается 32 символами, выравнивается вправо и уходит под градиентные маски краёв.
- Remote/status/running/draft/unread/close-индикаторы размещены поверх текста и не участвуют в расчёте ширины заголовка.
- Secondary-click по вкладке открывает меню рядом с указателем.
- Добавлены пункты `Close` и hover-подменю `Color`.
- Добавлены цвета `Standard`, `Ocean`, `Teal`, `Violet`, `Rose`, `Amber`, `Moss` со swatch-индикаторами; выбор сразу закрывает меню.
- Цвет сохраняется при duplicate/reopen внутри текущего процесса.

### 4. Регрессионные проверки в исходниках

Добавлены unit-тесты для:

- ожидания локального native prompt и таймаутного перехода в fallback;
- немедленной готовности remote pane;
- преобразования координаты колонки для wide Unicode и tab;
- приведения устаревших offsets к UTF-8 boundaries;
- точного cross-block диапазона и membership выбранных блоков;
- ограничения и сохранения правого хвоста длинного имени вкладки.

## Изменённые и новые файлы

- `crates/nexus-ui/Cargo.toml` → подключён уже закреплённый на уровне workspace `unicode-width` для безопасного расчёта terminal columns.
- `crates/nexus-ui/src/pane.rs` → новая transcript-selection model, точный render/copy, pointer hit mapping, bootstrap state gating, отложенный fallback snapshot и тесты.
- `crates/nexus-ui/src/workspace.rs` → adaptive/scrollable tab strip, directory-only titles, edge fades, context menu, tab colors и тест имени вкладки.
- `CHANGELOG.md` → добавлена запись `0.3.14`.
- `docs/IMPLEMENTATION_STATUS.md` → зафиксирован фактический scope и release gates итерации.
- `docs/ITERATION_14_TRANSCRIPT_TABS_BOOTSTRAP_2026-07-31.md` → описание решений, manual acceptance matrix и ограничения.
- `MANIFEST.sha256` → пересчитан для полного состояния репозитория.

## Архитектурные решения, важные для следующих итераций

1. Выделение принадлежит pane и адресует единый логический transcript, а не набор независимых selectable widgets. Это обеспечивает один clipboard contract для materialized и virtualized блоков.
2. Terminal core и `gpui-terminal` не изменялись: transcript остаётся presentation projection существующих `BlockRecord`.
3. Composer во время локального bootstrap является provisional UI, но submit запрещён до стабильного состояния. Это устраняет blank frame без ранней записи в shell.
4. Шестисекундный bootstrap grace ограничен и завершается запросом snapshot, поэтому отсутствие shell integration не превращается в зависание native mode.
5. Цвет вкладки хранится в runtime-модели `Tab`. Персистентная схема намеренно не расширялась без отдельного решения о workspace/session persistence.
6. Поздние roadmap-этапы не использованы для маскировки foundation-дефектов; изменения ограничены pane/workspace UI и базовым terminal UX.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | TOML/plist, локальные зависимости, обязательные assets, Rust delimiter/source sanity, Bash syntax и executable bits прошли; 398 файлов |
| `python3 -m compileall -q scripts` | passed | Python scripts компилируются; созданный `__pycache__` удалён из результата |
| `bash -n assets/shell-integration/nexus-bash-integration.bash scripts/*.sh` | passed | Bash syntax ошибок не обнаружено |
| `git diff --check` | passed | whitespace errors не обнаружены |
| `sha256sum -c MANIFEST.sha256` | passed | проверены 169 упаковываемых файлов |
| `cargo fmt --all -- --check` | failed | `cargo: command not found`, exit 127; форматирование не выполнялось |
| `cargo check --workspace --all-targets` | failed | `cargo: command not found`, exit 127; компиляция не выполнялась |
| `cargo clippy --workspace --all-targets -- -D warnings` | failed | `cargo: command not found`, exit 127; lint не выполнялся |
| `cargo test --workspace --all-features` | failed | `cargo: command not found`, exit 127; Rust-тесты не выполнялись |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | failed | `zsh: command not found`, exit 127 |
| `shellcheck assets/shell-integration/nexus-zsh-integration.zsh assets/shell-integration/nexus-bash-integration.bash scripts/*.sh` | failed | `shellcheck: command not found`, exit 127 |
| Живой запуск GPUI на macOS | not-run | среда Linux без AppKit/window server |
| PTY/TUI compatibility matrix и Instruments | not-run | требуется release build на macOS |

Попытка получить Rust toolchain через rustup ранее завершилась сетевой/DNS-ошибкой при обращении к `sh.rustup.rs`; непроверенное состояние не продвинуто в `current`.

## Как собрать и запустить

На macOS из корня распакованного репозитория:

```bash
xcode-select --install
rustup toolchain install 1.90.0 --profile minimal --component rustfmt,clippy
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-features
python3 scripts/static-validate.py
just dev
```

Полный репозиторный QA-проход после установки `zsh` и `shellcheck`:

```bash
./scripts/check.sh
shellcheck assets/shell-integration/nexus-zsh-integration.zsh \
  assets/shell-integration/nexus-bash-integration.bash scripts/*.sh
```

## Как проверить вручную

1. Открыть не менее восьми локальных вкладок в узком окне. Проверить одинаковое сужение, минимальную ширину, horizontal wheel/trackpad scroll и автоматическое появление активной вкладки при keyboard navigation.
2. Проверить directory-only title, вертикальное/горизонтальное центрирование коротких имён и сохранение правого хвоста длинных имён под edge fade.
3. Нажать правой кнопкой на вкладку. Проверить `Close`, hover `Color`, все swatches и возврат к `Standard`.
4. Многократно открыть новую локальную вкладку. Composer должен оставаться видимым; пустая область не должна заменять его; startup terminal card не должен мигать.
5. Ввести draft до готовности shell и нажать Enter. Draft должен сохраниться без записи в PTY.
6. Создать несколько завершённых блоков. Начать выделение внутри команды/вывода первого, не отпускать кнопку и перейти во второй/третий. Сверить точную подсветку и clipboard.
7. Проверить `Cmd+A`/`Cmd+C`, `Ctrl+A`/`Ctrl+C` и `Copy selected text` в правом меню.
8. Повторить тест с collapsed, virtualized и Unicode-containing блоками.
9. Выполнить compatibility smoke: `vim`, `nvim`, `less`, `htop`/`btop`, `sudo`, Python/Node REPL, `ssh`, `tmux`, resize, `Ctrl+C` и выход из alternate screen.

## Известные ограничения

- Rust-код не был отформатирован или скомпилирован в этой среде; API/type ошибки исключить нельзя.
- Точное визуальное span-selection реализовано для обычных завершённых transcript blocks. Running/styled blocks и alternate-screen приложения сохраняют terminal-core selection semantics.
- Pointer hit testing использует terminal-cell metrics; на macOS необходимо проверить каждый поддерживаемый font/size/line-height и при необходимости перейти на shaped-text hit testing GPUI.
- Автопрокрутка timeline при drag у верхнего/нижнего края viewport пока не реализована.
- Цвет вкладки не сохраняется после перезапуска приложения.
- Ширины и menu geometry должны пройти live-проверку на маленьком окне, fullscreen и Retina scale factors.
- Последующие этапы SSH Manager, Infra-as-Files и Project Workspace не считаются завершёнными этой итерацией.

## Что важно для следующей итерации

1. Сначала выполнить обязательные `fmt/check/clippy/test` на Rust 1.90.0 и устранить все ошибки до функциональных расширений.
2. Провести live GPUI test именно на macOS по двум приложенным сценариям и записать screen capture startup lifecycle.
3. Проверить shaped glyph alignment selection на нескольких monospace fonts и wide/combining Unicode.
4. Добавить edge autoscroll для длинного cross-block drag после подтверждения базового hit mapping.
5. Решить, должна ли tab color входить в session/workspace persistence; не добавлять ad-hoc файл только ради этой настройки.
6. Повторить TUI/PTY matrix, потому что видимый composer во время startup не должен влиять на verified alternate-screen capture.
7. Только после прохождения этих gates продвигать candidate в `/workspace/projects/nexus-terminal/current`.
