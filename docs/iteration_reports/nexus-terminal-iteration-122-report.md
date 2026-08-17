# Nexus Terminal — отчёт по итерации 122

**Статус: PARTIAL**  
**Дата:** 2026-08-16  
**Проект:** `nexus-terminal`  
**Итерация:** `122`

## Статус

Iteration 122 выполнена поверх **`nexus-terminal-iteration-121-result.zip`** как единственного authoritative code baseline. `cur-121-1-ok.png`, `curr-121-2-lose.png` и `curr-121-3-lines-emoji.png` использованы как runtime/visual evidence. `warp_v1_big(2).zip` использован только read-only как архитектурный и font-fallback reference; старый v108 код не смешивался с текущим деревом.

Найдены три связанные причины оставшихся Rich-регрессий.

1. Nexus уже имел один authoritative `alacritty_terminal` model и 60 Hz coalesced wakeups, однако UI **снимал `TerminalSurfaceFrame` в обработчике wakeup**, а рисовал его позже. За этот промежуток PTY/model мог получить более новый кусок Rich redraw. В результате на один GPUI frame фиксировалось промежуточное состояние, хотя terminal model уже был новее.
2. `snapshot_rows()` удалял trailing blank physical rows на **каждом live snapshot**. Rich/TUI обычно сначала очищает несколько строк, затем перерисовывает их. В фазе erase нижние строки реально становились blank и Nexus временно уменьшал высоту live block. Это точно соответствует `curr-121-2-lose.png`. В Warp active `BlockGrid` по умолчанию сохраняет максимальную достигнутую высоту (`max_cursor_point`) и отрезает неиспользованные строки только при `finish()`.
3. При completion Nexus замораживал физические rows из authoritative grid в `BlockRecord`, но терял terminal-column provenance. UI сразу считал completed output synthetic text и снова hard-wrap-ил его. Поэтому те же строки, которые были правильными во время работы программы, после завершения могли получить лишние переносы.

Исправление сделано на уровне ownership/presentation architecture, без Rich-specific sleep, padding, строковых эвристик или второго terminal parser.

Статус **PARTIAL** только потому, что в packaging environment нет Rust toolchain/`zsh`, поэтому native `fmt/check/clippy/test/release` и target-macOS frame-by-frame visual acceptance здесь не могут быть доказаны. Python/static contracts и clean-archive integrity проверены.

## Что сделано

### 1. Wakeup больше не является frozen terminal frame

По supplied Warp source:

- `app/src/terminal/event_listener.rs` держит отдельный wakeup channel специально для coalescing;
- `app/src/terminal/view.rs` throttles wakeups до 60 Hz;
- `handle_terminal_wakeup()` обновляет derived UI state и вызывает notify, но **не переносит terminal contents**;
- `app/src/terminal/block_list_element.rs::paint()` читает shared terminal model при paint и рисует `block.output_grid()` из одного актуального model state.

Nexus теперь использует тот же ownership invariant в своей GPUI архитектуре:

- terminal wakeup task только сохраняет latest `TerminalWakeup` и решает, нужен ли `cx.notify()`;
- PTY/grid contents не копируются в wakeup handler;
- непосредственно в `PaneView::render()`, после PTY resize sync, вызывается `refresh_terminal_surface_frame_for_render()`;
- frame берётся из **текущего authoritative model revision** как можно ближе к presentation boundary;
- несколько wakeups до одного paint остаются coalescible и не превращаются в очередь старых кадров.

Это устраняет дополнительную Nexus-specific задержку `wakeup snapshot -> later GPUI paint`, которой нет в Warp.

### 2. Active Rich/TUI height больше не схлопывается во время erase phase

В `TerminalSurfaceState` block anchor теперь хранит `max_absolute_line`.

При каждом PTY advance extent обновляется по двум terminal-owned сигналам:

- итоговой позиции authoritative cursor;
- parser-owned terminal damage rows.

