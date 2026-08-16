# Nexus Terminal — отчёт по итерации 124

**Статус: PARTIAL**  
**Дата:** 2026-08-16  
**Проект:** `nexus-terminal`  
**Итерация:** `124`

## Статус

Iteration 124 выполнена поверх **`nexus-terminal-iteration-123-result.zip`** как единственного authoritative code baseline. `curr-123-1.png` использован как runtime/visual evidence. Ранее предоставленный `warp_v1_big(2).zip` использован строго read-only для исследования reference-архитектуры и font fallback. Старый `archive_v118.zip` **не использовался как кодовая база**: из него восстановлены только точные hash-pinned font payloads, которые уже подключены актуальным кодом через `include_bytes!`, но были исключены из result ZIP предыдущих итераций.

Главный вывод исследования Warp для текущей проблемы: Warp **не заменяет один Unicode-символ другим**. В `app/src/terminal/grid_renderer/cell_glyph_cache.rs` terminal renderer передаёт исходный `char`/строку в font cache с fallback; `app/src/font_fallback.rs` выбирает font family для того же scalar; `app/src/terminal/grid_renderer.rs` рисует полученный glyph, а terminal occupancy берёт из grid/WIDE_CHAR. Поэтому превращать `🔄` U+1F504 в `⏳` U+23F3 внутри Nexus renderer было бы архитектурно неверно и прямо противоречило бы требованию не делать ручную замену.

Оставшееся отличие ширины связано с другим уровнем: в Warp terminal glyph идёт через единый scene glyph path, тогда как GPUI имеет отдельный color-emoji paint path. Iteration 124 адаптирует именно эту разницу, не меняя PTY bytes и terminal cells.

Статус остаётся **PARTIAL**, потому что в packaging environment отсутствуют Rust toolchain и `zsh`, а окончательная оценка реального raster result требует target macOS GPUI run.

## Что сделано

### 1. Убрана ручная U+23E9..U+23F3 ветка iteration 123

Удалён `terminal_renderer_presentation()`, который содержал hard-coded проверку диапазона media-control glyphs.

Вместо неё `shape_dynamic_glyph()` снова начинает с общего `terminal_glyph_presentation()` и reference fallback policy. Renderer больше не знает про конкретный U+23E9/U+23F3 диапазон.

### 2. Добавлен same-scalar capability-driven text probe

Для **plain single-scalar** glyph, который reference policy относит к emoji, Nexus теперь:

1. не меняет исходный scalar;
2. сначала проверяет base terminal font, как раньше;
3. если требуется fallback, пробует тот же scalar в configured Symbols family с VS15;
4. принимает probe только если реально получен non-emoji glyph;
5. если такого glyph нет, сохраняет normal color-emoji fallback.

Это не таблица замен и не Rich-specific logic. Например, если `Noto Sans Symbols 2` действительно содержит compact artwork для `⏩`/`⏳`, оно используется автоматически; если для `🔄` такого text glyph нет, scalar остаётся `🔄` и идёт в emoji fallback.

Explicit presentation не ломается:

- VS16 остаётся emoji;
- ZWJ/keycap остаются emoji;
- VS15 остаётся text;
- multi-scalar emoji sequence не проходит plain-scalar probe.

### 3. GPUI color emoji больше не может визуально разрастись шире одного monospace artwork slot

Для plain single-scalar, который после fallback всё ещё реально shape-ится как color emoji, `TerminalGlyphTemplate` сохраняет **natural shaped advance**.

При paint GPUI-specific path вычисляет scale:

```text
min(1.0, terminal_cell_width / natural_emoji_advance)
```

с защитой от патологических значений.

Важно: масштабируется **только bitmap/artwork**. Не меняются:

- `alacritty_terminal` cell width;
- `WIDE_CHAR` / spacer semantics;
- PTY columns;
- x-origin следующих terminal cells;
- selection/hit-test;
- completed physical-row provenance.

Таким образом крупный GPUI color emoji не должен визуально налезать на соседнюю TUI колонку и создавать ощущение, что emoji двигает progress layout.

### 4. Warp emoji fallback supplementary ranges сделаны точнее

Iteration 122/123 использовала компактный broad catch-all `U+1F000..U+1FAFF`.

Теперь supplementary emoji table повторяет явные диапазоны из supplied Warp `font_fallback.rs`, включая `U+1F004`, flags, pictographs, transport, symbols, modern emoji, tag scalars и reference private variation ranges. Broad plane catch-all удалён.

Это важно не только для текущего `🔄`: unsupported gaps больше не отправляются в Noto Color Emoji просто потому, что оказались в той же Unicode plane.

### 5. Не реализована ложная `🔄 -> ⏳` подмена

В supplied Warp source такой подмены нет.

`🔄` и `⏳` остаются разными scalars и отдельно покрыты tests/fixture. Если на target Mac Nexus действительно получает U+1F504, а Warp в том же логическом состоянии показывает U+23F3, это означает различие **до rasterizer** — application output/environment/state — и его нужно доказать по raw codepoints, а не скрывать в renderer.

