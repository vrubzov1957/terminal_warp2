# Nexus Terminal — iteration 56 report

## Статус

**PARTIAL**

Source-level кандидат подготовлен, шесть ошибок из `report55err.md` устранены по их общей причине, архитектурные и dependency-free проверки пройдены. Нативные `cargo fmt/check/clippy/test` и macOS GPUI/Instruments не выполнены: packaging environment не содержит `cargo`, `rustc`, `rustfmt` и не является macOS. Поэтому исправление не выдаётся за доказанную успешную компиляцию, а CPU/FPS targets — за измеренный результат. `/workspace/projects/nexus-terminal/current/` не обновлён.

## Входные материалы и роль

- `nexus-terminal-iteration-55-result.zip` — **основной архив / источник истины** для Nexus.
- `report55err.md` — **дополнительный материал**, authoritative target-Mac compiler diagnostics.
- `warp_v1_big.zip` — **архитектурный reference**. Он изучен отдельно и не смешивался с Nexus; исходный код Warp не копировался и не включён в результат.
- Документация iteration 51–55 внутри Nexus — история предыдущих гипотез и ограничений hot path.

## Подтверждённая причина ошибок компиляции

Iteration 55 выполнила частичное переименование двух разных signatures в противоположных направлениях:

- `TimelineVirtualModel` должен владеть `typography_signature`, потому что он отслеживает layout-зависимости: family, size, line height, wrap columns;
- `TimelineVirtualRenderState` должен владеть `glyph_typography_signature`, потому что glyph atlas зависит только от family/size.

Struct declarations, reads and construction sites были рассинхронизированы, что породило все шесть `E0609`/`E0560`. В iteration 56 ownership выровнен и закреплён validator, анализирующим отдельные struct bodies и критические use sites.

## Что показало изучение полного Warp source

Изучены конкретные desktop renderer paths:

- `app/src/terminal/block_list_element.rs` — custom viewport element, одна clipped scene layer и только visible items;
- `app/src/terminal/block_list_viewport.rs` — seek по cumulative heights и остановка iteration на viewport bottom;
- `app/src/terminal/model/blocks.rs` — summarized block-height tree;
- `app/src/terminal/blockgrid_renderer.rs` — вычисление видимых `start_row..end_row` до cell renderer;
- `app/src/terminal/grid_renderer.rs` — direct scene cell emission, background coalescing, grouped glyph/decorative work;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs` — glyph identity независимо от row/block lifetime.

Ключевой вывод: Warp не ускоряет cold scroll scrollback-sized кэшем строк. Он не создаёт UI subtree на каждую строку: viewport находит видимые blocks/rows, а renderer передаёт cells крупными scene batches. Nexus использует GPUI `ListState` как существующий variable-height viewport index и переносит недостающий принцип на уровень output item/paint granularity.

## Что сделано

### 1. Исправлены шесть compiler diagnostics

- Model field: `typography_signature`.
- Render-state field: `glyph_typography_signature`.
- Atlas reset, model comparisons/assignments и render-state construction используют своего владельца последовательно.
- Validator падает при повторной split-rename ошибке.

### 2. One-row virtualization заменена на 24-line chunks

- Добавлен `TIMELINE_OUTPUT_CHUNK_LINES = 24`.
- `BlockOutputChunk` хранит block handle и range, не копируя line text.
- Item count, footer index, item lookup, output-line navigation и splice invalidation стали chunk-aware.
- Один block на 1 749 plain rows теперь даёт около 73 output items вместо 1 749, плюс header/footer.

### 3. Один canvas/layer на chunk

Eligible chunk создаёт один `TerminalAsciiPaintChunk`, один GPUI `canvas` и один `paint_layer`. Внутри рисуется плоский cell buffer. Per-row `Div`/listener/canvas/layer construction исключены из ordinary cold-scroll path.

### 4. Direct-index glyph atlas

- Четыре font variants хранятся в фиксированном массиве.
- Каждый variant содержит 128 direct glyph slots.
- Per-cell `HashMap` lookup отсутствует.
- Shaping по-прежнему ограничен максимум четырьмя calls на font family/size, независимо от scrollback depth.

### 5. Compact contiguous paint data

Cell record содержит только `column`, `color_index`, `row`, `byte`, `variant`; regression test ограничивает его размер восемью байтами. Цвета дедуплицируются в небольшой chunk table. Это сокращает retained memory и cache bandwidth по сравнению с хранением `Hsla` на каждой ячейке.

Resolved theme color больше не кэшируется внутри cell plan. Domain foreground/faint token преобразуется на render, поэтому смена темы не оставляет stale paint cache.

### 6. Correctness gate выполняется до cache hit

Ранее потенциально cached fast row/chunk мог быть возвращён до проверки новой selection/search/hover/syntax state. Теперь rich dependency gate выполняется первым. Cached plain content не может скрыть selection, search matches, output targets или syntax enrichment.

Rich fallback сохранён для Unicode/graphemes, wrapping, hyperlinks, backgrounds, inverse, underline, strikethrough и semantic/interactive content.

### 7. Hard-bounded lifetime сохранён

Item cache и chunk paint cache остаются ограничены 256 virtual items и одним resident window. Typography glyph atlas имеет независимый lifetime и переживает model/viewport eviction. Cache size не увеличивался как попытка скрыть cold work.

### 8. Running-output work iteration 55 сохранён

32/64-ms publication cadence не замедлена. Pure PTY output не запускает history/workspace/catalog/Git/clipboard work без соответствующего lifecycle/metadata transition.

### 9. Расширена telemetry

`pane performance sample` дополнительно сообщает:

- `terminal_chunk_cache_items`;
- `terminal_chunk_cache_hits` / `terminal_chunk_cache_misses`;
- `terminal_chunk_fallbacks`;
- `terminal_chunk_layers`;
- `terminal_chunk_preparations` / `terminal_chunk_rows`;
- существующие glyph shape/cache и output-only/semantic snapshot counters.

Следующий log сможет различить низкое fast-path coverage, cache churn, повторное shaping и excessive layer materialization.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → compiler fix, chunk virtual model, flat renderer, direct glyph arrays, compact color-indexed cells, cache correctness gate, telemetry и regression tests.
- `scripts/validate-iteration-56.py` → dependency-free contracts compiler ownership, chunk model, one-layer fast path, compact direct indexing, cache gate и bounded caches.
- `docs/ITERATION_56_WARP_REFERENCED_CHUNK_RENDERER_2026-08-05.md` → root cause, Warp source audit, implementation и target-Mac procedure.
- `docs/superpowers/specs/2026-08-05-terminal-chunk-renderer-design.md` → validated architecture design and invariants.
- `docs/superpowers/plans/2026-08-05-iteration-56-terminal-chunk-renderer.md` → implementation/verification plan status.
- `CHANGELOG.md` → запись `0.3.56`.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration 56 source roles и mandatory native gates.
- `.llm/project.json` → iteration/source/candidate/commands/limitations.
- `.llm/decisions.md` → decisions, important for next renderer work.
- `.llm/reports/nexus-terminal-iteration-56-report.md` → repository copy of this report.
- `scripts/*.sh`, selected `scripts/*.py` → restored executable modes lost by the incoming ZIP; contents unchanged except new iteration validator.
- `MANIFEST.sha256` → regenerated for the complete candidate.

## Архитектурные решения для следующих итераций

1. **Render granularity is a first-class budget.** One logical history line must not imply one UI element/layer.
2. **GPUI list remains the height index for now.** Nexus does not add a second sum-tree while `ListState` already owns variable-height viewport lookup.
3. **Glyph lifetime follows typography, chunk lifetime follows viewport.** These caches must not be merged.
4. **Hot cell access is direct-indexed and contiguous.** Hash tables and per-row heap graphs are not accepted in ordinary paint.
5. **Cache hit never overrides dependencies.** Rich-render state is checked before fast cached content.
6. **Color plans store semantic tokens.** Theme-resolved values are not retained without a theme dependency signature.
7. **No scrollback-sized cache.** If paint remains dominant, the next architecture is a single custom GPUI timeline element/scene submission with explicit height summaries, not a larger resident window.
8. **Warp remains reference-only.** No AGPL implementation code is copied or redistributed.

## Проверки

| Команда / проверка | Результат | Причина / детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Repository/TOML/plist/local-dependency/source delimiter/shell/package contracts passed. |
| `python3 scripts/validate-iteration-56.py` | passed | All iteration-56 architecture contracts passed. |
| Python `compile(...)` / `py_compile` for validators | passed | Validator syntax valid; generated cache removed before packaging. |
| `bash -n` for repository Bash scripts | passed | Exit 0. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found`. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`, exit 127. |
| macOS GPUI runtime / Instruments | not-run | Packaging host is not macOS and has no Metal/window profiler. |
| `sha256sum -c MANIFEST.sha256` | passed | 361/361 repository entries verified. |
| ZIP clean extraction revalidation | passed | 447 ZIP entries; clean extraction repeated static validation, iteration contracts and 361/361 manifest verification. |

## Как собрать / запустить / проверить вручную

### Dependency-free

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-56.py
sha256sum -c MANIFEST.sha256
```

### Mandatory target-Mac native gates

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

### Release run

```bash
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

### Performance fixture

1. Start a fresh release process with the same font, window and approximately 153x37 PTY geometry.
2. Create or restore at least 1 749 ordinary ANSI output rows.
3. Record idle CPU for 30 seconds.
4. Perform the first complete upward traversal, then two warm traversals.
5. Record the same foreground program used in the Warp comparison for 30 seconds.
6. Preserve all `pane performance sample` lines.
7. Verify:
   - `virtual_items` is approximately chunked, not line-count-sized;
   - first unchanged typography has `glyph_variant_shape_samples <= 4`, later intervals `0`;
   - `terminal_chunk_layers` follows chunks, not rows;
   - warm traversal has dominant `terminal_chunk_cache_hits`;
   - plain fixture has low `terminal_chunk_fallbacks`;
   - output-only snapshots dominate semantic refreshes during sustained output.
8. Capture cold traversal:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

9. Verify selection/copy, block search, links/output targets, Unicode/wrapping/backgrounds/decorations, resize/font zoom, `vim`, `less`, `htop`, inline passthrough and alternate screen.

## Известные ограничения

- Native compilation is not proven in this environment. The six reported field mismatches are corrected source-level, but only target-Mac `cargo check` can close the build gate.
- CPU/FPS improvement is not measured here. Architecture and telemetry are implemented; acceptance requires the same hardware/fixture comparison.
- The fast path intentionally covers printable ASCII without background/inverse/underline/strike/hyperlink semantics. Complex chunks fall back as a whole; telemetry exposes this coverage.
- Direct GPUI `paint_glyph` is still called for each visible non-space glyph. GPUI is expected to batch scene glyph primitives internally, but Instruments must confirm driver/scene cost.
- Fixed 24-line chunks trade fewer list/layer operations against coarser fallback. The value should change only from measured coverage/layer data.
- `/workspace/projects/nexus-terminal/current/` remains unchanged until native and target-Mac gates pass.

## Что важно для следующей итерации

1. First run `fmt/check/clippy/test`; return the complete diagnostics, not only the first error.
2. Attach a runtime log containing all new `terminal_chunk_*` fields and `glyph_variant_shape_*`.
3. Compare cold and warm traversal in Time Profiler with the same fixture and release binary.
4. If `terminal_chunk_fallbacks` is high, classify exact content causes before expanding fast eligibility.
5. If chunk hits are high and shape samples are zero but CPU remains high, inspect `paint_glyph`/scene submission and implement one custom viewport element rather than another cache.
6. If `virtual_items` remains near line count, confirm the test binary actually contains iteration 56.
7. Promote to `current/` only after native gates and compatibility matrix pass.
