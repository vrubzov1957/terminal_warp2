# Nexus Terminal — отчёт по итерации 96

## Статус: PARTIAL

Функциональная работа по исходникам завершена и dependency-free контракты проходят, но `current` **не продвигается**: packaging host не содержит Rust toolchain/`zsh` и не может запустить macOS GPUI runtime. Поэтому нативные `fmt/check/clippy/test`, фактическая latency ввода и визуальный target-Mac acceptance остаются обязательными внешними gates.

### Вход и роль материалов

- **Основной источник истины:** фактически предоставленный `archive_v95.zip` (`SHA-256 156a9954648c7fc5e2e8b769b7f00b852a13bddf2f8af86e87c9986a66b090fe`). Хотя в тексте задания упомянут `nexus-terminal-iteration-92-result.zip`, такого вложения в текущей итерации нет; `archive_v95.zip` является единственным репозиторным архивом и содержит код/отчёт iteration 95, поэтому использован как authoritative slice.
- **Доп. материалы:** `it95run-1.md` и `it95run-2.md` — target-Mac runtime traces semantic composer; использованы как диагностическое доказательство причин flicker/lag.
- **Доп. материал:** `ch_roadmap_1-11(3).md` — продуктовый roadmap/архитектурный ориентир; не применялся как patch source.
- **Встроенный специализированный документ:** `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md` — semantic highlighting research/TZ.
- Сохранённого `/workspace/projects/nexus-terminal/current` на packaging host не было. Входной архив не смешивался с другим репозиторием.
- Входной архив содержал stale `.llm/project.json` (iteration 75) и неполную историческую `.gitignore` intent-training policy, несмотря на наличие отчётов/кода до iteration 95. Metadata приведена к iteration 96; ранее принятые ignore-инварианты восстановлены без изменения intent runtime.

## Что сделано

- Локализован главный источник красно-зелёного мерцания из target-Mac логов: sync command resolver правильно выдавал `KnownPrefix`/`KnownExecutable`, после чего cursor-oriented path validation проверял тот же обычный token как filesystem path и `NotFound` перезаписывал semantic role в `CommandMissing`.
- Разделены два разных path-контракта:
  - completion/navigation сохраняют прежний cursor-driven `extract_path_tokens`;
  - semantic foreground использует новый strict `extract_path_highlight_tokens`, который отправляет в filesystem validator только path-shaped tokens.
- Убрана filesystem path validation обычных command/argument tokens на каждом keypress. Это одновременно устраняет неверный override и уменьшает async work/repaint pressure в input hot path.
- Добавлен defensive merge invariant: path truth может заменить first-command semantic role только когда сам command token path-shaped (`/`, `./`, `../`, `~/...`, включая quoted form). Случайный `PathDecoration::NotFound` для `freeb` больше не способен сделать command prefix красным.
- Уточнена lifecycle-семантика prefix:
  - `freeb` при существующем `freebuff` → live `KnownPrefix`, green;
  - `freeb ` → token committed, exact command отсутствует → `Missing`, red;
  - `freebuff` и `freebuff ` → `KnownExecutable`, green.
