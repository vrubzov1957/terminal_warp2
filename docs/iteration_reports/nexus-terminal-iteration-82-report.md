# Nexus Terminal — отчёт по iteration 82

## Статус: PARTIAL

Iteration 82 выполнена поверх **точного iteration-81 result candidate, который был запущен пользователем на macOS**. По `it81run.md` устранены зафиксированные compile/test/Clippy regressions, переработан UX выбора AI-провайдеров, добавлена диагностируемая online-ветка Cactus с точным structured request/response contract, AI API keys перенесены из macOS Keychain в локальное зашифрованное хранилище приложения, а tab interaction переработан так, чтобы left mouse-down сразу выбирал вкладку и становился источником reorder gesture, не отдавая press transparent titlebar.

На packaging host отсутствуют `cargo`/`rustc`/`rustfmt`/`clippy`/`just`/`zsh`, поэтому новые Rust-изменения нельзя честно считать прошедшими обязательные native gates. Dependency-free validators и ML/router suites проходят. Candidate **не продвинут** в `/workspace/projects/nexus-terminal/current` до повторной target-macOS проверки.

## Источники и роли материалов

- **Основной срез / source of truth:** `nexus-terminal-iteration-81-result.zip` — полный candidate предыдущей итерации, который пользователь реально тестировал и для которого прислал target-Mac логи.
- **Дополнительный материал:** `it81run.md` — target-macOS runtime/build/check/clippy/test evidence и фактический список regressions iteration 81. Это не альтернативный срез кода и не патч.
- Ранее принятые roadmap/ADR/iteration reports остаются архитектурным контекстом; они не использовались для подмены фактических результатов `it81run.md`.
- Другие архивы к candidate не смешивались.

## Что показал `it81run.md`

### Cactus/online fallback

- Для локальной сессии Nexus уже передавал `platform="macos"` и `shell="zsh"`; проблема не была в том, что ОС всегда терялась.
- Локальный Cactus/Needle иногда работал корректно: в логе есть validated tips для `docker.ps` и `proc.top`.
- В других explicit запросах лог доходил до `local Cactus had no confident answer; ... online fallback`, но **не содержал transport-level подтверждения**, что HTTP request реально был сформирован/отправлен, какой exact prompt/body ушёл provider'у, какой HTTP status пришёл и что вернул provider. Поэтому по старому логу нельзя доказать, что online LLM фактически получил запрос.
- В одном случае native Needle вернул `confidence=1.0` и один function call, но application-level pipeline затем отказался принять результат. Старые логи не сохраняли выбранный tool/arguments и точную причину последующего reject, поэтому ретроспективно определить её из `it81run.md` нельзя.
- Большое число строк `debounce completed; enqueueing...` само по себе не означает LLM request: часть generations отменяется/устаревает ещё до dispatch/Needle/online escalation.

### Session warm-up

- Сессия перешла в `Ready` примерно через 567 ms, а спустя 5 s всё равно появился INFO `warm-up reached fallback timeout`. По коду это был misleading deadline log: `integration_timeout()` уже не переводил Ready-session в fallback. Лог исправлен так, чтобы INFO о fallback появлялся только при реальном state transition.

### Native проверки iteration 81

- `cargo check --workspace --all-targets --all-features` и `cargo test --workspace --all-features` падали в test scope `nexus-ui`: не импортированы `AiProviderProfile` и helper functions; obsolete selector test ссылался на удалённый cycling API.
- `cargo clippy ... -D warnings` находил `doc_markdown`, bare URL, `assigning_clones` в `nexus-domain`, а также unused `cx` в `pane.rs`.
- `block v0.1.6` и `proc-macro-error2 v2.0.1` отмечены Cargo как future-incompatible transitive packages. В этой итерации dependency graph не переписывался без точного `cargo report future-incompatibilities`, поскольку warning не указывает безопасную локальную замену.
- Завершение `just run` по `Ctrl+C` — ожидаемая ручная остановка, не defect приложения.

## Что сделано

### 1. AI Settings: provider cards и routing вместо неудобного cycling selector

