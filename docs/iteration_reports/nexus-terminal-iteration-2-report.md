# Nexus Terminal — отчёт по итерации 2

**Статус:** PARTIAL  
**Дата:** 29 июля 2026 года  
**Проект:** `nexus-terminal`  
**Источник кода:** `/workspace/projects/nexus-terminal/current` после итерации 1; нового основного архива в этой итерации не было  
**Результирующий архив:** `nexus-terminal-iteration-2-result.zip`  
**SHA-256 архива:** `347401379b7bd23c9852c2e1af25f355f1a7c1abd6ccca4a444e53aa5a94bfe8`

## Что сделано

### 1. Блоки выровнены по нижней границе

Для короткой истории блоков добавлен внутренний полноразмерный flex-контейнер с нижним выравниванием. Теперь несколько блоков располагаются непосредственно над закреплённым composer, а не у верхней границы окна. При переполнении сохраняется обычная вертикальная прокрутка сверху вниз. Composer по-прежнему находится вне scroll-контейнера и не вытесняется выводом.

### 2. Переработан SSH/SFTP file browser

Remote files теперь отображаются во вложенной визуальной поверхности внутри SSH Manager, а не как неструктурированный список панели.

Добавлено:

- заголовок выбранного host с адресом;
- отдельная маркировка `SFTP browser`;
- отображение home как `~`;
- текущий remote path с сокращением троеточием посередине;
- действия Back, Forward, Up и Refresh;
- локальная история навигации с лимитом 128 позиций;
- loading, empty и error states;
- типы объектов, размеры файлов и отдельная кнопка download;
- generation-bound обработка запросов, исключающая применение запоздавшего ответа после перехода в другую директорию;
- применение результата через обязательный request/reply channel, а не через ограниченный broadcast channel;
- защита от опасных и non-UTF-8 remote names: такие записи видны, но не доступны для перехода или загрузки, чтобы приложение не адресовало ошибочно родительский путь.

Server-side кнопка `zip` намеренно не добавлена. Запуск `zip/tar` через remote shell нарушил бы принятую границу structured SFTP, потребовал бы небезопасной сборки shell-команд и создал бы дополнительные сценарии переполнения remote disk/quota, зависания, orphaned temporary files и неоднозначной отмены. Безопасный вариант должен быть отдельной функцией folder download: рекурсивное перечисление через SFTP, предварительная оценка числа объектов и размера, подтверждение лимитов, потоковая упаковка в защищённую локальную временную директорию, progress/cancel и гарантированная очистка partial data.

### 3. Исправлено обнаружение и отображение Git context

Исправлена логика, из-за которой Git CWD мог считаться уже обработанным до фактического ответа worker-а. Теперь:

- successful refresh key фиксируется только после актуального успешного ответа;
- transient timeout/busy failures остаются повторяемыми;
- результат старого CWD не применяется к новому CWD;
- при stale response немедленно запрашивается актуальный контекст;
- одновременно выполняется не более одного Git request на pane;
- при смене CWD старый context очищается;
- composer показывает `detecting…`, branch или detached HEAD;
- показываются staged `+`, modified `~`, untracked `?`, conflicted `!`, operation state, stale marker и опциональные ahead/behind;
- default timeout увеличен с 300 до 1000 мс;
- после `env_clear()` Git получает явный безопасный `PATH`, включая стандартные macOS GUI locations `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`;
- секретные переменные окружения по-прежнему не передаются Git subprocess.

### 4. Добавлена обратная связь для существующих путей во вводе

Результаты безопасного path validation проецируются на точный диапазон существующего path token в native editor. Для существующего файла, директории, executable или symlink создаётся informational diagnostic. Диапазоны переводятся из UTF-8 byte offsets в editor positions с проверкой границ Unicode.

В текущем публичном API `gpui-component 0.5.1` нет внешнего API для произвольной замены foreground color отдельных диапазонов поверх встроенного tree-sitter highlighter. Поэтому реализована фактически видимая информационная подсветка через цветное diagnostic underline, без форка компонента и без второго редактора. Существующий path summary сохранён.

### 5. Исправлен hover вкладок

- вся вкладка стала одной hover group;
- крестик находится внутри вкладки;
- крестик невидим в обычном состоянии;
- крестик появляется только при hover вкладки;
- hover background применяется ко всей вкладке, включая область крестика;
- кнопка `+` занимает полную высоту tab bar, без верхнего и нижнего зазора в hit target.

