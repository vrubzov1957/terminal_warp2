# Nexus Terminal — iteration 125 report

## Статус: PARTIAL

Итерация выполнена поверх **`nexus-terminal-iteration-124-result.zip`**, который использован как единственный кодовый baseline. `cur-124-1.png` использован как runtime/visual evidence. Переданные исходники Warp (`warp_v1_big(2).zip`) и прежние Warp-captures использованы только read-only для исследования поведения terminal grid, font fallback и glyph paint; старые Nexus-архивы в код не смешивались.

Статус остаётся `PARTIAL`, потому что в доступной среде отсутствуют Rust/macOS toolchain и целевой GPUI runtime: невозможно честно подтвердить `cargo fmt/check/clippy/test/release`, фактический CoreText/GPUI raster и frame-by-frame визуальное сравнение на reference Mac. Все доступные статические, архитектурные и fixture-проверки пройдены; стандартный `scripts/check.sh` по-прежнему останавливается раньше Cargo на уже известном независимом iteration-82 contract.

## Что сделано

### 1. Найдена причина артефакта iteration 124 с маленькой галочкой и большим пустым местом

В iteration 124 Nexus пытался нормализовать plain color emoji на финальном GPUI paint boundary: bitmap `paint_emoji` уменьшался до одной snapped monospace cell, но authoritative terminal grid при этом продолжал хранить реальную 1/2-cell occupancy из `alacritty_terminal`.

Для glyph вроде `✅` это давало худший из двух вариантов одновременно:

- artwork становился заметно меньше;
- зарезервированные terminal columns не менялись;
- справа оставался визуальный зазор;
- TUI-программа продолжала рассчитывать свои правые колонки по terminal-cell model, а не по уменьшенному bitmap.

Именно это соответствует текущему `cur-124-1.png`: зелёная галочка уменьшена, но свободное место вокруг неё не исчезло.

### 2. Сверено с фактической архитектурой Warp

Исследованы supplied Warp sources, в частности:

- `app/src/terminal/model/grid/ansi_handler.rs`;
- `app/src/terminal/grid_renderer.rs`;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`;
- `app/src/font_fallback.rs`;
- `crates/warp_terminal/src/model/grid/cell.rs`;
- `crates/warp_terminal/src/model/grid/flat_storage/grapheme.rs`;
- `crates/warpui_core/src/fonts.rs`.

Ключевой контракт Warp:

1. **Terminal occupancy определяется grid-моделью**, а не glyph raster advance. Входной Unicode обрабатывается через `unicode-width`; wide character получает `WIDE_CHAR` + `WIDE_CHAR_SPACER`.
2. **Glyph fallback работает для исходного scalar/string.** `CellGlyphCache` просит font cache найти тот же символ с fallback; renderer не заменяет один emoji-кодпоинт другим.
3. **Emoji artwork не ужимается до одной terminal cell отдельным scale-хаком.** Разрешённый glyph рисуется с текущим terminal `font_size`; последующая terminal cell всё равно начинается в координате, заданной grid column.
4. Поэтому raster может визуально выступать за границу одной cell, но его shaped advance не должен сдвигать следующую terminal cell. Это и позволяет TUI-layout оставаться стабильным.

### 3. Удалён ошибочный one-cell bitmap scale

Из `crates/nexus-ui/src/pane.rs` удалены:

- `compact_emoji_advance`;
- `terminal_plain_emoji_paint_scale`;
- умножение terminal font size на synthetic `paint_scale`;
- trace-поля, описывающие искусственный compact scale.

Color emoji теперь отправляется в GPUI как:

```text
paint_emoji(..., font_size)
```

то есть с текущим terminal font size, как в reference architecture. Это **не меняет** authoritative model width и не пытается вручную объявить все emoji односимвольными.

### 4. Убран generic Symbols2 probe, который расходился с Warp fallback policy

Iteration 124 дополнительно пробовал plain emoji scalar через `Noto Sans Symbols 2` + VS15, если этот font случайно содержал тот же кодпоинт. Это было capability-driven, но всё равно расходилось с Warp: сам факт наличия glyph в Symbols2 не означает, что reference fallback map выбрал бы Symbols2.

Например supplied Warp fallback map относит проблемные emoji-range/scalars к `Noto Color Emoji`, включая соответствующие диапазоны с `⏩`, `⏳`, `✅`, `🔄`. Поэтому Nexus больше не перенаправляет emoji-mapped scalar в Symbols2 только потому, что там тоже имеется glyph.

Explicit text presentation (VS15) остаётся отдельным корректным случаем; explicit emoji presentation (VS16/ZWJ/keycap) не понижается в text fallback.

### 5. Сохранён главный geometry invariant

Nexus по-прежнему позиционирует glyph по authoritative cell column:

```text
x = terminal_origin + snapped_cell_width * model_column
```

а `StyledRun.cell_widths` для authoritative terminal surface продолжают происходить из `alacritty_terminal` `WIDE_CHAR` / spacer semantics.

Следствие:

- если model glyph = 1 cell, его bitmap может визуально overhang, но следующий character остаётся в `column + 1`;
- если model glyph = 2 cells, следующий character остаётся в `column + 2`;
- shaped font advance никогда не становится второй системой terminal layout;
- Rich/right-aligned TUI columns не должны смещаться из-за размеров artwork.

### 6. Добавлен regression contract iteration 125

Новый `scripts/validate-iteration-125.py` проверяет:

- emoji-mapped scalars остаются на Warp-compatible emoji fallback role;
- старый Symbols2 probe отсутствует;
- `paint_emoji` получает обычный terminal `font_size` без scale;
- authoritative 1/2-cell occupancy остаётся у `alacritty_terminal`;
- one-cell artwork может overhang без изменения model columns;
- two-cell glyph сохраняет two-column span;
- VS15 и VS16 остаются разными presentation paths;
- glyph trace содержит raw codepoints/model width/fallback информацию, но не synthetic paint scale.

Также Rust unit regression `terminal_scene_keeps_model_width_independent_from_emoji_artwork` покрывает обе геометрии:

- `A✅B` с model widths `[1, 2, 1]` → columns `[0, 1, 3]`;
- `A⚠B` с model widths `[1, 1, 1]` → columns `[0, 1, 2]`.

Это тестирует именно нужный Warp-like invariant: bitmap и terminal occupancy — разные ответственности.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/pane.rs` | Удалён iteration-124 compact emoji bitmap scale и generic Symbols2 probe; emoji paint возвращён к full terminal font size; model-column geometry оставлена authoritative; добавлен 1-cell/2-cell regression test. |
| `scripts/validate-iteration-125.py` | Новый regression/architecture validator iteration 125. |
| `scripts/check.sh` | Iteration-125 validator добавлен в стандартный validation pipeline перед native Cargo gates. |
| `scripts/validate-iteration-124.py` | Исторический validator сделан forward-compatible с superseding implementation: принимает как старый 124 contract, так и более строгий 125 Warp-like contract; metadata gate принимает последующие итерации. |
| `scripts/validate-iteration-123.py` | Исторический glyph-contract сделан forward-compatible после удаления superseded renderer exception. |
| `.llm/project.json` | Baseline/iteration обновлены на 125; зарегистрирован validator и актуальное ограничение target-macOS raster acceptance. |
| `.llm/decisions.md` | Зафиксировано решение разделять terminal occupancy и glyph raster, а также отмена one-cell bitmap scaling/Symbols2 probe. |
| `docs/iteration_reports/nexus-terminal-iteration-125-report.md` | Этот отчёт. |
| `MANIFEST.sha256` | Перегенерирован после завершения итерации и включает полное итоговое состояние репозитория. |

## Архитектурные решения, важные для следующих итераций