Damage нужен потому, что Rich может за один PTY chunk нарисовать несколько строк и в конце вернуть cursor наверх области. Если смотреть только на конечный cursor, нижние реально изменённые строки были бы потеряны.

Для live frame:

- `frame_for_active_block()` использует maximum reached extent;
- blank physical rows внутри уже достигнутой области **не удаляются**;
- значит короткая фаза `erase -> replacement` не меняет высоту block и не заставляет нижние строки исчезать.

Для completed frame:

- добавлен отдельный `frame_for_completed_block()`;
- только на lifecycle boundary разрешено trim trailing blank rows;
- это соответствует Warp `BlockGrid`: active grid сохраняет max extent, `finish()` превращает его в immutable finished geometry.

### 3. Completed authoritative output сохраняет physical-row provenance

В `BlockRecord` добавлен backward-compatible `output_terminal_columns: Option<u16>` с `#[serde(default)]`.

При freeze:

- session берёт `frame_for_completed_block()`;
- сохраняет physical `StyledLine` rows;
- сохраняет exact `frame.columns` рядом с immutable output.

UI теперь использует `output_terminal_columns` и после running -> completed transition. Поэтому:

- output, который был получен из terminal grid, остаётся physical/layout-final;
- он не получает второй hard-wrap сразу после completion;
- filter/synthetic/legacy records без terminal provenance продолжают использовать responsive text wrapping.

Это напрямую исправляет регрессию из `curr-121-3-lines-emoji.png`, где завершённый Rich block приобретал переносы, которых не было в active state.

### 4. Исправлена Warp-compatible fallback mapping для media-control glyphs

Повторный audit supplied Warp source показал, что temporary iteration-119 exception был неверен относительно исходников reference:

- Warp `app/src/font_fallback.rs`: `U+23E9..U+23F3` -> **Noto Color Emoji**;
- Braille `U+2800..U+28FF` -> **Noto Sans Symbols 2**;
- PUA/Nerd glyphs остаются Hack Nerd Font.

Nexus fallback table теперь повторяет это разделение. VS15/VS16/ZWJ/keycap priority сохранён.

При этом terminal width **не принудительно делается 1 cell**. Warp тоже определяет occupancy в grid parser (`UnicodeWidthChar`, `WIDE_CHAR`/spacer) и при render меняет только glyph/font artwork. Nexus сохраняет тот же invariant: next terminal column вычисляется из authoritative cell width, а не из GPUI shaped advance или визуальной ширины emoji glyph.

Это убирает неправильную смесь «маленький text-symbol glyph внутри wide terminal allocation» для plain media controls и сохраняет компактный Symbols2 для Braille spinner.

### 5. Добавлены regression tests

В `terminal_surface.rs` добавлены unit regressions:

- active three-row region не схлопывается, когда нижние строки временно erased;
- completed snapshot после этого может trim пустой tail;
- multi-row chunk, который в конце возвращает cursor наверх, всё равно сохраняет нижние changed rows через terminal damage.

В `projection.rs` проверяется, что frozen output сохраняет `output_terminal_columns`.

В `pane.rs` проверки physical-row layout расширены на completed authoritative output.

### 6. Добавлен manual tiny-write fixture

`tests/fixtures/rich-frame-coherence-122.py`:

- 10-row redraw region;
- 240 frames;
- erase и replacement намеренно разделены отдельными flush с 1 ms delay;
- Braille spinner/emoji присутствуют в строках;
- fixture не зависит от Rich и проверяет тот же transport pattern изолированно.

На target Mac высота region не должна прыгать/терять нижние rows даже при split writes.

### 7. Обновлена validation architecture

Добавлен `scripts/validate-iteration-122.py` — 12 source contracts на:

- wakeup-only presentation hints;
- paint-time authoritative sampling;
- stable active extent;
- completion-only trim;
- completed physical provenance;
- Warp fallback ranges;
- Rich fixture и metadata wiring.