- Previous-generation `path_decorations` очищаются до sync trace/merge, поэтому старые byte ranges не фигурируют как текущая semantic evidence и не дают `<invalid-range:...>` при новом draft.
- В async path-result path оставлена строгая session/generation gate; после `refresh_editor_semantics` удалён дополнительный unconditional `cx.notify()`. `InputState::set_custom_highlights` уже idempotent и уведомляет только при фактическом изменении presentation ranges.
- Добавлен positive-path regression: strict semantic extractor + filesystem validator должны вернуть `ExistingDirectory` для реально созданной temporary directory. Existing path merge в UI по-прежнему превращает положительный result в pale-green `ExistingPath`; missing ordinary path остаётся neutral.
- Убран диагностический источник лагов: `gpui-component` per-frame `semantic paint pass/range` переведён с DEBUG на TRACE. На DEBUG остаются change-driven editor snapshot, classification, published ranges, path results и фактически принятые `InputState` custom ranges.
- Добавлен отдельный глубокий режим `NEXUS_SEMANTIC_PAINT_TRACE=1` / `just run-semantic-paint-trace` для actual paint evidence. Обычный `just run-semantic-trace` теперь пригоден для проверки latency, потому что не пишет paint-event каждый frame.
- Добавлены Rust regression tests и dependency-free validator iteration 96; исторические validators 91–95 сделаны только metadata/source-lineage forward-compatible там, где новый authoritative archive/candidate иначе ошибочно отклонялся.
- Восстановлены отсутствовавшие во входном архиве `.gitignore` правила для local intent corpora/training venv/build staging, чтобы ранее принятые validators 79/80 снова выполняли исходный контракт.
- Обновлены metadata, changelog, implementation status, decisions и target-Mac validation note.

## Изменённые/новые файлы

- `.gitignore` → восстановлены ранее принятые ignore-пути `.intent-data`, training venv и transactional intent build staging; release model binaries не игнорируются.
- `.intent-data/` (generated local files из входного архива) → удалена из release candidate согласно восстановленной repository policy; raw external corpus/training state не является source artifact.
- `.llm/project.json` → project-id `nexus-terminal`, iteration 96, authoritative input hashes, candidate path, актуальные test commands и ограничения среды.
- `.llm/decisions.md` → зафиксированы separate completion/semantic path policies, live-prefix rule, path-shaped merge precedence, stale-range cleanup и TRACE-only paint logging.
- `CHANGELOG.md` → запись `0.3.96`.
- `BUILD_AND_VALIDATION_NOTE.md` → target-Mac native/visual/latency matrix iteration 96 и distinction DEBUG vs paint TRACE.
- `Justfile` → `run-semantic-trace` описан как change-driven DEBUG; добавлен `run-semantic-paint-trace` для opt-in per-frame renderer evidence.
- `crates/nexus-app/src/main.rs` → `NEXUS_SEMANTIC_PAINT_TRACE` участвует в file/line tracing diagnostics mode.
- `crates/nexus-intelligence/src/path.rs` → общая extractor implementation с cursor policy; новый strict `extract_path_highlight_tokens`; regression tests plain token/explicit path/real existing directory.
- `crates/nexus-ergonomics/src/lib.rs` → semantic path candidates используют strict extractor; `KnownPrefix` разрешён только для live draft token; regression tests `freeb/freebuff` и acceptance path candidate set.
- `crates/nexus-ui/src/pane.rs` → stale path ranges clear-before-sync; path-shaped command override gate; redundant async notify removed; defensive semantic merge test.
- `scripts/patch-gpui-component-semantic-input.py` → custom-range acceptance remains change-driven DEBUG; actual paint pass/ranges are TRACE-only.
- `scripts/run-dev.sh` → explicit DEBUG semantic mode и opt-in per-frame paint TRACE mode.
- `scripts/check.sh` → validator 96 добавлен до native Cargo gates.
- `scripts/validate-iteration-91.py` → только forward-compatible source/candidate lineage для iteration 96.
- `scripts/validate-iteration-92.py` → только forward-compatible source/candidate lineage для iteration 96.
- `scripts/validate-iteration-93.py` → только forward-compatible source lineage для supplied iteration-95 archive.
- `scripts/validate-iteration-94.py` → только forward-compatible source lineage для supplied iteration-95 archive.
- `scripts/validate-iteration-95.py` → metadata contract принимает iteration 95-or-newer, не ослабляя renderer contract.
- `scripts/validate-iteration-96.py` → новый dependency-free 17-point contract root cause / path hot path / prefix lifecycle / merge precedence / repaint / logging.
- `docs/ITERATION_96_SEMANTIC_INPUT_STABILITY_PERFORMANCE_2026-08-11.md` → root cause, data flow, logging policy и exact target-Mac acceptance.
- `docs/IMPLEMENTATION_STATUS.md` → iteration 96 status и обязательные native/live gates.
- `docs/iteration_reports/nexus-terminal-iteration-96-report.md` → данный отчёт.
- `MANIFEST.sha256` → пересобирается по финальному clean source tree перед упаковкой.