- Список provider profiles остаётся отдельным объектом: каждый provider хранит имя, тип, model, endpoint/auth metadata.
- На **каждой provider-card** теперь есть прямые действия:
  - `Use for Main` / `Main ✓`;
  - `Use for Cactus` / `Cactus ✓`;
  - `Remove`.
- Отдельный routing summary показывает одновременно `Main: ... · Cactus: ...`.
- Для каждого назначения есть явные `Clear Main` / `Clear Cactus` вместо циклического перебора `None → provider 1 → provider 2 → ...`.
- Удалён obsolete `next_ai_provider_selection`; соответствующие tests переведены на explicit routing semantics.
- Main Chat и Cactus fallback всё ещё могут использовать разные profiles или `None` независимо.

### 2. AI API keys: локальное encrypted store вместо macOS Keychain

- `nexus-ai` больше не зависит от `keyring` для AI provider secrets.
- AI API keys сохраняются вне TOML/config в app-local credential directory.
- Payload credentials сериализуются в JSON и шифруются **AES-256-GCM** через уже используемый в workspace `ring`.
- Для каждого write генерируется новый random nonce; ciphertext authenticated GCM tag'ом.
- Per-install 256-bit key хранится отдельным приватным файлом в том же app-data credential directory.
- На Unix directory принудительно `0700`, key/data/temp files — `0600`; запись делается temp + sync + atomic rename.
- Provider HTTP headers/API key никогда не попадают в новые diagnostic logs.
- Это сознательно **basic local-at-rest protection**, а не security boundary уровня Keychain: процесс, уже исполняющийся от того же OS user и способный читать оба локальных файла, теоретически может получить key. Цель — не хранить secret открытым текстом и не показывать системные Keychain prompts для обычной настройки LLM provider.
- Автоматическая миграция API key из iteration-81 Keychain не добавлялась, чтобы не инициировать старый Keychain access prompt. После обновления AI provider keys нужно ввести один раз заново.
- SSH/MCP credential policy этой итерацией не менялась.

### 3. Structured Cactus online request v2

- Online escalation остаётся после local Cactus/Needle и только для **explicit `Ctrl+Y`**. Automatic tips не создают network traffic.
- Request содержит отдельные поля:
  - `request` — исходный natural-language user request;
  - `platform` — текущая локальная platform или verified remote platform;
  - `shell`;
  - `cwd`.
- Prompt теперь явно объясняет platform semantics: `macos` означает стандартный macOS/BSD userland, `linux` — Linux/GNU conventions.
- LLM просят вернуть ровно **одну непосредственно исполнимую single-line command** для deterministic `Tab` acceptance.
- Provider contract: ровно `{"command":"..."}`; никакого Markdown/prose/alternatives/extra fields.
- Empty command разрешён только если без выдумывания обязательного hostname/credential/destructive target/package/path нельзя сформировать безопасную одну команду.
- Добавлены few-shot examples для macOS/Docker и Linux/process-memory.
- Для OpenRouter profile отправляется strict JSON Schema `response_format`; generic OpenAI-compatible endpoint получает тот же строгий prompt и локальный fail-closed JSON parser без предположения о поддержке schema API.
- Cactus request ограничен отдельно от main chat: connect timeout до 5 s, total request до 15 s, output до 128 tokens.
- Structured command request отправляется non-streaming, что упрощает корреляцию exact provider response и JSON validation.

### 4. Cactus/LLM observability для следующего теста

Добавлены отдельные targets `nexus::intent_tip`, `nexus::ai_provider`, `nexus::ai_payload`.

#### Local Cactus/Needle

Теперь debug trace показывает:

- количество function calls, если оно не равно одному;
- выбранный Needle tool name и typed arguments **до** Nexus validation;
- `nexus_no_match` reason;
- reject из candidate set;
- typed argument validation reject;
- semantic/entity grounding reject;
- renderer reject;
- финальный validated action/command.

В UI orchestration перед online escalation дополнительно логируется coarse local outcome: validated/no-match reason/unavailable.

#### Online fallback

На INFO логируются:

