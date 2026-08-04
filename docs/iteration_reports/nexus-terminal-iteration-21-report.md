# Nexus Terminal — отчёт по итерации 21

## Статус: PARTIAL

Кандидат реализации подготовлен на основе `archive_v20.zip`, но не продвинут в `/workspace/projects/nexus-terminal/current/`: в среде отсутствует Rust toolchain, а macOS/GPUI runtime недоступен. Статические, структурные и Git-процессные проверки пройдены; компиляция, Clippy, тесты Cargo и ручная проверка приложения на macOS остаются обязательными.

## Роль входных материалов

- `archive_v20.zip` — основной и единственный источник кодового среза для итерации.
- `cl_7_ai_git-mascot-ai.md` — продуктовое ТЗ для Git Review, mascot и AI.
- `ch_7_ai_git-mascot-ai.md` — инженерное ТЗ и архитектурные ограничения.
- `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` — базовые инварианты PTY, блоков, UI thread и деградации.
- `Nexus_Terminal_Product_Roadmap_5_TZ_Implementation_Guide_v1.md` — продуктовая последовательность и границы предыдущих этапов.
- `current-22.png` — референс текущего UI для выбора точек входа и размещения mascot.

Материалы не смешивались с альтернативными архивами или иными кодовыми срезами.

## Что сделано

### Git Review 1.0

Реализован отдельный read-only сервис `nexus-git-review`, работающий через системный Git без shell interpolation. Добавлены:

- режимы `All local changes`, `Working tree` и `Index`;
- bounded worker queue, timeout и лимиты stdout/stderr;
- `GIT_TERMINAL_PROMPT=0`, отключение pager и интерактивных credential helpers;
- обработка unified diff, hunk headers, line numbers и no-newline markers;
- staged/unstaged changes, untracked text files, rename/copy и binary cards;
- Unicode-safe word-level emphasis для соседних удалённых/добавленных строк;
- soft/hard лимиты по строкам и байтам;
- краткоживущий cache с явной invalidation на Refresh;
- полноэкранный GPUI viewer, открываемый по Git changes chip над composer;
- список файлов, цветные addition/removal/context/meta строки, выбор режима, Refresh, Open file и закрытие по Esc.

Git Review не выполняет stage, discard, commit, reset, push или иные Git-мутации.

### Mascot 1.0

Добавлен отдельный crate `nexus-mascot`:

- pure projection `AppActivitySummary -> MascotState`;
- состояния Idle, Listening, Thinking, Working, Awaiting Approval, Success, Warning, Error, Offline;
- compact console-face frames;
- приоритет состояний без отдельного бизнес-state;
- один общий workspace clock, не per-pane;
- clock останавливается при отключённом mascot, выключенной анимации или Reduced Motion и повторно запускается после включения;
- idle/static state не инициирует repaint;
- клик по mascot открывает AI/activity panel.

Mascot размещён в глобальной верхней панели: он не отнимает высоту у terminal viewport, остаётся связанным с глобальным состоянием приложения и не конфликтует с composer или terminal blocks.

### Native AI Ask/Analyze foundation

Добавлен отдельный crate `nexus-ai` без Bun/TypeScript sidecar:

- provider-neutral messages, activity и normalized streaming events;
- OpenAI Responses adapter;
- OpenAI-compatible Chat Completions adapter;
- Anthropic Messages adapter;
- HTTP/HTTPS endpoint validation, запрет credentials/query/fragment в base URL;
- native-root TLS, HTTP/1, отсутствие redirect-following слоя;
- bounded request queue, response/SSE limits, deadlines и cancellation polling;
- API keys через OS Keychain с разделением account по provider/profile;
- redacted Debug для provider request, чтобы headers/payload не попадали в диагностику;
- Ask/Analyze UI в существующей боковой панели;
- streaming response, Stop, usage metadata и provider setup;
- Ask mode без автоматического pane metadata;
- Analyze mode с минимальным локальным CWD/Git context;
- отдельный opt-in toggle для последнего завершённого локального block;
- remote terminal output/path автоматически не передаётся;
- bounded head/tail context truncation и assignment-secret redaction;
- permission classes, policy и read-only tool registry как доменная основа.

В этой итерации AI не исполняет tools, команды и patches, не пишет файлы, не меняет Git и не получает скрытый shell.

### Конфигурация и документация

Добавлены typed settings для `[git_review]`, `[mascot]` и `[ai]`, validation/clamping, настройки в UI, README/CHANGELOG, ADR, iteration note и копии исходных спецификаций в `docs/specs/`.

Статический валидатор расширен iteration-21 contracts, которые фиксируют:

- присутствие трёх новых crates и UI dependencies;
- read-only/system-Git границу;
- pure mascot projection;
- отсутствие command execution/file write path в AI MVP;
- явный opt-in latest-block context.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `Cargo.toml` | Подключены новые workspace members и общие зависимости AI/Git Review. |
| `Cargo.lock` | Зафиксированы новые локальные packages и используемые зависимости. |
| `MANIFEST.sha256` | Пересобран полный checksum manifest итогового репозитория. |
| `README.md` | Обновлён фактически реализованный scope итерации. |
| `CHANGELOG.md` | Добавлен релизный раздел 0.3.21. |
| `config/nexus.example.toml` | Добавлены примеры Git Review, mascot и AI settings. |
| `crates/nexus-domain/src/config.rs` | Typed config models, defaults и validation/clamping. |
| `crates/nexus-ui/Cargo.toml` | Подключены `nexus-git-review`, `nexus-mascot`, `nexus-ai`. |
| `crates/nexus-ui/src/actions.rs` | Добавлено действие и shortcut открытия AI panel. |
| `crates/nexus-ui/src/services.rs` | Новые application services в composition root. |
| `crates/nexus-ui/src/pane.rs` | Git Review state, requests, overlay/viewer и явный AI pane-context snapshot. |
| `crates/nexus-ui/src/workspace.rs` | AI panel/setup/streaming, context toggle, mascot projection/clock и settings integration. |
| `crates/nexus-git-review/Cargo.toml` | Manifest нового Git Review crate. |
| `crates/nexus-git-review/src/lib.rs` | Git process adapter, models, parser, limits, cache, word spans и unit tests. |
| `crates/nexus-mascot/Cargo.toml` | Manifest нового mascot crate. |
| `crates/nexus-mascot/src/lib.rs` | State projection, frames и unit tests. |
| `crates/nexus-ai/Cargo.toml` | Manifest native AI foundation. |
| `crates/nexus-ai/src/lib.rs` | Providers, HTTP streaming, cancellation, Keychain, context/redaction, permissions и tests. |
| `scripts/static-validate.py` | Добавлены iteration-21 architecture contracts. |
| `docs/ITERATION_21_GIT_REVIEW_MASCOT_AI_MVP_2026-07-31.md` | Реализованный scope, degradation и deferred work. |
| `docs/adr/0023-git-review-mascot-native-ai-foundation.md` | Зафиксированы архитектурные решения итерации. |
| `docs/specs/cl_7_ai_git-mascot-ai.md` | Сохранена продуктовая спецификация в репозитории. |
| `docs/specs/ch_7_ai_git-mascot-ai.md` | Сохранена инженерная спецификация в репозитории. |

## Архитектурные решения для следующих итераций

1. Git Review является независимым от AI read-only сервисом и будущей канонической поверхностью review AI patches.
2. Git запускается только argv-based через системный executable; shell, `git2/libgit2` и Git mutation отсутствуют.
3. Mascot является чистой проекцией существующих terminal/AI outcomes и не может менять application state.
4. AI runtime остаётся native Rust; sidecar не вводится.
5. Provider DTO/stream нормализуются до UI/runtime boundary; provider не выполняет локальные действия.
6. API keys хранятся в OS Keychain и scoped по provider/profile; config содержит только references/settings.
7. Ask mode не получает pane metadata автоматически. Analyze получает только минимальные local CWD/Git данные; terminal block включается отдельным opt-in действием.
8. Remote output не входит в автоматический AI context.
9. Edit/Agent, command execution и file mutation должны добавляться только через typed tools, validation, permission gate, exact approval и существующие Nexus services.
10. Кандидат не продвинут в `current`, пока не пройдены native Cargo gates и macOS runtime acceptance.

## Проверки

| Команда / проверка | Результат | Причина / вывод |
|---|---|---|
| `git diff --check` | passed | Whitespace/conflict-marker errors не обнаружены. |
| `python3 scripts/static-validate.py` | passed | TOML/plist, local deps, Rust delimiter scan, shell syntax, required assets и iteration contracts; 457 файлов в рабочем дереве с `.git`. |
| Workspace dependency validation | passed | Все `workspace = true` dependencies объявлены в root manifest; проверено 15 crate manifests. |
| Cargo.lock structural validation | passed | 862 package records; dependencies разрешаются по lock names; новые crates присутствуют по одному разу. |
| `MANIFEST.sha256` verification | passed | 199 packaged repository files совпали с checksum manifest. |
| Control-character scan | passed | В source/text файлах нет NUL или CR bytes. |
| Secret-pattern scan | passed | Private keys, очевидные API keys и credential files не найдены. |
| System-Git command smoke | passed | Все-local, unstaged, staged и NUL-delimited untracked команды выполнились; tracked diff 111077 bytes, 10 untracked entries. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`. |
| Установка Rust 1.90.0 через rustup | failed | Sandbox DNS: `Could not resolve host: sh.rustup.rs`. |
| macOS GPUI runtime/manual UX | not-run | Среда выполнения Linux; AppKit/macOS UI недоступны. |

Компиляция не считается подтверждённой и не заявляется как успешная.

## Как собрать и запустить

На macOS из корня распакованного репозитория:

```bash
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.90.0

cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Альтернативный проектный запуск:

```bash
just run
```

## Как проверить вручную

### Git Review

1. Открыть локальный Git repository с unstaged, staged, untracked, renamed и binary changes.
2. Нажать Git changes chip над composer.
3. Переключить `All local changes`, `Working tree`, `Index`.
4. Проверить file list, line numbers, addition/removal colors и word-level emphasis.
5. Проверить binary card, rename path, untracked text file и пустой mode.
6. Изменить файл с открытым viewer, нажать Refresh и убедиться, что cache invalidated.
7. Проверить Open file и закрытие по Esc.
8. Проверить большой diff: UI не должен зависнуть, soft/hard limits должны дать warning/error.

### Mascot

1. При idle должен отображаться static Idle.
2. Во время running terminal block — Working.
3. После exit 0 — transient Success; после non-zero — Error.
4. Во время AI request/stream — Thinking/Working; provider error — Offline/Error.
5. Отключить mascot и включить снова без перезапуска: clock должен корректно остановиться/запуститься.
6. Включить `appearance.reduced_motion = true`: frame должен оставаться static.
7. Клик по mascot должен открыть AI panel.

### AI Ask/Analyze

1. Открыть AI panel через mascot, side panel или `Cmd+Shift+A`.
2. Выбрать provider, endpoint, model и сохранить API key; убедиться, что key отсутствует в TOML/logs.
3. В Ask mode отправить запрос без latest-block toggle: pane metadata не должно включаться.
4. Включить latest-block toggle: отправляется только явно выбранный последний локальный block, без автоматического CWD/Git metadata Ask mode.
5. В Analyze mode проверить минимальные CWD/Git chips и отдельный block opt-in.
6. В SSH tab убедиться, что remote scrollback/path не добавляются автоматически.
7. Проверить streaming, Stop/cancel, timeout, invalid endpoint, missing key и offline provider.
8. Убедиться, что UI не предлагает и не выполняет command/file/Git mutation tools.

## Известные ограничения

- Rust source не прошёл `rustfmt`, type-check, Clippy или unit/integration tests в этой среде.
- macOS/GPUI layout, focus routing, Keychain backend и runtime behavior не проверены.
- Diff viewer использует цвет line-level и bounded word spans, но пока не применяет language syntax highlighting.
- UI ограничивает materialization первыми 5000 строками выбранного файла; полноценный variable-height virtualized list отложен.
- Нет branch-vs-base mode, conflict/submodule-specific cards и stale file-watcher indicator.
- Binary rename в модели отображается как Binary card; rename metadata сохраняется в paths, но статус не комбинированный.
- Deleted file нельзя открыть как существующий working-tree файл.
- AI threads не персистируются; SQLite thread store и FTS5 memory отсутствуют.
- Read-only tool registry пока является доменной основой и не подключён к workspace/file/Git execution services.
- Нет context preview, произвольных file/hunk chips, token estimator или provider cost budget.
- Нет patch proposal/apply, approval UI, hash preconditions, Agent Actions session, command execution, watchdog, audit persistence или autonomous loop.
- Git Review пока не имеет AI Proposed/Applied Patch modes.
- Custom local provider без API key требует `require_api_key = false` в config; отдельного UI toggle пока нет.

## Что важно для следующей итерации

1. Сначала запустить обязательные Cargo gates на Rust 1.90.0 и исправить все compile/rustfmt/Clippy/test failures.
2. Провести macOS manual acceptance по Git Review, mascot, AI panel, focus, resize и Keychain.
3. Только после успешных проверок продвинуть кандидат в `/workspace/projects/nexus-terminal/current/`.
4. Для Git Review следующим безопасным улучшением являются existing syntax service integration, true virtualization, stale watcher и branch-vs-base.
5. Для AI следующим этапом должен быть Analyze read-only tools: `read_file`, `search_text`, `list_files`, `git_status/git_diff`, с schema/domain validation, bounded output и visible tool cards.
6. Side effects не подключать до отдельного Patch/Permission stage: exact patch review в Git Review, hash preconditions и per-action approval.
7. Persistent threads/FTS5 memory добавлять отдельно, opt-in и без hidden reasoning.
