# nexus-terminal — iteration 57 report

## Статус: PARTIAL

Source-level архитектурная переработка и dependency-free проверки завершены. Статус не `SUCCESS`, потому что упаковочная среда не содержит `cargo`, `rustc`, `rustfmt` и `zsh`, не является macOS и не может подтвердить типовую корректность GPUI-кода, Clippy/tests, Metal runtime, фактический CPU или frame pacing. Кандидат не продвинут в `current/`.

## Что сделано

### Установлена фактическая причина провала iteration 56

`report56log.md` показывает, что новый renderer не использовался ни в одном измеренном кадре:

- `terminal_chunk_preparations=0`;
- `terminal_chunk_rows=0`;
- `terminal_chunk_layers=0`;
- `terminal_chunk_cache_items=0`;
- `terminal_chunk_fallbacks` растёт до 261–505 за интервал;
- верхнеуровневый `render_average_ms` остаётся около 0,09–0,12 мс;
- `model_average_ms` остаётся около 0,0014–0,0045 мс.

Следовательно, iteration 56 уменьшила число list items, но реальный transcript продолжал строить rich GPUI element tree. Группировка по 24 строки сделала каждый fallback крупнее, поэтому CPU мог вырасти до наблюдаемых 80%.

Предыдущие итерации не давали ожидаемого эффекта, потому что оптимизировали shaping, cache и подготовку данных, но не меняли владельца обычного display frame. Rich semantic renderer оставался в scroll hot path.

### Введена display-first архитектура

Обычный output теперь выбирает один из трёх режимов:

1. `Direct` — компактные terminal cells, один canvas/layer на 24-строчный chunk.
2. `DisplayFallback` — visual-only ANSI rendering для Unicode, background/inverse/decorated output без семантической сегментации.
3. `Rich` — selection/search/syntax/styled mode либо Command-hover над одним конкретным блоком.

URL/path hyperlink metadata больше не переводит обычный output в rich mode. Rich target state ограничен `block_id`; hover одной ссылки не отключает direct renderer для остальных видимых блоков.

### Убрана eager-компиляция всей истории

`TimelineVirtualBlock` и `TimelineVirtualModel` больше не хранят заранее построенные ASCII chunks. `TerminalAsciiChunkSource` строится только после запроса соответствующего virtual item со стороны GPUI list.

`source_chunk_cache` и `paint_chunk_cache`:

- ограничены общим resident window на 256 virtual items;
- вместе prune/recenter/invalidate/clear;
- сохраняют `None` для неподдерживаемого direct content, исключая повторный source scan каждого кадра.

### Добавлен semantic-free visual fallback

Неподдерживаемый direct content больше не переходит автоматически в `output_targets_for_line`, IPv4 detection, syntax segmentation, selection segmentation и listener tree. Visual fallback сохраняет базовые terminal foreground/background, inverse, bold, faint и hard wrapping.

Rich semantic processing материализуется только по явной пользовательской зависимости.

### Убран остаточный per-frame allocation

Resolved `Hsla` colors теперь хранятся в `TerminalAsciiPaintChunk`. Canvas callback использует direct color index и больше не создаёт новый `Vec<Hsla>` для каждого chunk в каждом кадре.

### Расширена telemetry

Добавлены/сохранены:

- `terminal_source_cache_items`;
- `terminal_chunk_cache_items`;
- `terminal_chunk_direct_frames`;
- `terminal_chunk_layers`;
- `terminal_chunk_interaction_fallbacks`;
- `terminal_chunk_source_fallbacks`;
- `terminal_chunk_display_fallbacks`;
- `terminal_chunk_preparations`/`rows`/cache hit/miss.

Следующий target log однозначно покажет, какой renderer реально использовался.

### Исправлен warning iteration 56

Удалены неиспользуемые поля `TimelineOutputMerge::old_len` и `new_len`. Локальные значения длины, используемые merge-алгоритмом, сохранены.

### Уточнён штатный check workflow