- `generation` и correlated `turn_id`;
- selected provider profile/model/endpoint;
- platform/shell/CWD;
- request size/output contract/instruction version;
- credential required/present и credential store **без значения secret**;
- provider request URL, streaming mode и payload bytes;
- HTTP response status/content-type/elapsed;
- response bytes и final success/failure/cancel;
- parsed one-command result.

На DEBUG `nexus::ai_payload` логируются:

- exact Cactus structured input;
- exact system instruction + message list;
- exact provider HTTP JSON body;
- raw structured provider response.

Authorization/API-key headers намеренно не логируются.

Для воспроизводимого запуска добавлен:

```bash
just run-ai-trace
```

Он включает verbose AI/Cactus payload trace только при `NEXUS_AI_TRACE=1`, не делая весь app глобально debug-noisy.

### 5. Tabs: selection восстановлен, reorder gesture больше не зависит от synthesized click

Причина regression iteration 81 была в ownership gesture: tab capture handler останавливал left mouse-down, чтобы transparent macOS titlebar не начинал move-window, но selection продолжала зависеть от downstream synthesized `on_click`. После остановленного mouse-down такой click не является надёжным owner event.

Теперь:

- left mouse-down на tab останавливает propagation до titlebar;
- **в этот же capture event** tab сразу становится active, открывается Terminal screen, активируется persisted tab и получает focus;
- одновременно создаётся `TabDragState`;
- reorder при move требует существующий `TabDragState` + `pressed_button == Left` и больше не зависит от `event.dragging()`, которое оказалось ненадёжным после captured titlebar gesture на pinned GPUI/macOS path;
- crossing другого tab вызывает existing `reorder_tab` и сохраняет dragged tab active;
- mouse-up/mouse-out очищают drag state и suppress-click marker;
- blank titlebar/header gaps остаются единственными `WindowControlArea::Drag` regions;
- обычный `on_click` оставлен fallback, но базовый выбор tab уже не зависит от него.

Это исправляет найденную логическую причину «tab нельзя даже выбрать» и возвращает reorder path, но реальная AppKit/GPUI interaction остаётся обязательным manual target-Mac gate.

### 6. Исправлены compile/test/Clippy defects из `it81run.md`

- `nexus-ui` tests импортируют `AiProviderProfile` и нужный parent helper; obsolete cycling-selector test удалён/заменён explicit-routing test.
- `nexus-domain` doc Markdown исправлен (`OpenRouter`, URL formatting).
- Assigning-clone hotspots переведены на `clone_from`/`clone_into` и небольшие in-place trim helpers.
- Unused `cx` в `pane.rs` переименован в `_cx`.
- Shell integration deadline log теперь сообщает INFO fallback только когда `integration_timeout()` действительно изменил состояние; если session уже Ready, это DEBUG deadline observation без ложного fallback.

### 7. Validation и repository metadata

- Добавлен `scripts/validate-iteration-82.py` — 25 dependency-free contracts для target compile/Clippy fixes, local encrypted credential store, provider routing, Cactus prompt/structured output, diagnostics, tab gesture и warm-up logging.
- `scripts/check.sh` запускает iteration-82 validator перед native Cargo gates.
- Historical iteration-81 validator сделан future-compatible для нового timeout/direct routing UI, не отключая его functional invariants.
- `scripts/static-validate.py` принимает новый AI credential ownership marker вместо обязательного AI Keychain marker.
- Добавлен ADR `0025-ai-provider-routing-and-local-credential-store.md`; AI-key часть ADR 0023 помечена superseded, SSH/MCP решения не затронуты.
- Обновлены changelog, implementation status, example config, README, build/validation note и `.llm` project/decisions.

## Изменённые/новые файлы