Historical validators 119/121 сделаны forward-compatible только в местах, которые iteration 122 намеренно supersedes. Их остальные contracts не ослаблены.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | stable active block extent; damage-aware max row; отдельные active/completed snapshot semantics; Rich unit regressions. |
| `crates/nexus-session/src/session.rs` | completion freeze использует completed-frame boundary и сохраняет terminal columns. |
| `crates/nexus-domain/src/block.rs` | persisted `output_terminal_columns` provenance для immutable physical terminal output. |
| `crates/nexus-terminal/src/projection.rs` | freeze API принимает terminal geometry; regression assertion. |
| `crates/nexus-ui/src/pane.rs` | wakeup больше не snapshots model; paint-time refresh; completed physical rows не rewrap; telemetry coalescing; updated fallback comment/tests. |
| `crates/nexus-ui/src/font_fallback_map.rs` | source-compatible Warp mapping U+23E9..U+23F3 -> Noto Color Emoji, Braille -> Symbols2. |
| `crates/nexus-ui/src/font_support.rs` | presentation tests синхронизированы с exact Warp fallback policy. |
| `tests/fixtures/rich-frame-coherence-122.py` | manual split-write fixed-height redraw fixture. |
| `scripts/validate-iteration-122.py` | iteration-122 architecture/regression contracts. |
| `scripts/validate-iteration-119.py` | forward compatibility для явно superseded completion/fallback contracts. |
| `scripts/validate-iteration-121.py` | forward compatibility: physical terminal provenance теперь может жить и после completion. |
| `scripts/check.sh` | iteration-122 validator включён в standard pipeline. |
| `.llm/project.json` | baseline/iteration/test commands/known limits обновлены. |
| `.llm/decisions.md` | зафиксированы paint-current, active max extent, completed physical provenance и exact Warp fallback decisions. |
| `docs/iteration_reports/nexus-terminal-iteration-122-report.md` | этот отчёт. |
| `MANIFEST.sha256` | пересобран по окончательному clean candidate; 670 payload entries. |

## Архитектурные решения, важные для следующих итераций

1. **Wakeup carries no framebuffer.** Terminal output notification coalescible; terminal state читается на presentation boundary.
2. **Один authoritative terminal model остаётся единственным владельцем cells/cursor/modes/damage.** Semantic projection не становится live renderer.
3. **Active block height не выводится из текущего bottommost nonblank row.** Для cursor-addressed UI это transport-intermediate value. Live extent хранит maximum reached row; finish может trim.
4. **Damage rows — только metadata из того же authoritative parser**, не второй diff/parser и не Rich heuristic.
5. **Frozen completed rows сохраняют provenance.** Нельзя после completion забывать, что это уже terminal-reflowed physical rows, и запускать обычный text hard-wrap на той же геометрии.
6. Synthetic/legacy output без provenance остаётся reflowable. Полноценный resize-reflow старых completed physical blocks в будущем должен решаться terminal-aware reflow, а не возвратом double-wrap.
7. **Emoji artwork и terminal occupancy разделены.** Fallback font выбирает artwork; `alacritty_terminal` cell width определяет columns. Нельзя глобально «сделать emoji 1 cell» ради визуального сходства.
8. Exact Warp fallback source имеет приоритет над временными визуальными догадками iteration 119: U+23E9..U+23F3 = Noto Color Emoji; U+2800..U+28FF = Noto Sans Symbols 2.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `671 files`; workspace manifest accepted. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23`. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17` после forward-compatible supersession rules. |
| `python3 scripts/validate-iteration-120.py` | **passed** | `8/8`. |
| `python3 scripts/validate-iteration-121.py` | **passed** | `11/11`. |
| `python3 scripts/validate-iteration-122.py` | **passed** | `12/12`. |
| `python3 -m py_compile scripts/validate-iteration-122.py tests/fixtures/rich-frame-coherence-122.py` | **passed** | Python syntax. |
| `python3 tests/fixtures/rich-frame-coherence-122.py` | **passed** | 240 split-write redraw frames, process exit 0. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh scripts/iteration-119-performance.sh scripts/prepare-gpui-component-semantic-patch.sh` | **passed** | shell syntax. |
| `./scripts/check.sh` | **failed before iteration-83/native Cargo gates** | iterations 79–81 pass; stops on the same pre-existing iteration-82 contract `shell warm-up timer logs INFO only on a real fallback`. |
| `cargo fmt --all -- --check` | **not-run** | `cargo/rustfmt` отсутствуют в packaging environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | Rust toolchain unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | Rust/Clippy unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | Rust toolchain unavailable. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | Rust toolchain unavailable. |
| `sha256sum -c MANIFEST.sha256` | **passed** | `670/670` payload files verified; manifest self-file excluded. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` unavailable. |
| target macOS Rich frame-by-frame / emoji comparison vs Warp | **not-run** | требует reference Mac, GPUI window и реальный workload. |

