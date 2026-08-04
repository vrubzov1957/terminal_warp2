# Nexus Terminal — отчёт по итерации 30

## Статус

**PARTIAL**

Изменения внесены в полный срез `archive_v29.zip`, dependency-free проверки пройдены. Обязательные Rust-проверки и запуск GPUI-приложения не выполнены: в среде отсутствуют `cargo`, `rustc`, `rustfmt`, macOS/AppKit/Metal, тестовый OpenSSH-хост и SFTP-сервер. Поэтому кандидат не продвинут в постоянный `current` и не заявляется как полностью проверенный.

## Источники итерации

- Основной архив и единственный источник кода: `archive_v29.zip`, SHA-256 `d70b84a878c346566bea8b74ba797ac7a73d7943a22cf21ab611e7eae77b9383`.
- `ch_roadmap_1-11.md`: продуктовая база и приоритеты; не использовался как доказательство фактической реализации.
- `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md`: архитектурные инварианты terminal core, PTY lifecycle, bounded queues и деградация без нарушения терминальной совместимости.
- `color-ip.md`: вспомогательная рекомендация. Идея принята частично, но вместо полного сканирования scrollback реализована bounded streaming-обработка только новых байтов presentation-потока.
- Скриншоты `current-25-nocolor`, `termius-1`, `current-25-panel`, `zed-1`: визуальные референсы подсветки IP и плотности боковой панели.

## Что сделано

### Workspace Search / Quick Open

- Результат можно активировать, пока поиск ещё стримится.
- Перед открытием отменяется текущий search job, но overlay, выбранная строка и позиция списка сохраняются.
- Overlay закрывается только после успешного подтверждения platform/editor opener. При ошибке остаётся открытым для повторной попытки.
- Backspace/Delete возвращает из Search/Quick Open в Shell не только при пустом запросе, но и когда курсор уже находится в крайней левой позиции. Отдельный Shell draft сохраняется.

### SSH lifecycle и состояние хостов

- Критические события PTY и SSH (`ReaderClosed`, `ChildExited`, fatal/pane failure, Connected/Offline) переведены с lossy `try_send` на надёжную bounded-channel delivery.
- После `exit`, EOF, потери terminal channel или transport failure pane переходит в конечное состояние, а карточка хоста перестаёт показывать ложный `connected`.
- Разделены состояния живой вкладки и доступного OpenSSH ControlMaster: `connected`, `session ended`, `archived`, `ready`, ошибка broker.
- Сохранена явная семантика: `Open` открывает существующую вкладку, `New` создаёт отдельную SSH-сессию.

### Unread-индикатор вкладки

- Синий кружок больше не зависит от generation/hash перерисовки.
- Он появляется только для содержательной активности неактивной вкладки: новый/изменённый output, завершение/прерывание/ошибка команды или disconnect.
- Выбор вкладки очищает unread-state; repaint без изменения пользовательского содержания его не создаёт.

### Подсветка IPv4

- Добавлен bounded ANSI-aware reader adapter только для GPUI terminal surface.
- Оригинальный PTY stream продолжает поступать в block projection без модификации.
- Валидность IPv4 проверяется через `std::net::Ipv4Addr`; ложные значения и встроенные последовательности не подсвечиваются.
- OSC/DCS/APC/PM и CSI payload не сканируются.
- При подсветке временно применяется Nexus semantic magenta `#CBA6F7`, затем восстанавливается исходный foreground: default, basic, indexed или RGB.
- Для completed blocks и transcript применяется тот же palette token по точным byte ranges, в том числе поверх ранее окрашенного ANSI-текста.
- Добавлены unit tests для boundary cases, chunk split, ANSI restore, control payloads и reader adapter; выполнить их в данной среде невозможно без Cargo.

### SFTP drag-and-drop

- Финальный transfer snapshot доставляется надёжно, progress остаётся коалесцируемым.
- После успешной загрузки обновляется содержимое текущей видимой remote-директории, чтобы новый файл появился без ручного Refresh.

### Удаление SSH-хостов и Project Workspaces

- SSH-host delete координирует host TOML, device-local credential binding и runtime SQLite metadata.
- Host-файл сначала перемещается в tombstone в той же директории; при ошибке восстанавливаются файл, binding и runtime row.
- Project Workspace rename меняет только имя и сохраняет остальные поля конфигурации.
- Project Workspace delete удаляет только `.nexus/workspace.toml`, пустую `.nexus` при безопасном условии и локальную registry-запись. Корень проекта и посторонние файлы не удаляются.
- В edit-формах добавлены красные кнопки Delete на всю ширину с двухэтапным подтверждением. Удаление блокируется, пока связанная вкладка открыта.