- `Cargo.toml` → workspace dependency `ring` для AI local credential encryption.
- `Cargo.lock` → `nexus-ai` теперь использует `ring` вместо `keyring`; прочие consumers `keyring` не удалены.
- `crates/nexus-ai/Cargo.toml` → замена AI `keyring` dependency на `ring`.
- `crates/nexus-ai/src/lib.rs` → AES-GCM credential store, protected atomic files, structured Cactus request v2, bounded non-stream output, OpenRouter JSON Schema, detailed redacted provider/payload diagnostics, parser regression tests.
- `crates/nexus-domain/src/config.rs` → Clippy fixes и документация нового AI secret ownership.
- `crates/nexus-local-intent/src/worker.rs` → точные Needle function/no-match/reject diagnostics.
- `crates/nexus-session/src/session.rs` → исправлен misleading shell integration fallback-timeout log/state update.
- `crates/nexus-ui/src/pane.rs` → Cactus local-outcome/online request/response diagnostics, failure correlation; unused closure variable fix.
- `crates/nexus-ui/src/workspace.rs` → direct Main/Cactus provider assignment UI, explicit clear routing, AI encrypted-store copy, immediate tab selection in captured press и pressed-button reorder gesture; test-scope compile fixes.
- `Justfile` → `run-ai-trace`.
- `scripts/run-dev.sh` → opt-in `NEXUS_AI_TRACE=1` tracing profile.
- `scripts/static-validate.py` → новый AI credential contract.
- `scripts/validate-iteration-81.py` → later-iteration compatibility для direct routing/new bound.
- `scripts/validate-iteration-82.py` → новый 25-check validator.
- `scripts/check.sh` → iteration-82 validation gate.
- `README.md` → AI credentials больше не описываются как Keychain.
- `config/nexus.example.toml` → AI secrets outside config в local encrypted store.
- `docs/IMPLEMENTATION_STATUS.md` → фактический credential ownership AI vs SSH/MCP.
- `docs/ITERATION_82_CACTUS_TRACE_PROVIDER_ROUTING_TABS_CREDENTIALS_2026-08-10.md` → detailed implementation/diagnostic note.
- `docs/adr/0023-git-review-mascot-native-ai-foundation.md` → AI-Keychain decision superseded only for AI provider credentials.
- `docs/adr/0025-ai-provider-routing-and-local-credential-store.md` → новый accepted ADR.
- `docs/iteration_reports/nexus-terminal-iteration-82-report.md` → этот отчёт.
- `.llm/project.json` → iteration 82 source/candidate/commands/known limitations.
- `.llm/decisions.md` → persistent iteration-82 decisions.
- `CHANGELOG.md` → `0.3.82`.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac acceptance и diagnostic recipe iteration 82.
- `MANIFEST.sha256` → пересобран по финальному source package после завершения отчёта.

## Архитектурные решения, важные для следующих итераций

