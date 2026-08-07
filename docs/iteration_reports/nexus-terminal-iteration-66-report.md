# nexus-terminal iteration 66 report

## Статус

**PARTIAL**

Кандидат доработан по наблюдениям target-Mac после iteration 65 и прошёл все доступные в packaging environment dependency-free проверки. Нативные Rust/GPUI проверки выполнить здесь невозможно: в окружении отсутствуют Cargo/rustc/rustfmt/Clippy/zsh, хост Linux, а целевая платформа проекта macOS. Поэтому `/workspace/projects/nexus-terminal/current` не обновлялся.

## Что сделано

- Исправлена зона обычного click-select блока: metadata/header, текст команды, output и footer используют одну модель whole-block selection. Интерактивные элементы блока остаются отдельными владельцами pointer events.
- Убрана причина кратковременного визуального переключения при удержании мыши. Plain mouse-down больше не создаёт `TimelineSelection` и не строит полный transcript. Text selection включается только после реального drag порога 3 px.
- Закрыт click-through у плавающей кнопки прокрутки выбранного блока вниз: элемент occluding и останавливает собственный mouse-down/click.
- Централизован keyboard-copy state machine: selected composer text → selected transcript text → selected blocks. Whole-block copy включает command + output и использует существующий единый formatter блока.
- Для PC foreground `Ctrl+C` сначала копируется явное Nexus selection, затем всё равно отправляется interrupt foreground-команде. macOS `Cmd+C` остаётся copy-only.
- `Close other tabs` и `Close tabs to right` теперь закрывают попавшие в scope SSH session tabs. Подтверждение для local running/unsaved activity сохранено; SSH transfer/forward lifecycle не перенесён в UI и остаётся broker-owned.
- Добавлено структурированное логирование фактических переходов semantic/rich presentation с `previous`, `next` и `reason`. Логирование не выполняется на каждом обычном mouse move.
- Проведён отдельный аудит производительного timeline path относительно iteration 59. Сохранены `TIMELINE_OUTPUT_CHUNK_LINES = 24`, `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`, исходный display-first predicate прямого renderer, bounded source/paint caches и modifier-scoped semantic enrichment. Whole-block selection и pending click не инвалидируют direct chunks.
- Обновлён historical validator iteration 65 так, чтобы он проверял собственные контракты и не ломал стандартный check workflow только потому, что текущая candidate iteration уже выше 65.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → deferred text-selection activation, whole-block click coverage, pointer isolation, copy priority, PC Ctrl+C behavior, semantic transition logging и regression test drag threshold.
- `crates/nexus-ui/src/workspace.rs` → SSH-aware bulk tab closing через существующий `close_tab_at`/session lifecycle.
- `scripts/validate-iteration-65.py` → historical metadata contract допускает последующие candidate iterations, сохраняя проверки iteration 65.
- `scripts/validate-iteration-66.py` → dependency-free contracts iteration 66, включая display-first/performance invariants iteration 59.
- `scripts/check.sh` → iteration 66 validator включён в стандартный check pipeline.
- `docs/ITERATION_66_BLOCK_INTERACTION_COPY_SSH_PERFORMANCE_2026-08-07.md` → root cause, архитектурная модель, performance audit и target-Mac acceptance matrix.
- `.llm/decisions.md` → зафиксирован display-first click invariant и clipboard/SSH решения.
- `.llm/project.json` → iteration/source/candidate/test commands/limitations обновлены на iteration 66.
- `.llm/reports/nexus-terminal-iteration-66-report.md` → этот отчёт.
- `CHANGELOG.md` → запись 0.3.66.
- `BUILD_AND_VALIDATION_NOTE.md` → validation/release note iteration 66.
- `MANIFEST.sha256` → будет пересчитан после финального формирования полного candidate tree.

## Архитектурные решения, важные для следующих итераций

