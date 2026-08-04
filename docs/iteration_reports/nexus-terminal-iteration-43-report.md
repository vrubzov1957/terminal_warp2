# Nexus Terminal — отчёт по итерации 43

**Дата:** 2026-08-03  
**Проект:** `nexus-terminal`  
**Итерация:** 43  
**Статус:** **PARTIAL**

Кандидат подготовлен на базе полного результата итерации 42. Визуальными ориентирами использованы предоставленные скриншоты `warp-1.png`, `current-42-1.png` и `current-42-2.png`. Постоянный `/workspace/projects/nexus-terminal/current` не заменён: в доступной среде отсутствуют `cargo`, `rustc`, `rustfmt` и Clippy, а фактический performance-профиль GPUI на macOS проверить здесь невозможно.

## Что сделано

### 1. Первый системный проход по производительности больших блоков

- Убран полный `timeline_transcript()` из обычного render/input path. Полный selectable transcript строится только во время реального текстового выделения.
- Материализуемые блоки больше не клонируются целиком перед каждым кадром; renderer использует ссылки на текущий snapshot.
- Поиск semantic targets и кастомная IP-подсветка отключаются для блоков свыше 256 строк, чтобы не выполнять дорогое повторное распознавание на каждом кадре.
- Snapshot projection публикуется с адаптивной частотой: lifecycle-события остаются немедленными, обычный поток вывода коалесцируется в зависимости от объёма retained output.
- Публикуемый snapshot ограничен хвостом: не более 25 000 строк суммарно и не более 600 строк на блок. Полный configured retention остаётся у terminal/projection слоя, но больше не копируется целиком в UI на каждом tick.
- Plain-output cache завершённого блока ограничен 1 МиБ и 5 000 строк; огромный блок больше не собирается автоматически в одну неограниченную строку при завершении.
- Добавлены regression-тесты bounded snapshot и пустого prompt.

### 2. Перенос строк и терминальные стили

- Длинные UTF-8 строки получают безопасные break points и визуально переносятся вместо обрезания.
- Для output учитываются ANSI foreground/background, inverse, faint и bold.
- Жирность из программы теперь отображается через `FontWeight::BOLD`, а цветовая схема опирается на terminal-owned ANSI styles, а не на жёсткое распознавание названий log levels.
- Размер основного terminal/block текста снижен до 12 px, line-height — до 1.18; вспомогательные подписи также уменьшены.
- Running command вынесена в полноширинную строку блока и больше не ограничена узкой левой частью header.

### 3. Реальное изменение размеров PTY

- `PaneView` хранит `ResizeHandle` активной сессии и последние переданные размеры.
- При изменении viewport вычисляются новые `cols/rows`; resize отправляется только при фактическом изменении геометрии.
- Существующий resize callback terminal capture surface сохранён.

### 4. Восстановление истории активной вкладки

- Restored snapshot теперь немедленно наполняет активный pane: blocks, startup output, CWD и shell-integration metadata видны до переключения на другую вкладку.
- При attach нового процесса архивный visual context больше не очищается до первого live snapshot.
- Неактивные восстановленные вкладки остаются lazy.

### 5. История SSH

- Команды SSH записываются и ищутся в Nexus History под scope `session_template_id = ssh:<host-id>`.
- История одного удалённого хоста отделена от локальной истории и от других SSH-хостов.
- При активации SSH-pane bounded background task объединяет:
  - локальную Nexus DB history этого host scope;
  - `.bash_history` через SFTP;
  - `.zsh_history`, включая extended-history records.
- Результат сортируется newest-first, дедуплицируется и ограничивается 500 командами.
- Недоступный SFTP или отсутствующие history-файлы дают graceful fallback к Nexus DB.

### 6. Platform-aware completion для SSH

- Completion request получает remote-platform marker из Enhanced SSH integration.
- Для Ubuntu/Debian добавлены `apt`, `apt-get`, `apt-cache`, `dpkg`; для Fedora/RHEL, Arch и SUSE применяются соответствующие platform filters.
- `systemctl` и `journalctl` не предлагаются для Alpine.
- Динамические shell completion scripts, Node и TypeScript runtime не запускаются.

### 7. Форматирование отдельного блока

- В header завершённого блока добавлен selector `text → bash → python` слева от меню `…`.
- Выбор хранится по `BlockId` и влияет только на конкретный блок.
- Подсветка лёгкая и bounded: keywords, strings, comments и numbers; строка более 16 КиБ не анализируется.
- Код не исполняется, внешний parser/LSP/Tree-sitter не добавлен.

### 8. Общая лента уведомлений

- Между глобальными title-bar controls добавлена кнопка-колокольчик с unread badge.
- Popup хранит до 100 уведомлений и показывает последние 24; длинные детали переносятся.
- Нажатие на уведомление копирует detail в clipboard; есть `Clear`.
- События SSH connection, forwarding, transfer, remote edit и warnings перенесены в общую ленту.
- Большие диагностические сообщения больше не выводятся внутри панели SSH-хостов.