## Как собрать / запустить / проверить вручную

На target Mac после замены source tree:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-122.py
```

Запуск:

```bash
just run
# или
./scripts/run-dev.sh
```

Изолированный redraw test:

```bash
python3 tests/fixtures/rich-frame-coherence-122.py
```

Проверить реальный `uv run summaries ...`:

1. Нижние task rows не должны исчезать на долю секунды во время active redraw.
2. Высота Rich region должна оставаться стабильной между erase/rewrite phases.
3. После `Обработка завершена` completed block не должен внезапно получать дополнительные wrapped rows.
4. Braille spinner должен оставаться compact Symbols2; media-control glyphs `⏩/⏳` должны использовать Warp-compatible emoji fallback, но terminal columns рядом с ними не должны разъезжаться.
5. Обычные server logs должны сохранить прежние horizontal margins — global Rich padding не добавлялся.
6. После этого снять 60 s matched Rich performance sample без `NEXUS_*TRACE` и сравнить CPU/frame pacing с Warp.

## Известные ограничения

- Native Rust formatting/type-check/Clippy/tests/release не выполнены в этой среде, поэтому итоговая итерация остаётся PARTIAL до target-Mac `cargo` gates.
- `scripts/check.sh` имеет старый iteration-82 static contract failure до native gates; этот unrelated baseline issue iteration 122 не меняет.
- Exact visual size цветного emoji всё ещё зависит от реально зарегистрированного managed Noto Color Emoji payload/GPUI rasterization на target Mac. Cell occupancy при этом детерминирована terminal model.
- Completed authoritative physical output теперь сохраняет source column geometry. Полноценный terminal-semantic reflow уже завершённых старых blocks при последующем значительном resize остаётся отдельной задачей; generic text hard-wrap назад не возвращается.
- Active block anchor после terminal resize/reflow по-прежнему использует conservative truncation policy из iteration 118 до появления reflow-stable terminal anchor API.
- Result archive, как и iterations 119–121, не содержит font binary payloads; target checkout должен восстановить managed font pack по manifest/local assets policy.

## Что важно для следующей итерации

- Первым делом прогнать именно пользовательский Rich workload на Mac и снять slow-motion/frame capture. Проверять отдельно: live row retention, completion transition, emoji geometry.
- Если live rows всё ещё исчезают, записать terminal revision + active extent + damage rows на коротком diagnostic run. Не возвращать settle timer или `pending_live_rewrites`.
- Если completed block теперь стабилен, но resize старого completed block нужен продуктово, реализовать terminal-aware physical-row reflow на основе сохранённых wrap/cell semantics, а не generic string wrap.
- После визуального acceptance выполнить matched Instruments profile. Paint-current architecture должна давать больше реального wakeup coalescing и не должна увеличивать model snapshot work на unrelated repaints.
- Если emoji artwork остаётся визуально крупнее Warp при одинаковом Noto payload/font size, следующий шаг — сравнить GPUI color-glyph baseline/bounds с Warp `draw_glyph`, не менять terminal cell width.
