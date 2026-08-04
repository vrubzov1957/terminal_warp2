# Nexus Terminal — отчёт по итерации 9

## Статус: PARTIAL

Изменения подготовлены в полном исходном дереве репозитория, но статус не может быть повышен до `SUCCESS`: в доступной среде отсутствуют Rust/Cargo, `zsh` и macOS GUI runtime. Поэтому нативные Rust-проверки, запуск GPUI-приложения и ручная приёмка поведения окна не выполнены. Дополнительно минимальная покраска текста в `InputState::AutoGrow` остаётся ограниченной API `gpui-component 0.5.1` и требует отдельного решения на уровне адаптера редактора либо контролируемого обновления зависимости.

## Исходные материалы и их роль

- `nexus-terminal-iteration-8-result.zip` — основной и единственный источник истины для кода этой итерации.
- `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` — базовые продуктовые и архитектурные требования.
- `Nexus_Terminal_Product_Roadmap_5_TZ_Implementation_Guide_v1.md` — ограничитель продуктового объёма: доработки выполнены в границах текущих этапов terminal foundation, ergonomics и уже существующего SSH-слоя; последующие этапы не внедрялись.
- `nexus_terminal_ux_fixes_diff.md` и `Nexus Terminal_ UX state machine и input fixes diff-20260730185051.md` — консультативные материалы. Они использовались только как указатели для проверки связанных мест; предложенные фрагменты не применялись механически и не считались достоверным срезом проекта.
- `current-15.png` — визуальный референс текущего дефекта компоновки composer и состояния окна.

## Что сделано

1. Убран синхронный запуск PTY/shell из конструктора новой панели. Новая вкладка теперь сначала создаёт отображаемое состояние и может отрисовать prompt, а сессия запускается в отдельном именованном потоке и присоединяется к панели асинхронно.
2. Добавлена безопасная процедура присоединения готового `SessionIo`: установка terminal view, обработчиков resize и `Ctrl+C`, фоновых задач snapshot/event и последующая синхронизация режима и фокуса.
3. Draft больше не теряется, если пользователь пытается отправить команду до завершения запуска shell: команда не выполняется, а интерфейс показывает состояние запуска.
4. Разделены ручной режим общего Terminal и протокольный terminal fallback. В принудительно открытом общем терминале добавлена явная кнопка `Blocks`, возвращающая в блочный режим.
5. Восстановлена семантика многострочного ввода: `Shift+Enter` вставляет ровно один перевод строки и не отправляет команду; обычный `Enter` остаётся submit. Реализованы как физический key-down маршрут, так и fallback через `InputEvent`.
6. Исправлена навигация истории в composer: первый `Up` из пустого prompt подставляет последнюю команду, повторные нажатия идут глубже, `Down` движется вперёд и восстанавливает исходный draft. Навигация не запускается для произвольного непустого текста.
7. При открытом `Ctrl+R` стрелки, `Enter`, `Tab` и `Escape` маршрутизируются в picker до того, как событие сможет попасть в composer.
8. Исправлен маршрут `Tab`: в нативном prompt он принимает актуальную ghost suggestion либо открывает completion; при открытом picker принимает выбранный результат. В terminal capture эти действия не должны забирать клавишу у foreground-процесса.
9. Скорректирована геометрия composer: фиксированная высота заменена на согласованные `min-height`/auto-height, контейнеры растягиваются по содержимому, высота внутреннего input согласована с рамкой.
10. В fullscreen оставлен постоянный прикладной путь выхода: видимая команда `Exit fullscreen`, существующий `Ctrl+Cmd+F` и `Escape`. Это не заменяет системный AppKit titlebar, но предотвращает состояние, из которого невозможно выйти через интерфейс приложения.
11. Обновлён контрольный `MANIFEST.sha256` для полного дерева исходников.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → асинхронный bootstrap сессии; присоединение `SessionIo`; возврат Terminal → Blocks; маршрутизация Enter/Shift+Enter, истории, picker и completion; коррекция высоты composer.
- `crates/nexus-ui/src/workspace.rs` → постоянный и однозначный fullscreen toggle/exit control в верхней панели.
- `MANIFEST.sha256` → пересчитан после изменения исходников.

