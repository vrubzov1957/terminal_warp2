# nexus-terminal — iteration 58 report

## Статус: PARTIAL

Архитектурная переработка normal-scroll renderer, расширенная telemetry и dependency-free проверки выполнены. Статус не `SUCCESS`, потому что упаковочная Linux-среда не содержит `cargo`, `rustc`, `rustfmt` и macOS GPUI/Metal runtime. Поэтому типовая корректность нового GPUI-кода, Clippy/tests и фактическое снижение CPU/FPS должны быть подтверждены на целевом Mac. Кандидат не продвинут в `/workspace/projects/nexus-terminal/current/`.

## Что установлено по `report57log.md`

За 15 performance intervals зафиксировано:

- `terminal_chunk_direct_frames = 255`;
- `terminal_chunk_display_fallbacks = 2727`;
- `terminal_chunk_source_fallbacks = 2727`;
- `terminal_chunk_preparations = 10`;
- direct path участвовал только примерно в **8,55%** direct/display решений;
- во многих интервалах direct preparations/frames были равны нулю, а fallback строился 140–527 раз;
- `render_average_ms ≈ 0,11–0,20` мс измерял только `PaneView::render`, но не последующие GPUI layout/prepaint/paint.

Это объясняет отсутствие эффекта iteration 57: архитектурно direct surface существовал, но ASCII-oriented source compiler отклонял реальные строки с wrapping, Unicode, background/inverse и decorations. Практически весь scroll продолжал строить GPUI `Div`/run tree. Предыдущие изменения ускоряли редкий путь и не уменьшали доминирующую работу.

## Что сделано

### 1. Direct terminal scene стала представлением по умолчанию

ASCII-only source заменён на `TerminalSceneSource`, который поддерживает в обычном display path:

- hard wrapping по PTY columns;
- tabs и spaces;
- printable Unicode grapheme clusters и wide cells;
- foreground, faint, bold и italic;
- background и inverse video;
- underline и strikethrough.

В visual source сохраняются компактные cells, visual-row spans, deduplicated glyph/color tables и объединённые horizontal background/decoration spans. Строка больше не переходит в GPUI tree только из-за обычного ANSI или Unicode.

### 2. Semantic tree оставлено только явным взаимодействиям

Rich renderer включается только для:

- active selection;
- block search;
- syntax/styled-output mode;
- Command-hover конкретного output target в конкретном block.

Обычные hyperlink metadata и визуальные стили не владеют scroll frame. Взаимодействие с одним блоком не переводит соседние блоки в rich mode.

### 3. Убран отдельный GPUI paint layer на каждый chunk

Direct chunk рисует backgrounds, glyphs/emoji и decorations непосредственно в текущую GPUI scene через canvas callback. Видимые rows вычисляются по content mask; невидимая часть 24-line chunk не рисуется. Отдельный `window.paint_layer(...)` на каждый chunk удалён.

### 4. Glyph work ограничена типографикой, а не глубиной истории

- четыре ASCII font variants остаются заранее shaped;
- printable non-ASCII graphemes используют bounded typography-scoped cache на 4096 identities;
- dynamic cache хранит и отрицательные результаты;
- typography signature сбрасывает fixed и dynamic glyph data;
- per-cell paint выполняет indexed array reads, без shaping и semantic processing.

### 5. Добавлена telemetry реальных фаз

`pane performance sample` теперь различает:

- source compilation: samples/average/max/rows/cells;
- dynamic glyph shaping: samples/average/max;
- display fallback tree build: samples/average/max/lines/runs;
- rich tree build: samples/average/max;
- direct canvas paint: samples/average/max/rows/glyphs/background spans/decorations;
- direct-frame ratio;
- typed source rejects: missing line/control/capacity/missing glyph;
- source/paint cache activation и fallback classes.

Эти counters агрегируются по chunk phase, не по каждому glyph, и позволяют отличить Nexus preparation от GPUI element construction/scene paint.

### 6. Уменьшены и измерены idle wakeups

Workspace topology persistence clock теперь использует:

