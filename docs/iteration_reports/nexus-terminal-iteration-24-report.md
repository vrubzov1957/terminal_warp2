# Nexus Terminal — отчёт по итерации 24

## Статус: PARTIAL

Кандидат итерации 24 подготовлен как полное состояние репозитория. Исправлены сломанная прокрутка виртуализированного Git Review, потеря PTY-control input при сохранённом command bar и нестабильный переход startup/fallback приблизительно через шесть секунд после открытия локальной вкладки.

Статус остаётся PARTIAL, поскольку в среде сборки отсутствуют `cargo`, `rustc`, `rustfmt` и macOS AppKit/Metal/GPUI runtime. Поэтому кандидат не перенесён в `/workspace/projects/nexus-terminal/current/` и не заявляется как скомпилированный или runtime-проверенный.

## Исходная точка

- Основной источник: сохранённый кандидат `/workspace/projects/nexus-terminal/work/iteration-23-source`, который соответствует архиву результата предыдущей итерации.
- Новый основной архив в этой итерации не передавался.
- Текст наблюдений пользователя является заданием итерации 24.
- Ранние ТЗ и архив `archive_v20.zip` не смешивались повторно с актуальным срезом.

## Что сделано

### Git Review

- `gpui::uniform_list` сохранён как единственный владелец вертикального virtual scroll state.
- Удалён `overflow_hidden()` непосредственно с `UniformList`; clipping остаётся на ограниченном по высоте родительском detail pane.
- Сохранены `UniformListScrollHandle`, fixed-height rows и материализация только видимого диапазона.
- Добавлен статический контракт, не позволяющий вернуть конфликтующий overflow на list scroll owner.

### Выполняющиеся команды и PTY input

- Введён гибридный режим: быстрые команды до одной секунды сохраняют геометрически стабильный заблокированный command bar.
- Если команда продолжает работать после одной секунды, автоматически открывается и фокусируется настоящий `TerminalView`.
- После handoff весь ввод проходит через существующий terminal encoder и PTY writer, а не через частичную имитацию в native composer.
- В коротком grace-window напрямую поддержаны `Ctrl+C` (ETX), `Ctrl+Z` (SUB) и `Ctrl+\` (FS).
- Кнопки `Terminal input` и `Interrupt` сохранены.
- Добавлена action binding `InterruptRunningCommand` для `NexusBusyPrompt`.

### Настройка поведения

- В `TerminalConfig` добавлен persisted-параметр `keep_command_bar_for_short_commands`, default `true`.
- В Settings → General добавлен iOS-style toggle «Keep command bar for short commands».
- При выключенной настройке local command сразу открывает terminal capture без grace period.

### Загрузка PTY и startup/fallback

- Native input теперь реально недоступен, пока session bootstrap не достиг verified `Ready` и session handle отсутствует.
- В заблокированном поле показывается `Terminal is loading…`.
- Введено состояние `ClassicFallbackReady`: по истечении integration grace приложение больше не переключает весь pane автоматически на потенциально пустой terminal capture.
- Вместо этого сохраняется стабильная timeline/composer geometry и показывается явная кнопка `Open terminal`.
- Если поздний verified native prompt приходит после timeout, UI переходит к обычному editor без промежуточной пустой полноэкранной поверхности.
- Workspace bootstrap корректно прекращается с понятной причиной, если доступен только explicit classic fallback.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `CHANGELOG.md` | Добавлен scope версии 0.3.24. |
| `README.md` | Описаны scrollable virtual Git Review и hybrid PTY handoff. |
| `MANIFEST.sha256` | Пересобран checksum manifest полного репозитория. |
| `config/nexus.example.toml` | Добавлен пример новой terminal-настройки. |
| `crates/nexus-domain/src/config.rs` | Добавлен persisted `keep_command_bar_for_short_commands`. |
| `crates/nexus-ui/src/actions.rs` | Добавлено действие и Ctrl+C binding для busy command bar. |
| `crates/nexus-ui/src/pane.rs` | Исправлены Git scroll ownership, command handoff, control characters, loading/fallback state и bootstrap guards. |
| `crates/nexus-ui/src/workspace.rs` | Добавлен General toggle новой настройки. |
| `docs/IMPLEMENTATION_STATUS.md` | Зафиксировано состояние итерации 24. |
| `docs/ITERATION_24_GIT_SCROLL_PTY_HANDOFF_STARTUP_STABILITY_2026-08-01.md` | Архитектурное описание и manual acceptance. |
| `docs/VALIDATION_REPORT.md` | Добавлены результаты проверок итерации. |
| `scripts/static-validate.py` | Добавлены iteration-24 invariants. |

## Архитектурные решения для следующих итераций

1. `UniformList` владеет scroll state; overflow clipping задаётся контейнеру с фиксированной доступной высотой, а не самому list element.
2. Native command editor не дублирует terminal input protocol. После короткой UX-задержки интерактивная/долгая команда всегда получает настоящий terminal surface.
3. До handoff разрешены только критические process-control bytes; полный набор keyboard semantics остаётся у `TerminalView`.
4. Startup timeout не должен автоматически менять всю визуальную модель pane. Classic fallback становится explicit user transition.
5. Composer считается интерактивным только при verified bootstrap `Ready` и наличии session handle.
6. Настройка short-command bar меняет только момент handoff и не создаёт второй источник PTY state.

## Проверки

| Команда / проверка | Результат | Причина / вывод |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 205 файлов; TOML/plist, local dependencies, Rust delimiter scan, shell assets и iteration 17–24 contracts прошли. |
| Parse всех `*.toml` через Python `tomllib` | passed | Включая новую terminal-настройку. |
| `bash -n` для shell integration | passed | Bash и zsh integration files синтаксически допустимы для Bash parser. |
| `python3 scripts/git-review-stress-fixture.py --force /tmp/nexus-git-review-iteration24-fixture` | passed | Создан и подтверждён diff `+2000 / -400`, 2408 patch lines. |
| `git diff --no-index --check` | passed | Whitespace errors отсутствуют. Exit 1 обусловлен наличием ожидаемых различий. |
| Secret pattern scan | passed | Common API/private-key markers не найдены. |
| `sha256sum -c MANIFEST.sha256` | passed | Все 204 repository entries совпадают. |
| Artifact hygiene | passed | Нет `target`, build/dist, node_modules, `__pycache__`, `.pyc`, логов или `.DS_Store`. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` отсутствуют. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain отсутствует. |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует. |
| macOS GPUI scroll/input/startup test | not-run | Требуются AppKit/Metal, реальный PTY и target Mac. |

