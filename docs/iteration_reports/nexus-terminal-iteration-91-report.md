# Nexus Terminal — отчёт по итерации 91

## Статус: PARTIAL

Итерация выполнена поверх `nexus-terminal-iteration-90-result.zip`, который использован как источник истины кода. `nexus-terminal-semantic-input-highlighting-research-tz.md` использован как обязательное ТЗ на динамическую семантическую подсветку composer. Предоставленный ранее Warp source в этой итерации не копировался и не становился зависимостью: его исследование уже зафиксировано в ТЗ, а реализация выполнена на существующих Nexus services и pinned Rust/GPUI stack.

Кандидат находится в `/workspace/projects/nexus-terminal/iteration-91-work`. `/workspace/projects/nexus-terminal/current` не обновлён: packaging host не содержит Rust toolchain/`cargo`/`rustfmt`/Clippy/`zsh`, поэтому обязательные native Rust gates невозможно честно подтвердить. Дополнительно pinned `gpui-component 0.5.1` не предоставляет публичный arbitrary foreground-range API для multiline `InputState`; semantic domain model реализован byte-range correct, но финальный presentation adapter пока использует изолированный exact-leaf Tree-sitter bridge и имеет одно явно описанное per-occurrence ограничение.

## Что сделано

- Реализован отдельный generation-bound semantic presentation model для текста composer: `CommandExact`, `CommandPrefix`, `CommandMissing`, `Subcommand`, `PlainText`, `ExistingPath`.
- Первое shell-command слово теперь различается по реальной доступности текущего окружения:
  - exact доступная команда/builtin/alias/function → зелёная semantic role;
  - неполный prefix, если существует хотя бы одна доступная команда/alias/function/builtin с таким prefix → зелёная semantic role;
  - definitive local miss после готовности catalog → красная semantic role;
  - dynamic expression, loading catalog и unresolved remote state → neutral, чтобы не давать ложный красный.
- Prefix lookup для PATH executables работает по уже загруженному сортированному in-memory catalog через lower-bound/`partition_point`; subprocess (`which`, `type`, `command -v`) и filesystem directory scan на каждый keypress не добавлены.
- Устранён отдельный UI tokenizer: в `nexus-intelligence` добавлен общий shell-aware `command_segments`, а прежний `command_tokens` теперь выводится из этой же модели. Она сохраняет command boundaries, wrappers (`sudo`, `env`, `command` и существующий wrapper contract) и byte-ranges аргументов.
- Subcommand classification переиспользует существующий `StaticCommandSpec` completion corpus, а не правило «второе слово всегда бирюзовое». Для acceptance-кейса добавлен минимальный `uv` spec с `run`.
- Реализован acceptance-контракт `uv run summaries /Users/.../subtitles/ --modes ...`:
  - `uv` → valid command role;
  - `run` → known subcommand role;
  - `summaries`, `--modes` и значение → normal foreground;
  - exact positively validated existing path → muted/pale green;
  - incomplete/missing ordinary path → normal foreground.
