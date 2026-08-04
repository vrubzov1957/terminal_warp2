# Nexus Terminal — отчёт по итерации 31

## Статус

**PARTIAL**

Изменения реализованы и прошли dependency-free проверки, проверку целостности manifest и повторную проверку из упакованного ZIP. Полная готовность не заявляется: в среде отсутствуют Rust/Cargo и macOS GPUI/AppKit runtime, поэтому компиляция, Clippy, Rust-тесты и фактическая проверка полноэкранного режима, системного открытия файлов, OpenSSH и SFTP не выполнены.

## Источник итерации

- Основной источник: `nexus-terminal-iteration-30-result.zip` — результат предыдущей, протестированной пользователем итерации.
- Дополнительный материал: `current-25.png` — визуальный источник проблем правой панели и Assistant.
- Постоянная ФС: `/workspace/projects/nexus-terminal/current` сохранена на состоянии итерации 30. Кандидат итерации 31 не повышен до `current`, поскольку нативные release-gates недоступны.

## Что сделано

### Правая панель, SSH и Workspaces

- Заменены чёрно-серые framework-кнопки верхней панели на компактные элементы в палитре Nexus.
- Верхние разделы теперь имеют и иконку, и подпись: `SSH`, `Workspaces`, `AI`.
- Сохранена фиксированная ширина правой панели 320 px; AI больше не может раздувать панель.
- При создании нового Project Workspace поле `Project Folder` автоматически получает CWD активной локальной terminal-вкладки.
- В SFTP browser скрыты действия, относящиеся только к списку SSH-хостов: поиск, открытие configuration folder и импорт `~/.ssh/config`.
- Добавлена явная кнопка `← Hosts`, возвращающая из SFTP browser к списку хостов и очищающая browser-only navigation/search state.
- Текст `Setup required` удалён. Ненастроенный Assistant обозначается красной рамкой и красным `!` на иконке настроек.

### Cmd+P / Cmd+Shift+F

- Enter и клик по результату используют системно ассоциированное приложение для файла или папки, без зависимости от наличия `zed`/`code` в GUI `PATH`.
- Корень поиска фиксируется при открытии режима и не меняется во время асинхронной активации результата.
- Текущий список, выбранная строка и scroll position сохраняются, пока system opener проверяется.
- Overlay закрывается только после успешного принятия цели системой; при ошибке остаётся открытым и показывает причину.
- Backspace при пустом поле или при курсоре в крайнем левом положении закрывает Search/Quick Open так же, как Escape, и возвращает отдельный Shell draft.
- Добавлен fallback маршрутизации Enter из `InputEvent`, чтобы focused composer не мог выполнить текст поиска как shell-команду.

### CWD, Unicode и длинные пути

- OSC 7 `file://` path percent-decode выполняется на границе terminal projection; `%D0...` больше не должен отображаться вместо кириллицы.
- Добавлен тест с путём `/Users/dev/Проект`.
- CWD chip ограничен по ширине и не вытесняет Git/другие элементы composer.
- Длинный путь сокращается Unicode-safe способом с многоточием посередине, сохраняя начало и конец пути.

### Private mode

- Команды Private mode по-прежнему не записываются в Nexus history.
- Передача в PTY отделена от semantic block text: в shell уходит один ведущий пробел, а в блоке остаётся исходная команда без искусственного пробела.
- Bundled zsh integration включает `HIST_IGNORE_SPACE`.
- Bundled Bash integration сохраняет существующий `HISTCONTROL` и добавляет `ignorespace`, только если отсутствуют `ignorespace`/`ignoreboth`.
- Workspace bootstrap не переписывается как private-команда: это product-owned startup flow, а не пользовательский приватный ввод.
- Нижнее поле ввода в Private mode получает отдельный нейтрально-серый фон.

### Startup и диагностика

- UX-этапы переименованы:
  - `Connecting to terminal` — создание/подключение terminal runtime;
  - `Warming up terminal` — ожидание shell integration / готовность fallback.
- Добавлены structured `tracing` события и длительности для:
  - запроса bootstrap;
  - worker completion;
  - разрешения shell profile;
  - подготовки managed profile;
  - открытия PTY;
  - spawn child;
  - готовности runtime workers;
  - присоединения runtime к GPUI pane;
  - первого snapshot;
  - переходов bootstrap state machine;
  - timeout прогрева shell integration.
- Устранён сброс общего bootstrap timer при attach, который мешал видеть реальное end-to-end время.

### Fullscreen