Для этого существующий `NEXUS_TERMINAL_GLYPH_TRACE=1` расширен: trace показывает raw `U+...`, model cell width, выбранную family/presentation mode, natural emoji advance и рассчитанный compact paint scale.

### 6. Добавлен glyph parity fixture

`tests/fixtures/terminal-glyph-parity-124.py` печатает без подмен:

- `⏩` U+23E9;
- `⏳` U+23F3;
- `🔄` U+1F504;
- `⚠`;
- `✅`;
- Braille spinner;
- VS15/VS16 варианты.

Fixture нужен для одновременного visual + trace сравнения Nexus/Warp и позволяет сразу увидеть, одинаковые ли scalars вообще поступают в оба терминала.

### 7. Result archive снова self-contained по font assets

В authoritative iteration-123 code уже присутствуют `include_bytes!` для Hack, Hack Nerd Font, Noto Color Emoji и Noto Sans Symbols 2, однако binary payloads предыдущие result archives намеренно не включали.

Iteration 124 восстанавливает **точно те же bytes**, которые hash-pinned существующими manifests/iteration-119 validator. Никакой старый Rust-код из v118 не переносился.

Это устраняет packaging contradiction: result ZIP теперь содержит все файлы, необходимые существующим `include_bytes!` declarations.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/pane.rs` | same-scalar Symbols probe; generic compact color-emoji paint scale; expanded glyph trace; unit regression. |
| `crates/nexus-ui/src/font_support.rs` | удалён hard-coded renderer media-control exception; сохранён общий fallback/presentation contract. |
| `crates/nexus-ui/src/font_fallback_map.rs` | explicit supplementary Noto Color Emoji ranges из Warp reference; tests на gaps и отсутствие scalar substitution. |
| `crates/nexus-ui/src/lib.rs` | удалён экспорт obsolete `terminal_renderer_presentation`. |
| `assets/fonts/hack/*.ttf` | восстановлены exact hash-pinned Hack 3.003 payloads, уже ожидаемые `include_bytes!`. |
| `assets/fonts/fallback/*.ttf` | восстановлены exact hash-pinned Hack Nerd/Noto Color Emoji/Noto Sans Symbols 2 payloads. |
| `assets/fonts/fallback/README.md` | описание fallback pack обновлено под capability-driven same-scalar policy без hard-coded media range. |
| `tests/fixtures/terminal-glyph-parity-124.py` | raw-scalar visual/diagnostic fixture. |
| `scripts/validate-iteration-124.py` | 16 architecture/regression contracts iteration 124. |
| `scripts/validate-iteration-123.py` | metadata/implementation gate сделан forward-compatible с superseding generic renderer policy без ослабления geometry contracts. |
| `scripts/check.sh` | iteration-124 validator подключён перед native Cargo gates. |
| `.llm/project.json` | baseline/iteration/test commands/limitations обновлены. |
| `.llm/decisions.md` | зафиксированы same-scalar fallback и GPUI artwork-only normalization. |
| `docs/iteration_reports/nexus-terminal-iteration-124-report.md` | этот отчёт. |
| `MANIFEST.sha256` | пересобран для clean result candidate; 686 payload entries, включая восстановленный font pack. |

## Архитектурные решения, важные для следующих итераций

1. **Terminal renderer не переводчик Unicode.** Он не имеет права превращать один scalar в другой ради визуального сходства.
2. Fallback selection и cell occupancy разделены: family/glyph artwork может меняться; terminal grid width — нет.
3. Plain single-scalar same-scalar Symbols probe — capability-based policy, а не codepoint-specific exception.
4. Explicit Unicode presentation selectors сильнее presentation-neutral fallback: VS16/ZWJ/keycap не downgrading.
5. GPUI color emoji normalization — только paint adaptation. Она не входит в terminal model и не должна появляться в `terminal_surface.rs`.
6. Broad “вся emoji plane” routing запрещён, если supplied reference имеет явные gaps/ranges.
7. Если reference и Nexus показывают **разные символы**, сначала сравнивать raw scalars. Fallback/font metrics не могут объяснить U+1F504 -> U+23F3.
8. One authoritative `alacritty_terminal` surface, paint-current wakeups, physical-row provenance, snapped grid geometry и 256 KiB PTY batching из 118–123 сохраняются.
9. Font binaries, на которые есть compile-time `include_bytes!`, должны входить в полный result archive или build нельзя считать воспроизводимым.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | workspace validation passed после изменений. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23`. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17`; font pack hashes/contracts также подтверждены. |
| `python3 scripts/validate-iteration-120.py` | **passed** | `8/8`. |
| `python3 scripts/validate-iteration-121.py` | **passed** | `11/11`. |
| `python3 scripts/validate-iteration-122.py` | **passed** | `12/12`. |
| `python3 scripts/validate-iteration-123.py` | **passed** | `14/14`; geometry invariants сохранены. |
| `python3 scripts/validate-iteration-124.py` | **passed** | `16/16`. |
| `python3 -m py_compile scripts/validate-iteration-123.py scripts/validate-iteration-124.py tests/fixtures/terminal-glyph-parity-124.py` | **passed** | Python syntax. |
| `python3 tests/fixtures/terminal-sgr-style-120.py` | **passed** | style fixture completed. |
| `python3 tests/fixtures/rich-exact-width-121.py` | **passed** | exact-width output fixture completed. |
| `python3 tests/fixtures/rich-frame-coherence-122.py` | **passed** | frame-coherence fixture completed. |
| `python3 tests/fixtures/rich-geometry-stability-123.py` | **passed** | 180-frame geometry fixture completed, `424821` bytes. |
| `python3 tests/fixtures/terminal-glyph-parity-124.py` | **passed** | raw-scalar fixture prints distinct U+23E9/U+23F3/U+1F504. |
| `bash -n scripts/check.sh ... assets/shell-integration/nexus-bash-integration.bash` | **passed** | shell syntax. |
| `./scripts/check.sh` | **failed before native Cargo** | unchanged pre-existing iteration-82 contract: `shell warm-up timer logs INFO only on a real fallback`; pipeline stops there. |
| `cargo fmt --all -- --check` | **not-run** | `cargo/rustfmt` absent in packaging environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Rust toolchain absent. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Rust/Clippy absent. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Rust toolchain absent. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | Rust toolchain absent. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` absent. |
| `sha256sum -c MANIFEST.sha256` | **passed** | `686/686` repository payloads verified. |
| final ZIP re-extract + manifest + iteration-124 validator | **passed** | archive re-extracted cleanly; `686/686`, no forbidden build/cache dirs, 10 required TTF payloads present. |
| target-macOS `uv run summaries` vs Warp | **not-run** | требуется реальный GPUI/font rasterizer на reference Mac. |
| matched Instruments CPU/frame pacing | **not-run** | требует target Mac; trace должен быть выключен. |

## Как собрать / запустить / проверить вручную

На target Mac после распаковки iteration 124:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-124.py
```

Запуск:

```bash
just run
# или
./scripts/run-dev.sh
```

Сначала проверить isolated glyph fixture:

```bash
python3 tests/fixtures/terminal-glyph-parity-124.py
```

Для короткой диагностической проверки **только если символ всё ещё отличается от Warp**:

```bash
NEXUS_TERMINAL_GLYPH_TRACE=1 ./scripts/run-dev.sh
```

Затем запустить тот же `uv run summaries ...` и найти в trace problematic cell:

- `U+23F3` означает, что приложение действительно отправило hourglass;
- `U+1F504` означает, что приложение отправило circular arrows;
- renderer не должен изменять одно на другое.

Visual acceptance:

1. Plain `⏩/⏳` должны быть compact и не раздвигать соседние progress columns.
2. Plain color emoji, для которых text glyph реально отсутствует, должны иметь artwork footprint не шире одного snapped terminal cell, при этом следующая TUI колонка остаётся на прежнем x.
3. VS16/ZWJ real emoji sequences должны остаться emoji, а не превращаться в monochrome symbols.
4. Braille spinner остаётся Symbols2 и занимает model-defined cell.
5. Правая `% | time | glyph` колонка Rich не должна сдвигаться из-за raster width emoji.
6. После completion физические terminal rows не должны получать новые wraps.
7. После visual acceptance повторить performance run **без** `NEXUS_TERMINAL_GLYPH_TRACE`.

## Известные ограничения

- Native Rust `fmt/check/clippy/test/release` не выполнены в этой среде; до прохождения на target Mac статус остаётся PARTIAL.
- Старый unrelated iteration-82 validator по-прежнему останавливает общий `scripts/check.sh` до Cargo gates.
- GPUI color emoji уменьшает artwork uniform font-size scale, потому что public paint boundary не предоставляет Nexus отдельный horizontal-only transform. Это должно убрать избыточный footprint, но окончательная визуальная плотность требует target-Mac сравнения.
- Если `uv run summaries` выдаёт U+1F504 в Nexus и U+23F3 в Warp, причина находится в producer/environment/state до terminal rasterizer. Исходники самой `summaries` программы в этой итерации не предоставлены, поэтому автоматически определить её branch невозможно.
- Deliberate real terminal resize всё ещё использует conservative geometry-epoch anchors; iteration 124 не меняет anchor architecture.

## Что важно для следующей итерации

- Первым делом снять короткий `curr-124` с тем же Rich workload и сравнить glyph footprint/right-column x-coordinate с Warp.
- Если artwork уже узкий, но glyph **содержательно** остаётся `🔄` вместо `⏳`, прислать короткий `NEXUS_TERMINAL_GLYPH_TRACE=1` fragment вокруг этой строки. Не добавлять substitution table.
- Если trace показывает одинаковый scalar в Nexus/Warp, но raster всё ещё различается, следующий шаг — сравнить exact `FontId`, bitmap bounds и GPUI `paint_emoji` vs Warp scene rasterization.
- Если right-column x всё ещё меняется при неизменных PTY cols, профилировать prepared scene origin/cache generation; terminal cell width уже не должен зависеть от glyph advance.
- После visual parity выполнить matched Instruments run и проверить, что compact paint path не увеличил CPU/shape misses.