1. **Нельзя исправлять emoji/TUI geometry масштабированием bitmap и ожидать, что terminal columns изменятся.** Grid ownership остаётся у authoritative terminal model.
2. **Нельзя использовать shaped glyph advance для cursor/layout.** Он описывает artwork, а не terminal grid.
3. **Не вводить универсальный `emoji = 1 cell` override.** Это сломает wide-character semantics, selection/cursor/right-edge handling и расходится с supplied Warp terminal model.
4. **Fallback должен выбирать font для исходного scalar/string, а не заменять Unicode.** Любая реальная разница `🔄` vs `⏳` должна сначала диагностироваться на producer/input boundary.
5. **Warp fallback map имеет приоритет над “font X тоже содержит этот glyph”.** Presence в Symbols2 не является основанием изменить reference role.
6. **GPUI и WarpUI имеют разные renderer backends.** Если после этой итерации artwork визуально отличается при одинаковых model columns/fallback role/font size, следующая работа должна идти в сторону font raster/bearing/baseline audit на target macOS, а не в сторону изменения PTY width.
7. Сохраняются архитектурные инварианты iterations 118–123: один authoritative terminal model, paint-time frame sample, physical live rows, stable snapped cell geometry и bounded/coalesced wakeups.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Static repository validation passed. |
| `python3 scripts/validate-iteration-118.py` | passed | 23/23. |
| `python3 scripts/validate-iteration-119.py` | passed | 17/17. |
| `python3 scripts/validate-iteration-120.py` | passed | 8/8. |
| `python3 scripts/validate-iteration-121.py` | passed | 11/11. |
| `python3 scripts/validate-iteration-122.py` | passed | 12/12. |
| `python3 scripts/validate-iteration-123.py` | passed | 14/14. |
| `python3 scripts/validate-iteration-124.py` | passed | 16/16 after forward-compatible metadata/contract update. |
| `python3 scripts/validate-iteration-125.py` | passed | 11/11. |
| `python3 tests/fixtures/terminal-sgr-style-120.py` | passed | Fixture executes. |
| `python3 tests/fixtures/rich-exact-width-121.py` | passed | Exact-width redraw fixture executes. |
| `python3 tests/fixtures/rich-frame-coherence-122.py` | passed | Multi-row tiny-write fixture executes. |
| `python3 tests/fixtures/rich-geometry-stability-123.py` | passed | 180-frame geometry fixture completes with stable fixed-width output. |
| `python3 tests/fixtures/terminal-glyph-parity-124.py` | passed | Raw scalar/VS15/VS16 reference fixture executes without scalar substitution. |
| `python3 -m py_compile ...` | passed | Modified Python validators/fixture compile. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh` | passed | Shell syntax accepted by Bash. |
| `./scripts/check.sh` | failed | Stops on **pre-existing iteration-82** contract: `shell warm-up timer logs INFO only on a real fallback`. This happens before Cargo and is not introduced by iteration 125. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` unavailable in this execution environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy-driver` unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `cargo` unavailable. |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain and target macOS runtime unavailable. |
| `j run` / `./scripts/run-dev.sh` | not-run | `just` and `zsh` unavailable; GPUI target runtime is macOS-specific for this acceptance. |

### Tool availability observed in this environment

Unavailable: `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh`.

Available: `python3`, `bash`.

## Как собрать / запустить / проверить вручную

На reference Mac из корня репозитория:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build -p nexus-app --release
```

Запуск dev build:

```bash
j run
```

или:

```bash
./scripts/run-dev.sh
```

Проверка текущей Rich-программы:

```bash
uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Что проверить визуально относительно Warp:

1. `✅` снова нормального визуального размера, а не маленькая иконка внутри прежнего большого зазора.
2. Правые progress/percent/time/action columns не прыгают между кадрами.
3. `⏳`, `⏩`, `✅`, `🔄`, warning и Braille spinner не меняют terminal columns в зависимости от raster/font fallback.
4. Нет возвращения лишних переносов при завершении Rich.
5. One-cell symbol может визуально слегка выступать, но следующий cell origin остаётся строго на grid.
6. Two-cell glyph не ужимается в одну cell искусственно и не сдвигает последующие колонки сверх своих model cells.

Для диагностики конкретного glyph:

```bash
NEXUS_TERMINAL_GLYPH_TRACE=1 ./scripts/run-dev.sh
```

В trace сравнить:

- raw `U+...` codepoints;
- `model_cell_width`;
- `presentation_mode`;
- requested/resolved font IDs/families.

Performance/visual parity проверять с trace **выключенным**.

## Известные ограничения

- Native Rust compile/lint/test/release не доказаны в текущей среде.
- Финальный CoreText/GPUI raster может отличаться от WarpUI даже при одинаковом scalar, fallback role и point size; это требует target-macOS screenshot/trace validation.
- Standard `scripts/check.sh` всё ещё имеет отдельный historical iteration-82 failure, существовавший до этой итерации.
- Реальная visual width некоторых emoji зависит от того, какую 1/2-cell occupancy выдаёт terminal model для конкретной Unicode sequence. Iteration 125 сознательно не подменяет этот model contract renderer-хаком.
- Resize/reflow-stable active block anchors остаются отдельным известным ограничением прошлых итераций; iteration 125 их не меняет.

## Что важно для следующей итерации

Если после target-Mac теста layout стабилен, но конкретные glyph всё ещё выглядят шире/уже Warp, не менять PTY columns и не возвращать bitmap scale. Сначала снять `NEXUS_TERMINAL_GLYPH_TRACE=1` для одних и тех же scalars и сравнить:

1. model width;
2. фактический fallback font ID;
3. font size;
4. glyph bearing/origin;
5. baseline/ascent/descent;
6. CoreText/GPUI emoji raster bounding box против WarpUI glyph bounds.

Если model width между Nexus и Warp различается для **того же raw Unicode sequence**, это уже отдельный terminal-width-policy audit (версии/таблицы `unicode-width`, VS15/VS16/ZWJ handling). Менять этот policy нужно только по доказанному расхождению, с regression fixtures для cursor, selection, right-edge wrapping и Rich geometry.
