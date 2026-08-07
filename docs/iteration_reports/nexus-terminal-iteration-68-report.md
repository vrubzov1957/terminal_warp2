# nexus-terminal iteration 68 report

## Статус

**PARTIAL**

Кандидат iteration 68 подготовлен на основе **точно выданного `nexus-terminal-iteration-67-result.zip`**. Target-Mac тест iteration 67 подтвердил, что высота animated Python/Rich-подобного running block больше не скачет, но остался локальный width-flicker одной live-строки и конфликт состояния floating-кнопки прокрутки к концу блока.

Оба дефекта доработаны без изменения authoritative terminal core и без отката iteration-59 virtualization. Все доступные dependency-free проверки проходят. Нативный Rust/GPUI gate на packaging-host выполнить невозможно: отсутствуют Cargo/rustc/rustfmt/Clippy/zsh, а хост не macOS. Поэтому `current` не заменён.

## Входные материалы и их роль

- `nexus-terminal-iteration-67-result.zip` → **основной источник истины** iteration 68.
- Результат runtime-теста пользователя → **acceptance input**: высота running output стабилизирована; одна строка продолжает мигать по ширине на каждом update tick; floating down-control мигает/исчезает при hover и не всегда прокручивает к низу блока.
- Предыдущее `upll.mov` → ранее полученный runtime-контекст той же Python-анимации; в iteration 68 не вводится отдельная трактовка ANSI-кодов поверх terminal core.
- Архитектурные решения iteration 59-67 → обязательные инварианты производительности и одного terminal truth.

## Что сделано

- Уточнён оставшийся width-flicker live output. Iteration 67 уже удерживает row-count high-water, но промежуточный erase/partial-redraw всё ещё мог инвалидировать direct-render chunk и на один frame показать более короткую строку.
- В live semantic presentation добавлен bounded coalescing для shrink-only rewrite существующей absolute line:
  - более короткая промежуточная версия не публикуется немедленно;
  - lifecycle-only snapshot не старит pending rewrite;
  - несколько подряд всё ещё более коротких partial redraw заменяют pending value, не попадая на экран;
  - одинаковая короткая строка при повторной output-publication считается устойчивой и публикуется;
  - non-shrinking redraw завершает quarantine сразу;
  - completion очищает pending state и остаётся точной authoritative синхронизацией.
- Pending rewrites остаются привязаны к bounded live deque и удаляются вместе с retention pruning. Отдельного background timer/cache не добавлено.
- Добавлен Rust regression lifecycle: normal rewrite/append → erase → lifecycle-only snapshot → ещё один partial shorter redraw → полный redraw → устойчивый genuinely-shorter row → exact completion.
- Исправлен root cause мигания floating `scroll-to-bottom` control:
  - button теперь владеет отдельным hover lock;
  - parent timeline больше не очищает child-owned lock, когда GPUI считает pointer ушедшим с parent surface на absolute/occluding child;
  - mouse move/down на кнопке останавливает propagation;
  - stale lock удаляется только когда target действительно перестал требовать прокрутки.
- Исправлена ошибка visibility predicate: materialized/requested range больше не используется как доказательство видимости. GPUI overdraw может заранее материализовать footer ниже viewport, поэтому fallback теперь опирается на measured visible range; native exact-bottom sentinel проверяется отдельно.
- Исправлена programmatic navigation кнопки для distant variable-height footer:
  - если footer уже measured, используется обычный `scroll_to_reveal_item`;
  - иначе `ListOffset` сначала staging-ит только последний output chunk;
  - после normal GPUI prepaint выполняется bounded reveal footer;
  - допускается максимум ещё один pass для unusually tall final chunk;
  - `measure_all` не используется, whole-list materialization не вводится.
- Усилена click-through защита: floating control очищает deferred block-click и pointer-origin state до global mouse-up selection path. Клик по кнопке не должен выделять блок под ней.
- Перепроверены iteration-59 invariants: 24-line chunks, 256-item viewport cache, display-first direct renderer, incremental live storage и один `ListState` сохранены.
- Historical validator iteration 67 обновлён так же, как 65/66 ранее: его release-record guard допускает более позднюю candidate iteration, не ослабляя собственные архитектурные контракты.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → live-row width coalescing, pending rewrite regression test, visible-range scroll-control predicate, child-owned hover/click isolation, bounded variable-height footer reveal.
- `scripts/validate-iteration-67.py` → historical project metadata guard допускает iteration > 67.
- `scripts/validate-iteration-68.py` → dependency-free contracts для live-row coalescing, button ownership, visible-range semantics, staged reveal и iteration-59 performance invariants.
- `scripts/check.sh` → iteration-68 validator включён в стандартный pipeline.
- `docs/ITERATION_68_LIVE_ROW_AND_SCROLL_CONTROL_STABILITY_2026-08-07.md` → root cause, архитектурные границы и target-Mac acceptance matrix.
- `.llm/project.json` → iteration/source/candidate/tests/limitations обновлены на 68.
- `.llm/decisions.md` → зафиксированы bounded live-row quarantine, child pointer ownership и запрет `measure_all` для этой навигации.
- `.llm/reports/nexus-terminal-iteration-68-report.md` → этот отчёт внутри полного candidate tree.
- `CHANGELOG.md` → запись `0.3.68`.
- `BUILD_AND_VALIDATION_NOTE.md` → validation/release note iteration 68.
- `MANIFEST.sha256` → пересчитан после окончательного формирования candidate tree.

## Архитектурные решения, важные для следующих итераций