`scripts/check.sh` теперь выполняет current architecture validator и обязательные workspace/all-features Rust gates.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → display-first renderer, viewport-lazy sources, visual-only fallback, scoped rich interaction, cached colors, path-specific telemetry, warning cleanup и regression/source contracts.
- `scripts/validate-iteration-57.py` → 11 dependency-free архитектурных контрактов iteration 57.
- `scripts/check.sh` → current validator и полные `--all-features` Rust проверки.
- `docs/superpowers/specs/2026-08-05-display-first-terminal-timeline-design.md` → root cause, Warp/GPUI comparison, design и acceptance gates.
- `docs/superpowers/plans/2026-08-05-iteration-57-display-first-terminal-timeline.md` → пошаговый implementation/verification plan.
- `docs/ITERATION_57_DISPLAY_FIRST_TERMINAL_TIMELINE_2026-08-05.md` → инженерная документация итерации и target telemetry.
- `CHANGELOG.md` → release entry `0.3.57`.
- `BUILD_AND_VALIDATION_NOTE.md` → build/runtime note iteration 57.
- `.llm/project.json` → iteration/candidate/source/check commands/limitations.
- `.llm/decisions.md` → постоянные архитектурные решения display-first path.
- `.llm/reports/nexus-terminal-iteration-57-report.md` → этот отчёт.
- `MANIFEST.sha256` → будет пересобран после финальной упаковки.

## Архитектурные решения, важные для следующих итераций

1. **Telemetry path activation first.** Оптимизация не считается участвующей в тесте, пока counters не подтверждают её использование.
2. **Display и semantics разделены.** Rich semantic tree не является authoritative normal-scroll representation.
3. **Один rich block максимум.** Command-hover/target interaction не должны переводить соседние блоки в rich mode.
4. **Unsupported direct content использует visual fallback.** Source limitation не является основанием запускать semantic extraction.
5. **Source preparation только viewport-lazy.** Запрещено компилировать retained transcript при model sync.
6. **Caches bounded together.** Source/paint item lifetime привязан к одному 256-item resident window; увеличение лимита не является допустимой cold-scroll оптимизацией.
7. **Glyph lifetime отличается от row lifetime.** Typography glyph variants переживают viewport eviction.
8. **Следующий крупный шаг, если direct path всё ещё недостаточен:** один custom GPUI `Element` для output viewport с собственными request-layout/prepaint/paint state и full Unicode/background cell painter. Не возвращаться к увеличению row caches.
9. **Warp используется только как reference.** Из supplied AGPL source не копировался implementation code.

## Сопоставление с Warp и GPUI

Из supplied Warp source изучены:

- `app/src/terminal/block_list_element.rs`;
- `app/src/terminal/block_list_viewport.rs`;
- `app/src/terminal/blockgrid_renderer.rs`;
- `app/src/terminal/grid_renderer.rs`;
- `app/src/terminal/grid_renderer/cell_glyph_cache.rs`.

Warp использует custom viewport element, cumulative block-height seek, visible-row clipping, direct scene cells, merged background runs и glyph cache независимо от block/row lifetime.

Официальный GPUI 0.2.2 contract подтверждает выбранную границу: views формируют element tree для кадра, custom `Element` предназначен для эффективных больших списков/custom layout, `canvas` открывает low-level paint API, а `Window::paint_layer` группирует неперекрывающуюся geometry с одним draw order. Iteration 57 остаётся на GPUI list+canvas; custom whole-output `Element` оставлен следующим измеримым шагом, если target profile всё ещё показывает layout/tree overhead.

## Проверки

| Команда | Результат | Причина/детали |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Чистая распаковка: 367 repository files; TOML/plist/local dependencies, Rust delimiter/source/package sanity. |
| `python3 scripts/validate-iteration-57.py` | passed | 11/11 current architecture contracts. |
| `git diff --check` | passed | Нет whitespace/conflict-marker ошибок. |
| `MANIFEST.sha256` verification | passed | 366/366 hashed repository files после чистой распаковки. |
| ZIP clean extraction | passed | 367 ZIP entries; forbidden build/cache/VCS artifacts отсутствуют. |
| Python source compilation (`compile(...)` для `scripts/*.py`) | passed | Проверяется повторно перед упаковкой без создания cache files. |
| `bash -n scripts/*.sh` | passed | Shell tooling syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | not-run | `cargo: command not found`, exit 127. |
| `cargo build -p nexus-app --release` | not-run | `cargo: command not found`, exit 127. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found`, exit 127. |
| macOS GPUI/Metal runtime | not-run | Linux packaging environment. |
| Instruments Time Profiler/frame pacing | not-run | Требуется target Mac. |

Исторические validators, жёстко проверяющие superseded row-renderer implementations или отсутствующие в исходном срезе старые документы, не являются acceptance gates iteration 57. Current validator и central static validator являются актуальными dependency-free gates.

## Как собрать

На target Mac из корня репозитория:

```bash
rustup show
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
```

Или полный repository workflow:

```bash
./scripts/check.sh
```

## Как запустить

Debug-профиль, совпадающий с предыдущими логами:

```bash
RUST_LOG=nexus=info cargo run -p nexus-app
```

Для CPU/FPS сравнения предпочтителен release:

```bash
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