## Архитектурные решения, важные для следующих итераций

- Completion и semantic path highlighting **не могут** использовать одинаковое правило «cursor token = probable path». Completion допускает speculative cursor token; foreground path truth — только explicit path-shaped token.
- Synchronous first-command status остаётся полностью in-memory. Нельзя добавлять process spawn, PATH scan или filesystem metadata lookup на каждый keypress ради command exact/prefix.
- `KnownPrefix` — transient editing affordance, а не валидность завершённой shell-команды. После commit separator нужен exact match либо definitive missing (если локальный catalog authoritative).
- Path truth имеет authority над command truth только для direct command path. Для обычного command name источником истины остаётся command catalog/shell catalog.
- Existing ordinary paths окрашиваются только positive filesystem truth; `NotFound` ordinary path не становится красным foreground.
- `InputState` остаётся единственным editor owner; никаких mirrored editors, same-text mutation repaint hacks и broad GPUI rewrite.
- Semantic diagnostics разделены по стоимости: DEBUG — change-driven semantic pipeline; TRACE — paint-frame proof. Performance measurements нельзя делать с per-frame TRACE.
- Стиль-only update обязан быть idempotent; дополнительный pane-level repaint после setter не добавляется без доказанной необходимости.
- `current` не продвигается до native compile/lint/test + target-Mac visual/latency proof.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Clean-tree прогон: `Static validation passed: 567 files; workspace manifest 29cfa3409193`. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-96.py` | passed | Все historical dependency-free contracts 58–96 пройдены сегментированными прогонами после исправления входной `.gitignore` policy. Semantic: 91 `17/17`, 92 `17/17`, 93 `10/10`, 94 `12/12`, 95 `16/16`, 96 `17/17`. |
| `python3 tools/intent-training/evaluate_router.py` | passed | all accuracy `0.884892`, top3 `0.992806`; multilingual top3 `1.0`. |
| `python3 tools/intent-training/evaluate_action_router.py` | passed | rows `76`, top1 `0.894737`, top3 `1.0`, critical `16/16`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_gate.py` | passed | rows `46`, accuracy `0.8696`, visible precision `1.0`, leakage `0`. |
| `python3 tools/intent-training/evaluate_tip_policy.py` | passed | failures `0`, reviewed visible precision `1.0`. |
| `python3 tools/intent-training/validate_model_bundle.py` | passed | bundle `1.095 MiB < 4 MiB`, exact model layouts recognized. |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python scripts compile; generated `__pycache__` removed before packaging. |
| `python3 -m py_compile scripts/validate-iteration-95.py scripts/validate-iteration-96.py scripts/patch-gpui-component-semantic-input.py` | passed | Modified Python validators/patcher syntactically valid. |
| `bash -n` modified/build shell scripts + Bash integration | passed | `setup/prepare/run-dev/cargo wrapper/dev/package` and Bash integration exit `0`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found` on packaging host. |
| `cargo fmt --all -- --check` | not-run / unavailable | `cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run / unavailable | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run / unavailable | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run / unavailable | `[nexus-semantic-input] cargo: command not found`, exit `127`. |
| `sha256sum -c MANIFEST.sha256` | passed in packaging pipeline | Manifest пересобирается после freeze отчёта и проверяется до ZIP; artifact доставляется только после повторного success. |
| clean ZIP extract + manifest/static/iteration-96 revalidation | passed in packaging pipeline | После freeze отчёта финальный ZIP распаковывается в чистый каталог и повторно проходит manifest, static validation и iteration-96 `17/17`; artifact доставляется только при success. |

