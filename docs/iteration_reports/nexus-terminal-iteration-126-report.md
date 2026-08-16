# Nexus Terminal — iteration 126 report

## Статус: PARTIAL

Итерация выполнена поверх **`nexus-terminal-iteration-125-result.zip`**, который использован как единственный кодовый baseline. `cur-125-check.png` и `cur-125-check-cmd.png` использованы как runtime/interaction evidence. `warp-125.png` и ранее переданный `warp_v1_big(2).zip` использованы только read-only для исследования terminal grid, glyph fallback/paint и interaction path; исходники Warp в Nexus механически не копировались.

Статус остаётся `PARTIAL`, потому что в доступной среде нет Rust/macOS toolchain и целевого GPUI/CoreText runtime. Поэтому невозможно честно подтвердить `cargo fmt/check/clippy/test/release` и фактическое поведение на reference Mac. Все доступные dependency-free architecture/fixture checks пройдены; стандартный `scripts/check.sh` по-прежнему доходит до уже известного независимого historical iteration-82 contract и останавливается там до Cargo.

## Что сделано

### 1. Найдена точная причина добавления строк при Cmd-hover

Проблема `cur-125-check-cmd.png` была не в PTY и не в Rich. В Nexus Cmd-hover менял **renderer ownership** блока:

- обычный output рисовался direct terminal scene по terminal-cell geometry;
- при platform modifier + hover блок попадал в `rich_output_block`;
- `timeline_direct_output_chunk_allowed()` после этого запрещал direct renderer;
- тот же output начинал строиться GPUI rich-text path;
- rich path заново рассчитывал wrap/layout и мог получить другие границы строк.

То есть простое удержание `Cmd` фактически меняло алгоритм вёрстки уже отрисованного terminal output. Поэтому появлялись дополнительные строки без каких-либо новых PTY bytes.

Исправление:

- `rich_output_block` полностью удалён как presentation-switch;
- hover/click по URL/path теперь являются только interaction metadata;
- normal terminal chunk остаётся в direct terminal scene независимо от `Cmd` и положения мыши;
- search/syntax/styled-output остаются реальными причинами rich fallback, потому что они действительно требуют другой presentation semantics.

### 2. Cmd-hover hit-test теперь работает прямо по уже отрисованным physical rows

После удаления renderer-switch нельзя было полагаться на child rich-text elements для URL/path hover.

Добавлен direct hit-test `timeline_output_target_at_virtual_position()`:

1. определяется уже materialized `BlockOutputChunk` под мышью;
2. используется тот же `terminal_columns`/physical-row contract, что и direct paint;
3. y-coordinate переводится в конкретную physical/visual row через `styled_line_visual_ranges()`;
4. x-coordinate переводится в byte offset через `StyledRun.cell_widths` и `byte_offset_for_styled_line_column()`;
5. URL/path target извлекается из конкретного `StyledLine`;
6. Cmd-click перехватывается до block-selection handlers и открывает target без смены renderer.

Дополнительно после финального аудита hot path убран второй скрытый источник нагрузки: resolver **не строит глобальный `TimelineTranscript` на каждом mouse-move**. Он работает только с текущей materialized строкой, поэтому Cmd-hover не должен создавать ни reflow, ни O(total transcript) работу на движение мыши.

### 3. Глубже сверена архитектура glyph width с supplied Warp source

Исследованы supplied Warp areas:

- `app/src/terminal/model/grid/ansi_handler.rs`;
- `app/src/terminal/grid_renderer.rs`;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`;
- `app/src/font_fallback.rs`;
- `crates/warp_terminal/src/model/grid/flat_storage/grapheme.rs`;
- wide-char/variation-selector tests Warp.

Важный результат исследования:

- Warp не двигает следующие terminal cells по shaped/raster advance glyph;
- terminal grid отдельно хранит narrow/wide cell occupancy и wide spacer;
- renderer рисует glyph внутри grid-owned cell bounds;
- fallback выбирает font для исходного scalar/string, а не заменяет Unicode;
- interaction/hyperlink state не является причиной пересоздавать terminal layout.

При этом supplied Warp source подтверждает, что model-level wide emoji действительно могут иметь 2-cell span. Поэтому Nexus не вводит глобальный `emoji = 1 cell` в PTY/cursor model и не ломает `alacritty_terminal` wide-char semantics.

### 4. Исправлена именно GPUI block-presentation ширина простых emoji

С supplied visual reference остаётся практическое отличие GPUI block renderer: plain emoji вроде `✅`, `🔄`, `⏩`, `⏳` визуально занимали слишком большой горизонтальный span и сдвигали последующие элементы Rich layout.

Iteration 126 разделяет две геометрии явно:

**Authoritative terminal model:**

- остаётся `alacritty_terminal`;
- продолжает владеть PTY cursor, wrap, WIDE_CHAR/spacer, resize и classic/alternate terminal;
- Unicode scalar не заменяется;
- model width не переписывается.

**Semantic block presentation:**

- plain single-scalar glyph, попавший в Warp-compatible emoji fallback role, может получить **1 presentation cell**;
- glyph bitmap не уменьшается и рисуется обычным terminal font size;
- artwork разрешено визуально overhang-ить соседнюю cell;
- следующие glyph origins вычисляются из presentation cells, а не shaped font advance;
- explicit VS16, ZWJ/keycap/complex emoji sequences сохраняют model width;
- CJK/wide text сохраняет model width;
- Classic/AlternateScreen viewport всегда использует literal model width без этого compatibility layer.

Это намеренно узкая адаптация под GPUI block presentation, а не изменение VT/PTY semantics.

### 5. Width/fallback policy вынесен из UI в общий domain слой

Создан `crates/nexus-domain/src/terminal_glyph.rs`.

Туда перенесены:

- Warp-compatible fallback ranges;
- `TerminalFallbackRole`;
- scalar/grapheme fallback resolution;
- block-presentation width policy.

`nexus-ui::font_fallback_map` теперь является compatibility re-export. Это устраняет риск, что session snapshot и UI shaping начнут использовать разные таблицы.

### 6. Live и completed semantic blocks используют одинаковую emoji presentation geometry

Compatibility width применяется при snapshot block output из authoritative surface как для running frame, так и при freeze completed block. Поэтому completion больше не должен менять ширину тех же emoji и заново перестраивать строку.

Classic/alternate viewport snapshot получает `compact_plain_emoji = false`, то есть обычный terminal режим остаётся literal alacritty grid.

Добавлен Rust regression contract:

- `A✅B🔄C界D` в block presentation → simple emoji compact, CJK остаётся wide;
- тот же authoritative viewport → literal two-cell model widths для wide emoji/CJK.

### 7. Добавлена малошумная диагностика на случай повторения

Добавлен opt-in режим:

```bash
NEXUS_TERMINAL_LAYOUT_TRACE=1 ./scripts/run-dev.sh
```

Он включает target `nexus::terminal_layout=debug` и логирует:

- raw codepoints изменённого glyph;
- `model_cell_width`;
- `presentation_cell_width`;
- счётчик width adjustments;
- Cmd-hover target transition;
- `direct_scene_preserved=true`.

Логи не идут на каждый glyph/mouse event:

- первый width adjustment;
- затем каждый 512-й adjustment в базовой sampled debug cadence;
- при explicit layout trace — каждый 128-й adjustment;
- hover логируется только при смене resolved target, а не при каждом пикселе движения.

Сохраняется отдельный glyph trace:

```bash
NEXUS_TERMINAL_GLYPH_TRACE=1 ./scripts/run-dev.sh
```

Оба режима автоматически добавляют нужные debug targets в `RUST_LOG` только при явном включении и не должны использоваться для финального performance measurement.

### 8. Добавлен iteration-126 regression/interaction fixture

Новый `tests/fixtures/terminal-layout-hover-126.py` содержит повторяющийся TUI-like redraw с:

- plain emoji;
- complex emoji;
- URL/path target;
- фиксированными строками;
- инструкцией удерживать Cmd и водить мышью по target.

`--check` даёт dependency-free self-test fixture.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-domain/src/terminal_glyph.rs` | Новый общий Warp-derived fallback/presentation policy; simple emoji block-width compatibility и unit contracts. |
| `crates/nexus-domain/src/lib.rs` | Экспорт нового `terminal_glyph` domain module. |
| `crates/nexus-session/src/terminal_surface.rs` | Block-only presentation width при snapshot; classic viewport сохраняет model width; sampled width diagnostics; regression tests. |
| `crates/nexus-ui/src/font_fallback_map.rs` | Удалена дублирующая policy table; оставлен re-export общего domain contract. |
| `crates/nexus-ui/src/pane.rs` | Удалён `rich_output_block`; Cmd-hover/click переведён на direct physical-row hit testing; direct renderer больше не зависит от hover; resolver не строит global transcript; добавлена opt-in layout diagnostics. |
| `crates/nexus-app/src/main.rs` | Glyph/layout trace flags включают verbose target/file-line tracing только при явной диагностике. |
| `scripts/run-dev.sh` | Wiring для `NEXUS_TERMINAL_LAYOUT_TRACE` и `NEXUS_TERMINAL_GLYPH_TRACE` без изменения normal logging. |
| `tests/fixtures/terminal-layout-hover-126.py` | Новый manual/self-check fixture для emoji geometry + Cmd-hover stability. |
| `scripts/validate-iteration-126.py` | Новый architecture/regression validator iteration 126. |
| `scripts/check.sh` | Iteration-126 validator добавлен перед native Cargo gates. |
| `scripts/validate-iteration-58.py` | Historical direct-renderer contract сделан forward-compatible с новым interaction-invariant hover path. |
| `scripts/validate-iteration-66.py` | Historical semantic-hover contract принимает superseding direct hit-test implementation. |
| `scripts/validate-iteration-67.py` | Historical direct-renderer contract принимает отсутствие `rich_output_block`. |
| `scripts/validate-iteration-68.py` | То же для iteration-68 gate. |
| `scripts/validate-iteration-69.py` | То же для iteration-69 gate. |
| `scripts/validate-iteration-70.py` | То же для iteration-70 gate. |
| `scripts/validate-iteration-71.py` | То же для iteration-71 gate. |
| `scripts/validate-iteration-118.py` | Historical glyph policy lookup сделан forward-compatible после переноса policy в `nexus-domain`. |
| `scripts/validate-iteration-119.py` | То же. |
| `scripts/validate-iteration-122.py` | То же. |
| `scripts/validate-iteration-123.py` | То же. |
| `scripts/validate-iteration-124.py` | То же. |
| `scripts/validate-iteration-125.py` | То же + metadata gate принимает последующую iteration. |
| `.llm/project.json` | Baseline/iteration/test commands/known limitations обновлены на 126. |
| `.llm/decisions.md` | Зафиксированы interaction-invariant layout и scoped block emoji presentation decisions. |
| `docs/iteration_reports/nexus-terminal-iteration-126-report.md` | Этот отчёт. |
| `MANIFEST.sha256` | Будет перегенерирован после финальной очистки/проверок и описывает итоговый архив. |