- 500 ms после фактического изменения;
- 2 s при стабильной topology.

Каждые десять секунд отдельно логируются topology polls/average/max/changes и mascot polls/average/max/notifies. Это позволит установить, откуда берутся наблюдаемые 2–10% idle CPU, вместо смешивания фоновой работы с pane renderer.

### 7. Обновлён штатный check workflow

`scripts/check.sh` теперь запускает current `validate-iteration-58.py`, затем обязательные workspace/all-features Rust gates и shell syntax checks.

## Сопоставление с Warp

В предоставленном полном Warp source повторно проверены custom block-list viewport, cumulative-height seek, visible-row clipping, grid/scene renderer, background-run merging и glyph-ID caching. Перенесены архитектурные принципы, но не AGPL implementation code:

- visual cells являются normal display representation;
- semantics не создают DOM-like tree в обычном кадре;
- scene получает только видимые rows;
- backgrounds/decorations объединяются в spans;
- glyph lifetime привязан к typography, viewport data — к bounded chunks.

Nexus пока сохраняет GPUI `ListState`. Если target log покажет direct activation выше 95%, fallback near-zero и всё ещё высокий CPU, следующий обязательный шаг — один custom GPUI `Element` для всей output viewport, единый scene submission и cumulative-height index. Дополнительное увеличение caches запрещено как неподтверждённая мера.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → universal terminal scene source, bounded dynamic glyph cache, direct visible-row paint, merged spans, typed rejects, phase telemetry и regression tests.
- `crates/nexus-ui/src/workspace.rs` → adaptive topology cadence и отдельная topology/mascot telemetry.
- `scripts/validate-iteration-58.py` → 11 current architecture/source contracts.
- `scripts/check.sh` → current iteration validator и native gates.
- `docs/ITERATION_58_TERMINAL_SCENE_RENDERER_V2_2026-08-05.md` → root cause, architecture, target acceptance.
- `docs/superpowers/specs/2026-08-05-terminal-scene-renderer-v2-design.md` → design and invariants.
- `docs/superpowers/plans/2026-08-05-iteration-58-terminal-scene-renderer-v2.md` → implementation/verification plan.
- `CHANGELOG.md` → release entry `0.3.58`.
- `BUILD_AND_VALIDATION_NOTE.md` → build/runtime gates and target telemetry.
- `.llm/project.json` → iteration/source/candidate/commands/limitations.
- `.llm/decisions.md` → persistent architecture decisions.
- `.llm/reports/nexus-terminal-iteration-58-report.md` → этот отчёт.
- `MANIFEST.sha256` → regenerated for complete candidate.

## Архитектурные решения для следующих итераций

1. **Path activation is a release gate.** Оптимизация не считается участвующей, пока telemetry не показывает её dominant use.
2. **Visual terminal state is not semantic UI.** Wrapping, Unicode и ANSI styles принадлежат direct scene.
3. **Rich mode is block-scoped and interaction-driven.** Он не является normal-scroll fallback.
4. **Actual phase telemetry replaces top-level render assumptions.** `PaneView::render` alone не измеряет GPUI layout/prepaint/paint.
5. **No per-chunk layer.** Direct primitives пишутся в текущую scene с visible-row clipping.
6. **Glyph cache and viewport cache have different lifetimes.** Их нельзя объединять или расширять до scrollback size.
7. **Idle work is independently measurable.** Topology/mascot counters обязательны в следующем runtime log.
8. **Decision gate after target profile:**
   - direct ratio ниже 95% → исправить конкретные typed rejects;
   - direct ratio выше 95%, direct paint дорогой → оптимизировать scene primitives/glyph submission;
   - direct ratio выше 95%, direct paint дешёвый, CPU высокий → заменить `ListState`/chunk element tree одним custom viewport `Element`;
   - idle topology/mascot costs высокие → перейти с polling на entity subscriptions/event-driven persistence.
9. **Warp remains reference-only.** Код Warp не копировался и не включён в результат.

## Проверки