- Сохранены нативный `Window::toggle_fullscreen`, Escape и отдельная кнопка `Exit fullscreen`.
- Добавлены диагностические события входа/выхода из native fullscreen.
- Unsafe/private AppKit workaround для глобальных presentation options не добавлялся: pinned GPUI не предоставляет поддерживаемого API управления появлением menu bar. Фактическое поведение верхнего края остаётся обязательной проверкой на macOS.

## Изменённые и новые файлы

- `Cargo.lock` → зафиксирована уже используемая workspace-зависимость `percent-encoding` для `nexus-terminal`.
- `assets/shell-integration/nexus-bash-integration.bash` → сохранение пользовательского `HISTCONTROL` и включение `ignorespace`.
- `assets/shell-integration/nexus-zsh-integration.zsh` → включение `HIST_IGNORE_SPACE`.
- `crates/nexus-intelligence/src/lib.rs` → экспорт system-associated target opener.
- `crates/nexus-intelligence/src/open_target.rs` → общий canonicalization helper и отдельные checked/unchecked системные opener-функции.
- `crates/nexus-session/src/session.rs` → private PTY transport, shell-history suppression flag и startup timing logs.
- `crates/nexus-terminal/Cargo.toml` → подключение `percent-encoding`.
- `crates/nexus-terminal/src/projection.rs` → percent-decoding OSC 7 paths и Unicode test.
- `crates/nexus-ui/src/actions.rs` → Backspace action для Workspace Search boundary.
- `crates/nexus-ui/src/pane.rs` → устойчивое открытие search results, search root/state retention, private composer, CWD ellipsis, startup labels/logs и fullscreen diagnostics.
- `crates/nexus-ui/src/theme.rs` → отдельная private/incognito surface.
- `crates/nexus-ui/src/workspace.rs` → labeled side-panel tabs, Workspace CWD prefill, SFTP/host-list separation и Assistant settings warning badge.
- `scripts/static-validate.py` → актуализированы startup UX contracts.
- `scripts/validate-iteration-29.py` → сохранён старый acceptance intent с новым system opener/state marker.
- `scripts/validate-iteration-30.py` → сохранён acceptance intent после замены AI settings control и opener.
- `scripts/validate-iteration-31.py` → новый dependency-free acceptance suite текущей итерации.
- `docs/ITERATION_31_SEARCH_PRIVACY_SIDEBAR_STARTUP_2026-08-01.md` → инженерное описание и manual acceptance plan.
- `CHANGELOG.md` → запись итерации 31.
- `BUILD_AND_VALIDATION_NOTE.md` → обновлённые release-gates и ограничения среды.
- `MANIFEST.sha256` → пересобран manifest полного результата.

## Архитектурные решения для следующих итераций

1. Workspace Search/Quick Open используют OS association. Editor-aware `file:line` opener остаётся отдельным путём для semantic output targets.
2. Search root является частью состояния overlay. Асинхронная выдача и изменение активного CWD не могут переопределить цель уже открытого поиска.
3. Private mode не мутирует semantic command. History suppression — свойство transport envelope и shell policy.
4. Percent-decoding выполняется при разборе OSC 7, а ограничение длины — только в presentation layer.
5. Fullscreen остаётся нативным GPUI/AppKit flow. Platform-private вызовы не добавляются без отдельного macOS adapter, тестового стенда и rollback path.
6. До оптимизации startup необходимо получить реальные phase timings. UI delay нельзя приписывать shell, PTY или GPUI без измерений.
7. `current` в постоянной ФС не обновляется кандидатами, которые не прошли обязательные Rust/macOS release-gates.

## Проверки

