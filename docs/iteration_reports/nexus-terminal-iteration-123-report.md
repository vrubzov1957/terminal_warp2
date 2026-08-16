# Nexus Terminal — отчёт по итерации 123

**Статус: PARTIAL**  
**Дата:** 2026-08-16  
**Проект:** `nexus-terminal`  
**Итерация:** `123`

## Статус

Iteration 123 выполнена поверх **`nexus-terminal-iteration-122-result.zip`** как единственного authoritative code baseline. `curr-122-1.png` и `curr-122-2.png` использованы как runtime/visual evidence. `warp-122.png` и ранее предоставленный `warp_v1_big(2).zip` использованы только read-only для сравнения архитектуры/рендера. Старый v108 код не использовался как точка опоры и не смешивался с актуальным деревом.

По двум Nexus-кадрам удалось локализовать оставшуюся нестабильность точнее. В `curr-122-1` правая вертикальная граница завершённого Rich box идёт «ступеньками»: соседние физические terminal rows заканчиваются на разных x/колонках. В `curr-122-2` та же область прямая. Это не похоже на обычный bearing одного glyph; такое состояние согласуется с тем, что Rich в разные моменты получил разные PTY column geometry и успел записать физические rows при разных ширинах. Параллельно Nexus использовал две разные горизонтальные метрики: PTY columns считались по GPUI-ширине `"M"`, а direct terminal paint повторно выводил cell width из shaped advance ASCII `0`. Оба значения были sub-pixel и могли расходиться.

Сверка с supplied Warp source показала три важных свойства reference:

1. `app/src/terminal/grid_size_util.rs` получает monospace advance для `m` и **округляет горизонтальную cell width до целого pixel**; эта grid geometry используется терминалом и renderer совместно.
2. `app/src/terminal/local_tty/event_loop.rs` использует PTY read buffer **256 KiB** и drain/read-burst model перед redraw wakeup, уменьшая transport fragmentation без quiet-window эвристики.
3. `app/src/terminal/grid_renderer.rs` отправляет fallback terminal glyphs через обычный glyph scene path. У GPUI есть отдельный color-emoji paint path, поэтому буквальное повторение Warp fallback-family table не гарантирует такое же эффективное terminal artwork.

Iteration 123 исправляет именно эти архитектурные расхождения. Статус остаётся **PARTIAL**, потому что текущая packaging environment не содержит Rust toolchain/`zsh`, а окончательное frame-by-frame подтверждение требует target macOS GPUI run.

## Что сделано

### 1. Один pixel-snapped cell width стал владельцем горизонтальной terminal geometry

Добавлен единый `snapped_terminal_cell_width_px()`:

- измеряется lowercase `m`, как в Warp reference;
- horizontal advance округляется до целого pixel;
- fallback width также округляется;
- результат записывается в `PaneView::terminal_cell_width_px`.

Эта одна величина теперь используется для:

- вычисления PTY `cols`;
- direct terminal scene `cell_width`;
- selection/hit-test, которые уже читали `terminal_cell_width_px`;
- paint-cache typography generation.

`TerminalGlyphVariant` больше не хранит собственный shaped `cell_width`. Shaping выбирает glyph/font/artwork, но не имеет права определять terminal-grid advance.

Это устраняет второй горизонтальный geometry owner, который мог отличаться от PTY geometry на доли pixel и давать разные x-origin/width у разных presentation chunks.

### 2. PTY sizing и block paint используют один horizontal inset

Раньше `sync_pty_dimensions()` имел отдельную жёсткую константу `40 px`, тогда как timeline output использует zoom-aware `timeline_output_horizontal_padding_px()`.

Теперь PTY usable width вычисляется из того же horizontal padding contract (`left + right`) с текущим UI zoom. Поэтому Rich видит количество колонок именно для той области, в которой потом рисуются terminal cells, а не для похожей, но независимо вычисленной ширины.