## Архитектурные решения, важные для следующих итераций

1. **Pointer/modifier interaction не имеет права менять terminal renderer/layout.** Cmd-hover, URL detection, context-menu hover и аналогичные features должны быть overlay/hit-test metadata над существующей grid geometry.
2. **Не возвращать `rich_output_block` или аналогичный hover-triggered presentation switch.** Rich fallback допустим только для функций, реально требующих иной presentation semantics.
3. **Direct hover hit-test должен оставаться local/visible-row operation.** Не строить полный transcript на mouse-move.
4. **PTY/cursor wide-char semantics остаются у `alacritty_terminal`.** Block presentation width нельзя использовать для classic/alternate screen, cursor movement, PTY columns или program-visible wcwidth.
5. **Scoped simple-emoji compaction — только compatibility layer semantic blocks.** Если она вызывает regression на конкретной Unicode sequence, корректировать классификацию sequence, а не вводить глобальный width override.
6. **Explicit VS16/ZWJ/keycap/CJK не компактятся.** Их multi-cell model semantics сохраняются.
7. **Glyph scalar и font-size не переписываются.** Artwork может overhang; shaped advance не является terminal cursor/layout source.
8. **Fallback/presentation policy имеет один owner в `nexus-domain`.** UI/session не заводят параллельные таблицы.
9. **Диагностика должна оставаться sampled/opt-in.** Performance comparison с Warp делается только с `NEXUS_TERMINAL_LAYOUT_TRACE=0` и `NEXUS_TERMINAL_GLYPH_TRACE=0`.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Static validation passed: 693 files; workspace manifest `ef3c9dd835c3`. |
| `python3 scripts/validate-iteration-118.py` | passed | 23/23. |
| `python3 scripts/validate-iteration-119.py` | passed | 17/17. |
| `python3 scripts/validate-iteration-120.py` | passed | 8/8. |
| `python3 scripts/validate-iteration-121.py` | passed | 11/11. |
| `python3 scripts/validate-iteration-122.py` | passed | 12/12. |
| `python3 scripts/validate-iteration-123.py` | passed | 14/14. |
| `python3 scripts/validate-iteration-124.py` | passed | 16/16. |
| `python3 scripts/validate-iteration-125.py` | passed | 11/11. |
| `python3 scripts/validate-iteration-126.py` | passed | 15/15. |
| `python3 tests/fixtures/terminal-layout-hover-126.py --check` | passed | Fixture self-check passed. |
| `python3 tests/fixtures/terminal-sgr-style-120.py` | passed | Existing style fixture executes. |
| `python3 tests/fixtures/rich-exact-width-121.py` | passed | Existing exact-width Rich fixture executes. |
| `python3 tests/fixtures/rich-frame-coherence-122.py` | passed | Existing coherence fixture executes. |
| `python3 tests/fixtures/rich-geometry-stability-123.py` | passed | Existing geometry fixture executes. |
| `python3 tests/fixtures/terminal-glyph-parity-124.py` | passed | Existing glyph/scalar fixture executes. |
| `python3 -m py_compile scripts/validate-iteration-126.py tests/fixtures/terminal-layout-hover-126.py` | passed | Python syntax/bytecode compilation succeeded; generated caches removed before packaging. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh` | passed | Bash syntax accepted. |
| `./scripts/check.sh` | failed | Reaches the pre-existing iteration-82 contract and stops on `shell warm-up timer logs INFO only on a real fallback` (24/25 there). This is before Cargo and is not introduced by iteration 126. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` unavailable in this execution environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy-driver` unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `cargo` unavailable. |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain and target macOS GPUI runtime unavailable. |
| `j run` / `./scripts/run-dev.sh` | not-run | `just`/`zsh`/macOS target runtime unavailable here. |

### Tool availability observed in this environment

Unavailable: `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh`.

Available: `python3`, `bash`.

## Как собрать / запустить / проверить вручную

На reference Mac из корня распакованного результата:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build -p nexus-app --release
```

