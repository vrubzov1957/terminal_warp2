# Nexus Terminal — отчёт по итерации 7

**Проект:** `nexus-terminal`  
**Итерация:** 7  
**Основной источник:** `nexus-terminal-iteration-6-result.zip`  
**Дополнительные материалы:** `current-12.png`, `current-13.png`; базовое ТЗ, дополнение по эргономике, SSH Manager/Smart Transfer и продуктовая карта  
**Статус:** **PARTIAL**

## 1. Итог

Выполнена очередная корректирующая итерация интерфейса и prompt-state-machine. Основной объём изменений относится к нативному полю ввода, Ctrl+R, обычной истории Up/Down, ghost/completion routing, Git-контексту, меню блоков, системному окну macOS и загрузке zsh-конфигурации.

Статус остаётся `PARTIAL`, потому что в доступной Linux-среде отсутствуют Rust toolchain, `just`, zsh и macOS/GPUI/AppKit runtime. Поэтому нельзя подтвердить компиляцию, Clippy, Rust-тесты, реальную геометрию GPUI, native resize/traffic lights/fullscreen, IME и поведение PTY на целевом Mac. Полный объём SSH Manager 1.0 и последующих ТЗ также не заявляется завершённым.

Постоянный `/workspace/projects/nexus-terminal/current/` не обновлялся: по правилам проекта продвижение разрешено только после успешных нативных проверок.

## 2. Что сделано

### 2.1. Окно macOS

- Начальный размер уменьшен с `1180×720` до `960×600`.
- Минимальный размер уменьшен с `760×480` до `640×420`.
- Сохранены native window flags: окно movable/resizable/minimizable.
- Реальные traffic lights остаются системными: используется transparent native titlebar без нарисованной подмены AppKit-кнопок.
- В fullscreen добавлена отдельная видимая кнопка выхода, вызывающая штатный `toggle_fullscreen()`. Она показывается только в полноэкранном режиме.

### 2.2. Поле ввода и многострочный режим

- Composer переведён с code-editor режима на `AutoGrow` от одной до шести визуальных строк.
- Устранена архитектура, где фон, текст и ghost фактически рассчитывались раздельно.
- Prompt marker, native input, muted suggestion и footer находятся внутри одного ограниченного composer surface.
- После шести строк прокруткой управляет native input widget.
- Plain `Enter` теперь проходит через отдельное действие `SubmitPrompt` и отправляет весь draft.
- `Shift+Enter` остаётся единственным явным способом вставить новую строку.
- Up/Down перехватываются историей только для single-line composer; в многострочном draft они остаются навигацией курсора.

### 2.3. Ghost suggestion, Tab и стрелки

Реализована явная последовательность разрешения действий:

1. Если picker открыт — `Tab`/`Enter` принимает выбранный элемент.
2. Если есть актуальный ghost — `Tab` принимает его целиком.
3. Иначе `Tab` открывает typed completion.
4. `Right` принимает ghost только при курсоре в конце текста; иначе выполняет обычное движение курсора.
5. `Alt+Right` принимает следующее слово ghost; иначе выполняет обычное движение по слову.

Ghost отображается через suffix native input, поэтому использует ту же вертикальную геометрию и clipping, что и текст composer.

### 2.4. Ctrl+R без второго поля ввода

- History overlay больше не использует отдельный видимый query input.
- Фокус остаётся в основном composer.
- Уже набранный draft сразу используется как первоначальный фильтр.
- Любое дальнейшее изменение основного composer обновляет history query.
- Повторный `Ctrl+R`, `Escape`, `Ctrl+C` или `Ctrl+Z` закрывает overlay и восстанавливает draft, существовавший до открытия поиска.
- `Enter`/`Tab` вставляет выбранную историю без выполнения.
- Up/Down picker остаётся циклическим, а materialized visible window удерживает выбранную строку в видимой области.

### 2.5. Обычная история Up/Down

История prompt теперь собирается в ограниченный дедуплицированный список из:

- блоков текущей pane;
- заранее прочитанной `.zsh_history`/Bash history;
- bounded in-memory hot cache Nexus history.

