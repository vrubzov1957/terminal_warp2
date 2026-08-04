# Nexus Terminal — iteration 27 report

## Статус

**PARTIAL**

Основной архив `archive_v26.zip` использован как единственный источник кода для итерации. `TZ_Addendum_F_Omnibox_MCP_SessionHistory-chatgpt.md` использован как основное инженерное ТЗ; `TZ_Addendum_F_Omnibox_MCP_SessionHistory.md` и `TZ_Addendum_F_Omnibox_MCP_SessionHistory-opus.md` использованы как продуктовые и архитектурные пояснения. Архивы или альтернативные срезы не смешивались.

Реализован базовый MVP-контур Addendum F: явные режимы Omnibox для Shell/Workspace Search, bounded live-search, строгая session-local история, честное переоткрытие вкладок как новых процессов, reference-based activity contracts, общий Context Gateway, generic permission model для AI/MCP/будущих платформенных плагинов и отключённый по умолчанию read-only MCP server через stdio и локальный IPC.

Статус не `SUCCESS`, потому что в среде нет Rust toolchain и macOS/GPUI runtime, а более широкие части ТЗ — FTS5-ускоритель, persisted archives, полноценный heterogeneous timeline UI, MCP client и inline AI Ask — сознательно не выдаются за реализованные.

## Что сделано

### Context Omnibox и Workspace Search

- Добавлены явные действия `Cmd+Shift+F` для Workspace Search и `Cmd+P` для Quick Open.
- Shell draft и search draft хранятся отдельно; `Esc` возвращает исходный Shell draft.
- Не добавлялась эвристика определения намерения, `/` не перехватывается как search-prefix.
- Поиск не может выполнить текст как shell-команду.
- Live search выполняется вне GPUI event loop, имеет debounce, request generation, cancellation, timeout и bounded result batches.
- Основной content provider — system `rg --json`; path/name provider и fallback — `ignore::WalkBuilder` и Rust file reader.
- Применяются workspace-root scope, `.gitignore`/`.ignore`, hidden/binary/large-file и sensitive-path policy.
- `Ctrl+P`/`Ctrl+N` добавлены как эквивалент строгой session-local навигации `Up`/`Down` только в native composer; в PTY-owned режимах они не перехватываются.

### Session identity, history и reopen

- Добавлены `TabLineageId`, `ClosedSessionArchiveId`, `ActivityItemId` и `SearchActivityId`.
- History schema поднята до версии 3; добавлены session instance и tab lineage filters/indexes.
- `Up`/`Down` используют только команды текущей live session и не переходят в workspace/global history.
- `Ctrl+R` остаётся явной широкой историей и только вставляет выбранную команду.
- `Cmd+Shift+T` восстанавливает local, Project Workspace и SSH tab как новый process/session, сохраняя tab lineage.
- Показывается read-only marker предыдущего контекста; старый PID/PTY/socket/process не изображается живым.
- Closed-tab metadata bounded по количеству; output persistence остаётся выключенным.

### Activity и Context boundaries

- Добавлена reference-based модель activity item, не превращающая Terminal Block в универсальный тип.
- Добавлен bounded `ActivityTimeline` window contract.
- Добавлен `ContextGateway` для active context, history и workspace search.
- MCP/внешний caller не может выбрать произвольный filesystem root: Workspace Search принудительно ограничивается активным Project Workspace.
- Absolute paths и SSH host/connection identifiers скрыты по умолчанию; CWD сохраняется в полезной workspace-relative форме.
- История возвращает provenance, freshness, sensitivity, redacted и truncated metadata.

### Generic permission model

- Добавлен независимый от AI/GPUI/PTY crate `nexus-policy`.
- Поддерживаются actors: user action, AI agent, MCP integration и future platform plugin.
- Поддерживаются capability classes, resource scopes и уровни `deny/read/write/execute/admin`.
- Execute не является неявным Write; Write и Execute имеют отдельную семантику.
- Process execution, filesystem write, network, remote, credentials и destructive classes требуют approval path для non-user actors.
- Существующая AI permission policy переведена на общий engine без потери отдельного `ProposePatch` gate.