### 3. Убрано one-column дрожание geometry на границе floor()

Добавлен узкий **1 px hysteresis** только вокруг перехода `N <-> N±1` columns.

Он не является frame settle и не задерживает terminal output. Его назначение — не превращать subpixel/scrollbar/layout noise около ровно одной cell boundary в последовательность:

```text
120 cols -> 121 -> 120 -> 121
```

Реальный resize, вышедший за 1 px dead-band, применяется. Изменение более чем на одну колонку принимается сразу.

Также pixel-only изменение меньше одной terminal cell больше не отправляет лишний PTY resize/SIGWINCH, если `rows/cols` остались прежними. Существенное pixel изменение или изменение cell count по-прежнему отправляется.

Это особенно важно для Rich: даже одинаковый `COLUMNS` с лишними SIGWINCH может инициировать повторный responsive redraw, а alternating columns напрямую фиксируют physical rows разной ширины.

### 4. Paint cache теперь зависит от authoritative snapped cell width

`TerminalScenePaintChunk` содержит готовый `cell_width`. Раньше cache typography signature не включал реальную измеренную grid width.

Теперь `terminal_cell_width_px.to_bits()` входит в `terminal_glyph_typography_signature()`.

Следствие: после display-scale/font-metric transition нельзя случайно использовать prepared scene, построенную под старую x-grid.

### 5. GPUI terminal adapter для plain media-control glyphs

Exact Warp fallback source mapping U+23E9..U+23F3 -> `Noto Color Emoji` оставлен как reference-data contract в `font_fallback_map.rs`.

Однако GPUI и Warp различаются в последнем render boundary:

- Warp terminal renderer использует общий terminal glyph scene;
- GPUI маркирует color emoji отдельно и Nexus вызывает специальный `paint_emoji`, что на supplied screenshots даёт крупный синий rounded-square artwork.

Добавлен `terminal_renderer_presentation()` как **GPUI-specific terminal adapter**:

- plain U+23E9..U+23F3 без presentation selector -> compact `Noto Sans Symbols 2` text artwork;
- explicit VS16, ZWJ, keycap -> остаются color emoji;
- VS15 -> text symbol;
- Braille и Nerd policies не меняются.

Проверено, что bundled `NotoSansSymbols2-Regular.ttf` из исходного font pack содержит U+23E9/U+23F3. Terminal cell occupancy при этом **не меняется**: шириной 1/2 cells владеет `alacritty_terminal`, а renderer меняет только рисунок внутри уже выделенных cells.

Таким образом исправление не вводит опасный глобальный `emoji = 1 cell` hack и не двигает последующие terminal columns по shaped bitmap advance.

### 6. PTY transport batch приблизился к reference

`PTY_CHUNK_SIZE` увеличен с 64 KiB до **256 KiB**, как `READ_BUFFER_SIZE` в supplied Warp PTY event loop.

Это уменьшает вероятность, что один уже доступный Rich redraw искусственно разрежется reader->model thread boundary на несколько channel deliveries.

Это только transport optimization:

- нет sleep/quiet-window;
- нет возврата 2 ms settle;
- one authoritative terminal model остаётся источником истины;
- coalesced <=60 Hz redraw hints сохраняются.

### 7. Добавлены unit/source contracts на geometry ownership

В `pane.rs` добавлены unit regressions:

- monospace width действительно pixel-snapped;
- ±1 px noise у column boundary не переключает columns;
- реальный переход за dead-band переключает columns;
- pixel-only change меньше cell не считается material PTY resize;
- реальный cell-count change resize-ится.

### 8. Добавлен manual Rich-like geometry fixture

`tests/fixtures/rich-geometry-stability-123.py`:

- 8 одновременно redraw-ящихся строк;
- 180 кадров при ~60 Hz;
- каждая строка строится относительно реального terminal width;
- присутствует plain `⏩`;
- после animation строится full-width box.