1. **Cactus network escalation остаётся explicit-only repair path.** Typing/automatic tips не должны незаметно отправлять terminal context внешнему provider.
2. **Exact observability без secrets является частью Cactus contract.** Каждый online request должен иметь generation/turn-id, context platform/shell/CWD, provider metadata, payload trace при opt-in debug и terminal outcome.
3. **Provider config, role routing и credentials — три разные сущности.** Provider card описывает endpoint/model; Main/Cactus role assignment выбирает profile ID; credential store владеет secret.
4. **AI credentials больше не используют OS Keychain.** Для AI принят app-local encrypted store с честно ограниченной threat model. SSH/MCP не мигрируются автоматически на эту модель.
5. **Одна команда на один Cactus tip.** Provider может рассуждать внутри модели, но application contract возвращает один deterministic command acceptance target.
6. **Remote OS не угадывается.** Local = current platform; SSH fallback требует verified Enhanced SSH platform.
7. **Tab press имеет собственный interaction owner.** На transparent-titlebar UI нельзя останавливать mouse-down и затем полагаться только на synthesized click; selection начинается там же, где gesture capture.
8. **Window move принадлежит только blank header hit regions.** Tab surfaces не объявляются native window drag areas.
9. **Не лечить transitive future-incompat warning случайной dependency/GPUI миграцией.** Сначала нужен exact Cargo diagnostic и понимание upstream owner, особенно при pinned GPUI stack.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | `518` source/config/local-dependency checks; workspace manifest source check проходит. |
| `python3 scripts/validate-iteration-82.py` | passed | `25/25 PASS`. |
| `scripts/validate-iteration-58.py` … `scripts/validate-iteration-82.py` | passed | Все доступные historical dependency-free iteration validators 58–82 прошли в последовательном прогоне. |
| `python3 tools/intent-training/evaluate_router.py ...` | passed | Router holdout accuracy ≈ `0.8849`, top-3 ≈ `0.9928`; multilingual slices не регрессировали относительно текущих fixtures. |
| `python3 tools/intent-training/evaluate_action_router.py ...` | passed | `76` rows, top-1 ≈ `0.8947`, top-3 `1.0`, critical `16/16`. |
| `python3 tools/intent-training/evaluate_tip_gate.py ...` | passed | `46` rows, accuracy ≈ `0.8696`, visible precision `1.0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py ...` | passed | Reviewed visible precision `1.0`, failures `0`. |
| `python3 tools/intent-training/validate_model_bundle.py ...` | passed | Model bundle ≈ `1.095 MiB`, under `4 MiB` budget. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python tooling compiles; generated `__pycache__` удалён после проверки. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/run-dev.sh` | passed | Shell syntax нового AI trace mode. |
| `bash -n scripts/dev-macos.sh` | passed | Shell syntax. |
| `bash -n scripts/package-macos.sh` | passed | Shell syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| JSON/TOML parse (`.llm/project.json`, root/nexus-ai Cargo TOML, example config) | passed | Metadata/config syntactically parse. |
| `bash scripts/check.sh` | failed | На медленном packaging host script прошёл множество dependency-free validators, но два запуска достигли host execution timeout до native phase; отдельные validators/ML suites, из которых состоит pre-Cargo часть, прогнаны напрямую и прошли. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют: `cargo: command not found`. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` отсутствуют. Именно этот gate должен подтвердить исправление iteration-81 test-scope imports на target Mac. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy` отсутствуют. Именно этот gate должен подтвердить исправления Clippy из `it81run.md`. |
| `cargo test --workspace --all-features` | not-run | `cargo`/`rustc` отсутствуют. |
| `cargo build -p nexus-app --release` | not-run | `cargo`/`rustc` отсутствуют. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует. |
| `just run-ai-trace` | not-run | `just` и native macOS Rust runtime отсутствуют. |
| live provider HTTP request | not-run | Нет user secrets и target provider connectivity на packaging host; новый trace предназначен для следующего target-Mac run. |
| macOS GPUI tab selection/reorder | not-run | AppKit/GPUI interaction недоступна на Linux packaging host. |

## Как собрать / запустить / проверить вручную

### 1. Обязательные native gates

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Если Cargo снова покажет future-incompat warning, отдельно сохранить полный вывод:

```bash
cargo report future-incompatibilities --id 1
```

### 2. Обычный запуск

```bash
./scripts/prepare-cactus-needle.sh
just run
```

### 3. Диагностический запуск Cactus/LLM

```bash
just run-ai-trace
```

Эквивалентно:

```bash
NEXUS_AI_TRACE=1 ./scripts/run-dev.sh
```

Для explicit request, который локальный Cactus не решил, в логе ожидается связная цепочка:

1. local Needle tool/arguments или precise `NoMatch`/reject reason;
2. `prepared Cactus online fallback request` с `generation` + `turn_id` + platform/shell/CWD/provider/model;
3. `AI provider credential resolution completed` (`present=true/false`, без key);
4. `nexus::ai_payload` exact instruction/messages/provider JSON body;
5. provider HTTP send + status/content-type/elapsed;
6. raw structured provider response на debug;
7. parsed command **или** конкретная parser/provider/timeout/cancel ошибка.

Если пункт 2 есть, а 5 нет — проблема до transport/send. Если 5 есть, но HTTP status не success — проблема provider/auth/endpoint. Если success + raw response есть, но parsed command отсутствует — видно exact contract mismatch. Это позволяет следующий Cactus bug разбирать без догадок.

### 4. Manual macOS acceptance iteration 82

1. **Tabs, click:** открыть 3+ tabs и по одному click выбрать каждую; focus/editor session должен соответствовать выбранной вкладке.
2. **Tabs, reorder:** press+drag tab через соседний tab; меняется порядок tabs, окно не двигается.
3. **Window drag:** drag по пустому header gap двигает окно; tab itself не является window-drag region.
4. **Provider setup:** добавить минимум два profiles; на cards назначить разные `Main` и `Cactus`; restart — routing сохраняется.
5. **Clear routing:** `Clear Main` и `Clear Cactus` дают независимый `None`, не цикля остальные providers.
6. **AI key storage:** после сохранения нового provider macOS Keychain prompt для AI не должен появляться. Проверить restart и успешный authenticated request.
7. **Iteration-81 key:** старый provider, whose key existed only in Keychain, должен потребовать повторный ввод key один раз; silent Keychain migration не ожидается.
8. **Local Cactus success:** `Ctrl+Y` для известного intent; local validated tip не делает online provider request.
9. **Online fallback:** подобрать explicit request, где local pipeline abstains; tip показывает `Cactusing...`, затем одну command или explicit failure.
10. **Platform:** local Mac online trace должен показывать `platform="macos"`; Enhanced SSH — verified remote platform, а не guessed local value.
11. **Prompt/body:** в `nexus::ai_payload` проверить, что user request, platform, shell, cwd и JSON `{"command":...}` contract реально присутствуют в provider body.
12. **Failure:** неверный key/endpoint/unsupported structured output должен дать конкретный provider trace и UI `Cactus couldn't find a command.`, без hidden retry/failover.
13. **Warm-up log:** когда terminal уже `Ready`, через 5 s не должен появляться misleading INFO `switched to classic fallback`.

