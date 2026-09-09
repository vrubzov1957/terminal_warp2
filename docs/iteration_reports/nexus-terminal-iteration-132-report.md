# Nexus Terminal — iteration 132 report

Status: **PARTIAL**

## Baseline и роль входных материалов

В тексте задания был назван `nexus_v130.zip`, но фактически в текущей итерации загружен единственный основной архив `nexus_v131.zip`; внутри него последним отчётом является iteration 131. Поэтому `nexus_v131.zip` использован как фактический current/baseline. `nexus_screen.png` использован как reference текущей компоновки top bar, `termius_screen.png` — только как визуальный reference менеджера хостов; код/архитектура из reference не переносились.

Статус не повышен до SUCCESS: реализация завершена на уровне исходников и regression tests, но в среде отсутствуют `cargo`, `rustc` и `rustfmt`, поэтому Rust compile/clippy/tests и target-macOS GPUI manual run здесь недоступны. Canonical `scripts/check.sh` также останавливается до Rust gates на уже существующем baseline failure `scripts/static-validate.py`; modified и pristine v131 дают идентичный static-validation output.

## Что сделано

### 1. Добавлен отдельный виртуальный экран Hosts

- В top bar добавлена фиксированная кнопка **Hosts** справа, непосредственно рядом с fullscreen control; она не участвует в draggable terminal-tab strip и не уменьшает tab area без соответствующего reserve в width budget.
- Добавлен `WorkspaceScreen::Hosts`: terminal panes при открытом менеджере помечаются неактивными так же, как при Settings; `Cmd+W`/CloseTab возвращает из Hosts в терминал, не закрывая активную terminal tab.
- Hosts page не зависит от состояния правой terminal side panel и использует отдельный search state, поэтому запрос из полноэкранного менеджера не оставляет скрытый фильтр в компактной SSH side panel.

### 2. Реализован Termius-like connection-manager layout

- Слева добавлена постоянная navigation rail: Hosts, Keychain, Port Forwarding, Snippets, Known Hosts, Logs и возврат в terminal.
- Hosts — рабочий раздел. Остальные разделы в этой итерации намеренно являются честными placeholder surfaces без фальшивых действий; существующие backend boundaries не подменены моками.
- Вверху Hosts добавлен постоянно видимый быстрый поиск, работающий по display name, hostname/address, username, SSH config alias, folder, tags и сохранённому/inferred OS label.
- Добавлены быстрые действия **Import SSH config**, **Config folder**, **New host**.
- Saved hosts отображаются responsive карточками с адресом, connection/session status, количеством live/archived/ended tabs, folder/tags, favorite и edit action.
- Favorites сортируются первыми, затем учитывается `last_connected_at`, затем имя; тот же порядок применяется при initial load, refresh и `HostsChanged`.

### 3. Добавлены OS badges с цветом и runtime-aware определением

- В SSH host model добавлен `SshHostPlatform`: Auto, Linux, Ubuntu, Debian, Fedora, RHEL, CentOS, Alpine, Arch, macOS, Windows.
- Для host card используются distinct OS badge/icon/color и readable platform label.
- Для `Auto` manager сначала использует уже верифицированный `remote_platform` активной enhanced SSH pane, если он есть; затем безопасные hints из host inventory (label/hostname/alias/folder/tags). Не выполняется скрытый network probe только ради иконки.
- Явно выбранный пользователем OS всегда имеет приоритет над runtime/inference.
- `PaneView` получил read-only accessor к уже существующей shell-integration remote platform metadata; нового source of truth не создано.

### 4. Полный CRUD host editor интегрирован как правая drawer-панель

- New/Edit открываются в правой drawer поверх Hosts page, в стиле reference UI.
- Редактор теперь покрывает Label, Hostname, Port, Username, Folder, Tags, OS, Favorite и существующий Enhanced Bash blocks mode.
- Save использует существующий `SshService::save_host`, а не отдельное хранилище/обход service boundary.
- Delete сохраняет существующую double-confirm policy и запрет удаления host definition, пока для него существуют tabs.
- Favorite toggle на карточке сохраняется через тот же SSH service и не мутирует runtime session profile.
- Компактная SSH side panel также получила Folder, Tags, OS и Favorite, чтобы два UI entry point не расходились по editable host data.

### 5. OS metadata сохранена совместимо с file-backed infrastructure authority

- `platform` хранится в существующем per-host TOML рядом с остальными presentation/config fields; SQLite runtime по-прежнему не становится configuration authority.
- Поле `platform` имеет serde default `Auto`, поэтому host files из v131 без этого поля продолжают читаться.
- Schema version не повышалась: изменение additive/optional, а старый reader Serde также игнорирует неизвестное поле, то есть отдельная migration boundary не требуется.
- Legacy SQLite import получает `Auto` и дальше следует обычному file-backed save path.
- Folder по-прежнему кодируется расположением host file внутри Infrastructure Workspace и не дублируется в TOML.