### 6. Проверена архитектура terminal core

Переход с собственного VTE grid не потребовался. Активная terminal surface уже создаётся через `gpui_terminal::TerminalView`; `gpui-terminal 0.1.0` использует `alacritty_terminal 0.25.1` как terminal state engine.

Крейт `nexus-terminal` с зависимостью `vte` является параллельным semantic projection tap для OSC/block metadata. Он не владеет экраном, cursor, alternate screen или terminal rendering. В static validator добавлен architecture contract, который проверяет наличие `gpui-terminal`/`alacritty_terminal`, зависимость UI и создание `TerminalView`.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` — нижнее выравнивание timeline; generation-safe Git refresh; Git status UI; existing-path diagnostics; Unicode-range и Git-summary tests.
- `crates/nexus-ui/src/workspace.rs` — вложенный SFTP browser; navigation history; Back/Forward/Up/Refresh; loading/error states; stale-response generation; remote path display; tab hover и plus hit target; helper tests.
- `crates/nexus-ssh/src/sftp.rs` — unsafe/non-UTF-8 directory entries становятся non-operable; добавлен regression test.
- `crates/nexus-intelligence/src/git.rs` — explicit environment allowlist и macOS GUI-safe PATH; regression assertion.
- `crates/nexus-domain/src/config.rs` — default Git timeout 1000 мс.
- `config/nexus.example.toml` — пример Git timeout 1000 мс.
- `scripts/static-validate.py` — проверка terminal-core architecture contract.
- `docs/ITERATION_2_TIMELINE_SFTP_GIT_TABS_2026-07-29.md` — архитектурное описание итерации и решение по безопасному folder archive/download.
- `docs/IMPLEMENTATION_STATUS.md` — обновлён фактический статус UI/intelligence hardening.
- `BUILD_AND_VALIDATION_NOTE.md` — добавлена запись об итерации 2 и pending macOS gates.
- `CHANGELOG.md` — добавлен релизный раздел `0.3.3`.
- `MANIFEST.sha256` — пересчитан для полного состояния репозитория.

## Архитектурные решения для следующих итераций

1. `TerminalView`/`alacritty_terminal` остаётся authoritative terminal state. Semantic VTE projection не превращается во второй terminal core.
2. Composer остаётся отдельной закреплённой нижней областью; timeline заполняет оставшуюся высоту и сам отвечает за нижнее выравнивание короткого содержимого.
3. Remote filesystem остаётся typed SFTP API. UI не парсит `ls` и не строит произвольные remote shell commands.
4. SFTP browser применяет directory result только через generation-bound request/reply path. Broadcast events не должны обходить stale-response protection.
5. Unsafe/non-UTF-8 remote names не преобразуются в ложные operable paths.
6. Folder archive/download следует реализовывать локально поверх SFTP traversal и transfer engine, а не через server-side `zip`.
7. Git subprocess сохраняет `env_clear()` и allowlist; GUI PATH добавляется явно.
8. Native editor остаётся единственным владельцем draft. Path intelligence только декорирует editor snapshot и ничего не выполняет.
9. Exact Warp-like per-token foreground coloring потребует поддерживаемого decoration API либо локально поддерживаемого adapter/fork `gpui-component`; это не должно приводить к появлению второго command editor.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | PASSED | Проверено 158 файлов; workspace manifest `bf50e1baf8d3`. |
| `python3 -m compileall -q scripts` | PASSED | Python scripts синтаксически корректны; созданные cache directories удалены. |
| Python `tomllib` parse всех `*.toml` | PASSED | Успешно разобрано 17 TOML-файлов. |
| `bash -n` для shell integration и `scripts/*.sh` | PASSED | Shell syntax ошибок не содержит. |
| `sha256sum -c MANIFEST.sha256` в promoted `current` | PASSED | Все 157 записей manifest совпали. |
| `unzip -t nexus-terminal-iteration-2-result.zip` | PASSED | Повреждённых ZIP entries нет. |
| `sha256sum -c MANIFEST.sha256` после отдельной распаковки ZIP | PASSED | Содержимое архива соответствует manifest. |
| Проверка исключений архива | PASSED | Нет `.git`, `target`, `build`, `dist`, `node_modules`, caches, `*.pyc` и `*.log`. |
| `cargo fmt --all -- --check` | NOT-RUN | Команда была вызвана, но в execution environment отсутствует `cargo`/`rustfmt`: `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | NOT-RUN | В execution environment отсутствует `cargo`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | NOT-RUN | В execution environment отсутствует `cargo`/Clippy. |
| `cargo test --workspace --all-features` | NOT-RUN | В execution environment отсутствует `cargo`. |
| `just dev` | NOT-RUN | В execution environment отсутствует `just` и нет macOS GPUI runtime. |
| Native macOS UI/OpenSSH/SFTP manual matrix | NOT-RUN | Текущая среда Debian Linux без macOS window server, Keychain и целевого OpenSSH UI flow. |

## Как собрать и запустить на macOS

Из корня распакованного проекта:

```bash
xcode-select --install
rustup toolchain install 1.90.0 --profile minimal --component rustfmt,clippy
rustup override set 1.90.0
brew install just pkg-config
just bootstrap
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just dev
```

Для release build:

```bash
cargo build --release --workspace --all-features
```

## Ручная проверка

1. Запустить `just dev` в Git-репозитории.
2. Убедиться, что при двух-трёх блоках они расположены непосредственно над composer.
3. Выполнить достаточно команд для переполнения окна и проверить обычную прокрутку без смещения composer.
4. Проверить composer Git chips: сначала `detecting…`, затем branch и `clean` либо счётчики `+`, `~`, `?`, `!`.
5. Создать/изменить/untrack файлы и после завершения команды проверить обновление счётчиков.
6. Ввести существующий локальный путь, например `cat ./Cargo.toml`, и проверить informational underline на точном path token.
7. Навести курсор на tab: весь tab должен получить hover, крестик должен появиться внутри tab. После ухода курсора крестик должен исчезнуть.
8. Проверить hit target `+` по всей высоте tab bar.
9. Открыть сохранённый SSH host, затем `Files`.
10. Проверить host/address header, отображение `~`, middle ellipsis длинного пути, Back/Forward/Up/Refresh.
11. Быстро перейти в несколько директорий и убедиться, что медленный старый ответ не заменяет текущую директорию.
12. Скачать обычный файл и проверить Transfer Center и итог в `~/Downloads`.
13. Проверить директорию с большим числом файлов и необычными именами; unsafe/non-UTF-8 entries должны оставаться read-only.
14. Запустить remote `vim`, `htop`, `tmux`, выполнить resize и `Ctrl+C`; terminal capture должен оставаться совместимым.

## Известные ограничения

- Итерация не подтверждена компилятором Rust, rustfmt, Clippy и workspace tests в этой среде.
- Нативный macOS runtime не проверен; возможны API/layout проблемы, которые проявятся только после `just dev`.
- Existing-path feedback использует diagnostic underline, а не полноценную замену foreground color path token.
- Remote directory rows пока materialize-ятся напрямую; production target в 10 000 entries требует виртуализации списка и отдельного performance test.
- Folder download/archive не реализован. Remote shell `zip` сознательно не добавлен из-за security/reliability рисков.
- Transfer destination для download остаётся `~/Downloads`; native save dialog и conflict UX требуют дальнейшей реализации.
- Полный SSH Manager 1.0 по ТЗ всё ещё не закрыт: host-key native dialogs, comprehensive Keychain flow, transfer recovery/resume, forwarding hardening, sleep/wake/reconnect matrix и 24-hour soak требуют следующих итераций.
- Exact release performance budgets и compatibility matrix не измерялись.

## Что важно для следующей итерации

1. Первым действием прогнать все Rust gates на macOS и исправить реальные compiler/rustfmt/Clippy/test результаты.
2. Проверить визуальное нижнее выравнивание при resize и после больших completed blocks.
3. Провести manual Git matrix для обычного repo, worktree, detached HEAD, merge/rebase и directory вне repo.
4. При необходимости реализовать поддерживаемый custom decoration layer для foreground-color path tokens, не заменяя `NativeInputEditor`.
5. Виртуализировать remote directory list и добавить 10 000-entry fixture.
6. Спроектировать safe folder download как SFTP traversal + local archive с лимитами, progress/cancel и cleanup.
7. Доработать download conflict/save-destination UX и transfer retry/cancel states.
8. Продолжить обязательные требования SSH Manager 1.0 без перехода к этапам Infra-as-Files и Project Workspaces до закрытия Gate C.
