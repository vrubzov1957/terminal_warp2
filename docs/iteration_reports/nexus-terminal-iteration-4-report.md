# Nexus Terminal — отчёт по итерации 4

**Статус:** PARTIAL  
**Дата:** 30 июля 2026 года  
**Проект:** `nexus-terminal`  
**Основной источник кода:** сохранённый `current` после итерации 3 (`nexus-terminal-iteration-3-result.zip`)  
**Сопровождающие материалы:** `current-9.png`, базовое ТЗ, дополнение по эргономике и SSH-документы из `docs/` и `docs/specs/`

## Что сделано

1. Восстановлено нативное поведение окна macOS без возврата некрасивой стандартной шапки:
   - приложение создаёт прозрачный native titlebar GPUI;
   - close/minimize/zoom и resize снова принадлежат macOS, а не нарисованным декоративным кругам;
   - фальшивый «светофор» удалён из `WorkspaceView`;
   - в custom tab bar зарезервирована область под реальные traffic lights;
   - свободные участки tab bar объявлены draggable window-control areas;
   - default window уменьшено с 1500×860 до 1180×720 и центрируется;
   - minimum window уменьшено с 920×560 до 760×480;
   - явно включены movable/resizable/minimizable.

2. Исправлена навигация в `Ctrl+R`:
   - выбранная строка имеет видимый focus background;
   - окно materialized rows всегда содержит выбранный результат;
   - Up/Down циклично переходят с первого результата на последний и обратно;
   - footer показывает позицию `N / total` и факт циклической навигации;
   - логика picker остаётся общей для history/completion/files и не меняет PTY geometry.

3. Усилен read-only provider системной shell history:
   - добавлены `.zsh_history`, `.zshhistory`, `.zhistory`, `.bash_history` и `$HISTFILE`;
   - поддержаны `~`, relative `$HISTFILE` и `ZDOTDIR`;
   - отдельные парсеры для bash и zsh;
   - zsh extended-history prefix разбирается отдельно;
   - физические continuation lines восстанавливаются как настоящая многострочная команда;
   - не-UTF-8/метафицированные байты больше не приводят к полному отбрасыванию файла: используется безопасное lossy представление;
   - badges shell/source и физический номер первой строки сохраняются;
   - внешняя история остаётся read-only и не импортируется в Nexus SQLite.

4. Добавлена shell-like навигация по текущей истории клавишами Up/Down в composer:
   - команды берутся из блоков текущей pane newest-first;
   - одинаковые команды дедуплицируются;
   - исходный draft сохраняется и восстанавливается при переходе вперёд за newest entry;
   - navigation state сбрасывается при ручном редактировании, submit, clear и принятии picker result;
   - `Ctrl+C`/`Ctrl+Z` очищают draft в prompt mode, но в открытом overlay только закрывают overlay и восстанавливают draft.

5. Исправлена первопричина ложного `not repository`:
   - локальный zsh может эмитить OSC 7 с hostname, не совпадающим с переменными GUI-процесса;
   - прежняя логика ошибочно помечала такой local CWD как remote и отключала Git provider;
   - теперь remote/local определяется authoritative `PaneKind`; только `PaneKind::Ssh` является remote;
   - добавлен regression test для local OSC 7 с hostname;
   - Git executable resolver поддерживает `NEXUS_GIT`, `/usr/bin/git`, Homebrew locations и PATH fallback;
   - существующие timeout, sanitized environment, no-network policy и filesystem fallback сохранены.

6. Исправлена геометрия block header:
   - command column получает `flex_1/min_w_0` и использует свободную ширину;
   - status dot и menu закреплены в отдельном non-shrinking right slot;
   - визуальный перенос больше не вызывается большим зарезервированным пустым пространством справа.

7. Исправлено контекстное меню блоков:
   - меню открывается вверх от кнопки и не уходит под composer;
   - timeline добавляет временный bottom reserve, пока меню открыто;
   - правый клик по любой области блока открывает тот же набор действий;
   - dots и right-click используют одну state/action модель.

8. Добавлен безопасный механизм выделения текста completed block:
   - действие **Select text** переключает конкретный блок в selectable plain-text projection;
   - мышью можно выделять только command/output, без кнопок и metadata UI;
   - `Cmd+C` копирует selection через `gpui-component::TextView`;
   - default renderer остаётся styled/virtualized и не заменяется тяжёлым selectable view;
   - режим отключается тем же menu action.

9. Улучшена видимость ghost/completion:
   - текущий suggestion показывается бледным inline suffix `Tab → …`;
   - Tab принимает только актуальный generation-bound ghost;
   - если актуального ghost нет, Tab открывает existing typed completion picker;
   - Alt+Right принимает следующее слово;
   - completion по-прежнему применяет replacement range, а не слепой append.

