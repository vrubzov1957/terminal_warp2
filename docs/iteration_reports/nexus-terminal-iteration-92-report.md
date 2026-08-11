# Nexus Terminal — отчёт по итерации 92

## Статус: PARTIAL

Итерация выполнена поверх `nexus-terminal-iteration-91-result.zip` (SHA-256 `c8acbaa0f42446b8283072a48d25739704a1bff875f2361d0a7770c3198d2e66`), который использован как источник истины кода. `nexus-terminal-semantic-input-highlighting-research-tz.md` (SHA-256 `7f405b1f27ef18cde668f3358e91274b8057e31d4d265b3f3625fcf5f2b2df0f`) использован как обязательный архитектурный контракт semantic highlighting. Основание итерации — live feedback по iteration 91: alias-команда `github-backup` визуально могла менять foreground между бирюзовым, белым и серым.

Кандидат соответствует `/workspace/projects/nexus-terminal/iteration-92-work`. `/workspace/projects/nexus-terminal/current` не обновлён: packaging host не содержит `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`, поэтому обязательные native Rust gates и target-macOS GPUI visual acceptance невозможно честно подтвердить в этой среде.

## Что сделано

- Проведён повторный аудит полного пути `InputState buffer → shell segmentation → command/catalog semantics → path semantics → semantic snapshot → gpui-component renderer`.
- Найдена основная причина случайного цвета iteration 91: semantic Tree-sitter captures дописывались поверх штатного Bash highlight query, поэтому один и тот же AST node одновременно имел generic Bash foreground и Nexus semantic foreground. Итог зависел от внутреннего capture precedence, а не от semantic role.
- Удалена конкуренция foreground: composer всегда использует per-pane semantic-only highlight config. Bash grammar сохранена как structural parser, но стандартный Bash highlight query больше не является источником foreground composer.
- Даже при пустом semantic token set highlighter больше не откатывается на `bash`; uncaptured текст стабильно использует один `editor.foreground`.
- `PlainText` полностью исключён из semantic render captures. Обычные аргументы/options больше не получают дополнительную generic semantic окраску и не конкурируют с command/subcommand/path roles.
- Command exact/prefix/missing capture ограничен AST node `command_name`. Это устраняет типичный literal collision: в `echo echo` второй `echo` не может получить command color только из-за совпадения текста с первым.
- Найдена вторая причина нестабильности: shell integration асинхронно обновляла aliases/functions/builtins и completion catalog, но уже введённый draft не переоценивался до следующего text edit.
- `refresh_shell_catalog` теперь после смены `catalog_generation` немедленно пересчитывает command semantics для **текущего неизменённого InputState buffer**.
- Catalog-only recompute является presentation-only: не увеличивает editor generation, не меняет draft/cursor/selection, не принимает/скрывает ghost, не трогает Next Command и не инвалидирует Cactus tip state.
- Добавлен Rust regression contract для пользовательского кейса `github-backup`: shell alias обязан давать `KnownAlias → CommandExact`, а не `Subcommand`/neutral.
- Сохранены iteration-91 правила:
  - exact команда/alias/function/builtin/PATH executable → green;
  - любой подтверждённый prefix доступной команды → green;
  - definitive local miss после готовности catalog → red;
  - dynamic/catalog-loading/unresolved remote → neutral;
  - known subcommand из existing completion spec → turquoise;
  - exact positively validated path → pale green;
  - ordinary argument/option/missing ordinary path → normal foreground.
