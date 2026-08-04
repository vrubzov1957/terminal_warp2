# Nexus Terminal — iteration 28 report

## Статус

**PARTIAL**

Исходный кандидат подготовлен и прошёл доступные статические, структурные, fixture-, manifest- и archive-проверки. Нативные Rust quality gates и фактический GPUI/AppKit/OpenSSH/SFTP прогон не выполнены, поскольку в рабочей среде отсутствуют Rust toolchain и macOS runtime. По правилам проекта кандидат не перенесён в `/workspace/projects/nexus-terminal/current`.

## Источники итерации

- Основной кодовый срез: `nexus-terminal-iteration-27-result.zip`.
- Продуктовый ориентир: `ch_roadmap_1-11.md`.
- Базовый маршрут первых пяти стадий: `ch_roadmap_1-5.md`.
- Визуальные референсы текущего интерфейса: `current-23-1.png`, `current-23-2.png`, `current-23-3.png`.

Роудмапы использованы как контекст терминологии и границ: terminal truth остаётся в PTY/terminal core; восстановление вкладки не изображает старый процесс живым; Remote Edit и drag-and-drop работают через SFTP; AI/SSH/Workspace UI не создают параллельные settings/permission/file services.

## Что сделано

### 1. Workspace Search и Quick Open стали рабочими точками навигации

- Клик по строке результата теперь выполняет то же действие, что и `Enter`.
- Файл открывается через общий platform-aware `OpenTarget` adapter.
- Каталог открывается системным способом.
- Для `file:line:column` на macOS сначала проверяются известные CLI-пути Zed и VS Code, затем используется системный opener.
- Workspace config, output targets, Git-related local targets и локальная копия Remote Edit используют тот же adapter.
- При пустом Search/Quick Open поле `Backspace`/`Delete` возвращает в Shell и восстанавливает исходный shell draft; `Esc` сохранён.

### 2. Открытые вкладки и ограниченная история восстанавливаются после перезапуска

- Добавлено versioned хранилище открытой topology приложения.
- Сохраняются local/Project Workspace/SSH tabs, активный индекс, `TabLineageId`, title, pin, color, shell draft и bounded block projection.
- Запись выполняется атомарно во временный файл с последующим rename.
- На Unix каталог получает mode `0700`, файл — `0600`.
- На запуске вкладки создаются как dormant/read-only projections: без PTY, workspace startup и SSH connection.
- Явный клик/keyboard activation создаёт новую local/project/SSH session и добавляет сохранённую историю перед новой live history.
- Незавершённая при сохранении команда отображается как interrupted, а не running.
- Явно закрытая вкладка исключается из следующего topology snapshot.
- Persistence использует стабильную restorable-state signature и не сериализует full projection на каждый PTY repaint.

### 3. Исправлен Remote Edit upload-back

- Детектируются обычные in-place saves и atomic-save/rename workflow редакторов macOS.
- Сначала сравнивается дешёвый stamp: size, mtime и Unix file identity.
- SHA-256 вычисляется только после потенциального изменения.
- Кратковременное отсутствие файла во время rename допускается несколько poll-циклов.
- Перед upload повторно проверяется remote metadata fingerprint.
- После успешной загрузки обновляется baseline и публикуется saved state.

### 4. Исправлен Finder drag-and-drop в SFTP browser

- Drop target расширен на всю видимую карточку активного remote browser.
- Destination повторно определяется по текущему host/path в момент drop.
- Очередь ограничена 32 regular files за один drop.
- Каталоги и неподдерживаемые элементы не маскируются под успешную загрузку; UI получает skipped/error summary.
- Кнопка Upload сохранена как основной fallback.

### 5. Добавлен realtime SSH status от connection broker

- SSH worker с интервалом 2–5 секунд проверяет существующие OpenSSH ControlMaster sockets вне UI thread.
- Недоступный master удаляется из broker и публикует `ConnectionStatus::Offline` с причиной.
- Host cards получают изменение через существующий `SshEvent` stream, без следующего пользовательского действия.

### 6. Переработана правая панель

#### SSH

- Search input скрыт до клика по magnifier.
- Server — full-width card.
- Клик по card открывает/подключает; pencil внутри card открывает edit и останавливает propagation.
- Подключённый host имеет компактные Files/Disconnect actions.
- `+ SSH Server` занимает всю ширину.
- Add/edit state: back слева, зелёный check справа.
- SFTP browser и transfer state остаются в той же SSH section.

#### Project Workspaces

- Search input скрыт до magnifier.
- Workspace — full-width card с inline pencil.
- `+ Workspace` занимает всю ширину.
- Add state: back слева, зелёный check справа.
- При подтверждении создаётся минимальный `.nexus/workspace.toml`, если его ещё нет, либо открывается существующая конфигурация.

#### AI

