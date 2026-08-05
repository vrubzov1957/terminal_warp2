# Nexus Terminal — iteration 55 report

## Статус

**PARTIAL**

Кандидат репозитория подготовлен, dependency-free проверки и проверка структуры пройдены. Нативные Rust-компиляция, `rustfmt`, Clippy, workspace tests и macOS/GPUI profiling не выполнены: в packaging environment отсутствуют `cargo`, `rustc`, `rustfmt`, `zsh`, а среда не является target macOS. Поэтому достигнутые CPU/FPS-метрики не заявляются и `/workspace/projects/nexus-terminal/current/` не обновлён.

## Входные материалы и их роль

- `nexus-terminal-iteration-54-result.zip` — **основной архив / источник истины** для итерации 55.
- `report54log.md` — **дополнительный материал**, runtime/performance trace с target Mac.
- Документация последних итераций внутри репозитория — **контекст архитектурной эволюции**, включая неудачную гипотезу iteration 54.
- Официальные Warp/WarpUI и GPUI sources/docs — **внешние архитектурные references**; код Warp application не переносился.

## Почему iteration 54 не дала заметного эффекта

Лог даёт прямой ответ: во втором пятисекундном интервале было 299 synchronous full-row shape misses со средним временем около 1,32 мс, 204 shaped-row eviction и только 102 retained shaped rows. Таким образом, первый scroll всё ещё выполнял сотни дорогих операций на UI path, а большая часть результатов удалялась в том же проходе.

При этом верхнеуровневые `render_average_ms` и `model_average_ms` оставались примерно 0,10 мс и 0,001 мс. Эти таймеры не включают downstream GPUI shaping/glyph/paint. Плавность после полного прохода объясняется главным образом прогревом внутреннего GPUI glyph sprite atlas, а не Nexus cache: предыдущий cache был ограничен 256 строками и физически не мог удержать 1 749 строк.

Отдельный source trace выявил hot path для CPU при запущенной программе: каждый output snapshot, даже без semantic changes, повторно запускал full-block history reconciliation, workspace bootstrap reconciliation, shell catalog check, Git scan/refresh check и clipboard handling.

## Измеримая цель

На том же Mac, release build, font/window/153×37 PTY geometry и 1 749-row fixture:

- первый подъём по scrollback без прогрессивной «вязкости»;
- `glyph_variant_shape_samples <= 4` только при первом typography warm-up и `0` во всех последующих интервалах при неизменном font/size;
- отсутствие full-row shaping при materialization eligible ASCII rows;
- ни одного UI stall больше 50 мс;
- P95 input-to-paint не более 16,7 мс;
- P95 PTY-byte-to-frame не более 33 мс;
- scroll CPU не более 35%, stretch target — не более 30%;
- foreground non-output-heavy program не более 8% как промежуточный gate с продолжением к 1–4%;
- idle CPU не более 4% как текущий gate с продолжением к roadmap target ниже 1% одного core.

## Что сделано

### 1. Удалена ошибочная единица cache

Viewport-scoped `Arc<gpui::ShapedLine>` cache удалён. Expensive work больше не привязан к количеству впервые посещённых строк и не выбрасывается вместе с 256-item resident window.

### 2. Добавлен typography-scoped terminal glyph atlas

Printable ASCII repertoire (`!`…`~`) shape-ится максимум один раз для четырёх вариантов:

- normal;
- bold;
- italic;
- bold italic.

Из GPUI layout извлекаются публичные `FontId`, `GlyphId`, glyph-relative positions и metrics. Atlas зависит только от terminal font family/font size, переживает viewport recenter/model clear и сбрасывается только при изменении glyph typography.

Таким образом, expensive shaping budget становится постоянным: максимум четыре calls на typography signature, независимо от 1 749 или 100 000 строк scrollback.

### 3. Bounded row paint plans вместо shaped rows

В существующем hard-bounded 256-index window остаются только дешёвые paint plans:

- terminal column;
- foreground color;
- ссылка на immutable glyph template.

Eviction такого row plan больше не приводит к повторному shaping: rebuild выполняет только ASCII/style mapping.

### 4. Прямой GPUI fixed-cell paint

Eligible rows рисуются через один `canvas`/`Window::paint_layer`, используя `paint_glyph`/`paint_emoji` на фиксированных terminal columns. Это исключает per-row `shape_line`, полный `ShapedLine` и per-run text element construction.

Rich GPUI renderer сохранён для:

- Unicode, emoji и combining/contextual text;
- wrapping/multiline;
- selection/copy mapping;
- block search;
- hyperlinks и output targets;
- background/inverse/underline/strikethrough;
- syntax/semantic enrichment.

Если glyph template не найден, строка безопасно возвращается на rich path.