Новые production-зависимости не добавлялись. Архитектура terminal core, session runtime, SSH и последующих roadmap-этапов не переписывалась.

## Архитектурные решения, важные для следующих итераций

1. `InputState::AutoGrow` остаётся единственным владельцем draft. UI не хранит второй буфер ввода и не пишет пользовательский prompt напрямую в PTY.
2. Создание PTY и shell не должно выполняться на GPUI constructor/render path. Первый paint не зависит от shell startup и shell integration handshake.
3. Ручной classic mode и автоматический protocol fallback — разные причины одного визуального режима. Только ручной режим обязан всегда иметь явное обратное действие `Blocks`.
4. Prompt-owned клавиши обрабатываются на границе `NativePrompt`; при passthrough/alternate-screen владение остаётся у foreground terminal application.
5. `gpui-component 0.5.1` не предоставляет корректную per-range подсветку для `InputMode::AutoGrow`, а внутренний текстовый элемент не использует внешний `Input::text_color` как источник фактического цвета текста. Временная имитация вторым editor/overlay отклонена как риск рассинхронизации draft, IME, selection и cursor geometry.
6. GPUI 0.2.2 не предоставляет в используемом публичном API готовый эквивалент внутреннего Zed platform adapter для динамического показа macOS titlebar в fullscreen. До отдельной платформенной доработки сохраняется app-owned выход из fullscreen.
7. Текущий `current` не обновлён: итерация сохранена как кандидат до прохождения Rust и macOS проверок.

## Проверки

| Команда / проверка | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Проверено 165 файлов; workspace manifest согласован. |
| `python3 -m py_compile scripts/static-validate.py scripts/generate-icons.py` | passed | Python-скрипты синтаксически корректны; созданный cache удалён. |
| `bash -n scripts/*.sh` и Bash shell integration | passed | Доступные shell-скрипты прошли синтаксическую проверку Bash. |
| Проверка whitespace/patch integrity через `git diff --no-index --check` | passed | Ошибок пробелов и повреждённых строк в изменённых Rust-файлах не обнаружено. |
| Статические source assertions для async bootstrap, Shift+Enter, history, picker arrows, Tab и Terminal → Blocks | passed | Все ожидаемые маршруты и guards присутствуют в итоговом исходнике. |
| Сравнение с исходным архивом | passed | До пересчёта manifest изменены только `pane.rs` и `workspace.rs`; несвязанные файлы не переписаны. |
| `cargo fmt --all -- --check` | failed (environment) | Команда запущена, но `cargo` отсутствует: `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | failed (environment) | `cargo` отсутствует, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | failed (environment) | `cargo` отсутствует, exit 127. |
| `cargo test --workspace --all-features` | failed (environment) | `cargo` отсутствует, exit 127. |
| `zsh -n` для zsh integration | not-run | `zsh` отсутствует в среде. |
| Запуск `nexus-app` и ручная GPUI/macOS приёмка | not-run | Среда не является macOS и не содержит GUI/AppKit runtime. |

## Как собрать и запустить

Требования репозитория: macOS 14+, Apple Silicon как основной таргет, Rust 1.90.0.

Из корня репозитория:

```bash
just bootstrap
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

Альтернативный запуск без helper-скрипта:

```bash
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Release-сборка:

```bash
cargo build -p nexus-app --release
```

## Как проверить вручную

1. Открыть подряд три новые вкладки. Каркас вкладки и composer должны появляться сразу, без блокировки окна на 1–5 секунд; до готовности shell допустим статус `Starting shell…`.
2. В composer ввести две части команды через `Shift+Enter`. Должен появиться ровно один перенос строки; обычный `Enter` должен отправить весь буфер и очистить composer только после успешной постановки submit.
3. На пустом prompt нажать `Up`: должна появиться последняя команда. Повторный `Up` показывает предыдущие команды. `Down` идёт в обратную сторону и в конце восстанавливает исходный пустой draft.
4. Открыть `Ctrl+R`. `Up`/`Down` должны менять выделенную строку, `Enter` или `Tab` — вставлять выбранную команду без автоматического выполнения, `Escape` — закрывать picker и возвращать draft.
5. Ввести начало команды с доступной suggestion. `Tab` должен принять ghost text либо открыть completion. Затем открыть Vim, fzf, SSH/tmux или другой capture-сценарий и убедиться, что `Tab`/стрелки получает foreground-программа.
6. Нажать `Terminal`, затем `Blocks` в заголовке общего терминала. Должен восстановиться блочный режим и корректный фокус composer.
7. Войти в macOS fullscreen системной кнопкой и через `Ctrl+Cmd+F`. Проверить выход через системную панель, кнопку `Exit fullscreen`, повторный shortcut и `Escape`.
8. Проверить вертикальное выравнивание текста и cursor в однострочном и многострочном composer, при изменённом масштабе дисплея и размере шрифта.
9. Выполнить smoke matrix: обычная команда, большой output, `sudo`, Python REPL, SSH, Vim/htop/tmux, resize, `Ctrl+C`, закрытие вкладки во время запуска shell.

## Известные ограничения

1. Rust-код не был скомпилирован в текущей среде. Даже успешные статические проверки не доказывают совместимость с точными API GPUI и borrow checker.
2. Реальное ускорение создания новой вкладки требует измерения на macOS. UI path больше не ждёт spawn, но фактический first-paint и возможные задержки главного executor должны быть подтверждены Instruments/signpost либо хотя бы ручным профилированием.
3. Минималистичная покраска фактического текста AutoGrow composer полностью не восстановлена. В текущем `gpui-component 0.5.1` CodeEditor поддерживает syntax runs, но AutoGrow — нет; переключение режима ломает динамическую многострочную высоту. Нужен отдельный ADR: обновление/patch upstream, тонкий fork или собственный native composer adapter с сохранением IME и selection.
4. Ghost/completion используют уже существующие provider-механизмы проекта. Полный паритет с `zsh-autosuggestions`, `zsh-completions` и `fzf-tab` не реализуется этой итерацией и по roadmap не должен подменять стабильность native input.
5. Поведение системной macOS titlebar при наведении в fullscreen не подтверждено. Реализован гарантированный прикладной выход, но Zed-подобная platform integration требует отдельного исследования актуального GPUI/Zed adapter на macOS.
6. Асинхронный bootstrap должен быть проверен на race-сценариях: закрытие вкладки до завершения spawn, быстрое создание/закрытие многих вкладок, shell spawn failure, приложение закрывается во время bootstrap.

## Что важно для следующей итерации

1. В первую очередь прогнать все Rust quality gates на macOS с Rust 1.90.0 и устранить любые compile/clippy/test failures без расширения scope.
2. Выполнить ручную acceptance matrix из этого отчёта и приложить логи/видео для first-paint, Shift+Enter, history, picker, capture routing и fullscreen.
3. Добавить unit/integration tests для истории draft restoration, key alias routing и закрытия панели во время async bootstrap, если GPUI test harness текущей версии это позволяет.
4. Отдельно принять решение по composer highlighting: upstream upgrade/patch либо собственный адаптер. Не смешивать его с PTY/session изменениями.
5. Для fullscreen изучить фактический код platform/window adapter текущей зафиксированной версии Zed/GPUI на macOS и реализовать native titlebar policy только через поддерживаемый window API, без layout-имитации fullscreen.
6. После успешной проверки перенести кандидат из `versions/iteration-9-partial` в `current` и обновить `.llm/project.json` на `SUCCESS` либо зафиксировать точные оставшиеся дефекты новой итерацией.