| Команда / проверка | Результат | Причина / детали |
|---|---|---|
| `python3 scripts/validate-iteration-58.py` | passed | 11/11 current architecture contracts. |
| `python3 scripts/static-validate.py` | passed | Repository/TOML/plist/local dependency/Rust delimiter/package sanity. |
| `git diff --check` | passed | Whitespace/conflict-marker errors отсутствуют. |
| Python compilation for `scripts/*.py` | passed | `python3 -m compileall -q scripts`; generated caches removed. |
| `bash -n` for `scripts/*.sh` | passed | Exit 0. |
| `.llm/project.json` parse | passed | Valid JSON. |
| `MANIFEST.sha256` verification | passed | 371/371 hashed repository files после clean extraction. |
| ZIP clean extraction | passed | 372 repository files, 457 ZIP entries; forbidden build/cache/VCS/log artifacts отсутствуют. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют в packaging environment. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`. |
| `cargo build -p nexus-app --release` | not-run | `cargo: command not found`. |
| macOS GPUI/Metal runtime | not-run | Packaging host is Linux. |
| Instruments Time Profiler/Core Animation FPS | not-run | Требуется target Mac и тот же performance fixture. |

## Как собрать / запустить / проверить вручную

На target Mac из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
```

Полный repository workflow:

```bash
./scripts/check.sh
```

Запуск release candidate:

```bash
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Debug run, сопоставимый с текущими логами:

```bash
RUST_LOG=nexus=info cargo run -p nexus-app
```

### Обязательный performance fixture

1. Использовать тот же Mac, размер окна, шрифт и PTY geometry около `153x37`.
2. Открыть свежий process и историю не менее 1 749 output rows.
3. Записать 30 секунд idle.
4. Выполнить первый полный быстрый scroll вверх, затем два warm traversals.
5. Сохранить все `pane performance sample` и `workspace background performance sample`.
6. Проверить:
   - `terminal_direct_frame_ratio_pct > 95`;
   - `terminal_chunk_source_fallbacks` близок к нулю;
   - typed reject counters объясняют каждый fallback;
   - `direct_paint_samples > 0` и direct-paint max укладывается в frame budget;
   - display/rich fallback build samples равны нулю во время обычного scrolling;
   - topology stable cadence близка к одному poll за 2 s;
   - mascot notifications соответствуют реальной смене frame/state.
7. Записать Instruments trace:

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

8. Отдельно проверить selection/copy, block search, Command-hover links, styled/syntax mode, Unicode, backgrounds/inverse/decorations, resize/font zoom, `vim`, `less`, `htop`, inline passthrough и alternate screen.

## Известные ограничения

- Новый Rust/GPUI код не прошёл native compiler в этой среде; source validators не заменяют `cargo check`.
- CPU/FPS improvement не измерен здесь и не заявляется как подтверждённый.
- Direct Unicode glyph shaping впервые встреченного grapheme выполняется синхронно, но bounded typography cache исключает повторную работу. Target telemetry покажет, существенен ли этот путь.
- GPUI `paint_glyph` всё ещё вызывается для каждого видимого glyph primitive; scene/backend batching должен быть подтверждён Instruments.
- `ListState` и chunk containers пока остаются. Они являются следующим архитектурным кандидатом только после доказанной >95% direct activation.
- Topology persistence пока использует adaptive polling, а не полностью event-driven subscriptions.
- `/workspace/projects/nexus-terminal/current/` не изменён до native и target-performance gates.

## Что важно для следующей итерации

1. Вернуть полный вывод `fmt/check/clippy/test`, включая все warnings/errors.
2. Приложить runtime log с новыми `source_build_*`, `display_fallback_build_*`, `rich_build_*`, `direct_paint_*`, direct-ratio и typed reject fields.
3. Приложить `workspace background performance sample` для idle interval.
4. Снять release Instruments trace первого и warm scroll.
5. Не менять cache size и chunk size без telemetry, показывающей конкретный bottleneck.
6. При >95% direct activation и высоком CPU реализовать custom whole-viewport `Element`, а не очередной fallback/cache patch.