## Как собрать и запустить

На macOS 14+ Apple Silicon из корня распакованного репозитория:

```bash
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.90.0

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Либо:

```bash
just run
```

## Как проверить вручную

1. Создать fixture: `python3 scripts/git-review-stress-fixture.py --force /tmp/nexus-git-review-iteration24-fixture`.
2. Открыть fixture в Nexus, нажать `+−`, прокрутить diff от начала до конца wheel и trackpad.
3. Выполнить `pwd`: command bar не должен заметно прыгать.
4. Выполнить `ping 8.8.8.8`: через одну секунду должен открыться terminal capture; `Ctrl+C` завершает процесс.
5. Выполнить `sleep 10` и нажать `Ctrl+C` в первую секунду: interrupt должен пройти до автоматического handoff.
6. Проверить `Ctrl+Z` и `Ctrl+\` в grace-window на тестовой foreground-команде.
7. Отключить General → Keep command bar for short commands: terminal capture должен открываться сразу.
8. Открыть новую вкладку и печатать до готовности PTY: поле не должно принимать текст, label — `Terminal is loading…`.
9. Задержать/отключить shell integration: через fallback grace pane не должен исчезать; должна появиться кнопка `Open terminal`.
10. Проверить Vim/htop/tmux/ssh/sudo/REPL: после terminal handoff ввод и resize должны работать через обычный capture path.

## Известные ограничения

- Rust type correctness и форматирование не подтверждены toolchain-ом в этой среде.
- Wheel/trackpad routing исправлен по GPUI scroll ownership contract, но фактическое поведение должно быть подтверждено на macOS.
- Односекундный handoff требует ручного UX-подтверждения на быстрых password prompts и REPL.
- Прямые `Ctrl+Z`/`Ctrl+\` до handoff зависят от GPUI key naming; после handoff эти комбинации обрабатывает настоящий terminal encoder.
- Таймер handoff создаётся на command-mode transition и хранится в pane task set; долгий soak должен подтвердить отсутствие нежелательного накопления completed tasks.
- Explicit classic fallback требует одного пользовательского клика, если shell integration действительно отсутствует. Это осознанная цена устранения случайного blank-pane transition.

## Что важно для следующей итерации

1. Сначала прогнать Rust 1.90 quality gates и исправить любые compiler/Clippy failures.
2. На macOS проверить wheel + trackpad Git scrolling и FPS на fixture `+2000/-400`.
3. Проверить `ping`, `sleep`, sudo, REPL, ssh, fzf, Vim/tmux и terminal process-control combinations.
4. Воспроизвести прежний flash на 20–30 новых вкладках и подтвердить отсутствие automatic capture switch.
5. При необходимости заменить хранение завершённых one-shot tasks на pruning/cancellable slot после runtime profiling, а не заранее.