### 6. Добавлены regression tests

- Persist/round-trip OS platform в host TOML.
- Backward compatibility host file без `platform` → `Auto`.
- Manager search по name/address/folder/tag/alias/platform.
- Runtime remote-platform mapping и приоритет explicit platform над runtime metadata.
- Auto inference из inventory hints.
- Tag parser: trim, case-insensitive deduplication и bounded count.

## Изменённые / новые файлы

- `crates/nexus-ssh/src/model.rs` → typed `SshHostPlatform`, поле platform в `SshHost`/`SshHostDraft`, backward-compatible serde default.
- `crates/nexus-ssh/src/lib.rs` → публичный export `SshHostPlatform` для UI/service consumers.
- `crates/nexus-ssh/src/store.rs` → file-backed platform persistence/read/legacy default и compatibility tests.
- `crates/nexus-ssh/src/openssh.rs` → обновлён test host literal под расширенную модель.
- `crates/nexus-ui/src/pane.rs` → read-only accessor существующей verified remote platform metadata для manager badge.
- `crates/nexus-ui/src/workspace.rs` → Hosts virtual screen/top-bar entry, navigation rail, search/cards/editor drawer, CRUD/favorite wiring, OS badge logic, side-panel form parity и UI regression helpers/tests.
- `docs/iteration_reports/nexus-terminal-iteration-132-report.md` → отчёт текущей итерации.
- `MANIFEST.sha256` → регенерируется после финальной сборки iteration artifact.

Новых зависимостей не добавлено.

## Важные архитектурные решения

Новый ADR не создавался: изменение остаётся внутри boundaries ADR-0019 (file-backed Infrastructure Workspace как SSH configuration authority) и ADR-0021 (side panel как navigation/config surface, а не отдельная session hierarchy).

1. **Hosts — отдельный virtual screen, а не новый terminal tab kind.** Это сохраняет lifecycle terminal panes и не смешивает host inventory с session hierarchy.
2. **Один SSH service и одна host form state machine для двух представлений.** Full-page manager и compact side panel используют существующие save/delete/import/connect paths; параллельного store или дублирующего CRUD нет.
3. **Full-page search отделён от side-panel search.** Это предотвращает невидимую фильтрацию compact list после возврата из Hosts.
4. **OS — presentation/config metadata в host file.** Runtime platform может улучшить Auto badge, но не переписывает host definition автоматически и не становится authoritative конфигурацией.
5. **Explicit user selection имеет приоритет.** Runtime metadata используется только для `Auto`, чтобы активная сессия не переопределяла намеренно заданный badge.
6. **Неактивные Termius-like sections не притворяются готовыми.** Keychain/Forwarding/Snippets/Known Hosts/Logs оставлены как clearly-labeled placeholders до отдельной итерации, без фиктивных side effects.

## Checks

| Команда / проверка | Статус | Результат / причина |
|---|---|---|
| `TERM=dumb python3 scripts/static-validate.py` | **failed (pre-existing baseline)** | Modified v132 candidate и pristine v131 завершаются rc=1 с одинаковыми четырьмя сообщениями: stale local dependency entries в `Cargo.lock` (`nexus-app`, `nexus-domain`, `nexus-session`) и старый iteration-22 mascot marker. Diff outputs = empty. |
| `TERM=dumb ./scripts/check.sh` | **failed (pre-existing baseline)** | Canonical check останавливается на первом `scripts/static-validate.py`, до остальных validators и Rust gates; причина та же, что на pristine v131. |
| `git diff --no-index --check /mnt/data/nexus_pristine_v131 /mnt/data/nexus_work` | **passed (whitespace diagnostics)** | Команда возвращает rc=1 из-за наличия ожидаемых различий деревьев; whitespace diagnostics отсутствуют. |
| `./scripts/cargo-nexus.sh fmt --all -- --check` | **not-run** | Wrapper rc=127: `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Wrapper rc=127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Wrapper rc=127: `cargo: command not found`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Wrapper rc=127: `cargo: command not found`. |
| Target macOS GPUI build/run/manual interaction | **not-run** | Текущая среда не является target Mac GUI environment и не содержит Rust toolchain. |
| `sha256sum -c MANIFEST.sha256` | **passed** | Финальный manifest регенерирован после report; проверены 717/717 tracked repo files (сам manifest исключён из собственного списка). |

Дополнительный запуск downstream Python validators из `scripts/check.sh` отдельно от упавшего первого gate был начат только как diagnostic probe, но не завершился в лимит среды; он не считается passed и не используется как доказательство корректности этой итерации.

## Точные команды build / run / manual verify

На target Mac из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
./scripts/cargo-nexus.sh fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build -p nexus-app
just dev
```

Focused tests после доступности Rust toolchain:

```bash
./scripts/cargo-nexus.sh test -p nexus-ssh round_trip_host_as_toml_without_runtime_data
./scripts/cargo-nexus.sh test -p nexus-ssh host_file_without_platform_remains_backward_compatible
./scripts/cargo-nexus.sh test -p nexus-ui ssh_host_manager_searches_name_address_folder_tags_alias_and_platform
./scripts/cargo-nexus.sh test -p nexus-ui ssh_host_runtime_platform_maps_verified_remote_metadata
./scripts/cargo-nexus.sh test -p nexus-ui ssh_host_platform_auto_infers_inventory_hints_but_explicit_value_wins
./scripts/cargo-nexus.sh test -p nexus-ui ssh_host_tag_parser_trims_deduplicates_and_bounds_input
```

Manual verify iteration 132:

1. Запустить Nexus и убедиться, что в правой части top bar рядом с fullscreen control есть фиксированный `Hosts`; terminal tabs по-прежнему располагаются/скроллятся корректно.
2. Открыть `Hosts`: должна появиться отдельная page surface с левой navigation rail и Hosts inventory. Нажатие `Cmd+W` должно вернуть в активную terminal tab, не закрывая её.
3. Переключить Keychain / Port Forwarding / Snippets / Known Hosts / Logs: должны открываться явно обозначенные placeholder surfaces без фиктивных операций; возврат в Hosts восстанавливает inventory.
4. В поиске проверить display name, hostname/IP, `user@host:port`, SSH alias, folder и tag. Затем вернуться в terminal SSH side panel: её list не должен оставаться скрыто отфильтрованным full-page query.
5. Нажать `New host`, заполнить Label/Hostname/Port/Username/Folder/Tags, выбрать Ubuntu, Favorite и при необходимости Enhanced mode; сохранить. Карточка должна появиться вверху favorites, с Ubuntu badge/color и metadata chips.
6. Открыть созданный per-host TOML в Infrastructure Workspace: `platform = "ubuntu"` должен быть сохранён, секретов/`keychain_ref` там быть не должно; folder должен оставаться частью пути host file.
7. Нажать edit на карточке, изменить folder/tags/OS/favorite и сохранить; убедиться, что definition обновилась через file-backed store и карточка пересортировалась. Delete должен требовать повторного подтверждения, а host с существующими tabs не должен удаляться.
8. Для host с `platform = Auto` подключиться в Enhanced mode к Ubuntu/Debian/Fedora/macOS host: после verified shell-integration metadata карточка при следующем открытии Hosts должна использовать runtime OS badge. Затем задать explicit OS и убедиться, что runtime metadata его не переопределяет.
9. Проверить `Import SSH config` и `Config folder`; импортированные aliases должны появляться как saved hosts и оставаться `Auto`, пока OS не известна из runtime/hints или не задана вручную.
10. Открыть старый v131 host TOML без поля `platform`: manager должен загрузить его без migration error; редактирование/сохранение может добавить `platform = "auto"`.
11. Открыть compact SSH side panel и проверить, что прежние connect/edit/delete flows работают, а в форме доступны новые Folder/Tags/OS/Favorite поля.

## Известные ограничения

- Rust compile, fmt, clippy и unit tests не выполнены в этой среде из-за отсутствующего Rust toolchain; это основной reason статуса PARTIAL.
- Target-Mac GPUI layout/input/focus matrix не выполнена; визуальное соответствие reference требует ручной проверки на реальном приложении.
- Keychain, Port Forwarding, Snippets, Known Hosts и Logs на новой page пока являются navigation placeholders. Backend capabilities не удалены и не подменены.
- `Auto` не инициирует скрытое SSH-подключение ради определения ОС: без verified runtime metadata или понятных inventory hints карточка остаётся generic `Server` до явного выбора пользователя.
- Дистрибутив, узнанный из активной enhanced session, используется только как presentation hint и намеренно не записывается автоматически в host definition.
- Authentication/keychain/proxy-jump advanced editing не расширялось сверх существующего host-management scope; эти данные сохраняются при обычном edit через draft-from-existing.
- Pristine v131 уже не проходит canonical static gate из-за `Cargo.lock`/iteration-22 contract drift; iteration 132 не маскирует и не исправляет эту несвязанную проблему.

## Что важно следующей итерации

1. На target Mac закрыть fmt/check/clippy/test и manual UI matrix для Hosts screen, включая narrow window, fullscreen, drawer focus, double-click/drag tab behaviour и несколько live SSH sessions.
2. После подтверждения layout решить отдельным scope, какие из placeholder sections делать следующими: наиболее естественные кандидаты — Known Hosts browser и Port Forwarding management поверх уже существующих SSH backend APIs.
3. Если нужен persist learned OS, сначала определить UX подтверждения и provenance: runtime observation не должна молча менять shared host files.
4. Отдельно синхронизировать baseline `Cargo.lock` и устаревший iteration-22 static contract, чтобы canonical `scripts/check.sh` снова доходил до Rust gates.