| Команда / проверка | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/validate-iteration-28.py` | passed | Контракты topology/open-target/remote/sidebar предыдущей базы сохранены. |
| `python3 scripts/validate-iteration-29.py` | passed | Контракты top bar, search activation и SSH presence сохранены. |
| `python3 scripts/validate-iteration-30.py` | passed | Контракты SSH lifecycle, semantic IP, deletion и side panel сохранены. |
| `python3 scripts/validate-iteration-31.py` | passed | Новые search/privacy/encoding/sidebar/startup contracts найдены. |
| `python3 scripts/static-validate.py` | passed | 231 файл; TOML/plist, локальные зависимости, Rust delimiter scan, shell syntax, required assets и executable bits. |
| `python3 -m py_compile scripts/*.py` | passed | Python validators компилируются; созданные cache-файлы удалены перед упаковкой. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash syntax. |
| `bash -n assets/shell-integration/nexus-zsh-integration.zsh` | passed | zsh script прошёл общий shell syntax parser; live zsh отсутствует. |
| `bash -n scripts/*.sh` | passed | Shell scripts синтаксически корректны. |
| Bash interactive leading-space history fixture | passed | Public-команда попала в temporary history, private-команда с ведущим пробелом отсутствовала. |
| Cargo.lock package/dependency check | passed | `nexus-terminal` содержит `percent-encoding`. |
| `MANIFEST.sha256` verification | passed | Все 230 перечисленных файлов совпали по SHA-256. |
| `unzip -t nexus-terminal-iteration-31-result.zip` | passed | Ошибок compressed data нет. |
| Повторный manifest + iteration-31 validator после распаковки | passed | Архив самодостаточен и воспроизводит проверки. |
| `python3 scripts/validate-iteration-27.py` | failed | В исходном iteration-30 archive отсутствуют три legacy Addendum F документа; кодовый контракт текущей итерации не затронут. Файлы не синтезировались. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`. |
| `cargo check --workspace --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`. |
| Live GPUI/AppKit/OpenSSH/SFTP validation | not-run | Среда Linux, macOS runtime отсутствует. |
| Live zsh history validation | not-run | `zsh` отсутствует в среде. |

## Как собрать и запустить

На macOS из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=nexus_ui=info,nexus_session=info,nexus_ssh=info cargo run -p nexus-app
```

Эквивалентный обычный запуск проекта:

```bash
just run
```

Для dependency-free проверки:

```bash
python3 scripts/validate-iteration-31.py
```

## Как проверить вручную

1. Открыть локальную вкладку в каталоге с кириллицей и длинным путём. Проверить читаемый CWD с многоточием посередине и отсутствие сдвига Git/control chips.
2. Открыть `Cmd+P`, выбрать файл и папку, нажать Enter; повторить кликом. Проверить системно ассоциированное приложение/Finder.
3. Открыть `Cmd+Shift+F`, прокрутить результаты, активировать выбранный. Проверить, что список не перескакивает до успешного открытия.
4. В Search/Quick Open проверить Backspace при пустом query и при курсоре в позиции 0; Shell draft должен восстановиться.
5. Открыть SSH host → Files. Убедиться, что host search/config/import отсутствуют, а `← Hosts` возвращает к списку.
6. Открыть создание Workspace из локальной вкладки. `Project Folder` должен совпасть с её текущим CWD.
7. При ненастроенном AI убедиться, что текста `Setup required` нет, а settings icon имеет красный `!`.
8. Включить Private mode, выполнить уникальную команду, затем проверить Nexus history и shell history (`history`, history file после корректного завершения shell). Повторить для Bash и zsh.
9. Войти в native fullscreen. Проверить macOS menu bar при наведении к верхнему краю, traffic lights и оба выхода: нативный и `Exit fullscreen`.
10. Открыть новую вкладку с `RUST_LOG` из команды выше. Сопоставить `elapsed_ms`, `backend_ms`, `ui_elapsed_ms`, `overhead_ms` и timeout event с фактической задержкой.

## Известные ограничения

- Rust-код не прошёл реальную компиляцию/форматирование/Clippy/tests в этой среде.
- Нельзя подтвердить, что конкретная конфигурация macOS показывает menu bar и traffic lights на top-edge hover. Реализация использует native fullscreen, но результат зависит от GPUI/AppKit и системных настроек.
- Итерация добавляет измерения startup, но не заявляет устранение неизвестного 1–5-секундного bottleneck до получения target-Mac logs.
- System-associated opener не гарантирует переход к line/column для content-search result; это сознательно отделено от editor-aware semantic output opener.
- Shell-history suppression гарантирован для bundled Bash/zsh integration. Сторонний shell profile, который не загружает integration или переопределяет history options позже, требует отдельной проверки.
- Live SFTP/OpenSSH и системный file opener не могут быть проверены в headless Linux environment.

## Что важно для следующей итерации

- Приложить target-Mac startup log от `terminal bootstrap requested` до `terminal bootstrap phase changed` в `Ready`/fallback; без этого не оптимизировать этап вслепую.
- Зафиксировать macOS version, режим `Automatically hide and show the menu bar` и поведение native fullscreen при top-edge hover.
- Прислать результат четырёх Cargo release-gates. Любую ошибку компиляции исправлять поверх этого архива, не поверх старого `current`.
- Проверить Private mode в реальном interactive zsh и Bash с пользовательскими Oh My Zsh/Starship/history options.
- Проверить Quick Open/content-search на файлах, folders, Cyrillic paths и ассоциациях Finder/default applications.