## Как проверить вручную

### Plain cold/warm history fixture

В новой сессии:

```bash
python3 -c 'for i in range(20000): print(f"{i:05d} plain terminal history line with repeated ascii text")'
```

После завершения:

1. Не удерживая Command и не открывая search/selection/syntax, быстро пройти до самого верха.
2. Повторить полный проход вниз/вверх два раза.
3. Сравнить cold/warm duration, CPU и frame pacing с Warp при одинаковом окне/font/geometry.

Ожидаемый log signature:

- `terminal_chunk_preparations > 0`;
- `terminal_chunk_direct_frames > 0`;
- `terminal_chunk_layers > 0`;
- `terminal_chunk_interaction_fallbacks = 0`;
- для plain ASCII `terminal_chunk_source_fallbacks = 0` и `terminal_chunk_display_fallbacks = 0`;
- после первого прохода растёт `terminal_chunk_cache_hits`;
- source/paint cache items не превышают 256.

### Interaction correctness

```bash
printf 'https://example.com /tmp/demo.rs:42 127.0.0.1\n'
printf '\033[31mred\033[0m plain \033[7minverse\033[0m\n'
printf 'Unicode: Привет 世界 é 👩‍💻\n'
```

Проверить:

- обычный scroll остаётся плавным;
- Command-hover включает target semantics только у hovered block;
- Command-click URL/path работает;
- selection/copy работает через несколько chunks;
- block search и syntax mode показывают rich representation;
- inverse/background/Unicode визуально корректны через display fallback;
- после закрытия interaction block возвращается на direct/display path.

### TUI/terminal compatibility

```bash
vim
less /usr/share/dict/words
htop
```

Проверить inline passthrough, alternate screen, resize, `Ctrl+C`, возврат к native prompt и отсутствие повреждения scrollback.

### Instruments

```bash
xcrun xctrace record --template 'Time Profiler' --launch -- ./target/release/nexus-terminal
```

В первую очередь сравнить:

- GPUI/Taffy layout;
- text shaping/layout;
- `Div`/listener element construction;
- `render_timeline_virtual_fast_ascii_chunk`;
- visual fallback;
- Metal scene submission;
- event/wakeup frequency при running program без нового output.

## Известные ограничения

- Нативная компиляция iteration 57 в упаковочной среде не подтверждена.
- Direct cell painter пока ограничен printable ASCII без background/inverse/underline/strikethrough. Остальное использует visual-only fallback.
- Visual-only fallback всё ещё создаёт GPUI elements на ANSI runs. Он существенно дешевле rich semantics, но не равен Warp-style full cell scene для Unicode/decorations.
- В target log присутствует startup UI overhead около 412 мс; iteration 57 сосредоточена на scroll path и не заявляет исправление startup latency.
- macOS warning `Window move completed without beginning` не локализован без framework stack/profile.
- Transitive `block 0.1.6` и `proc-macro-error2 2.0.1` продолжают сообщаться Cargo как future-incompatible; это отдельный dependency maintenance task.
- Фактические CPU/FPS/idle/running-program показатели неизвестны до target-Mac запуска.

## Что важно для следующей итерации

1. Сначала проверить counters. Если direct preparations/frames/layers снова нулевые, не профилировать кэши — исправлять routing.
2. Если direct path активен, но CPU всё ещё высокий, снять Instruments call tree с cold scroll и разделить layout/text/paint/Metal/event costs.
3. Если dominant cost остаётся GPUI tree/layout, перейти к одному custom output `Element` с собственными viewport height summaries и cell hit-testing.
4. Если dominant cost — visual fallback, расширить direct painter на Unicode grapheme glyph cache и batched backgrounds/decorations.
5. Отдельно измерить running-program scenario: no-output foreground process и sustained-output process требуют разных профилей.
6. Продвигать candidate в `current/` только после clean fmt/check/Clippy/tests и target performance/compatibility gates.