10. Добавлена защита от незаметных многострочных команд:
    - composer показывает badge `N lines`;
    - footer явно сообщает `Enter runs all lines`;
    - это объясняет наблюдаемое `zsh: permission denied: /`: `/` был отдельной строкой/командой, а не обычным визуальным wrap;
    - intentional multiline history не flatten-ится, поскольку изменение newline на пробел меняет shell semantics.

11. PATH command catalog вынесен с startup/hot input path:
    - initial cache пуст и заполняется отдельным named background thread;
    - refresh также asynchronous;
    - ошибка spawn логируется и не ломает editor;
    - per-keystroke `man`, shell eval или subprocess invocation не добавлены;
    - до готовности PATH cache остаются доступны static specs, history и shell catalog providers.

12. Проверена архитектурная граница terminal core. Миграция на `alacritty_terminal` не требуется: live terminal surface уже создаётся через `gpui_terminal::TerminalView`, основанный на `alacritty_terminal`. Локальный `vte` используется только для bounded semantic projection OSC/CWD/block metadata и не является вторым terminal grid.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-app/src/main.rs` | Native transparent titlebar, working macOS controls/resize, reduced centered default/minimum window. |
| `crates/nexus-ui/src/workspace.rs` | Removed fake traffic lights; reserved native-control area and retained draggable custom tab strip. |
| `crates/nexus-picker/src/lib.rs` | Public selected index, selection-aware visible window and cyclic-navigation regression test. |
| `crates/nexus-intelligence/src/shell_history.rs` | Robust bash/zsh source discovery, zsh extended/multiline parsing, path resolution and tests. |
| `crates/nexus-terminal/src/projection.rs` | Pane-kind-authoritative remote CWD classification and local OSC 7 regression test. |
| `crates/nexus-intelligence/src/git.rs` | Stable Git executable discovery and test. |
| `crates/nexus-ui/src/actions.rs` | Prompt Up/Down actions and keybindings. |
| `crates/nexus-ui/src/pane.rs` | Prompt history, visible cyclic picker focus, block layout/menu/right-click, selectable mode, ghost hint and multiline safety UI. |
| `crates/nexus-ergonomics/src/lib.rs` | Asynchronous PATH executable cache refresh and failure logging. |
| `CHANGELOG.md` | Iteration 4 release notes. |
| `BUILD_AND_VALIDATION_NOTE.md` | Updated build/validation constraints and iteration summary. |
| `docs/IMPLEMENTATION_STATUS.md` | Current source capabilities and runtime-validation caveats. |
| `docs/REQUIREMENTS_TRACEABILITY.md` | Window/history/completion traceability updated. |
| `docs/ITERATION_4_WINDOW_HISTORY_GIT_SELECTION_2026-07-30.md` | Detailed engineering note, decisions, manual acceptance and limitations. |
| `MANIFEST.sha256` | Recomputed after final source/document changes. |

## Архитектурные решения, важные для следующих итераций

1. **Native titlebar вместо нарисованного светофора.** Custom tab strip может выглядеть как Warp, но close/minimize/zoom, resize hit testing и standard window lifecycle должны оставаться у macOS.

2. **Pane kind authoritative для local/remote.** Hostname внутри OSC 7 является контекстом URI, но не надёжным доказательством remote session. Managed SSH identity уже существует в typed domain model.

3. **System history — supplementary read-only provider.** Nexus SQLite остаётся основной историей с metadata/privacy. Удаление внешней записи через Nexus запрещено.

4. **Multiline semantics не переписываются.** UI обязан показать реальный newline, а не молча превратить его в пробел. Иначе возможна другая команда и другие shell effects.

5. **Selectable block — отдельная projection mode.** Постоянное использование HTML/TextView для всех blocks ухудшило бы styled ANSI rendering и virtualization. Полностью бесшовное выделение в normal renderer требует собственного cell/row selection model.

6. **Command catalog cache-based.** PATH сканируется background и bounded. `man`, ZLE/Readline sidecar и shell startup files не входят в keystroke hot path.

7. **No second terminal core.** `gpui-terminal`/`alacritty_terminal` владеет live screen. `nexus-terminal`/`vte` остаётся semantic metadata layer.

## Проверки

| Команда | Результат | Причина/примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 161 files; TOML/plist/local-dependency/assets/shell/source/terminal-core contract checks. |
| `bash -n scripts/*.sh` | passed | Все shell scripts синтаксически корректны. |
| `python3 -m py_compile scripts/*.py` | passed | Python helper scripts parsed; generated `__pycache__` removed. |
| Python `tomllib` over all `*.toml` | passed | Все TOML documents parsed. |
| Python `json` over all `*.json` | passed | Все JSON documents parsed. |
| `/tmp/rust_lex_check.py crates` | passed | Dependency-free Rust string/comment/delimiter lexical scan. |
| Conflict-marker scan over repository | passed | Не найдено unresolved merge markers. |
| Trailing-whitespace scan over changed Rust files | passed | Не найдено trailing spaces/tabs в изменённом Rust. |
| Hard secret-marker scan | passed | Не найдено AWS access keys/private-key blocks. |
| Temporary Git repository + `git status --porcelain=v2 --branch` | passed | Fixture verified branch, modified and untracked records expected by parser. |
| `cargo fmt --all -- --check` | not-run | В среде отсутствуют `cargo`/`rustfmt`. |
| `cargo check --workspace --all-features` | not-run | В среде отсутствует Rust toolchain; network/DNS unavailable for installation. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | В среде отсутствуют Cargo/Clippy. |
| `cargo test --workspace --all-features` | not-run | В среде отсутствует Rust toolchain. |
| `just dev` | not-run | В среде отсутствует `just` и macOS GUI/runtime. |
| Live close/minimize/zoom/resize/IME/PTY/SSH test | not-run | Packaging environment is Linux, not macOS. |

## Как собрать и запустить

На целевом Mac из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

Raw debug launch without the development `.app` bundle:

```bash
RUST_LOG=nexus=debug just run
```

## Как проверить вручную

1. Запустить `just dev`; проверить настоящие macOS close/minimize/zoom, resize за все края/углы и drag за свободную часть tab bar.
2. Проверить initial window 1180×720 и minimum 760×480 на небольшом экране.
3. В local Git repository проверить branch и staged/modified/untracked counts; выполнить `cd` в другой repository и наружу.
4. Открыть `Ctrl+R`, удерживать Up/Down через оба края; selected row должен оставаться видимым и циклическим.
5. Проверить results из `.zsh_history`/`.zhistory`/`.bash_history` с badges и line numbers.
6. Нажать Enter на history result: команда должна появиться в composer, но не выполниться.
7. Проверить Up/Down в composer и возврат исходного draft.
8. Проверить Ctrl+C/Ctrl+Z: overlay закрывается; обычный prompt draft очищается; running/TUI получает control byte.
9. Открыть block menu dots и right-click; оба меню должны быть выше composer.
10. Включить **Select text**, выделить fragment output мышью и скопировать Cmd+C.
11. Набрать existing path и известную PATH command; проверить underline/chip и completion.
12. Вставить multiline command; проверить `N lines` warning до Enter.
13. Проверить SSH/TUI regression: `ssh`, `htop`, `vim`, `less`, resize и Ctrl+C не должны перейти в native prompt routing.

## Известные ограничения

- Статус остаётся **PARTIAL**, потому что Rust build/test/Clippy/rustfmt и macOS runtime acceptance не выполнены в доступной среде.
- Исправление Git основано на найденной логической первопричине и unit fixture, но должно быть подтверждено в реальном GUI process на macOS.
- Selectable block mode использует plain text и не сохраняет ANSI colors. Selection прямо в normal styled renderer остаётся отдельной инженерной задачей.
- Prompt Up/Down использует команды текущей pane. Полный scoped/global/system search остаётся в Ctrl+R.
- System zsh history с нестандартным `$HISTFILE`, не содержащим shell marker в имени и не экспортированным GUI process, может потребовать explicit profile setting.
- Ghost suggestion не является zsh ZLE/readline mirror; он строится Nexus providers и history cache.
- Exact foreground coloring отдельных path tokens внутри используемого Input abstraction не добавлено; безопасный exact-range diagnostic underline и validation chip сохранены.
- Полный SSH Manager 1.0 не завершён: Quick Connect, host folders/tags/favorites, dedicated changed-key dialog, drag-and-drop, robust resume/retry persistence, forwarding UI, sleep/wake recovery и Enhanced Remote остаются дальнейшими этапами.
- Полная приёмка базового/ergonomics ТЗ по latency, memory, TUI matrix и soak tests не выполнена и не заявляется.

## Что важно для следующей итерации

1. Сначала прогнать полный cargo gate на Mac и исправить любые API/borrow/rustfmt/Clippy ошибки без добавления новых features.
2. Подтвердить native titlebar/resizing и Git context в real GPUI/macOS runtime.
3. После green build решить, нужен ли собственный styled block selection model вместо opt-in plain-text mode.
4. Добавить deterministic integration tests для Ctrl+R focus/acceptance и prompt Up/Down через GPUI action dispatch.
5. Не начинать shell completion sidecar до отдельного security/performance spike; существующий cache-based completion должен оставаться baseline.
6. Продолжать SSH Manager по typed state machines, не парсить UI state из human stderr и не выполнять hidden remote shell operations.

## Использованные внешние технические источники

- GPUI 0.2.2 `WindowOptions`, `WindowBounds`, `TitlebarOptions`: https://docs.rs/gpui/0.2.2/gpui/
- GPUI Component title bar behavior: https://longbridge.github.io/gpui-component/docs/components/title-bar
- GPUI Component selectable text support: https://docs.rs/gpui-component/0.5.1/gpui_component/text/
- zsh history/options documentation: https://zsh.sourceforge.io/Doc/Release/Options.html
- Rust `std::env::split_paths`: https://doc.rust-lang.org/std/env/fn.split_paths.html