### 9. Компактные SSH host rows

- Карточки заменены на компактные строки высотой 46 px от края до края.
- В строке остаются label, status dot и edit action.
- Цвет точки: зелёный — live connected session, красный — failed/degraded, синий — этап подключения, серый — offline.
- Внизу строки показывается 2 px stage progress для resolving/trust/auth/reconnect/connected; offline/failed не рисуют progress.

### 10. Создание локальных вкладок

- Новая локальная вкладка наследует текущий CWD активной local/project вкладки.
- SSH remote CWD не переносится в локальную сессию.
- Новая вкладка вставляется сразу справа от активной, а не всегда в конец.

### 11. Закрытие всего окна с работающими процессами

- Зарегистрирован window-close guard.
- При наличии foreground process активируется первая такая вкладка и показывается существующий confirmation dialog.
- После подтверждения вкладка закрывается и проверяется следующая.
- `Cancel` на любом шаге прекращает весь window-close flow.
- После закрытия всех конфликтующих вкладок окно удаляется штатно.

### 12. Пустой Enter

- Пустой Enter в готовом NativePrompt отправляет `\r` в PTY и создаёт завершённый empty block с `exit 0`.
- Работает для local и Enhanced SSH native prompt; Classic Terminal продолжает получать Enter напрямую.

## Изменённые и новые файлы

| Путь | Что изменено и зачем |
|---|---|
| `crates/nexus-domain/src/block.rs` | Bounded plain-output cache и clone хвоста output для UI snapshot. |
| `crates/nexus-domain/src/config.rs` | Новый размер шрифта/line-height и увеличенные bounded scrollback/block budgets. |
| `crates/nexus-domain/src/session.rs` | `ProjectionSnapshot::bounded_clone`. |
| `crates/nexus-ergonomics/src/lib.rs` | Remote platform context и platform-specific static completion. |
| `crates/nexus-history/src/lib.rs` | Фильтр `session_template_id` в SQLite/hot cache и regression test SSH scopes. |
| `crates/nexus-session/src/session.rs` | Adaptive snapshot cadence и `EmptyPrompt` command path. |
| `crates/nexus-ssh/src/service.rs` | Bounded SFTP file-read command для remote history. |
| `crates/nexus-ssh/src/sftp.rs` | Безопасное чтение небольшого remote-файла с обязательным close handle. |
| `crates/nexus-terminal/src/projection.rs` | Bounded published snapshots и empty-prompt block. |
| `crates/nexus-ui/src/pane.rs` | Render hot-path, wrapping/ANSI/bold, PTY resize, restore seeding, SSH history, syntax selector. |
| `crates/nexus-ui/src/workspace.rs` | Notification feed, compact SSH rows, inherited CWD/right insertion, sequential window close. |
| `crates/nexus-app/src/main.rs` | Регистрация GPUI window-close guard. |
| `config/nexus.example.toml` | Актуальные terminal/block defaults. |
| `scripts/validate-iteration-39.py` | Актуализирован scrollback contract. |
| `scripts/validate-iteration-41.py` | Актуализирован SSH mode UI contract. |
| `scripts/validate-iteration-42.py` | Актуализирован notification/host-row contract. |
| `scripts/validate-iteration-43.py` | Новый dependency-free contract validator. |
| `docs/ITERATION_43_RENDER_PIPELINE_REMOTE_HISTORY_NOTIFICATIONS_2026-08-03.md` | Архитектурные решения и границы итерации. |
| `CHANGELOG.md` | Запись версии 0.3.43. |
| `MANIFEST.sha256` | Полный пересчёт source integrity manifest. |

## Архитектурные решения для следующих итераций

1. **Terminal/projection остаётся владельцем retained cell/output data.** UI получает bounded snapshot, а не неограниченную копию каждой строки на каждый кадр.
2. **Selectable transcript — временная производная.** Он допустим во время selection, но запрещён в обычном render/input path.
3. **ANSI стили авторитетнее эвристик log-level.** Nexus не должен перекрашивать весь вывод по словам `INFO/ERROR`, если программа уже передала терминальные атрибуты.
4. **Remote history имеет host scope.** Локальная и удалённая history не смешиваются; remote shell files являются дополнительным best-effort источником.
5. **Completion деградирует по известности remote platform.** Неизвестная платформа получает общий static pack без выдуманного package manager.
6. **SSH diagnostics принадлежат общей notification feed.** Host list остаётся навигацией/status surface, а не лог-консолью.
7. **Window close использует существующий per-tab termination flow.** Второй независимый process-kill dialog не создаётся.
8. **Per-block syntax mode — presentation-only.** Он не меняет retained output, shell semantics или глобальные настройки.

## Проверки