### 5. Unicode geometry убрана с обычного ASCII materialization path

Для printable ASCII row количество columns определяется непосредственно при проходе bytes. `String` allocation и grapheme-width/wrap traversal выполняются только в rich fallback или при реальном mouse hit testing.

### 6. Running-output snapshots отделены от semantic services

Добавлена `SnapshotSemanticRefresh` policy. Pure output snapshot по-прежнему losslessly merge-ится в virtual model и repaint-ится по прежнему budget, но не запускает unrelated services.

- Clipboard handling — только при изменении request ID.
- History — только при session/block lifecycle transition.
- Workspace bootstrap — только при lifecycle/mode/bootstrap transition; отдельный timeout worker сохранён.
- Shell catalog — только при изменении catalog generation.
- Git — только при block lifecycle или CWD/remote-state transition; focus-triggered refresh сохранён.

Оригинальная normal/medium publication cadence **32/64 мс сохранена**. Экспериментальный 50/80-мс throttle удалён: CPU не оптимизируется ценой отзывчивости.

### 7. Добавлена проверяемая telemetry

`pane performance sample` теперь содержит:

- `glyph_cache_items`;
- `glyph_cache_hits` / `glyph_cache_misses` / `glyph_cache_evictions`;
- `glyph_variant_shape_samples`;
- `glyph_variant_shape_average_ms` / `glyph_variant_shape_max_ms`;
- `terminal_cell_rows` / `terminal_cell_glyphs`;
- `snapshot_semantic_refreshes`;
- `snapshot_output_only_updates`.

Ожидаемый runtime signature: первый sample — максимум 4 variant shapes; далее `0` независимо от scroll distance. При running program `snapshot_output_only_updates` должны преобладать над semantic refreshes.

### 8. Исправлен compiler warning

Удалена unused function `terminal_text_fits_row`, указанная в `report54log.md`. Test-only helper остаётся используемым.

### 9. Regression contracts и документация

Добавлены tests/source contracts для ASCII eligibility, repertoire, variant bound, atlas lifetime, viewport row-plan bounds, semantic snapshot gating и сохранённого 32/64-мс latency budget. Добавлены design, implementation plan, iteration note и project decisions.

## Изменённые и новые файлы

- `crates/nexus-ui/src/pane.rs` → typography glyph atlas, fixed-cell paint path, lazy rich fallback, semantic snapshot gating, telemetry, warning removal и regression tests.
- `crates/nexus-session/src/session.rs` → сохранён и явно протестирован 32/64-мс snapshot latency budget; комментарий отражает semantic gating вместо throttling.
- `scripts/validate-iteration-55.py` → dependency-free architecture contracts iteration 55.
- `docs/ITERATION_55_TERMINAL_GLYPH_ATLAS_2026-08-05.md` → диагноз, архитектура, expected telemetry и target-Mac procedure.
- `docs/superpowers/specs/2026-08-05-terminal-glyph-atlas-design.md` → design decision record.
- `docs/superpowers/plans/2026-08-05-iteration-55-terminal-glyph-atlas.md` → implementation plan и pending native gates.
- `CHANGELOG.md` → запись `0.3.55`.
- `BUILD_AND_VALIDATION_NOTE.md` → актуальные проверки и ограничения среды.
- `.llm/project.json` → stack/source/iteration/commands/limitations.
- `.llm/decisions.md` → архитектурные решения, важные для следующих итераций.
- `.llm/reports/nexus-terminal-iteration-55-report.md` → копия этого отчёта внутри полного repository state.
- `MANIFEST.sha256` → пересобран для полного результата.

## Архитектурные решения для следующих итераций

1. **Cache dependency должна совпадать с реальным lifetime.** Glyph identity зависит от font family/size, а не от virtual row index; row plan зависит от resident transcript window.
2. **Scrollback depth не должна определять shaping cost.** Для обычного terminal ASCII expensive shape budget constant и ограничен четырьмя variants.
3. **Fixed-cell terminal semantics важнее contextual ligatures.** Printable ASCII fast path рисует cells; contextual/non-ASCII content остаётся на rich shaper.
4. **Pure output не является semantic transition.** History/workspace/catalog/Git/clipboard services не должны poll-иться на каждом PTY output snapshot.
5. **Не снижать cadence для сокрытия CPU.** 32-мс normal budget сохранён; дальнейшие оптимизации должны сокращать work per update.
6. **Не увеличивать cache limit.** Если CPU останется в paint/layout после устранения shaping, следующий кандидат — единый custom/batched terminal viewport element, а не scrollback-sized cache.
7. **Observability обязательна.** Следующий лог должен подтвердить fast-path coverage и `<=4 → 0` variant shape pattern до новых архитектурных изменений.
8. **Warp code не копировался.** Независимо использованы публичные идеи recycled render data/custom scene painting. Warp application repository — AGPL-3.0; GPUI public low-level APIs использованы нативно.