### Read-only MCP server foundation

- Добавлены `nexus-mcp` и helper binary `nexus-mcp-stdio`.
- Protocol baseline зафиксирован на `2025-11-25`; другой configured baseline отклоняется.
- Transport MVP: stdio helper → authenticated local Unix-domain socket → running Nexus `ContextGateway`.
- Capability token хранится в OS credential store; socket/runtime path ограничены user-only permissions.
- MCP выключен по умолчанию; history/search/failure/output/path/host data classes не расширяются автоматически.
- Реализованы Resources для active context/recent history и read-only Tools для active context, recent/search history, workspace search и last failure.
- Mutating tools отсутствуют: нет command execution, write/apply patch, Git mutation, SSH control, network или credential access.
- JSON-RPC version/method/tool arguments валидируются локально.
- Notifications не создают stdout response.
- Stdio и IPC frames bounded до неограниченной аллокации.
- MCP stdout содержит только protocol messages; diagnostics идут в stderr.

### Settings и документация

- В General Settings добавлены включение Context Omnibox, Workspace Search, closed-session reopen и granular MCP read grants.
- Отдельные switches управляют command history, workspace search, failure summary, absolute paths и SSH host labels.
- Добавлены protocol freeze, ADR, implementation note и все три исходных Addendum F документа.

## Изменённые и новые файлы

### Workspace и документация

- `Cargo.toml` → подключены новые crates и stdio tool.
- `Cargo.lock` → добавлены локальные workspace packages/dependencies.
- `CHANGELOG.md` → запись версии 0.3.27.
- `README.md` → актуализирован implemented/deferred scope.
- `MANIFEST.sha256` → пересобран для полного candidate repository.
- `config/nexus.example.toml` → Omnibox, Workspace Search, Session Archive и MCP defaults/grants.
- `assets/mascot/nexus-mascot.toml` → существующий idle frame hold приведён к уже зафиксированному static animation contract.
- `docs/MCP_IMPLEMENTATION_BASELINE.md` → protocol/transport/capability freeze.
- `docs/adr/0024-context-omnibox-session-history-read-only-mcp.md` → принятые архитектурные решения.
- `docs/ITERATION_27_CONTEXT_OMNIBOX_MCP_SESSION_HISTORY_2026-08-01.md` → реализация, deferred scope и manual focus.
- `docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory-chatgpt.md` → инженерный источник сохранён в репозитории.
- `docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory.md` → продуктовый источник сохранён в репозитории.
- `docs/specs/TZ_Addendum_F_Omnibox_MCP_SessionHistory-opus.md` → архитектурный источник сохранён в репозитории.

### Новые crates/tools

- `crates/nexus-policy/Cargo.toml`, `crates/nexus-policy/src/lib.rs` → общий capability/access/approval engine для AI, MCP и будущих plugins/scripts.
- `crates/nexus-activity/Cargo.toml`, `crates/nexus-activity/src/lib.rs` → reference-based bounded activity timeline contracts.
- `crates/nexus-workspace-search/Cargo.toml`, `crates/nexus-workspace-search/src/lib.rs` → bounded `rg`/`ignore` live search, fallback, cancellation и policy.
- `crates/nexus-context/Cargo.toml`, `crates/nexus-context/src/lib.rs` → immutable bounded context gateway, provenance и redaction.
- `crates/nexus-mcp/Cargo.toml`, `crates/nexus-mcp/src/lib.rs` → read-only MCP protocol adapter, grants, Keychain token и local IPC server.
- `tools/nexus-mcp-stdio/Cargo.toml`, `tools/nexus-mcp-stdio/src/main.rs` → stdout-pure bounded stdio bridge.

### Existing domain/services/UI