- Direct command paths (`./tool`, `/path/to/tool`, `~/...`) не получают ложное решение из PATH catalog: их command role уточняется existing async path validation. `ExistingExecutable` делает command valid; definitive missing/non-executable path делает command invalid; unresolved/timeout остаётся neutral.
- Path validation осталась асинхронной, bounded/cancellable и generation-gated. При каждом edit command/subcommand semantic snapshot обновляется синхронно, старый path-color немедленно снимается, а pale-green возвращается только после положительного результата той же generation.
- Semantic snapshot содержит generation и точный source text. Stale semantic/path result не может быть применён к изменившемуся draft.
- `gpui-component::InputState` остался единственным владельцем реального текста, cursor, selection, multiline, soft-wrap, IME и undo/redo. Второй mirrored/overlay editor не создавался.
- Ghost autosuggestion и Next Command остаются отдельным presentation layer и не включаются в semantic parser input. Prefix command state не считается executable для Next Command acceptance.
- Cactus/Needle tip state и completion popup не объединялись с semantic renderer; подсветка только переиспользует command/signature knowledge и не вызывает inference/accept/submit.
- Текущий path-only exact Tree-sitter adapter обобщён в один semantic renderer bridge с exact leaf captures (`word`, `raw_string`, `string`) без wildcard. Роли отображаются на theme captures: green, red, turquoise, pale-green, neutral.
- Добавлен красный theme capture для definitive invalid command; существующие green/turquoise/pale-green/neutral theme roles переиспользованы.
- Добавлены Rust model/regression tests для exact/prefix/missing, `uv run`, remote fail-neutral, generation staleness, existing/missing path merge, direct executable path, Unicode path и запрета wildcard query.
- Добавлен dependency-free validator iteration 91 и включён до Cargo gates в `scripts/check.sh`.
- Исторические validators 89/90 сделаны metadata-forward-compatible для iteration 91; их функциональные DnD/window contracts не ослаблялись.
- Исходное research-ТЗ сохранено внутри репозитория для traceability, добавлен implementation design iteration 91, обновлены implementation status, decisions, changelog и project metadata.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 91, authoritative source hashes, candidate path, проверки и ограничения среды/renderer.
- `.llm/decisions.md` → архитектурные решения semantic composer pipeline и renderer boundary.
- `CHANGELOG.md` → запись `0.3.91`.
- `crates/nexus-intelligence/src/syntax.rs` → общий `CommandSegment`/`command_segments`; `command_tokens` теперь использует тот же parser model; добавлена regression-проверка wrappers/arguments/command boundaries.
- `crates/nexus-ergonomics/src/lib.rs` → `KnownPrefix`, semantic snapshot/span model, exact/prefix/missing resolver, subcommand classification через existing specs, минимальный `uv run` corpus и Rust acceptance tests.
- `crates/nexus-ui/src/pane.rs` → generation-safe semantic snapshot orchestration, sync command repaint + async path merge, semantic role → exact-leaf renderer adapter, stale protection, direct command-path truth и UI regression tests; InputState/ghost/Cactus ownership сохранены.
- `crates/nexus-app/src/main.rs` → theme capture для красной invalid-command semantic role.
- `docs/IMPLEMENTATION_STATUS.md` → состояние iteration 91 и обязательные target gates.
- `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md` → копия обязательного research/implementation ТЗ для repository traceability.
- `docs/ITERATION_91_SEMANTIC_COMPOSER_HIGHLIGHTING_2026-08-11.md` → архитектурное описание реализации, data flow, invariants и renderer limitation.
- `docs/iteration_reports/nexus-terminal-iteration-91-report.md` → данный отчёт.
- `scripts/check.sh` → validator 91 добавлен до native Cargo gates.
- `scripts/validate-iteration-89.py` → только metadata-forward-compatibility для последующей итерации; DnD assertions сохранены.
- `scripts/validate-iteration-90.py` → только metadata-forward-compatibility для последующей итерации; tab/window gesture assertions сохранены.
- `scripts/validate-iteration-91.py` → dependency-free contract semantic highlighting, performance boundaries и соседнего UX ownership.
- `MANIFEST.sha256` → будет пересобран после удаления generated caches непосредственно перед упаковкой результата.

## Архитектурные решения, важные для следующих итераций

