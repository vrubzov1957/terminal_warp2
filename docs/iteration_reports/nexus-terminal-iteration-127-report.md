# Nexus Terminal — iteration 127 report

## Статус: PARTIAL

Итерация выполнена поверх **`nexus-terminal-iteration-126-result.zip`**, который использован как единственный кодовый baseline. `curr-126-1.png` использован как runtime evidence текущей проблемы ширины `⚡`. Ранее переданный `warp_v1_big(2).zip` использован строго read-only для исследования font fallback, glyph cache и terminal width ownership; renderer-код Warp механически не копировался.

Статус `PARTIAL`: доступная среда не содержит Rust/macOS toolchain (`cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just`, `zsh`) и не может воспроизвести GPUI/CoreText target-Mac raster. Dependency-free contracts/fixtures проходят, но native `fmt/check/clippy/test/release` и визуальная приемка на reference Mac остаются обязательными.

## Что сделано

### 1. Найдена точная причина оставшейся ширины `⚡`

В iteration 126 общий fallback policy всё ещё содержал крупный ручной Symbols2 bucket `U+2300..U+27FF`. Из-за этого U+26A1 HIGH VOLTAGE SIGN (`⚡`) классифицировался как `Noto Sans Symbols 2`.

В supplied Warp `app/src/font_fallback.rs` U+26A1 находится в arm **`HACK_NERD_FONT`**, а не в Symbols2 или Color Emoji. Это объясняет, почему локальная ручная таблица Nexus могла выбирать иной glyph/metrics и оставлять неправильную presentation geometry.

### 2. Проверена реальная fallback-архитектура Warp

Исследованы:

- `app/src/font_fallback.rs`;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`;
- `crates/warpui_core/src/fonts.rs`;
- `crates/warpui_core/src/fonts/external_fallback.rs`.

Reference invariant:

1. terminal cell/grid geometry существует отдельно от glyph raster;
2. `CellGlyphCache::glyph_for_char()` вызывает font cache с fallback enabled;
3. font cache сначала ищет glyph в выбранном terminal font;
4. только если glyph отсутствует, применяется app fallback map, затем system fallback;
5. fallback map выбирает **семейство для того же Unicode scalar**, не заменяя scalar;
6. artwork/advance fallback font не становится источником cursor/grid advance.

Nexus сохраняет тот же base-font-first принцип в `shape_dynamic_glyph`; iteration 127 меняет именно таблицу deterministic fallback и block-presentation span, а не PTY/parser geometry.

### 3. Ручные диапазоны заменены generated exact Warp ranges

Добавлен `tools/import-warp-terminal-fallback.py`, который воспроизводимо импортирует диапазоны из supplied Warp `font_fallback.rs`.

Generated `crates/nexus-domain/src/terminal_glyph_ranges.rs` закреплён SHA-256 reference source:

`f68325c17ebc474c11129d3555d91dfb6b422b5ccc7578112cbb69b3524a6b4d`

Импортировано только три семейства, которые Nexus уже умеет детерминированно регистрировать:

- `Noto Sans Symbols 2` — 135 ranges;
- `Hack Nerd Font` — 120 ranges;
- `Noto Color Emoji` — 143 ranges.

Крупные ручные `0x2300..=0x27FF`/PUA/emoji buckets удалены. Для больших таблиц используется binary search.

### 4. Не сделана опасная «подмена всего подряд»

Warp reference содержит дополнительные fallback families (`Noto Sans Symbols`, CJK/script families и др.), которых в текущем deterministic Nexus font pack нет.

Iteration 127 **не перенаправляет** эти диапазоны в ближайший имеющийся Symbols2/Nerd font. Это дало бы неверное artwork/metrics и снова создало бы нестабильность. Такие scalars остаются на base/platform fallback до отдельного решения по payload/licensing/registration.

То есть реализована именно безопасная массовая маршрутизация тех диапазонов, для которых Nexus уже имеет корректный family target.

### 5. `⚡` и другие controlled fallback glyphs получают стабильную block width

`terminal_presentation_cell_width()` больше не ограничен только `Emoji` role.

Если одновременно выполняется всё ниже:

- glyph — plain single Unicode scalar;
- authoritative model считает его width > 1;
- scalar входит в один из exact controlled Warp fallback ranges (`Emoji`, `Symbols2`, `Nerd`);

то semantic block может представить его как **1 presentation cell**.

Это применимо к `⚡`, когда текущий model table даёт ему две клетки, и устраняет лишний горизонтальный span в Rich block layout.

При этом:

- Unicode scalar не переписывается;
- PTY bytes не меняются;
- `alacritty_terminal` cursor/wrap/WIDE_CHAR остаются authoritative;
- glyph bitmap не уменьшается;
- normal-size glyph может визуально overhang соседнюю cell, как terminal artwork;
- explicit VS16, ZWJ/keycap sequences сохраняют model width;
- CJK/ordinary wide text сохраняет model width;
- Classic/AlternateScreen viewport всегда использует literal model width.

### 6. Running и completed block используют одну policy

Width policy применяется внутри authoritative terminal-surface snapshot path, который используется как для active block, так и для freeze completed block. Поэтому один и тот же `⚡`/mapped glyph не должен менять horizontal layout при завершении команды.

Добавлен отдельный Rust regression для `A⚡B`:

- semantic block presentation ожидает `[1, 1, 1]`;
- literal terminal viewport сохраняет model `[1, 2, 1]`.

### 7. Fallback diagnostics стали полезнее и не спамят

Существующий opt-in:

```bash
NEXUS_TERMINAL_LAYOUT_TRACE=1 ./scripts/run-dev.sh
```

теперь в sampled width-adjustment event дополнительно пишет `fallback_role`, наряду с:

- raw codepoints;
- `model_cell_width`;
- `presentation_cell_width`.

Периодичность iteration 126 сохранена; per-frame/per-glyph unconditional logging не добавлялось.

Для расследования реального выбранного GPUI font/glyph остаётся:

```bash
NEXUS_TERMINAL_GLYPH_TRACE=1 ./scripts/run-dev.sh
```

### 8. Добавлен iteration-127 fixture

`tests/fixtures/terminal-fallback-width-127.py` содержит рядом:

- `⚡` — Nerd fallback;
- `✅`, `🔄`, `⏩`, `⏳` — emoji fallback;
- Braille и `⌘` — Symbols2;
- CJK wide glyph;
- ZWJ emoji;
- explicit VS16.

Manual mode обновляет строки примерно в 60 FPS, чтобы видеть дрожание B-column/right border; `--check` даёт dependency-free self-test.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-domain/src/terminal_glyph_ranges.rs` | Новый generated exact fallback map из supplied Warp snapshot: Symbols2/Nerd/Emoji. |
| `tools/import-warp-terminal-fallback.py` | Reproducible importer exact range arms + source hash pin. |
| `crates/nexus-domain/src/terminal_glyph.rs` | Удалены broad manual buckets; binary-search exact map; `⚡ → Nerd`; family-scoped one-cell semantic presentation. |
| `crates/nexus-domain/src/lib.rs` | Подключён private generated range module. |
| `crates/nexus-session/src/terminal_surface.rs` | Generalized compact fallback presentation, sampled `fallback_role` diagnostic, `⚡` model-vs-block regression. |
| `crates/nexus-ui/src/font_support.rs` | Regression: `⚡` должен разрешаться как `NerdSymbol`; existing base-first shaping сохранён. |
| `tests/fixtures/terminal-fallback-width-127.py` | Новый manual/self-check fixture для fallback families и width stability. |
| `scripts/validate-iteration-127.py` | Новый architecture/regression validator iteration 127. |
| `scripts/check.sh` | Iteration-127 validator подключён перед native Cargo gates. |
| `scripts/validate-iteration-118.py` | Historical fallback contract сделан forward-compatible с generated range owner. |
| `scripts/validate-iteration-119.py` | То же. |
| `scripts/validate-iteration-122.py` | То же. |
| `scripts/validate-iteration-123.py` | То же. |
| `scripts/validate-iteration-124.py` | Принимает generated exact emoji table вместо superseded local constant. |
| `scripts/validate-iteration-125.py` | Fallback checks читают generated table. |
| `scripts/validate-iteration-126.py` | Forward-compatible с generalized fallback compaction naming/generated ranges. |
| `.llm/project.json` | Baseline/iteration/tests/known limitations обновлены на 127. |
| `.llm/decisions.md` | Зафиксированы exact generated fallback и family-scoped width decisions. |
| `CHANGELOG.md` | Краткое описание iteration 127. |
| `BUILD_AND_VALIDATION_NOTE.md` | Краткое описание iteration 127 и validation direction. |
| `docs/iteration_reports/nexus-terminal-iteration-127-report.md` | Этот отчёт. |
| `MANIFEST.sha256` | Перегенерируется после финальной очистки/packaging. |

## Архитектурные решения, важные для следующих итераций