Запуск:

```bash
j run
```

или:

```bash
./scripts/run-dev.sh
```

Текущий Rich workload:

```bash
uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Проверить:

1. `✅`, `🔄`, `⏳`, `⏩` в semantic block не оставляют прежний двухколоночный визуальный зазор и не сдвигают правые Rich columns.
2. Glyph остаётся нормального размера; он не должен снова стать маленькой иконкой iteration 124.
3. Удерживание `Cmd` и движение мышью над блоком/URL/path **не меняет количество строк, wrap и положение правых колонок ни на один кадр**.
4. Cmd-click по URL/path открывает target; обычный click/selection продолжают работать.
5. Завершение Rich не меняет geometry тех же строк.
6. CJK и complex emoji/ZWJ/VS16 sequences не становятся искусственно narrow.
7. Classic/alternate-screen/TUI apps продолжают использовать literal terminal model geometry.

Manual fixture:

```bash
python3 tests/fixtures/terminal-layout-hover-126.py
```

Во время redraw удерживать Cmd над напечатанным URL/path: высота и ширина строк не должны меняться.

Если проблема повторится, один короткий diagnostic run:

```bash
NEXUS_TERMINAL_LAYOUT_TRACE=1 \
NEXUS_TERMINAL_GLYPH_TRACE=1 \
./scripts/run-dev.sh 2>&1 | tee it126run.md
```

Важные строки:

```text
nexus::terminal_layout ... model_cell_width=... presentation_cell_width=...
nexus::terminal_layout ... direct_scene_preserved=true
nexus::terminal_glyph ... codepoints=... model_cell_width=...
```

После воспроизведения выключить trace и только затем измерять CPU/frame pacing.

## Известные ограничения

- Native Rust compile/lint/test/release не доказаны в этой execution environment.
- Финальная visual parity для GPUI/CoreText требует target-macOS run и comparison с Warp.
- `scripts/check.sh` всё ещё содержит отдельный historical iteration-82 failure, существовавший до этой итерации.
- Simple-emoji one-cell block presentation — намеренно scoped compatibility adaptation. Она не применяется к classic/alternate terminal и не должна использоваться как общий Unicode wcwidth policy.
- Complex emoji sequences остаются model-width; если конкретный Rich producer присылает explicit VS16/ZWJ sequence, он сознательно не будет compacted этим правилом.
- Resize/reflow-stable active block anchors остаются отдельным известным ограничением предыдущих итераций; iteration 126 их не меняет.

## Что важно для следующей итерации

Если target-Mac тест всё ещё покажет горизонтальное расхождение при **одинаковом числе PTY columns**, сначала сохранить короткий `NEXUS_TERMINAL_LAYOUT_TRACE=1` + `NEXUS_TERMINAL_GLYPH_TRACE=1` run и сравнить для конкретной строки:

1. raw codepoints;
2. model width vs block presentation width;
3. PTY columns;
4. snapped cell width;
5. resolved fallback font;
6. direct-scene vs fallback counters;
7. whether the line is physical or synthetic/filtered.

Не возвращать hover-triggered rich renderer и не лечить расхождение изменением global terminal wcwidth без доказательства, что program-visible terminal width действительно отличается от reference.