- `alacritty_terminal` остаётся authoritative VT/grid. Coalescing касается только semantic block presentation между PTY publications; ANSI/VT parser в UI не дублируется.
- Live semantic presentation может временно удерживать предыдущую более широкую строку, если новая версия является shrink-only intermediate. Это не меняет final transcript: non-running snapshot всегда точный barrier.
- Quarantine не должен превращаться в timer, unbounded animation history или full-frame buffering. State ограничен текущими pending absolute rows внутри уже bounded live output.
- GPUI `materialized`/overdraw range нельзя использовать как synonym `visible`. Для pointer affordance требуется real bounds или measured visible range.
- Floating child controls владеют своим pointer/hover state и обязаны останавливать click-through в underlying block selection.
- Variable-height `ListState` остаётся единственным scroll model. Для distant reveal разрешён только bounded stage-near-target → normal prepaint → reveal. `measure_all` для такой UX-кнопки запрещён.
- Iteration-59 performance architecture остаётся release gate: `TIMELINE_OUTPUT_CHUNK_LINES = 24`, `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`, direct output path и bounded caches нельзя обходить ради устранения визуального flicker.

## Проверки

| Команда / проверка | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | static repo contracts |
| `python3 scripts/validate-iteration-58.py` | passed | historical renderer contract |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12, performance baseline |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-65.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-66.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-67.py` | passed | 10/10 после historical metadata guard |
| `python3 scripts/validate-iteration-68.py` | passed | 10/10 |
| `python3 -m py_compile scripts/validate-iteration-67.py scripts/validate-iteration-68.py` | passed | Python syntax |
| `bash -n scripts/check.sh` | passed | check-runner syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | dependency-free validations проходят; затем `cargo: command not found`, exit 127 |
| `cargo fmt --all -- --check` | not-run | cargo/rustfmt отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain отсутствует |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | Rust toolchain + target macOS GPUI runtime отсутствуют |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | zsh отсутствует |
| Source-use audit новых helper/state names | passed | все новые production helpers/fields имеют реальные call/read sites; dead-code suppression не добавлялся |
| `sha256sum -c MANIFEST.sha256` | passed | 412/412 файлов candidate tree после финального пересчёта |
| Повторная распаковка итогового ZIP + `sha256sum -c MANIFEST.sha256` | passed | полный archive tree совпадает по manifest; build/cache/log-мусор отсутствует |

## Как собрать / запустить / проверить вручную

Из корня результата на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free suite:

```bash
python3 scripts/static-validate.py
for n in {58..68}; do python3 scripts/validate-iteration-$n.py; done
```

Manual acceptance:

1. Запустить тот же Python/Rich-подобный workload, на котором iteration 67 уже перестал прыгать по высоте. Наблюдать минимум несколько десятков update ticks.
2. Проверить строку, которая раньше мигала по ширине: erase/partial redraw не должны проскакивать отдельным узким frame. При этом реальные проценты/текст обязаны продолжать обновляться.
3. Дать genuinely-shorter live line повториться/стабилизироваться: она должна стать видимой, то есть coalescing не должен навечно замораживать старую строку.
4. После завершения команды проверить точный final output и отсутствие оставшихся presentation high-water/pending артефактов.
5. В длинном блоке прокрутиться так, чтобы footer был далеко ниже viewport. Навести мышь на floating down-control и полностью остановить движение мышки: control должен оставаться стабильным, без мигания/исчезновения.
6. Нажать control. Он должен довести viewport до footer текущего блока даже если footer до клика не был materialized. Допускается быстрый bounded two/three-frame stage/reveal, но не no-op.
7. После клика убедиться, что блок, находившийся визуально под control, не стал selected/toggled.
8. На exact global tail control не должен оставаться из-за stale visible range.
9. Повторить iteration-59 large-output fixture с сотнями тысяч строк: fast scrolling/direct-frame telemetry не должны уходить в whole-transcript/rich path из-за этой доработки.
10. Повторно проверить exact-bottom scrollbar/text selection/context menu из iterations 64-66, поскольку используется тот же `ListState`.

## Известные ограничения

- Packaging-host не способен подтвердить Rust compilation, rustfmt, Clippy `-D warnings`, Rust unit tests или macOS GPUI interaction.
- `ListOffset`/`ListState` integration проверена по pinned GPUI 0.2.2 API и source contracts, но окончательный borrow/type/UI gate остаётся target compilation/runtime.
- Live-row coalescing намеренно может задержать genuinely-shorter строку до следующей meaningful output publication или её повторения. Completion всегда снимает это состояние.
- Raw PTY trace конкретной Python-библиотеки не предоставлен, поэтому не утверждается конкретная escape-sequence cadence. Решение работает на semantic incremental rewrite boundary, а не на строковом распознавании ANSI.
- Button reveal остаётся bounded multi-frame operation для ранее unmeasured variable-height footer; это сознательная альтернатива дорогому `measure_all`.
- Performance invariants статически сохранены, но target Instruments/soak остаётся окончательным критерием.
- Candidate не заменяет `/workspace/projects/nexus-terminal/current`, пока не пройдены native Rust + target-Mac gates.

## Что важно для следующей итерации

- Прислать полный вывод `cargo run`, а при любой проблеме также `cargo check` и `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
- Сообщить отдельно три runtime результата: **width flicker**, **hover stability down-control**, **реальный scroll-to-footer после клика**.
- Если width flash останется, следующий диагностический материал должен включать короткое новое видео и по возможности raw PTY byte capture/trace вокруг нескольких тиков; тогда можно отличить multi-publication partial redraw от реально меняющейся ширины application-owned progress row.
- Если control всё ещё не доводит до footer, снять `RUST_LOG=nexus=info` вокруг клика и добавить временную telemetry только для `logical_scroll_top`, target footer index, measured bounds и staged pass. Не переходить к `measure_all`.
- При любом regression больших блоков сначала сравнить iteration-59 `terminal_direct_frame_ratio_pct`, cache counts и render timings, не увеличивать cache/overdraw вслепую.
