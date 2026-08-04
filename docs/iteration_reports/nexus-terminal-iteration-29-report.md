# Nexus Terminal — Iteration 29 Report

## Статус: PARTIAL

Исходная точка: `archive_v28.zip`.

Кандидат реализации собран полностью, статически проверен и упакован. Он не перенесён в постоянный `current`, поскольку в рабочей среде отсутствуют Rust 1.97.1/Cargo и macOS runtime; обязательные native build/runtime gates остаются непроверенными.

## Что сделано

### Верхняя панель и вкладки

- Верхняя панель теперь заранее резервирует ширину для системной drag-зоны, `+`, fullscreen, mascot, переключателя боковой панели и круглой кнопки профиля/Settings.
- Обычные вкладки и временная вкладка Settings делят только оставшееся пространство и прокручиваются внутри собственного горизонтального контейнера.
- Синий индикатор вкладки больше не зависит от любого repaint/generation. Он появляется только при изменении содержательной активности блока/startup в неактивной вкладке и очищается при активации.
- Cursor-only repaint и изменение номера snapshot сами по себе не создают unread-состояние.

### Workspace Search и Quick Open

- `Cmd+P` и `Cmd+Shift+F` используют один проверяемый local-target adapter.
- Клик и `Enter` сохраняют текущие результаты и выбранную строку, пока editor/platform launcher проверяется вне UI thread.
- Немедленный non-zero launcher exit оставляет picker открытым и показывает ошибку; выбор и окно результатов не сбрасываются.
- Launcher, который остаётся жив после короткого окна проверки, считается принявшим запрос и не завершается Nexus.
- На время открытия отменяется только дальнейшая выдача текущего search request; уже показанные результаты остаются на месте.
- Search/Quick Open закрываются по `Esc`, пустому `Backspace` и `Backspace` при caret в позиции 0, с восстановлением отдельного Shell draft.

### SSH presence и управление сессиями

- В UI разделены два состояния: reusable OpenSSH ControlMaster и конкретные SSH terminal panes.
- Статусы host card:
  - `connected` — существует живой SSH pane и master доступен;
  - `session ended` — pane завершён, но master ещё доступен;
  - `archived` — существует только dormant/restored tab;
  - `ready` — master доступен, но terminal pane нет;
  - `offline`/`failed`/`reconnecting` и другие broker states имеют приоритет при фактической потере соединения.
- После `exit` pane lifecycle меняет карточку через parent topology projection, не дожидаясь ручного обновления списка.
- `Open` выбирает существующую живую вкладку, активирует archived вкладку либо пересоздаёт завершившуюся сессию в той же вкладке.
- `New` всегда создаёт дополнительный SSH terminal channel.
- Состояние панели обновляется по событиям OpenSSH broker и по bounded topology clock; unrelated tabs не затрагиваются.

### SFTP и Remote Edit

- После завершённого upload обновляется текущая удалённая директория, если она является parent загруженного remote path.
- Тот же refresh выполняется после успешного Remote Edit save-back.
- Refresh проходит через существующий generation-bound directory pipeline, поэтому поздний ответ старого запроса не может заменить новую директорию.

### Подсветка адресов SSH

- Host inventory использует уже типизированные поля `username`, `hostname`, `port`, alias.
- IPv4/IPv6 определяется через `std::net::IpAddr` один раз при построении небольшой host card; адрес получает пастельно-бирюзовый акцент.
- IPv6 визуально заключается в квадратные скобки перед отображением нестандартного порта.
- Regex по terminal viewport, per-cell scan и дополнительная работа terminal renderer не добавлялись.

### Правая панель

- Полноширинные `+ SSH Server` и `+ Workspace` центрированы.
- SSH toolbar: открыть папку конфигурации, показать/скрыть поиск, импортировать `~/.ssh/config`.
- Workspaces toolbar: показать/скрыть поиск и refresh.
- Большие текстовые кнопки Import/Refresh удалены.
- Реализован существовавший service pipeline `forget_project_workspace`: действие доступно только без открытой/dormant вкладки и удаляет лишь локальную registry entry, не меняя `.nexus/workspace.toml`.

### Дополнительное

- Idle mascot frame hold приведён к установленному animation budget.
- Добавлены iteration-29 contracts, документация, changelog и обновлён checksum manifest фактического содержимого репозитория.

## Изменённые и новые файлы

- `crates/nexus-intelligence/src/open_target.rs` — checked local target activation и immediate launcher failure detection.
- `crates/nexus-intelligence/src/lib.rs` — экспорт нового target adapter.
- `crates/nexus-ssh/src/store.rs` — единый resolver папки Infrastructure Workspace с SSH-конфигурациями.
- `crates/nexus-ssh/src/lib.rs` — экспорт resolver.
- `crates/nexus-ui/src/pane.rs` — Search/Quick Open activation, backspace escape, meaningful unread revision, tab-active contract.
- `crates/nexus-ui/src/workspace.rs` — title-bar budget, SSH pane/master projection, Open/New UX, SFTP refresh, host address rendering, compact toolbars, Workspace forget.
- `assets/mascot/nexus-mascot.toml` — более редкий idle-frame transition.
- `scripts/validate-iteration-29.py` — source-level acceptance checks.
- `docs/ITERATION_29_TOP_BAR_SEARCH_SSH_PRESENCE_SIDEBAR_2026-08-01.md` — решения и native acceptance checklist.
- `docs/IMPLEMENTATION_STATUS.md` — состояние итерации.
- `CHANGELOG.md` — пользовательские изменения 0.3.29.
- `MANIFEST.sha256` — актуальные hashes и file list кандидата.