- Side panel содержит только conversation workspace: Ask/Analyze preset, provider/model label, context, messages, composer и Send/Stop.
- Endpoint, model, API key и optional system prompt перенесены в Settings → Git review & AI.
- User system prompt ограничен 16 384 символами и добавляется после immutable safety instruction, не заменяя её.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `Cargo.lock` | Добавлены локальные dependency edges для topology persistence. |
| `config/nexus.example.toml` | Добавлен optional AI preset `system_prompt`. |
| `crates/nexus-activity/Cargo.toml` | Добавлены `directories`, `serde_json`, `thiserror`, test `tempfile`. |
| `crates/nexus-activity/src/lib.rs` | Versioned bounded session topology model/store, atomic save/load/clear, permissions, round-trip test. |
| `crates/nexus-ai/src/lib.rs` | Custom preset prompt добавляется к неизменяемому safety/context system instruction; regression test. |
| `crates/nexus-domain/src/config.rs` | `AiConfig.system_prompt`, default и validation cap. |
| `crates/nexus-intelligence/src/lib.rs` | Re-export общего OpenTarget adapter. |
| `crates/nexus-intelligence/src/open_target.rs` | Новый platform-aware open/reveal service для file/directory/source location. |
| `crates/nexus-ssh/src/openssh.rs` | Periodic ControlMaster health probing и Offline event. |
| `crates/nexus-ssh/src/service.rs` | Atomic-save-aware Remote Edit fingerprint/upload loop и regression test. |
| `crates/nexus-ui/Cargo.toml` | Подключён `nexus-activity`. |
| `crates/nexus-ui/src/pane.rs` | Search result activation, empty Backspace exit, dormant pane, bounded persisted snapshots, restored history seeding. |
| `crates/nexus-ui/src/services.rs` | Shared `SessionTopologyStore` в application services. |
| `crates/nexus-ui/src/workspace.rs` | Startup restore, lazy tab activation, topology writer, compact SSH/Workspace panels, full-card DnD, chat-only AI panel/settings split. |
| `scripts/validate-iteration-28.py` | Static acceptance contracts для новых путей и anti-regressions. |
| `docs/ITERATION_28_SESSION_TOPOLOGY_OPEN_TARGET_REMOTE_SYNC_SIDEBAR_2026-08-01.md` | Архитектура, решения и manual validation iteration 28. |
| `docs/REQUIREMENTS_TRACEABILITY.md` | Traceability новых требований. |
| `docs/IMPLEMENTATION_STATUS.md` | Текущий source status и невыполненные native gates. |
| `README.md` | Обновлён implemented scope и границы full raw replay. |
| `CHANGELOG.md` | Добавлен release entry `0.3.28`. |
| `BUILD_AND_VALIDATION_NOTE.md` | Добавлены native build/manual checks iteration 28. |
| `MANIFEST.sha256` | Пересчитан полный checksum manifest результата. |

## Архитектурные решения, важные для следующих итераций

1. **Dormant tab — это archive projection, не session.** До явной активации нет PTY/process/socket/auth state.
2. **Новый lifecycle получает новый `SessionInstanceId`, lineage сохраняется.** Нельзя обещать process continuity.
3. **Topology persistence bounded.** Максимум 500 tabs, 500 blocks/tab, 32 MiB aggregate output budget, 128 MiB hard file limit.
4. **Текущий store — JSON MVP.** Центральный roadmap предпочитает SQLite для topology/runtime state; миграция должна быть отдельной и не менять пользовательскую семантику.
5. **Один OpenTarget adapter.** Следующие file/search/Git/output действия должны потреблять его, а не создавать новые `Command::new(open/zed/code)` ветви в UI.
6. **Remote file authority — SFTP service.** Terminal output и PTY не используются для upload/edit synchronization.
7. **Connection status authority — OpenSSH broker.** UI не должен вычислять status из last-used timestamps.
8. **Side panel — action surface.** Provider prompts/keys и другие long-lived settings остаются в Settings.
9. **User AI prompt не может заменить safety instruction.** В будущем preset registry должен сохранять тот же composition rule.

## Проверки

| Команда / проверка | Результат | Детали |
|---|---|---|
| `python3 scripts/validate-iteration-28.py` | **passed** | Static contracts, TOML, delimiter scan, Cargo.lock local edges, iteration 27 base validator. |
| `python3 -m py_compile scripts/*.py` | **passed** | Python scripts parse. |
| `bash -n` для shell scripts | **passed** | Shell syntax accepted by Bash parser. |
| Python `plistlib.load` для `*.plist` | **passed** | 1 plist parsed. |
| `git diff --no-index --check /tmp/nexus27 <candidate>` | **passed** | Whitespace-error output absent. |
| Secret-pattern scan | **passed** | Не обнаружены API keys/private keys/plain secret assignments. |
| `python3 scripts/git-review-stress-fixture.py ...` | **passed** | Exact fixture: 2 000 additions, 400 deletions, 2 408 patch lines. |
| `sha256sum -c MANIFEST.sha256` | **passed** | 226 manifest entries. |
| `unzip -t nexus-terminal-iteration-28-result.zip` | **passed** | Повреждений архива нет. |
| ZIP forbidden-path scan | **passed** | Нет `target`, `build`, `dist`, `node_modules`, caches, `.git`, `.llm`, agent logs. |
| Manifest verification после распаковки ZIP | **passed** | Все 226 payload checksums совпадают. |
| `cargo fmt --all -- --check` | **not-run** | `cargo`/`rustfmt` отсутствуют. |
| `cargo check --workspace --all-targets --all-features` | **not-run** | `cargo`/`rustc` отсутствуют. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Rust toolchain отсутствует. |
| `cargo test --workspace --all-features` | **not-run** | Rust toolchain отсутствует. |
| `shellcheck` | **not-run** | `shellcheck` отсутствует. |
| Live GPUI/AppKit/OpenSSH/SFTP/Finder/Keychain validation | **not-run** | Требуется macOS и тестовый SSH/SFTP host. |