1. **Не возвращать broad handwritten Unicode buckets.** Exact generated reference table — один source of truth для controlled fallback.
2. **Fallback остаётся base-font-first.** Range table не должна безусловно отбирать glyph у выбранного terminal font, если base face его реально содержит.
3. **Не заменять Unicode scalar.** `🔄`, `⏳`, `⚡` и др. остаются исходными codepoints; меняется только fallback family/presentation geometry.
4. **PTY/model width не переписывать.** Semantic-block compatibility width не используется для cursor, PTY columns, alternate screen или program-visible terminal semantics.
5. **Одна block-presentation cell допустима только для plain single-scalar controlled fallback.** Explicit VS16/ZWJ/keycap и ordinary CJK сохраняют model width.
6. **Не направлять ranges неизвестного family в «похожий» bundled font.** Сначала добавить/лицензировать/register правильный family, затем расширять importer/runtime role model.
7. **Artwork не управляет следующей колонкой.** Glyph может overhang; next glyph position идёт по cell grid.
8. **Running/completed должны использовать одинаковую width policy.** Completion не является поводом пересчитывать glyph span другим алгоритмом.
9. **Diagnostics остаются sampled/opt-in.** Performance run всегда выполняется с layout/glyph TRACE off.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 tools/import-warp-terminal-fallback.py /path/to/warp/app/src/font_fallback.rs /tmp/generated.rs && cmp /tmp/generated.rs crates/nexus-domain/src/terminal_glyph_ranges.rs` | passed | Generated file воспроизводится byte-for-byte; 135 Symbols2 / 120 Nerd / 143 Emoji ranges. |
| `python3 scripts/static-validate.py` | passed | Dependency-free static repository validation прошёл. |
| `python3 scripts/validate-iteration-118.py` | passed | 23/23. |
| `python3 scripts/validate-iteration-119.py` | passed | 17/17. |
| `python3 scripts/validate-iteration-120.py` | passed | 8/8. |
| `python3 scripts/validate-iteration-121.py` | passed | 11/11. |
| `python3 scripts/validate-iteration-122.py` | passed | 12/12. |
| `python3 scripts/validate-iteration-123.py` | passed | 14/14. |
| `python3 scripts/validate-iteration-124.py` | passed | 16/16. |
| `python3 scripts/validate-iteration-125.py` | passed | 11/11. |
| `python3 scripts/validate-iteration-126.py` | passed | 15/15. |
| `python3 scripts/validate-iteration-127.py` | passed | 16/16. |
| `python3 tests/fixtures/terminal-fallback-width-127.py --check` | passed | Fixture self-check passed. |
| `python3 tests/fixtures/terminal-layout-hover-126.py --check` | passed | Previous interaction/geometry fixture remains valid. |
| iteration 120–124 Python fixtures | passed | Existing SGR/Rich/coherence/geometry/glyph fixture scripts execute successfully. |
| `python3 -m py_compile ...` | passed | New/updated Python validator/importer/fixture syntax accepted; generated `__pycache__` removed. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh` | passed | Bash syntax accepted. |
| `./scripts/check.sh` | failed | Stops at the pre-existing iteration-82 contract `shell warm-up timer logs INFO only on a real fallback` (24/25), before native Cargo. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` unavailable in this environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy-driver` unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `cargo` unavailable. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | not-run | Rust toolchain/target macOS GPUI runtime unavailable. |
| `j run` / `./scripts/run-dev.sh` | not-run | `just`/`zsh`/target macOS runtime unavailable. |

## Как собрать / запустить / проверить вручную

На reference Mac из корня iteration 127:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
```

Запуск:

```bash
j run
```

Проверка reported Rich case:

```bash
uv run summaries /Users/user/Desktop/Валом/subtitles/ --modes default#mistral#medium#1,socratic#5-mistral-medium
```

Проверить в running и completed block:

- `⚡` не резервирует лишнюю колонку и не двигает правую часть строки;
- `✅`, `🔄`, `⏩`, `⏳`, Braille остаются стабильными;
- CJK и complex/VS16 emoji не сжимаются ошибочно;
- completion не меняет ширину уже показанных строк;
- Cmd-hover из iteration 126 по-прежнему не меняет layout.

Дополнительный fixture:

```bash
python3 tests/fixtures/terminal-fallback-width-127.py
```

Если проблема повторится, один диагностический запуск:

```bash
NEXUS_TERMINAL_LAYOUT_TRACE=1 NEXUS_TERMINAL_GLYPH_TRACE=1 ./scripts/run-dev.sh
```

В логах искать `nexus::terminal_layout` / `nexus::terminal_glyph`: для проблемного codepoint нужны `fallback_role`, model/presentation width и реально resolved font id/family. После получения диагностического лога TRACE снова выключить перед performance comparison.

## Известные ограничения

- Native Rust gates и target-Mac GPUI visual behavior в этой среде не проверены; поэтому `SUCCESS` заявлять нельзя.
- `scripts/check.sh` всё ещё заблокирован прежним iteration-82 historical contract до Cargo.
- Exact Warp fallback table содержит дополнительные families, которые Nexus пока не включает в deterministic font pack; iteration 127 намеренно не делает ложную перенаправку этих ranges.
- Semantic-block one-cell compatibility layer не меняет `alacritty_terminal` model width. Это сознательное разделение presentation и PTY semantics; classic/alternate-screen остаются literal model geometry.
- Для delivery-архива font binary payloads не передаются повторно. Они не менялись в iteration 127; перед native build нужно восстановить неизменённый `assets/fonts/**/*.ttf` из вашего iteration-126 baseline. Остальной repository state и manifests передаются в result archive.

## Что важно для следующей итерации

1. Сначала выполнить native Cargo/Clippy/tests на reference Mac и проверить новый `⚡` regression.
2. Снять `curr-127` running + completed screenshot на том же окне/масштабе, что Warp.
3. Если конкретный glyph всё ещё неверен, использовать один sampled layout+glyph trace и сравнить **raw scalar → model width → generated fallback role → resolved font**; не добавлять новый hard-coded glyph exception.
4. Если потребуется больше Warp families, расширять deterministic font-pack/registration и importer по family, а не возвращать broad ranges.
5. После визуального подтверждения выполнить matched Rich CPU run с TRACE disabled; iteration 127 не меняет hot renderer loop и не должна ухудшать frame cadence.