- `SemanticDecorationSnapshot` остаётся generation + source-text bound; stale path/semantic truth не применяется к другому draft.
- Никаких process spawn, `which`, `type`, `command -v` или PATH directory scan на keypress не добавлено.
- `gpui-component::InputState` остаётся единственным editor owner; mirrored overlay editor не добавлен.
- Ghost/history Next Command, completion popup и Cactus tip остаются отдельными presentation/state machines и не включаются в semantic parser input.
- Добавлен iteration-92 dependency-free source contract 17/17 и включён до Cargo gates.
- Historical iteration-91 validator сделан только metadata-forward-compatible; его semantic architecture checks не ослаблены.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 92, authoritative source hashes, candidate path, checks и актуальные ограничения renderer/native host.
- `.llm/decisions.md` → фиксированы новые invariants: semantic-only foreground ownership, immediate catalog reclassification, `command_name` scope, fail-neutral unknown.
- `CHANGELOG.md` → запись `0.3.92`.
- `crates/nexus-ui/src/pane.rs` → устранена stock Bash capture competition; semantic-only per-pane config; `PlainText` capture removal; `command_name` scoped command captures; shell-catalog refresh теперь немедленно пересчитывает неизменённый draft; добавлены renderer regression tests.
- `crates/nexus-ergonomics/src/lib.rs` → regression test `github-backup` как `KnownAlias → CommandExact`.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный iteration-92 runtime/renderer status.
- `docs/ITERATION_92_SEMANTIC_HIGHLIGHT_STABILIZATION_2026-08-11.md` → архитектура стабилизации, обе root causes, acceptance и target-Mac checklist.
- `docs/iteration_reports/nexus-terminal-iteration-92-report.md` → данный отчёт.
- `scripts/check.sh` → validator 92 перед native Cargo gates.
- `scripts/validate-iteration-91.py` → только metadata-forward compatibility для iteration 92; функциональные iteration-91 assertions сохранены.
- `scripts/validate-iteration-92.py` → новый dependency-free contract 17 checks.
- `MANIFEST.sha256` → пересобран перед упаковкой полного candidate.

## Архитектурные решения, важные для следующих итераций

- `SemanticDecorationSnapshot` — единственный semantic source of truth для foreground. Нельзя снова объединять его с generic Bash syntax colors как с равноправным источником.
- `InputState` остаётся single source of truth для draft/cursor/selection/IME/undo/wrap. Второй editor/overlay с копией текста запрещён.
- Shell parser и semantic resolver разделены: command positions идут через общий `nexus-intelligence::command_segments`; availability/prefix/subcommand — через existing catalog/spec services; UI не должен создавать отдельный shell parser.
- Catalog refresh является входным событием semantic presentation так же, как text edit. Если aliases/functions/builtins изменились, visible draft должен переоцениваться без необходимости дополнительного keystroke.
- Red foreground — только definitive local miss. `Unknown` не равен invalid.
- Command captures текущего renderer bridge должны быть structural (`command_name`), а не generic literal `word`, где это возможно.
- Pinned `gpui-component 0.5.1` по-прежнему не даёт публичный arbitrary foreground byte-range API. Поэтому domain model range-correct, а exact-literal Tree-sitter слой рассматривается только как replaceable renderer adapter.
- Оставшееся renderer limitation: одинаковые **non-command** literals, которые в одной строке реально имеют разные semantic roles, нельзя идеально различить по occurrence текущим exact-literal adapter. Для command position типичный collision устранён через `command_name`.
- Если это ограничение станет реальным live blocker, следующий шаг — compile-verified минимальный `InputState` custom-range seam/upstream patch, а не возврат к stock Bash captures и не mirrored editor.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-76.py` | passed | Исторические dependency-free contracts пройдены. |
| `python3 scripts/validate-iteration-77.py` | passed | `20/20`; action/family semantic regressions и terminal invariants сохранены. |
| `python3 scripts/validate-iteration-78.py` … `python3 scripts/validate-iteration-88.py` | passed | Исторические contracts пройдены; длинный объединённый shell-run делился на группы только из-за host timeout. |
| `python3 scripts/validate-iteration-89.py` | passed | `19/19`; typed GPUI tab DnD и adjacent contracts сохранены. |
| `python3 scripts/validate-iteration-90.py` | passed | `14/14`; macOS tab/window gesture source contract сохранён. |
| `python3 scripts/validate-iteration-91.py` | passed | `17/17`; semantic iteration-91 baseline сохранён. |
| `python3 scripts/validate-iteration-92.py` | passed | `17/17`; semantic-only foreground, alias refresh, `command_name`, ghost/Cactus ownership и metadata contract. |
| `python3 scripts/static-validate.py` | passed | Статическая source-package validation прошла после финальных изменений. |
| `python3 -m compileall -q scripts` | passed | Python scripts syntax/precompile check. |
| `python3 tools/intent-training/evaluate_router.py` | passed | all accuracy `0.8849`, top3 `0.9928`; EN `0.9000`, RU `0.9333`, multi `0.8333`. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | top1 `0.8947`, top3 `1.0`, critical `16/16`, exact phrase leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | accuracy `0.8696`, visible precision `1.0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures `0`, reviewed visible precision `1.0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | pre-Cactus artifact bundle `1.095 MiB`, budget `4 MiB`. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Bash syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Bash syntax. |
| `bash -n scripts/run-dev.sh` | passed | Bash syntax. |
| `bash -n scripts/dev-macos.sh` | passed | Bash syntax. |
| `bash -n scripts/package-macos.sh` | passed | Bash syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| `cargo fmt --all -- --check` | not-run | `bash: cargo: command not found` (exit 127). |
| `cargo check --workspace --all-targets --all-features` | not-run | `bash: cargo: command not found` (exit 127). |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `bash: cargo: command not found` (exit 127). |
| `cargo test --workspace --all-features` | not-run | `bash: cargo: command not found` (exit 127). |
| `cargo build -p nexus-app --release` | not-run | `bash: cargo: command not found` (exit 127). |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `bash: zsh: command not found` (exit 127). |

## Как собрать / запустить / проверить вручную

На целевом Mac из корня репозитория:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
```