- `InputState` остаётся single source of truth и единственным editor owner. Нельзя решать semantic colors вторым прозрачным/mirrored editor: это создаст расхождение cursor/selection/IME/wrap/glyph shaping.
- Syntax и semantics разделены. Tree-sitter остаётся presentation/syntax transport текущего pinned Input, но truth command validity/subcommands/paths находится в `nexus-intelligence` + `nexus-ergonomics` + path service.
- Не вводить второй shell tokenizer в UI. Command positions, wrappers и argument ranges должны продолжать идти через `command_segments`.
- Command validity не имеет права запускать process/file scan на keypress. PATH catalog должен обновляться отдельно, а interactive lookup оставаться in-memory.
- Prefix validity — отдельное состояние, не эквивалент exact executable. Оно подходит для foreground UX, но не должно автоматически разрешать Next Command execution/acceptance или другие side effects.
- Unknown не равен invalid: remote/catalog-loading/dynamic command должен fail-neutral.
- Subcommand semantic role подтверждается command signature/completion knowledge; ordinal position не является семантикой.
- Existing path color является только exact positive filesystem truth. Prefix completion существующего пути не делает неполный введённый token существующим.
- Все async path responses привязаны к editor generation. Старый green path никогда не должен переживать edit нового path token.
- `SemanticDecorationSnapshot` является целевой domain boundary. Текущий `SemanticShellToken`/Tree-sitter exact-literal слой — replaceable renderer adapter, а не новая source of truth.
- Нельзя возвращать wildcard Tree-sitter captures: iteration 52 уже показала over-capture enclosing Bash nodes.
- Pinned `gpui-component 0.5.1` renderer пока не умеет публичные arbitrary byte-range foreground styles. Если на target-Mac потребуется устранить identical-literal limitation, следующий шаг — небольшой compile-verified patch/upstream seam именно в Input renderer, а не fork GPUI архитектуры и не новый editor.
- Warp source остаётся research reference; AGPL implementation не копируется в Nexus.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Статическая проверка репозитория прошла после финальных semantic изменений. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-88.py` | passed | Исторический dependency-free regression-контур пройден; тяжёлые validators запускались группами из-за timeout одного общего shell процесса. |
| `python3 scripts/validate-iteration-89.py` | passed | 19/19; Warp-style tab DnD contract сохранён. |
| `python3 scripts/validate-iteration-90.py` | passed | 14/14; macOS tab/window gesture ownership contract сохранён. |
| `python3 scripts/validate-iteration-91.py` | passed | 17/17; semantic command/prefix/subcommand/path, stale protection, palette и соседний UX ownership. |
| `python3 tools/intent-training/evaluate_router.py` | passed | Overall accuracy 0.8849, top-3 0.9928; EN/RU/multilingual slices в прежнем диапазоне. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | 76 reviewed rows; top-1 0.8947, top-3 1.0, critical 16/16. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | 46 rows; accuracy 0.8696, visible precision 1.0. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures 0, reviewed visible precision 1.0. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | Pre-Cactus bundle 1.095 MiB при budget 4 MiB. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python scripts/tooling byte-compile; generated `__pycache__` удалены перед упаковкой. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Bash syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Bash syntax. |
| `bash -n scripts/run-dev.sh` | passed | Bash syntax. |
| `bash -n scripts/dev-macos.sh` | passed | Bash syntax. |
| `bash -n scripts/package-macos.sh` | passed | Bash syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| Parse repository JSON/TOML | passed | JSON 11/11, TOML 40/40. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found` (exit 127). |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found` (exit 127). |
| `cargo build -p nexus-app --release` | not-run | `cargo: command not found` (exit 127). |
| `just run` | not-run | `just: command not found` (exit 127). |
| Live GPUI composer visual/IME/macOS test | not-run | Packaging environment is Linux and has no built Nexus/macOS runtime. |

`rustc`, `rustfmt` и `clippy-driver` также отсутствуют (`command not found`). Static/source validators не выдаются за доказательство Rust-компиляции. Поэтому статус не повышен до `SUCCESS`, а `current` не продвинут.

## Как собрать / запустить / проверить вручную

На target Mac из корня распакованного результата:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
just run
```

После native gates выполнить acceptance вручную.

### Основной semantic case

В composer набрать:

```text
uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

При условии, что `uv` доступен в активном PATH, а `/Users/user/Desktop/subtitles/` действительно существует:

1. `uv` — зелёный.
2. `run` — бирюзовый.
3. `summaries` — обычный белый/сероватый foreground.
4. Полный существующий `/Users/user/Desktop/subtitles/` — бледно-зелёный.
5. Изменить путь на несуществующий `/Users/user/Desktop/subtitle`: он должен сразу стать neutral и не ждать старого async green result.
6. `--modes` и всё значение — обычный foreground.

### Prefix / missing

При доступных `uv`/`uname`/других `u*`:

```text
u
uv
uvz
ds
```

Проверить:

- `u` → green prefix;
- `uv` → green exact;
- `uvz` → red после готовности local catalog, если такого prefix нет;
- `ds` → red после готовности local catalog, если такого prefix нет.

Проверить builtin/alias/function prefix отдельно: доступная shell-команда не должна становиться red только потому, что она не отдельный бинарник.

### Structural cases

Проверить:

```text
git status && cargo test
sudo uv run summaries /tmp/input
$TOOL run
./existing-executable
./missing-executable
```

Ожидания:

- command после `&&`, pipeline/newline снова получает command validity;
- `status`, `test`, `run` окрашиваются как subcommand только при наличии соответствующего static spec;
- positional args не становятся бирюзовыми по позиции;
- dynamic `$TOOL` neutral;
- direct existing executable green после path validation;
- definitive missing direct executable red.

### Regression UX

1. Вводить быстро символы в command prefix и path: цвет не должен отставать/возвращаться от stale generation.
2. Получить history/Next Command faint ghost; менять command prefix. Ghost остаётся faint и не перекрашивается как реальный token.
3. Принять ghost `Right`: только после вставки в реальный buffer вставленная часть участвует в semantic analysis.
4. Открыть native completion и использовать `Tab`; semantic repaint не должен менять popup selection/replacement range.
5. Вызвать Cactus tip (`Ctrl+Y` по текущему contract); semantic coloring не должно запускать второй inference, сбрасывать tip или принимать команду.
6. Проверить multiline/Shift+Enter, soft-wrap, selection, copy/paste, undo/redo.
7. Проверить IME/dead keys и Unicode path/arguments.
8. Проверить `git git`/другой одинаковый literal в разных semantic roles: это текущий известный renderer edge-case; domain semantics правильны, но exact-literal adapter может дать обоим occurrences один приоритетный цвет.
9. Повторно проверить tab drag из iteration 90, чтобы composer changes не затронули topbar interaction.

После ручной проверки выполнить полный pipeline:

```bash
bash scripts/check.sh
```

## Известные ограничения

- Native Rust `fmt/check/clippy/test/build` не выполнены на packaging host из-за отсутствия Rust toolchain. Это главный blocker для promotion.
- Pinned `gpui-component 0.5.1` не имеет публичного произвольного foreground styling по byte-ranges multiline `InputState`. Для этой итерации semantic truth отделена от renderer и отображается через проверенный exact-leaf Tree-sitter transport.
- Из-за exact-literal renderer transport два одинаковых literal token в одном draft с разными semantic roles нельзя гарантированно окрасить различно по occurrence; применяется deterministic highest-priority role для такого literal. Это presentation limitation, а не потеря range-информации domain snapshot.
- Из-за того же pinned renderer semantic token-set change всё ещё требует обновления per-pane highlighter language/query. Interactive resolver не выполняет process/filesystem scan, но окончательный desired arbitrary-range seam устранит и эту renderer churn.
- Добавлен только минимальный `uv run` static signature, достаточный для acceptance-кейса. Полнота semantic subcommand coverage зависит от существующего versioned completion corpus и должна расширяться там, а не отдельным highlight-only словарём.
- Unknown remote command намеренно neutral до появления authoritative remote catalog; local PATH нельзя использовать как truth для SSH pane.
- Live macOS visual behavior, IME и exact palette perception требуют target-Mac проверки.
- `/workspace/projects/nexus-terminal/current` намеренно не обновлён.

## Что важно для следующей итерации

- Первое действие: на target Mac выполнить `fmt/check/clippy/test/build` и ручную semantic/ghost/Cactus/IME матрицу из этого отчёта. Все compile/lint failures исправлять поверх iteration-91 candidate, не откатывая semantic architecture.
- Если primary acceptance визуально работает, а remaining issue только identical-literal/per-occurrence, не переписывать semantic resolver. Добавить минимальный compile-verified arbitrary range-style seam в exact pinned `gpui-component` Input renderer либо дождаться/использовать совместимый upstream API.
- После появления native range styling удалить `SemanticShellToken -> dynamic Tree-sitter query` adapter, но оставить `SemanticDecorationSnapshot`/command/path services без изменения.
- Не создавать highlight-only subcommand dictionary. Расширять `StaticCommandSpec`/completion IR как общий source of truth.
- Измерить input latency на target Mac. Semantic fast path должен оставаться полностью in-memory; любое появление subprocess/file scan на keypress считать regression.
- После успешных native gates и live acceptance можно продвинуть candidate в `current`; до этого source result остаётся PARTIAL candidate.