| Команда | Результат | Детали |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 643 files; workspace manifest 71d84d77ca9f`. |
| `python3 scripts/validate-iteration-33.py` … `validate-iteration-43.py` | **passed** | Все актуальные dependency-free contracts 33–43 прошли. |
| `git diff --check` | **passed** | Ошибок whitespace/diff structure нет. |
| Bash syntax для `*.sh`, `*.bash`, `*.zsh` | **passed** | Все найденные scripts прошли `bash -n`. |
| TOML parsing | **passed** | 34 файла. |
| JSON parsing | **passed** | 3 файла. |
| plist parsing | **passed** | 1 файл. |
| `MANIFEST.sha256` | **passed** | 276 файлов существуют и совпадают с digest. |
| `cargo fmt --all -- --check` | **failed** | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | `cargo: command not found`, exit 127. |
| `cargo run -p nexus-app` | **failed** | `cargo: command not found`, exit 127. |
| macOS GPUI Instruments/profile | **not-run** | В среде нет macOS/AppKit и Rust toolchain. |

## Как собрать и запустить

На целевом macOS из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

После успешного цикла рекомендуется повторить с lock enforcement:

```bash
cargo check --workspace --all-targets --all-features --locked
cargo test --workspace --all-features --locked
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
for n in 33 34 35 36 37 38 39 40 41 42 43; do
  python3 "scripts/validate-iteration-$n.py"
done
```

## Ручная проверка

1. Запустить fixture с 1 000, 10 000 и 100 000 строками; во время вывода печатать в input, прокручивать timeline и менять размер окна. Снять Instruments trace для layout/paint/allocation.
2. Проверить длинные строки с Unicode, ANSI foreground/background, bold, faint и inverse. Ни одна строка не должна молча обрезаться.
3. Запустить non-fullscreen TUI/программу, менять окно и проверить реальный `stty size`; затем проверить Vim/htop alternate screen.
4. Перезапустить приложение с local и Enhanced SSH вкладками; активная вкладка должна сразу показать сохранённую историю без промежуточного переключения.
5. В Enhanced SSH выполнить несколько команд, перезапустить pane и проверить Up/Down и Ctrl+R. Проверить отдельную историю двух хостов.
6. На Ubuntu SSH набрать `ap` и нажать Tab: должны появиться `apt`, `apt-get`, `apt-cache`; на Fedora — `dnf`, на Arch — `pacman`.
7. Для одного блока переключить `text/bash/python`; остальные блоки не должны менять оформление.
8. Выполнить SSH connect/disconnect, transfer, remote edit и ошибку host key; сообщения должны появиться в колокольчике, а SSH list должен оставаться компактным.
9. Из local вкладки перейти в вложенный CWD, нажать `+`; новая вкладка должна появиться справа от активной и стартовать в том же CWD.
10. Открыть несколько foreground processes и закрыть красным светофором окно: подтверждения должны идти последовательно; Cancel должен остановить закрытие окна.
11. Нажать Enter в пустом local и Enhanced SSH prompt: должен появиться пустой завершённый block, а shell должен отрисовать новый prompt.

## Известные ограничения

- Нативная Rust type/API correctness не подтверждена до `cargo check` на целевой машине.
- Это первый performance pass, а не финальная виртуализация уровня Warp. Projection удерживает до 100 000 строк, но UI materialization по-прежнему ограничена `max_materialized_blocks = 50` и `max_materialized_lines_per_block = 500`; непрерывная прокрутка всех 100 000 retained строк ещё не реализована.
- Не выполнены реальные latency/RSS/CPU measurements. Нельзя заявлять поддержку сотен тысяч отображаемых строк только на основании source-изменений.
- Remote `.bash_history`/`.zsh_history` читается best effort: текущий shell может буферизовать последние команды до выхода, а нестандартный history format может быть пропущен.
- Remote platform completion зависит от подтверждённого Enhanced SSH platform marker; Classic SSH получает общий static pack.
- Connection progress в SSH rows этапный, а не временной; анимация между стадиями пока не интерполируется.
- `bash/python` mode использует лёгкий lexer, а не полный parser; сложные heredoc/triple-string случаи могут окрашиваться приблизительно.
- PTY geometry вычисляется по текущему pane viewport и chrome estimates; требуется ручная матрица split/side-panel/fullscreen/Retina.

## Что важно для следующей итерации

1. Сначала выполнить полный `fmt/check/clippy/test` и устранить все реальные diagnostics без `allow`-маскировки.
2. Снять macOS Instruments trace на 1k/10k/100k fixtures и подтвердить, какой hotspot остаётся: GPUI tree materialization, text shaping, terminal snapshots или semantic enrichment.
3. Следующий performance gate — настоящий virtualized output-row model, сохраняющий selection, semantic targets и block boundaries без materialization 500 строк на block.
4. Добавить измеряемые regression benchmarks: input-to-paint, output-to-frame, scroll frame time, allocations per snapshot и peak RSS.
5. Проверить remote history на Bash/Zsh разных версий и решить, нужен ли вызов безопасного history flush через integration hook.
6. После подтверждения stage model добавить плавную анимацию 2 px SSH progress без постоянного redraw idle rows.