- Ordinary block click обязан оставаться display-first. Он не имеет права создавать full transcript или rich output только ради определения будущего click vs drag.
- Whole-block selection и transcript text selection являются двумя разными state machines. Rich transcript selection разрешён только после фактического drag.
- `selected_blocks`, `pending_block_click` и pointer origin не должны входить в `timeline_direct_output_chunk_allowed`; иначе click-select снова станет performance regression.
- Semantic hover для URL/path/IP остаётся opt-in по platform modifier и только для одного hovered block. Если presentation mode меняется, причина должна быть видна в structured logs.
- Clipboard ownership определяется явным selection state, а не текущим keyboard focus. Это необходимо потому, что composer намеренно остаётся главным focus owner после timeline interaction.
- PC `Ctrl+C` в foreground сохраняет terminal interrupt semantics даже если одновременно копирует выделенный Nexus text.
- Explicit bulk close является достаточным intent для SSH session tabs. Local unsafe work сохраняет отдельный safety gate. Transport-level transfer/forward state не должен привязываться к lifetime одной session tab.
- Iteration-59 virtual list/direct renderer architecture остаётся performance baseline. Новые UX-функции должны добавляться как bounded overlay/state, а не через materialization всей истории.

## Проверки

| Команда | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | dependency-free repo contracts прошли |
| `python3 scripts/validate-iteration-58.py` | passed | historical contract |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12, включая direct renderer/cache contracts |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-65.py` | passed | 10/10 после исправления historical metadata guard |
| `python3 scripts/validate-iteration-66.py` | passed | 10/10 |
| `python3 -m py_compile scripts/static-validate.py scripts/validate-iteration-{58..66}.py` | passed | Python syntax |
| `bash -n scripts/check.sh` | passed | shell syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | все dependency-free validators 58-66 проходят, затем `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain отсутствует |
| `RUST_LOG=nexus=info cargo run -p nexus-app` | not-run | Rust toolchain + macOS GPUI runtime отсутствуют |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует |

## Как собрать / запустить / проверить вручную

Из корня репозитория на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info cargo run -p nexus-app
```

Dependency-free regression suite:

```bash
python3 scripts/static-validate.py
for n in {58..66}; do python3 scripts/validate-iteration-$n.py; done
```

Manual acceptance:

1. Plain-click metadata, command, output and footer у разных блоков: каждый регион выбирает whole block.
2. Кликнуть filter/syntax/three-dot/scroll-to-bottom: действия выполняются, underlying block не выбирается как side effect.
3. Выбрать несколько блоков `Cmd`/`Shift` и нажать `Cmd+C`: clipboard содержит command + output выбранных блоков в timeline order.
4. При одновременно выбранных blocks и composer text `Cmd+C` копирует composer text.
5. При отсутствии composer selection, но наличии transcript text selection, copy берёт transcript text, а не whole blocks.
6. С PC keyboard mapping и running foreground command выделить transcript text, нажать `Ctrl+C`: selection копируется и процесс получает interrupt.
7. На нескольких local/SSH tabs проверить `Close other tabs` и `Close tabs to right`: SSH sessions закрываются; unsafe local tabs сохраняют safety behavior.
8. Нажать и удерживать мышь на обычном block output без drag: IP/path semantic decoration и chrome geometry не должны появляться/переключаться только из-за mouse-down.
9. Удержать `Cmd` над semantic output: enriched state появляется только у hovered block; в `RUST_LOG=nexus=info` есть `timeline semantic enrichment changed` с корректным reason.
10. Повторить large-output fixture iteration 59 с блоками в десятки/сотни тысяч строк и проверить latency/scroll telemetry: normal path остаётся chunked/direct, ordinary clicks не вызывают full transcript materialization.

## Известные ограничения

- Packaging host не может подтвердить Rust compilation, Clippy warnings/dead-code/accessibility diagnostics или Rust tests.
- GPUI bubbling/capture/occlusion и system clipboard behavior требуют живого macOS runtime acceptance.
- PC `Ctrl+C` ветка требует фактической проверки с PC keyboard mapping/host input path.
- Live SSH close semantics требуют реального connected host, включая проверку, что broker-owned transfer/forward остаётся независимым.
- Performance audit подтверждает сохранность архитектуры и устраняет найденную post-59 regression path, но не заменяет target profiling/soak large-output fixture.
- Candidate не должен заменять `current` до прохождения native Rust + target-Mac gates.

## Что важно для следующей итерации

- Прислать полный вывод `cargo run` / `cargo check` / `cargo clippy -D warnings`, если target compiler найдёт API/type/warning issues.
- При UX-регрессии приложить короткий сценарий: область click, modifiers, whether pointer dragged, current timeline position и relevant `timeline semantic enrichment changed` log lines.
- Если large-output profiling ухудшится, сначала сравнивать telemetry direct-frame ratio/cache misses/transcript activation с iteration 59. Не увеличивать cache и не переводить normal output в rich renderer без профилирования.