## Как собрать / запустить / проверить вручную

На target Mac из корня репозитория:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
python3 scripts/validate-iteration-96.py
just run-semantic-trace
```

Manual acceptance в обычном DEBUG semantic mode:

1. Убедиться, что `freebuff` есть в command catalog/PATH.
2. Набирать по символам `f → fr → fre → free → freeb → freebu → freebuf → freebuff`: допустимый live prefix и exact command должны быть **стабильно зелёными**, без краткого красного/зелёного oscillation.
3. `freeb ` → красный; `freebuff ` → зелёный.
4. Гарантированно невозможный local prefix (`ds...`, выбранный так, чтобы ни одной команды с ним не было) → красный и **без** `path classification` для этого plain command token.
5. `uv run summaries /REAL/EXISTING/PATH/ --modes default#mistral#medium#1,socratic#5-mistral-medium` → `uv` green, `run` turquoise, `summaries` neutral, existing path pale green после positive path-result, `--modes` и value neutral.
6. Изменить path на отсутствующий → ordinary path neutral, не command-invalid red.
7. Rapid typing/backspace/paste: проверить отсутствие sticky input/visible delay. Для latency наблюдения не включать paint TRACE.
8. Unicode/quoted paths/multiline/selection/IME/undo-redo/ghost/completion/Cactus не должны менять ownership или ломаться от semantic repaint.
9. В DEBUG логах должны быть input snapshot → command semantic → published range → `InputState` accepted range; старые `<invalid-range>` path ranges не должны переноситься между editor generations.

Только если нужно доказать actual GPUI paint boundary:

```bash
just run-semantic-paint-trace
```

Этот режим специально пишет per-frame paint TRACE и **не пригоден** для оценки responsiveness.

## Известные ограничения

- Native Rust source correctness не подтверждена этим packaging host: отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy-driver`.
- macOS GPUI runtime здесь недоступен, поэтому нельзя честно заявить измеренное устранение input latency/flicker или визуально доказать pale-green existing path. Исправление опирается на target-Mac traces + source/data-flow contracts; live acceptance обязателен.
- `zsh` отсутствует, поэтому syntax gate Zsh integration не выполнен.
- Входной `archive_v95.zip` сам был metadata/ignore-policy inconsistent с содержащимися в нём iteration-95 docs; исправления этой repository bookkeeping policy включены и отдельно отмечены.
- Exact `gpui-component 0.5.1` local source patch остаётся обязательным через `scripts/cargo-nexus.sh`; raw dependency-resolving Cargo command без wrapper обходит semantic renderer patch.
- Cactus/Needle external runtime/license/target-network limitations предыдущих итераций не менялись.

## Что важно для следующей итерации

- Первый обязательный шаг — target-Mac native `fmt/check/clippy/test`, затем manual matrix выше с **обычным DEBUG**, не paint TRACE.
- Если `freeb/freebuff` всё ещё меняют цвет, прислать новый DEBUG fragment: теперь обычный token не должен иметь path-result вообще. Если path-result всё-таки есть, проблема локализована в extractor/request boundary.
- Если command semantics stable, но existing real path не pale green, включить DEBUG и проверить strict path candidate → `ExistingDirectory/ExistingFile/...` → published `ExistingPath`. Только затем при необходимости включать `run-semantic-paint-trace`.
- Если DEBUG показывает правильные ranges, а визуально цвет неверен, resolver/path code больше не менять: исследовать patched `InputState` style precedence/visible byte range actual paint.
- Измерить input-to-paint P95 на target Mac без TRACE и сравнить с roadmap gate (P95 ≤ 16.7 ms). Логи iteration 95 уже доказали, что прежний DEBUG paint spam нельзя использовать для такого измерения.
- После native + live acceptance можно продвинуть `/workspace/projects/nexus-terminal/current`; до этого iteration 96 должен оставаться candidate.