Release build после native gates:

```bash
cargo build -p nexus-app --release
```

Полный QA:

```bash
bash scripts/check.sh
```

## Известные ограничения

- Новые Rust-изменения **не скомпилированы на packaging host** из-за отсутствия toolchain; dependency-free source validators не заменяют `cargo check/clippy/test`.
- Tab fix основан на найденной event-ownership причине и source contract, но pinned GPUI 0.2.2/macOS AppKit behavior нужно подтвердить живым click+drag тестом.
- App-local AI credential encryption защищает от accidental/plaintext/config leakage и простого чтения одного ciphertext file, но не защищает от уже скомпрометированного процесса того же OS user, имеющего доступ и к ciphertext, и к локальному encryption key.
- Existing iteration-81 AI keys в Keychain намеренно не мигрируются автоматически; нужен one-time re-entry.
- OpenRouter strict JSON Schema работает только там, где выбранная model/provider действительно принимает structured-output contract. Ошибка видна в trace и fail-closed, automatic provider failover отсутствует.
- Generic OpenAI-compatible endpoints не получают принудительный `response_format`, чтобы не ломать endpoints без поддержки JSON Schema; их response всё равно проходит strict local parser.
- Online Cactus остаётся explicit `Ctrl+Y` only; automatic local tips не отправляют network request.
- Classic SSH не получает guessed Linux. Remote online fallback доступен только при verified platform Enhanced SSH.
- Future-incompat warnings `block`/`proc-macro-error2` не устранены без target-toolchain `cargo report` и безопасного upstream migration path.
- `/workspace/projects/nexus-terminal/current` не обновлён до native validation.

## Что важно для следующей итерации

1. Сначала прогнать **native** `fmt/check/clippy/test` на том же Mac/toolchain, где был `it81run.md`; если что-то падает — прислать полный output, не только последнюю ошибку.
2. Тестировать Cactus через `just run-ai-trace` и прислать участок от local explicit generation до final provider outcome. Новых логов должно хватить, чтобы увидеть exact prompt/body/OS/status/response без API key.
3. Для tab interaction проверить отдельно click, slow drag, fast drag через несколько tabs, mouse-up вне tab strip и затем обычный window drag; это самый важный живой GPUI gate этой итерации.
4. Прислать `cargo report future-incompatibilities --id 1`; после этого можно решать, нужен ли upstream dependency bump/GPUI migration и какой именно, вместо случайного обновления lockfile.
5. После успешных native gates iteration 82 можно продвинуть в `current`; до этого он остаётся отдельным full-source candidate.