## Как собрать и запустить

На macOS из корня репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Альтернативно через существующий project runner:

```bash
just run
```

Для отдельной статической проверки iteration 28:

```bash
python3 scripts/validate-iteration-28.py
sha256sum -c MANIFEST.sha256
```

## Как проверить вручную

### Search/OpenTarget

1. Открыть `Cmd+P`, найти файл и кликнуть строку.
2. Повторить через `Enter`.
3. Проверить directory target.
4. Открыть `Cmd+Shift+F`, выбрать source match и проверить line navigation в Zed/VS Code.
5. Сохранить непустой Shell draft, открыть search, очистить query и нажать `Backspace`; draft должен восстановиться.

### Durable tabs

1. Создать local, Project Workspace и SSH tabs.
2. Выполнить команды, оставить draft, назначить tab colors/pin.
3. Закрыть приложение штатно и открыть снова.
4. Убедиться, что tabs/history появились, но SSH не подключён и workspace startup не запущен.
5. Кликнуть только одну restored tab и убедиться, что только она запускает новый lifecycle.
6. Явно закрыть tab, дождаться не менее одной секунды, перезапустить приложение и убедиться, что tab не вернулась.

### Remote Edit и SFTP drop

1. Открыть remote file через Edit.
2. Сохранить в Zed/VS Code/TextEdit; проверить upload на server.
3. Изменить remote file независимо и затем сохранить local copy; должен появиться conflict, без overwrite.
4. Перетащить regular files на всю карточку открытого remote browser и проверить destination/queue/completion.
5. Проверить folder rejection и Upload fallback.

### Realtime SSH status

1. Подключить host и открыть terminal/browser.
2. Остановить host, сеть или ControlMaster.
3. Проверить переход host card в Offline без повторного клика.
4. Восстановить сеть и выполнить reconnect.

### Side panel / AI

1. Проверить hidden search toggle и focus в SSH и Workspaces.
2. Проверить full-card open и независимый pencil edit.
3. Проверить back/check add flow.
4. Открыть AI section: там не должно быть provider credential form.
5. Настроить endpoint/model/key/system prompt в Settings и проверить Ask/Analyze turn.

## Известные ограничения

- Rust-код не прошёл компиляцию, rustfmt, Clippy и tests в данной среде.
- Нативное поведение GPUI event routing, AppKit opener, Finder drop и Keychain не проверено.
- Topology store пока JSON, а не SQLite. Изменение в последние 750 мс перед аварийным завершением процесса может не попасть в последний snapshot; штатный soak/quit test обязателен.
- Persistence не восстанавливает raw VT state, terminal cursor, alternate-screen contents, PID, PTY, socket, SSH auth или running process.
- История и output bounded; старые/крупные outputs могут восстановиться с explicit truncation.
- Source-location open поддерживает известные CLI paths Zed/VS Code и platform fallback; полноценный user-selected editor profile остаётся отдельной задачей.
- Remote Edit остаётся polling-based; типичная доставка save занимает около одного poll + settle interval. Directory edit/recursive upload не входят в MVP.
- Finder drop принимает regular files, максимум 32 за один drop; каталоги не загружаются рекурсивно.
- Offline detection зависит от ответа OpenSSH ControlMaster и keepalive semantics; физическая network partition может стать видимой не мгновенно, а после того, как OpenSSH сочтёт master недоступным.
- AI preset UX пока ограничен Ask/Analyze и одним конфигурируемым provider profile; полноценный preset registry не реализован.

## Что важно для следующей итерации

1. Сначала устранить любые `cargo fmt/check/clippy/test` ошибки на фактическом macOS toolchain, не добавляя новые функции.
2. Провести quit/relaunch matrix: normal close, Dock reopen, app quit, force kill, 1/20/100 tabs, large bounded history.
3. При необходимости заменить fire-and-forget topology writes на один bounded persistence worker с latest-wins snapshot и explicit shutdown flush.
4. Провести Zed/VS Code/TextEdit save matrix и добавить watcher abstraction только после измерений polling path.
5. Проверить OpenSSH loss timing с keepalive/server shutdown/sleep-wake и не выполнять blocking probes на UI thread.
6. После стабилизации перенести topology persistence в существующий SQLite runtime store с versioned migration, сохранив dormant semantics.
7. Только затем развивать preset registry, FTS5 workspace index и более полный Activity Timeline.