## Архитектурные решения для следующих итераций

1. Fixed title controls не входят в tab flex budget. Новые обязательные controls должны добавляться в явный reserved-width contract.
2. Unread — доменное состояние «невидимая содержательная активность», а не snapshot generation, cursor blink или tab age.
3. Search target открывается через shared adapter. UI не должен напрямую вызывать editor-specific commands и не должен закрывать picker до отсутствия immediate failure.
4. OpenSSH master availability и terminal session liveness — разные сущности. Нельзя маркировать host `connected` только по ControlMaster.
5. SSH `Open` и `New` имеют разные intent: reuse/reconnect preferred tab против обязательного нового channel.
6. SFTP directory refresh является следствием confirmed write event и использует тот же stale-generation protection, что ручная навигация.
7. Подсветка structured host address выполняется на уровне host view model. Terminal-output IP recognition остаётся отдельной будущей функцией Output Interaction.
8. Project Workspace forget изменяет только local device registry. Удаление project-owned config требует отдельного destructive flow.

## Проверки

| Команда / проверка | Результат | Примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 537 source files, workspace manifest contract passed |
| `python3 scripts/validate-iteration-28.py` | passed | previous iteration contracts preserved |
| `python3 scripts/validate-iteration-29.py` | passed | new source contracts and delimiter validation |
| `python3 -m compileall -q scripts` | passed | Python scripts parse/compile |
| TOML/JSON/plist parse | passed | all repository data/config files parsed |
| `bash -n` for shell/Bash integration scripts | passed | syntax validation |
| `git diff --check` | passed | no whitespace errors |
| `MANIFEST.sha256` full verification | passed | 225 actual repository files covered |
| secret-pattern scan | passed | no likely API/private-key material found outside docs/lockfile |
| Git Review fixture `+2000/-400` | passed | exact numstat; 2405 patch lines |
| `cargo fmt --all -- --check` | not-run | Cargo/rustfmt unavailable in assembly environment |
| `cargo check --workspace --all-targets` | not-run | Cargo unavailable |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Cargo/Clippy unavailable |
| `cargo test --workspace --all-features` | not-run | Cargo unavailable |
| `zsh -n` | not-run | zsh unavailable |
| `shellcheck` | not-run | shellcheck unavailable |
| GPUI/AppKit launch and interaction | not-run | requires macOS GUI runtime |
| OpenSSH/SFTP/Remote Edit/Finder DnD | not-run | requires macOS and a test SSH host |

## Как собрать и запустить

На macOS из корня репозитория:

```bash
rustup toolchain install 1.97.1 --profile minimal --component rustfmt --component clippy
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run
```

Если `just` отсутствует:

```bash
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

## Ручная проверка

1. Открыть много вкладок и убедиться, что mascot, side-panel toggle и круглая кнопка профиля/Settings не исчезают; tab strip прокручивается отдельно.
2. Запустить output в неактивной вкладке: появляется одна синяя точка. Переключиться на вкладку: точка исчезает. Cursor blink/repaint не должен создавать её снова.
3. Проверить `Cmd+P` для файла и директории, `Cmd+Shift+F` для content match, клик и `Enter`; файл должен открыться, а source location — передаться поддерживаемому editor CLI.
4. Проверить несуществующий/сломанный launcher: picker, selection и текущая видимая группа результатов остаются на месте.
5. Проверить `Esc`, пустой Backspace и Backspace с caret в позиции 0; исходный Shell draft восстанавливается.
6. Подключиться к SSH, выполнить `exit`: card меняется с `connected` на `session ended`. `Open` пересоздаёт channel в этой вкладке, `New` создаёт дополнительную.
7. Разорвать сеть/ControlMaster: broker status должен стать offline/degraded и перекрыть stale live-pane label.
8. Выполнить Finder drag-and-drop upload в открытую SFTP directory: после completed transfer файл появляется без ручного Refresh.
9. Изменить remote file через локальный editor и сохранить: после confirmed save-back matching directory обновляется.
10. Проверить toolbar SSH: folder/search/import; Workspaces: search/refresh; centred add cards; Workspace forget не трогает project file.
11. Проверить IPv4, IPv6 и hostname: только IP получает пастельно-бирюзовый акцент, IPv6+port читается однозначно.

## Известные ограничения

- Native compilation и GPUI type compatibility не доказаны без Rust toolchain.
- Checked target opening обнаруживает immediate launcher failure, но не может подтвердить, что стороннее GUI-приложение действительно отрисовало окно.
- Network-loss latency зависит от OpenSSH ControlMaster probe; закрытие конкретной terminal session отражается быстрее через pane lifecycle.
- IP highlighting реализован только для structured SSH inventory. Распознавание IP в произвольном terminal output не входит в эту итерацию.
- SFTP watcher/save-back и Finder DnD требуют реального macOS/OpenSSH dogfood.
- Изменение constants/geometry в title bar требует ручной проверки на narrow window, fullscreen, Retina scaling и mascot disabled/enabled.

## Что важно для следующей итерации

- Сначала прогнать все Cargo gates и устранить любые GPUI/API ошибки на основе реального compiler output.
- Снять короткий trace при crowded tabs и background output, чтобы подтвердить отсутствие лишних parent repaints/topology writes.
- Проверить Open/New на одном host с несколькими terminal channels и корректность выбора preferred live tab.
- Проверить atomic-save editors для Remote Edit и refresh после upload в nested remote directories.
- Не расширять terminal-output pattern recognition до отдельного bounded/damage-aware Output Interaction этапа.