- `crates/nexus-domain/src/config.rs` → typed configs/defaults/validation для новых subsystems.
- `crates/nexus-domain/src/ids.rs` → lineage/archive/activity/search IDs.
- `crates/nexus-history/src/lib.rs` → schema v3, session/lineage/source filters и scoped dedupe.
- `crates/nexus-ergonomics/src/lib.rs` → test fixture адаптирован к новому history dimension.
- `crates/nexus-picker/src/lib.rs` → `WorkspaceSearch` overlay kind.
- `crates/nexus-ai/Cargo.toml`, `crates/nexus-ai/src/lib.rs` → общий policy engine с сохранением AI mode boundaries.
- `crates/nexus-ui/Cargo.toml` → зависимости новых services.
- `crates/nexus-ui/src/actions.rs` → search/quick-open/reopen и session-local Ctrl+P/N bindings.
- `crates/nexus-ui/src/lib.rs` → экспорт restored-session context model.
- `crates/nexus-ui/src/pane.rs` → separate drafts, live-search UI, strict live-session history, context snapshots и restored markers.
- `crates/nexus-ui/src/services.rs` → composition root для Search/Context/MCP runtime.
- `crates/nexus-ui/src/workspace.rs` → closed-tab model/reopen flow, active context publication и General/MCP settings.
- `scripts/static-validate.py` → Rust sanity теперь включает workspace tools.
- `scripts/validate-iteration-27.py` → Addendum F/MCP/security static contracts.

## Архитектурные решения для следующих итераций

1. `SessionId` — один process lifecycle; `TabLineageId` — цепочка UI tab/reopen. Их нельзя объединять.
2. Reopen всегда создаёт новый process; continuity живого процесса остаётся задачей tmux/zellij/mosh/remote infrastructure.
3. Terminal/PTY core остаётся authoritative; Search/AI/MCP работают через typed application services.
4. Omnibox — одна visual shell, но не один semantic buffer. Каждый mode хранит отдельный draft и controller state.
5. Activity timeline хранит typed references, а specialized records/renderers сохраняют собственное владение.
6. Filesystem — source of truth; будущий FTS5 — только rebuildable accelerator.
7. `ContextGateway` — единая граница для UI/AI/MCP/plugins. Новые integrations не должны читать SQLite или GPUI entities напрямую.
8. `nexus-policy` — общий platform permission contract. Plugin runtime должен использовать его, а не создавать отдельную allowlist-систему.
9. MCP 1.0 остаётся read-only и local-stdio. MCP client и любые side effects требуют отдельного stage с Agent PEP.
10. External MCP names/clientInfo не являются authorization identity; profile capability является authoritative identity.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 224 files; source/metadata/assets/shell/static contracts passed |
| `python3 scripts/validate-iteration-27.py` | passed | Addendum F, generic policy, strict history and read-only MCP contracts passed |
| Python parse all `*.toml` / `*.plist` | passed | 31 TOML, 1 plist |
| Cargo workspace/lock consistency script | passed | 21 members represented in `Cargo.lock` |
| `python3 -m py_compile scripts/*.py` | passed | Python scripts compile; generated cache removed |
| `bash -n scripts/*.sh assets/shell-integration/*.bash` | passed | shell syntax passed |
| `python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress-iter27 --force` | passed | exact `+2000/-400`, 2408 patch lines |
| temporary `rg --json` workspace fixture | passed | structured result found; `.env` excluded |
| `git diff --no-index --check archive_v26 candidate` | passed | no whitespace diagnostics; exit 1 is expected because trees differ |
| secret-pattern scan | passed | no private-key header, OpenAI-style key or AWS access-key pattern in candidate |
| `sha256sum -c MANIFEST.sha256` | passed | all 223 manifest entries verified |
| `unzip -t nexus-terminal-iteration-27-result.zip` | passed | no compressed-data errors |
| ZIP forbidden-content scan | passed | no target/build/dist/node_modules/cache/.git/log artifacts |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found` |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: cargo: command not found` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: cargo: command not found` |
| `cargo test --workspace --all-features` | not-run | `bash: cargo: command not found` |
| `shellcheck ...` | not-run | `bash: shellcheck: command not found` |
| macOS GPUI/Keychain/manual runtime | not-run | текущая среда Linux без macOS window/runtime APIs |

## Как собрать и запустить

На macOS из корня распакованного репозитория:

```bash
rustup toolchain install 1.97.1
rustup override set 1.97.1
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -p nexus-app
```

Альтернативно:

```bash
just run
```

Read-only MCP bridge после явного включения server/profile grants и перезапуска Nexus:

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"manual-test","version":"1"}}}' \
  | cargo run -p nexus-mcp-stdio -- --profile default
```