### Боковая панель

- SSH, Workspaces и AI приведены к общей фиксированной ширине 320 px.
- AI-панель уплотнена по модели Zed: оставлены mode/preset/context, conversation и composer; provider setup остаётся в Settings.
- Неинтуитивные toolbar actions заменены compact framework icon buttons с нативными tooltip.
- Из нижней части списка SSH-хостов удалены дублирующие `Import` и `Upload`; top import и upload внутри SFTP-browser сохранены.
- Прямой IP в адресе host card получает semantic tint.

### Сопутствующее

- Idle-анимация mascot замедлена до принятого animation budget.
- Обновлены changelog, validation contracts и документация итерации.
- Добавлен отдельный validator итерации 30 и адаптированы исторические source contracts к текущему UX.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `assets/mascot/nexus-mascot.toml` | Скорректирован idle frame hold для принятого animation budget. |
| `BUILD_AND_VALIDATION_NOTE.md` | Добавлены scope, native gates и manual acceptance итерации 30. |
| `CHANGELOG.md` | Добавлена запись `0.3.30`. |
| `crates/nexus-project-workspace/src/service.rs` | Безопасные rename/delete definition, rollback и тесты сохранности посторонних файлов. |
| `crates/nexus-session/src/session.rs` | Критические PTY lifecycle events сделаны недропаемыми. |
| `crates/nexus-ssh/src/openssh.rs` | Authoritative Connected/Offline events доставляются надёжно. |
| `crates/nexus-ssh/src/service.rs` | Надёжная доставка terminal-open failure и final transfer snapshot. |
| `crates/nexus-ssh/src/store.rs` | Tombstone/rollback delete для host TOML, credential binding и SQLite runtime metadata; тест удаления. |
| `crates/nexus-ui/src/lib.rs` | Подключён новый semantic output module. |
| `crates/nexus-ui/src/pane.rs` | Search activation/backspace, unread semantics, terminal lifecycle state и IP presentation для live/completed output. |
| `crates/nexus-ui/src/semantic_output.rs` | **Новый:** bounded ANSI-aware IPv4 reader/colorizer, range/segment helpers и unit tests. |
| `crates/nexus-ui/src/theme.rs` | Добавлен единый palette token для IP address. |
| `crates/nexus-ui/src/workspace.rs` | Truthful SSH presence, Open/New UX, delete forms, SFTP refresh и компактные равновеликие side panels/tooltips. |
| `docs/ITERATION_30_SEARCH_SSH_LIFECYCLE_SEMANTIC_IP_SIDEBAR_2026-08-01.md` | **Новый:** решения, validation contract и manual acceptance. |
| `scripts/static-validate.py` | Исторические source assertions приведены к текущему UX. |
| `scripts/validate-iteration-29.py` | Validator предыдущего среза адаптирован к актуальным unread/delete markers. |
| `scripts/validate-iteration-30.py` | **Новый:** source-level контракты текущей итерации и совместимость с iteration 28/static validator. |
| `MANIFEST.sha256` | Перегенерирован после финализации среза. |

## Архитектурные решения для следующих итераций

1. **Terminal truth не изменён.** IP colorizer существует только в presentation-reader GPUI; block/session pipeline получает исходные PTY bytes.
2. **Критические lifecycle events не должны быть lossy.** `try_send` допустим для progress/warnings/snapshots, которые можно коалесцировать, но не для terminal EOF, child exit, fatal failure или authoritative SSH presence.
3. **ControlMaster не равен live terminal session.** UI должен отдельно моделировать reusable broker и pane/channel lifecycle.
4. **Search activation — checked handoff.** Результат и viewport остаются стабильными до подтверждённого открытия; asynchronous launch не должен преждевременно сбрасывать overlay.
5. **Unread — доменное событие, а не render generation.** Generation/damage/hash используются для paint, но не определяют пользовательскую «новизну» вкладки.
6. **Удаление definition не означает удаление пользовательского root.** Для file-backed entities сначала tombstone, затем coordinated metadata cleanup, при ошибке rollback.
7. **Side-panel chrome должен переиспользовать GPUI/gpui-component.** Нативные tooltip и standard buttons предпочтительнее собственного tooltip/menu слоя.

## Проверки