На одинаковой геометрии right edge/bar columns должны оставаться неподвижными от первого до последнего кадра.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/pane.rs` | единый snapped cell width; shared PTY/paint padding; 1 px column hysteresis; sub-cell resize suppression; direct scene использует PaneView cell geometry; cache signature включает cell width; unit regressions. |
| `crates/nexus-ui/src/font_support.rs` | GPUI-specific compact media-control presentation без изменения model-owned cell occupancy; tests explicit/plain variants. |
| `crates/nexus-ui/src/lib.rs` | экспорт нового terminal renderer presentation adapter. |
| `crates/nexus-session/src/session.rs` | PTY read buffer 256 KiB для reference-like read batching без timing heuristic. |
| `tests/fixtures/rich-geometry-stability-123.py` | manual full-width redraw/box/media-control fixture. |
| `scripts/validate-iteration-123.py` | 14 architecture/regression contracts iteration 123. |
| `scripts/validate-iteration-122.py` | только metadata gate сделан forward-compatible (`>=122`) для следующей итерации; поведенческие contracts не ослаблены. |
| `scripts/check.sh` | iteration-123 validator включён до native Cargo gates. |
| `.llm/project.json` | baseline, iteration, test commands и known limitations обновлены. |
| `.llm/decisions.md` | зафиксированы single snapped geometry, resize hysteresis и GPUI/Warp glyph-render adaptation. |
| `docs/iteration_reports/nexus-terminal-iteration-123-report.md` | этот отчёт. |
| `MANIFEST.sha256` | пересобран для финального clean candidate; 673 payload entries. |

## Архитектурные решения, важные для следующих итераций

1. **Terminal geometry имеет одного владельца.** PTY columns и terminal paint обязаны использовать один measured + pixel-snapped cell width.
2. Shaping/fallback bitmap metrics не определяют cell advance. `StyledRun.width`/alacritty cells определяют occupancy; GPUI shaping рисует artwork внутри cells.
3. Prepared paint cache должен инвалидироваться при изменении фактической grid cell geometry, даже если font family/point size строково не изменились.
4. `SIGWINCH`/PTY resize не должен генерироваться из sub-cell layout noise. Hysteresis применяется к geometry boundary, а не к terminal output cadence.
5. Rich-specific padding/regex/parser запрещены. Responsive программа должна получать правдивую стабильную PTY geometry.
6. Warp fallback data и Warp effective paint behavior — разные уровни. В адаптации к GPUI допустим renderer-specific artwork resolver, если он не меняет model cell width и сохраняет explicit emoji semantics.
7. Plain U+23E9..U+23F3 в GPUI terminal surface теперь presentation-neutral text symbols; explicit VS16/ZWJ/keycap остаются emoji.
8. 256 KiB PTY read buffer — throughput/coalescing choice, не semantic frame boundary.
9. One-authoritative-terminal-model, paint-current wakeup model, active max extent и completed physical-row provenance из 118–122 сохраняются.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `674 files`; workspace manifest accepted. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23`. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17`. |
| `python3 scripts/validate-iteration-120.py` | **passed** | `8/8`. |
| `python3 scripts/validate-iteration-121.py` | **passed** | `11/11`. |
| `python3 scripts/validate-iteration-122.py` | **passed** | `12/12`; metadata gate forward-compatible. |
| `python3 scripts/validate-iteration-123.py` | **passed** | `14/14`. |
| `python3 -m py_compile scripts/validate-iteration-123.py tests/fixtures/rich-geometry-stability-123.py` | **passed** | Python syntax. |
| `python3 tests/fixtures/rich-geometry-stability-123.py >/tmp/rich123.out` | **passed** | 180-frame fixture completed; `424821` output bytes; media glyph present. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh scripts/iteration-119-performance.sh scripts/prepare-gpui-component-semantic-patch.sh` | **passed** | shell syntax. |
| `./scripts/check.sh` | **failed before native Cargo** | same pre-existing iteration-82 contract: `shell warm-up timer logs INFO only on a real fallback`; iteration 81 passes and pipeline stops at 82. |
| `cargo fmt --all -- --check` | **not-run** | `cargo/rustfmt` absent in packaging environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Rust toolchain unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Rust/Clippy unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Rust toolchain unavailable. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | Rust toolchain unavailable. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` absent. |
| `sha256sum -c MANIFEST.sha256` | **passed** | `673/673` payload files verified. |
| target-macOS `uv run summaries` frame-by-frame vs Warp | **not-run** | requires real GPUI app/reference Mac. |
| matched Instruments CPU/frame pacing | **not-run** | requires target Mac and trace-disabled workload. |

## Как собрать / запустить / проверить вручную

На target Mac после замены дерева:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-123.py
```