Для обычного development запуска, если `just` установлен:

```bash
just run
```

или напрямую:

```bash
cargo run -p nexus-app
```

Обязательная live acceptance semantic composer:

1. Дождаться shell integration/catalog aliases.
2. Набрать `github-backup` и не исполнять: цвет должен стабильно оставаться green, без переключения turquoise/white/gray после фоновых snapshot/catalog events.
3. Набрать существующий command prefix (`g`, `uv`/`u` в окружении, где такие команды есть): green.
4. Набрать заведомо отсутствующий уникальный prefix после готовности catalog: red.
5. Проверить `echo echo`: первый `echo` green, второй normal foreground.
6. Проверить acceptance:

```text
uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Ожидание: `uv` green; `run` turquoise; `summaries` normal; exact existing directory pale green; `--modes` + value normal.
7. Проверить command pipeline (`git status && cargo test`) и wrappers (`sudo ...`) на отсутствие случайных generic Bash colors.
8. Одновременно держать history ghost / Next Command: ghost остаётся faint и не становится частью semantic input.
9. Держать Cactus tip: catalog/background semantic refresh не должен скрывать/перезапускать tip.
10. Проверить Unicode, multiline, soft wrap, selection, copy/paste, undo/redo и IME.

## Известные ограничения

- Native Rust compile/fmt/clippy/test не подтверждены на packaging host из-за полного отсутствия Rust toolchain.
- Живой GPUI/macOS rendering не может быть воспроизведён на Linux packaging host; пользовательская target-Mac проверка остаётся обязательной.
- `gpui-component 0.5.1` не предоставляет публичный arbitrary multiline foreground byte-range API. Semantic domain snapshot хранит корректные ranges, но текущий non-command renderer bridge всё ещё использует exact literal Tree-sitter predicates.
- Из-за этого редкий случай двух одинаковых non-command literals с разными semantic roles в одном draft остаётся ограничением presentation adapter. Reported alias/first-command collision устранён structural `command_name` scope и semantic-only foreground ownership.
- Shell-aware domain parsing по-прежнему распознаёт effective command за wrappers (`sudo`/`env`/`command` и т. п.), однако текущий exact-literal Tree-sitter bridge намеренно не возвращает generic `word` fallback для такого effective command: в отдельных wrapper-формах он может остаться neutral до внедрения настоящих byte-range style ranges. Это сознательный fail-neutral выбор против возврата literal-collision/random-color класса ошибок.

## Что важно для следующей итерации

- В первую очередь получить target-Mac `fmt/check/clippy/test` и live composer evidence именно для `github-backup`, `echo echo`, acceptance `uv run ...`, pipeline/wrapper, ghost и Cactus.
- Если native compiler покажет API/type mismatch, исправлять конкретный диагностический инвентарь без изменения semantic architecture.
- Если live test подтвердит стабильный reported alias case, не возвращать stock Bash syntax foreground в composer.
- Если останется реальная per-occurrence проблема одинаковых non-command literals, рассматривать минимальный compile-verified custom foreground range seam в pinned `InputState`; semantic/catalog/path services менять для этого не требуется.