| Команда | Результат | Причина/детали |
|---|---|---|
| `PYTHONDONTWRITEBYTECODE=1 python3 scripts/validate-iteration-30.py` | **passed** | Iteration-30 contracts, iteration-28 compatibility и static validation пройдены. |
| `python3 scripts/validate-iteration-29.py` | **passed** | Исторический validator после миграции contract markers. |
| `find . -type f -name '*.sh' ... bash -n` | **passed** | Все shell scripts синтаксически валидны для `bash -n`. |
| Python parse всех `*.toml` и `*.plist` | **passed** | Успешно разобраны 31 TOML и 1 plist. |
| `rg 'try_send\(SessionEvent::(ReaderClosed|ChildExited|PaneCrashed)' crates` | **passed** | Запрещённые lossy lifecycle sends отсутствуют. |
| `cargo fmt --all -- --check` | **not-run** | Команда была запущена, но shell вернул `cargo: command not found` (exit 127). |
| `cargo check --workspace --all-features` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | **not-run** | `cargo: command not found` (exit 127); новые Rust unit tests не исполнены. |
| GPUI/macOS runtime acceptance | **not-run** | Среда Linux без AppKit/Metal/Finder/macOS window runtime. |
| OpenSSH/SFTP integration acceptance | **not-run** | Нет тестового SSH-host, ControlMaster и SFTP-server. |

## Как собрать и запустить

Требуется macOS с Rust `1.97.1`, Xcode Command Line Tools и зависимостями проекта.

```bash
cd nexus-terminal
./scripts/bootstrap-macos.sh

cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Release build:

```bash
cargo build -p nexus-app --release
```

Альтернативно через project commands:

```bash
just bootstrap
just static
just run
just release
```

## Как проверить вручную

1. Запустить продолжительный `Cmd+Shift+F` и `Cmd+P`, прокрутить список, активировать найденный файл/каталог до окончания стриминга. При success overlay закрывается; при launcher failure выбранная строка и scroll остаются.
2. В Search/Quick Open поставить курсор в начало непустой строки и нажать Backspace; должен восстановиться Shell mode и прежний Shell draft.
3. Подключиться к saved SSH host через панель, выполнить `exit`. Карточка должна перейти в `session ended`, не оставаться `connected`.
4. Оборвать сеть или OpenSSH master. Статус должен уйти из connected без ручного переоткрытия панели.
5. Открыть новый SSH terminal через `New`, затем проверить, что `Open` фокусирует существующую вкладку.
6. Оставить SSH/local tab неактивной, получить output и завершение команды; unread dot появляется. Переключиться на вкладку — dot исчезает. Простая перерисовка dot не создаёт.
7. Проверить login/banner строки с уже зелёным или иным ANSI foreground и IPv4: только IP должен стать `#CBA6F7`, окружающий цвет должен восстановиться.
8. Drag-and-drop файл в текущую SFTP-папку; после завершения upload directory listing должен обновиться автоматически.
9. На disposable host проверить Delete: host TOML, local binding и runtime record исчезают. При искусственной ошибке filesystem/DB состояние должно откатиться.
10. На disposable Project Workspace проверить rename и delete: посторонние файлы в root сохраняются, удаляется только Nexus definition/registry entry.
11. Сравнить ширину SSH/Workspaces/AI; проверить tooltips у folder/search/import/refresh controls и отсутствие нижних Import/Upload в host list.

## Известные ограничения

- Rust-код не прошёл `rustfmt`, type-check, Clippy и unit/integration tests в текущей среде.
- GPUI API usage и layout/focus/tooltip behavior не подтверждены живым macOS build.
- Platform opener success/failure и Finder directory reveal требуют проверки на macOS.
- Реальное время реакции на SSH `exit`, master failure и network loss зависит от OpenSSH/PTY runtime и должно быть измерено на тестовом сервере.
- SFTP completion refresh и destructive rollback не проверены на реальной remote filesystem/SQLite failure injection.
- IPv4 presentation намеренно не подсвечивает IPv6; это отдельный scope с иными boundary и rendering requirements.
- Streaming colorizer удерживает только один bounded candidate до delimiter/EOF; он не сканирует старый scrollback и не является general hyperlink detector.

## Что важно для следующей итерации

- Сначала выполнить обязательные native gates на целевом Mac и исправить любые compile/Clippy/test regressions до дальнейшего расширения scope.
- Провести отдельный e2e fixture для SSH lifecycle: `exit`, remote EOF, ControlMaster kill, network loss, reconnect, existing-tab Open и independent New.
- Добавить failure-injection tests для host/workspace delete rollback и SFTP final refresh.
- Профилировать IP adapter на burst output и проверить, что semantic SGR не влияет на block projection, cursor/reporting и alternate-screen programs.
- После фактического успешного native validation продвинуть кандидат в `/workspace/projects/nexus-terminal/current/`; до этого `incoming/work` остаётся непроверенным кандидатом.