I/O не выполняется непосредственно в обработчике клавиши. Down после самого нового recalled item возвращает исходный draft.

Многострочные записи истории не переписываются в базе, но перед вставкой преобразуются в безопасный однострочный draft: физические переносы и continuation-backslash не разрушают composer.

### 2.6. Git detection

- Добавлен `session_start_cwd`.
- До появления достоверного OSC 7 Git service использует effective CWD из session command/config/`NEXUS_INITIAL_CWD`/process CWD.
- Git state больше не сбрасывается только потому, что shell ещё не передал CWD marker.
- Это исправляет GUI/dev-launch сценарий, когда приложение стартовало не из репозитория.

Ограничение: ZIP не содержит `.git`, поэтому branch/dirty state нужно проверять в реальном clone или после `cd` в настоящий Git working tree.

### 2.7. Исправление zsh bootstrap

Найден дефект в session-wrapper:

- zsh запускался с временным Nexus `ZDOTDIR`;
- wrapper вычислял «пользовательский» `ZDOTDIR` уже из временного значения;
- последующие `.zprofile`/`.zshrc` могли искаться в temporary directory;
- из-за этого могли не загрузиться Oh My Zsh/plugins/aliases/HISTFILE/prompt setup.

Теперь wrapper сначала восстанавливает реальный пользовательский `ZDOTDIR`, затем source-ит user `.zshenv`, сохраняет возможное пользовательское изменение `ZDOTDIR`, загружает Nexus integration и оставляет итоговый user `ZDOTDIR` для следующих startup files.

Добавлен regression test порядка generated wrapper. Это также устраняет один вероятный источник аномалий zsh/history. Конкретную ошибку `zsh: permission denied: /` необходимо повторно проверить на macOS: без runtime-лога нельзя честно утверждать, что её единственная причина доказана.

### 2.8. Контекстное меню блока

- Right-click и three-dot используют одну и ту же menu state-machine.
- Right-click не начинает text selection.
- Меню привязано к pointer position.
- Координаты ограничиваются актуальным `window.viewport_size()`.
- Меню открывается справа от указателя, если хватает места, иначе слева.
- Вертикальная позиция ограничивается так, чтобы scrollable menu оставалось доступным на небольшом экране.
- Меню закрывается по Escape, выбору команды, клику вне меню и фокусировке другого блока.
- Меню рендерится pane-level overlay и не сдвигает block layout/Composer.

### 2.9. Выделение текста блока и ширина header

- Completed block command/output использует selectable native text surface.
- Drag selection и `Cmd+C` работают по терминальному тексту, а не по UI chrome.
- Secondary click перехватывается до начала выделения.
- Header command area получил `flex_1/min_w_0`, а status/menu area — `flex_shrink_0`, чтобы правый индикатор не уезжал влево и текст не переносился при наличии свободной ширины.

### 2.10. Command catalog и path intelligence

- Словарь executable commands уже построен через асинхронный кеш PATH, shell catalog и static completion specs.
- Новый процесс `man`/shell не запускается на каждый keypress.
- Сохранены generation/cancellation и bounded providers.
- Safe path tokenization/stat validation остаётся активным и отображается через context chips.

Exact blue underline в AutoGrow не заявляется готовым: pinned `gpui-component 0.5.1` не рисует diagnostics/highlighter decorations в AutoGrow, а code-editor mode создаёт лишний внутренний scroll padding и возвращает дефект геометрии. Для корректной реализации требуется проверенный upstream upgrade либо небольшой vendored patch с IME/wrap/selection regression tests.

## 3. Изменённые и новые файлы