## Проверки

| Команда / проверка | Результат | Причина / детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 357 repository files; TOML/plist/local-dependency/source delimiter/shell/package contracts прошли. |
| `python3 scripts/validate-iteration-55.py` | passed | 10/10 architecture contracts passed. |
| Python `compile(...)` для validators | passed | `scripts/static-validate.py` и `scripts/validate-iteration-55.py` синтаксически корректны без оставления bytecode cache. |
| `bash -n` для `.sh`/`.bash` under assets/scripts/packaging/tools | passed | Bash syntax valid. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`, exit 127. |
| macOS GPUI runtime / Instruments | not-run | Packaging host не является macOS и не предоставляет Metal/window profiler. |
| `sha256sum -c MANIFEST.sha256` | passed | 356/356 repository entries verified. |
| Build/cache/secret packaging scan | passed | Нет `target/build/dist/node_modules/__pycache__`, `.git`, `.env`/private-key artifacts, symlinks или входных runtime logs. |
| ZIP integrity + clean extraction revalidation | passed | 442 ZIP entries; extracted tree повторно прошёл static validator, iteration validator и manifest verification. |

## Как собрать, запустить и проверить вручную

### Dependency-free checks

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-55.py
sha256sum -c MANIFEST.sha256
```

### Обязательные native Rust gates на target Mac

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

### Release build и запуск

```bash
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Development run:

```bash
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

### Точный performance fixture

1. Запустить свежий release process, чтобы GPUI glyph atlas не был прогрет предыдущим run.
2. Использовать тот же font/font size/window и PTY около 153 × 37, что в `report54log.md`.
3. Восстановить или создать минимум 1 749 ordinary ANSI output rows.
4. Записать idle CPU 30 секунд.
5. Непрерывно пройти от tail до самых старых строк первый раз; сохранить CPU, frame hitches и все `pane performance sample`.
6. Пройти обратно и повторить ещё два раза.
7. Запустить тот же foreground program, что использовался для сравнения с Warp, и снять 30 секунд.
8. Проверить telemetry:
   - первый interval: `glyph_variant_shape_samples <= 4`;
   - все последующие при неизменном font/size: `glyph_variant_shape_samples=0`;
   - `glyph_cache_items` стабилен и не растёт с transcript;
   - `terminal_cell_rows` растёт на fixture;
   - при sustained output `snapshot_output_only_updates` преобладает.
9. Записать первый cold traversal в Instruments:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

10. Проверить selection, block search, hyperlinks/output targets, wrapped Unicode, backgrounds/decorations, resize/font zoom, `vim`, `less`, `htop`, inline passthrough и alternate screen.

## Известные ограничения

- Кандидат не скомпилирован в этой среде; возможные GPUI API/type/rustfmt/Clippy findings должны быть устранены только по результатам native gates.
- Фактическое снижение CPU и устранение «вязкости» не измерены здесь; приведены acceptance targets, а не результаты.
- Direct path всё ещё вызывает один low-level glyph paint на каждый видимый non-space cell. Если после устранения shaping CPU остаётся высоким, нужен единый custom/batched viewport surface.
- Fixed-cell printable ASCII path сознательно не применяет contextual font ligatures. Unicode/contextual/decorated rows используют rich renderer.
- Если user fixture содержит много backgrounds/underlines/hyperlinks или small-block semantic enrichment, fast-path coverage может быть ниже; это теперь видно по `terminal_cell_rows`.
- Periodic workspace topology budget iteration 54 сохранён; он не является предметом этой корректировки.
- `/workspace/projects/nexus-terminal/current/` не обновлён до native Rust и target-Mac gates.

## Что важно для следующей итерации

1. Сначала прогнать `fmt/check/clippy/test`; не профилировать binary с compiler warnings/errors.
2. Приложить полный новый log с `glyph_variant_shape_*`, `terminal_cell_*`, `snapshot_semantic_refreshes` и `snapshot_output_only_updates`.
3. Снять одинаковые cold/warm Time Profiler traces.
4. При `glyph_variant_shape_samples > 4` расследовать typography invalidation; не добавлять ещё cache.
5. При низком `terminal_cell_rows` найти точную fallback-причину и расширять eligibility только с correctness tests.
6. При `shape_samples=0`, но высоком scroll CPU, перейти к custom viewport/batched scene submission и GPUI list/layout profiling.
7. При высоком running CPU и доминировании output-only snapshots профилировать `sync_timeline_virtual_model`, list splice/notify и paint; semantic services уже не должны быть в этих stacks.
8. Продвинуть candidate в `current/` только после успешных native gates и manual compatibility matrix.