Запуск:

```bash
just run
# или
./scripts/run-dev.sh
```

Изолированный geometry test:

```bash
python3 tests/fixtures/rich-geometry-stability-123.py
```

Для реального `uv run summaries ...` проверить:

1. Не менять размер окна во время первого контрольного запуска.
2. Правая колонка `% | time | icon` не должна прыгать на несколько pixel/одну cell между кадрами.
3. Full-width линии/box borders должны иметь одну прямую правую границу, без «ступенек» между строками.
4. После completion physical rows не должны внезапно приобретать дополнительные wraps.
5. Plain `⏩/⏳` должны выглядеть компактнее и не превращаться в крупный blue rounded-square artwork; explicit real emoji sequences должны остаться emoji.
6. Обычные logs должны иметь прежние margins — глобальный Rich-only right padding не добавлялся.
7. Затем аккуратно resize окно на несколько terminal cells: Rich должен один раз перестроиться на новую geometry, а не переключаться туда-сюда около boundary.
8. После visual acceptance снять 60 s Instruments sample без `NEXUS_*TRACE`.

## Известные ограничения

- Native Rust `fmt/check/clippy/test/release` не выполнены в этой среде; до их прохождения статус остаётся PARTIAL.
- Старый unrelated iteration-82 validator по-прежнему блокирует общий `scripts/check.sh` до Cargo gates.
- Target-Mac runtime должен подтвердить, что Noto Sans Symbols 2 media-control artwork в GPUI действительно совпадает по визуальной плотности с reference. Policy детерминирована, но окончательный raster result зависит от GPUI/font backend.
- Реальный deliberate resize во время активного блока всё ещё использует conservative geometry-epoch anchor policy iteration 118. Iteration 123 убирает ложные micro-resize, но не создаёт reflow-stable terminal anchor API.
- 256 KiB read buffer уменьшает reader/model fragmentation, но не объявляет произвольный non-DEC2026 output атомарной application frame. Для настоящей protocol-level atomicity остаётся DEC 2026.
- Result archive сохраняет packaging policy 122 и не включает font binary payloads; перед release packaging target checkout должен восстановить verified managed font pack.

## Что важно для следующей итерации

- Сначала прогнать именно supplied `uv run summaries` без window resize и снять короткий 60 fps capture. Сравнить x-coordinate правой колонки/box border по последовательным frames.
- Если column count всё ещё меняется сам по себе, включить короткий trace только `resizing authoritative PTY/grid geometry` / `suppressed sub-cell PTY geometry jitter` и записать `viewport width`, `cell_width_px`, `cols`; не добавлять задержки output.
- Если PTY columns стабильны, но отдельные rows всё ещё x-shifted, следующий профиль должен смотреть prepared-chunk cache key/scene origin, а не terminal parser.
- Если plain media controls визуально всё ещё крупнее Warp, сравнить exact GPUI glyph bounds/FontId для Symbols2 и Warp glyph scene. Не изменять `alacritty_terminal` cell widths.
- После geometry acceptance выполнить matched Instruments test; iteration 123 также увеличил PTY read batching, поэтому отдельно проверить model-worker CPU и wakeup coalescing.