| Путь | Что изменено и зачем |
|---|---|
| `crates/nexus-app/src/main.rs` | Уменьшены default/min window bounds; сохранены native resize/move/minimize/titlebar параметры. |
| `crates/nexus-session/src/bootstrap.rs` | Исправлено восстановление user `ZDOTDIR`; добавлен regression test generated zsh wrapper. |
| `crates/nexus-ui/src/actions.rs` | Добавлен `SubmitPrompt`; уточнены контекстные bindings Enter/Tab/Up/Down/Ctrl+R/Escape/Ctrl+C/Ctrl+Z. |
| `crates/nexus-ui/src/pane.rs` | AutoGrow composer, history/ghost/completion state-machine, effective CWD, shell-history prefetch, multiline normalization, block selection/header, pointer menu positioning/dismissal. |
| `crates/nexus-ui/src/workspace.rs` | Fullscreen-aware top bar и явный штатный выход из fullscreen. |
| `CHANGELOG.md` | Добавлена запись `0.3.7`. |
| `BUILD_AND_VALIDATION_NOTE.md` | Зафиксирован scope и validation boundary итерации 7. |
| `docs/IMPLEMENTATION_STATUS.md` | Обновлён фактический статус функций и ограничения. |
| `docs/VALIDATION_REPORT.md` | Добавлена матрица проверок итерации 7. |
| `docs/ITERATION_7_WINDOW_COMPOSER_HISTORY_MENU_GIT_2026-07-30.md` | Новый инженерный документ с решениями, ограничениями и manual acceptance. |
| `MANIFEST.sha256` | Перегенерирован после завершения дерева кандидата. |

## 4. Архитектурные решения для следующих итераций

1. **Native editor остаётся единственным владельцем draft.** Ctrl+R, history и completion не получают отдельный command buffer.
2. **Composer geometry принадлежит input widget.** Внешняя pane ограничивает rows/overlay, но не имитирует внутреннюю caret/scroll state.
3. **История на keypress только memory-backed.** Shell/SQLite I/O выполняется заранее или async.
4. **Shell history event сохраняется как есть, editor insertion нормализуется отдельно.** Persistence и UX не смешиваются.
5. **Git использует launch CWD до OSC 7, но OSC 7 остаётся более авторитетным после появления.**
6. **Системные traffic lights не рисуются Nexus.** Custom top bar дополняет, но не подменяет native AppKit window controls.
7. **Context menu является pane overlay, а не child блока.** Это исключает layout shift и clipping composer/block border.
8. **Command dictionary остаётся cache/provider архитектурой.** Никаких `man`/shell invocations на каждое изменение draft.
9. **AutoGrow underline требует dependency-level решения.** Не возвращать code-editor mode только ради подсветки, пока не устранён его дополнительный scroll padding.
10. **zsh wrapper должен сохранять startup semantics.** Temporary bootstrap directories не могут оставаться user `ZDOTDIR` после integration injection.

## 5. Проверки

| Команда/проверка | Результат | Причина/детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 164 файла; source tree, local dependencies, TOML/plist, required assets, Rust lexical scan и unfinished-macro scan прошли. |
| `bash -n scripts/*.sh` | passed | Bash-совместимые scripts синтаксически корректны. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration синтаксически корректна. |
| Python compile from source | passed | 2 Python-файла скомпилированы без создания cache. |
| TOML parse | passed | 17 TOML-файлов успешно разобраны `tomllib`. |
| plist parse | passed | 1 plist успешно разобран `plistlib`. |
| Changed-file whitespace/EOF scan | passed | 10 изменённых/новых текстовых файлов без trailing whitespace и malformed EOF. |
| Iteration-specific source assertions | passed | Проверены window bounds, AutoGrow, SubmitPrompt, main-composer Ctrl+R, effective CWD, menu clamp, fullscreen exit и zsh restoration. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют: `cargo: command not found`. |
| `cargo check --workspace --all-features` | not-run | `cargo`/`rustc` отсутствуют. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain отсутствует. |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует. |
| `just qa` | not-run | `just: command not found`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found`. |
| GPUI/AppKit runtime | not-run | Среда Linux; нет macOS windowing, native PTY, AppKit traffic lights/resize/fullscreen и IME. |
| Rust bootstrap | failed | Предыдущая попытка rustup не дошла до загрузки: DNS не разрешил `sh.rustup.rs`. |
| SHA-256 manifest verification | passed | Проверяется после финальной генерации архива. |
| ZIP integrity | passed | Проверяется после финальной упаковки. |

## 6. Как собрать и запустить

На Apple Silicon macOS 14+ из корня проекта:

```bash
./scripts/bootstrap-macos.sh
./scripts/check.sh
just dev
```

Эквивалентные явные проверки:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
RUST_LOG=nexus=debug just dev
```