## Как проверить вручную

1. В Shell набрать незавершённую команду, открыть `Cmd+Shift+F`, выполнить несколько запросов, нажать `Esc`; shell draft должен восстановиться без изменений.
2. Нажимать `Cmd+Shift+F`/`Cmd+P`, быстро менять query; stale batches не должны заменять последний запрос.
3. Нажать `Enter` на Search result; должен открыться файл/директория, но в PTY не должна уйти команда.
4. Открыть две вкладки, выполнить разные команды; `Up/Down` и `Ctrl+P/N` должны показывать только команды текущей live session.
5. Через `Ctrl+R` найти workspace command; выбор должен только вставить её.
6. Закрыть и через `Cmd+Shift+T` открыть local, Project Workspace и SSH tab; должен стартовать новый process и появиться read-only marker.
7. Открыть Vim/tmux/htop; Search/history application shortcuts не должны отбирать PTY-owned control keys.
8. В Settings включить MCP server, затем по одному data grant. После restart проверить, что ungranted Tools/Resources отсутствуют или возвращают permission error.
9. Оставить absolute paths и host labels выключенными; external active context должен показывать basename/workspace-relative path и redacted SSH identifiers.
10. Выполнить manual Instruments/profile pass одновременно с terminal output и rapid Workspace Search.

## Известные ограничения

- Rust source не прошёл реальную компиляцию, rustfmt, Clippy и unit/integration tests в этой среде.
- GPUI shortcuts, focus, file opening, tab recreation, Keychain и Unix socket lifecycle не проверены на macOS runtime.
- Workspace FTS5 index, BM25 hybrid ranking и watcher invalidation не реализованы; live `rg`/Rust fallback являются source of truth.
- Quick Open path ranking пока базовый deterministic substring/subsequence filter, без отдельного ranked top-K index.
- Closed session archive хранится в памяти текущего app process; persistence across restart, expiry timestamps и output archive не реализованы.
- `max_command_refs`/`retention_days` подготовлены в config, но persistence/cleanup service отложен.
- Activity crate — typed foundation; pinned Search, persisted mixed timeline and specialized heterogeneous UI are not completed.
- Inline AI Ask mode не добавлен; существующий AI runtime остаётся отдельной panel entry point.
- MCP server использует один local profile model; нет persisted integration-profile/audit DB, expiry/revoke UI и peer-UID verification.
- MCP client, external server supervisor и external tool mapping to PEP не реализованы.
- No Streamable HTTP, remote MCP, Prompts/Sampling/Roots/Logging/Elicitation or mutating tools.

## Что важно для следующей итерации

1. Сначала выполнить Rust/macOS build gates и исправить реальные compile/Clippy/GPUI API issues, не расширяя scope.
2. Провести manual focus tests: Shell ↔ Search draft, alternate screen, foreground command keyboard ownership.
3. Добавить persistent `closed_session_archive` migration/service и retention without output by default.
4. Интегрировать `ActivityItemRef::Search` и archive markers в virtualized mixed timeline, не меняя terminal Block ownership.
5. Реализовать FTS5 accelerator только после benchmark live search и с обязательным fallback.
6. Для MCP public beta добавить peer UID, integration profiles, expiry/revocation, audit metadata и external host conformance fixtures.
7. MCP client начинать только после стабилизации generic policy/Agent PEP; repository config не должен auto-start executable server.

## Состояние постоянной ФС

Candidate оставлен в:

```text
/workspace/projects/nexus-terminal/staging/iteration-27
```

`/workspace/projects/nexus-terminal/current` не обновлён: обязательные Cargo/macOS checks не выполнены, поэтому candidate не объявляется проверенным актуальным состоянием.

## Артефакты

- `nexus-terminal-iteration-27-result.zip`
  - size: 1,632,514 bytes
  - SHA-256: `34a227ae64384a294d891244f833f04a27d26f4abf7c28bec51752ea12c45049`
- `nexus-terminal-iteration-27-report.md`