Release build:

```bash
cargo build -p nexus-app --release
```

## 7. Ручная проверка на macOS

1. Запустить `just dev` на небольшом дисплее; проверить default `960×600` и resize за четыре стороны/четыре угла.
2. Проверить close/minimize/zoom traffic lights; они должны быть настоящими AppKit controls.
3. Войти в fullscreen, убедиться в наличии кнопки выхода и штатном возврате.
4. Набирать одну строку, затем 2–6 строк через Shift+Enter; проверить рост, text/background alignment и внутреннюю прокрутку после лимита.
5. Нажать plain Enter и убедиться, что draft выполняется, а не получает newline.
6. Получить ghost; проверить Tab, Right и Alt+Right. Без ghost Tab должен открыть completion.
7. Набрать prefix, нажать Ctrl+R; проверить отсутствие второго query field, фильтрацию через composer, cyclic Up/Down и видимость последней строки.
8. Нажать Ctrl+R второй раз, Escape, Ctrl+C и Ctrl+Z в отдельных прогонах; исходный draft должен восстановиться.
9. Проверить Up/Down по `.zsh_history`, Bash history и Nexus history; Down в конце должен вернуть draft.
10. Проверить, что multiline recalled history вставляется одной строкой.
11. Запустить из настоящего Git clone; проверить branch, staged/modified/untracked counters, затем `cd` в другой repo/non-repo.
12. Проверить Oh My Zsh/plugins/aliases/HISTFILE и отсутствие прежнего подавления `.zshrc`.
13. Повторить сценарий, ранее создававший `zsh: permission denied: /`, с `RUST_LOG=nexus=debug`; сохранить command bytes/startup diagnostics, если ошибка останется.
14. Right-click по центру и у всех краёв окна; меню должно открываться рядом, менять сторону при нехватке места и не уходить под composer/за viewport.
15. Закрыть меню Escape, кликом вне и каждым menu action.
16. Drag-select часть command/output; скопировать `Cmd+C`; UI chrome не должен попадать в clipboard.
17. Проверить IME, Unicode, paste, resize во время multiline draft и переключение вкладок с draft.

## 8. Известные ограничения

- Rust-код не прошёл compiler/type checker/rustfmt/Clippy/test suite в текущей среде.
- Изменения GPUI/AppKit не проверены на реальном macOS runtime.
- Exact caret-anchored ghost и blue underline path diagnostics ограничены публичным API pinned `gpui-component 0.5.1`; текущий ghost использует aligned suffix, path status — chips.
- Источник `zsh: permission denied: /` не доказан без воспроизводимого runtime trace; исправлен существенный zsh bootstrap defect, после чего требуется повторный тест.
- Git branch/dirty state невозможен внутри распакованного ZIP без `.git`.
- Completion не заявляет полный parity со всеми ZLE/fzf-tab widgets; реализована безопасная native provider architecture.
- Полный SSH Manager 1.0 не завершён: остаются production host-key dialogs, полноценный Keychain/askpass UX, полный SFTP browser/transfer recovery, forwarding UI, sleep/wake/reconnect и Enhanced Remote.
- Этапы Infra-as-Files и Project Workspace Tabs не входят в эту итерацию.

## 9. Что важно для следующей итерации

1. Сначала выполнить `./scripts/check.sh` на целевом Mac и исправить любые Rust API/rustfmt/Clippy ошибки без новых UX-изменений.
2. Провести manual visual acceptance current-12/current-13 сценариев и приложить новые screenshots до расширения scope.
3. Снять debug trace для оставшейся `permission denied: /`, если она воспроизводится после `ZDOTDIR` fix.
4. Решить path underline через проверенный upgrade/fork `gpui-component`, а не отдельный абсолютно позиционированный text layer.
5. После стабилизации базового prompt вернуться к неполным Must SSH Manager 1.0 по product roadmap.
6. Только после нативного green gate обновить `/workspace/projects/nexus-terminal/current/`.
