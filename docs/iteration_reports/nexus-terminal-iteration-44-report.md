# Nexus Terminal — отчёт по итерации 44

**Дата:** 2026-08-03  
**Проект:** `nexus-terminal`  
**Итерация:** 44  
**Статус:** **PARTIAL**

Кандидат подготовлен на базе полного результата итерации 43. `it43.sug.md` использован как отчёт фактической сборки на целевом macOS: из него перенесены подтверждённые compiler/test corrections. Скриншоты `current-43-1.png` и `current-43-2.png` использованы как визуальные подтверждения крупной типографики, flex-переносов и схлопывания Search Review.

Постоянный `/workspace/projects/nexus-terminal/current` не заменён: в доступной среде нет `cargo`, `rustc`, `rustfmt`, Clippy и macOS/GPUI runtime. Поэтому фактическую type/API correctness и измерение input-to-paint нельзя подтвердить здесь.

## Что сделано

### 1. Исправления по целевой сборке iteration 43

- В `projection.rs` добавлен отсутствовавший импорт `CommandSource` для пустого prompt-блока.
- `PaneView` инициализирует `block_syntax_modes` во всех новых экземплярах.
- `TerminalDimensions` получил `Copy`, `Eq` и `PartialEq`, поэтому resize можно сравнивать и повторно передавать без move-ошибки.
- Клик по уведомлению больше не обращается к отсутствующему `WorkspaceView::status_message`; подтверждение копирования проходит через общую notification feed.
- Исправлен large-output projection test: используется достаточный retention, сначала выполняется snapshot/flush, затем проверяется retained output и bounded published tail.
- Advisory OSC 133 test приведён к фактической trust-модели: marker обнаруживается как `ThirdPartyOsc133`, но не разрешает NativePrompt.
- `WaitingForPrompt` снова имеет отдельную подпись `Waiting for prompt`, согласованную с тестом.
- Удалены неиспользуемые helpers старого verbose SSH sidebar; test-only status helpers ограничены `#[cfg(test)]` вместо подавления warnings.

### 2. Исправлена основная алгоритмическая причина роста задержки

Предыдущий проход ограничивал уже готовый snapshot, но перед этим `ProjectionEngine::snapshot()` всё равно вызывал `TranscriptBuffer::styled_lines()` для **всего** растущего блока. То есть при 1 000, 10 000 или 100 000 строках каждый новый publish повторно преобразовывал все retained cells в `StyledLine`, после чего большая часть результата отбрасывалась.

Теперь pipeline разделён:

```text
полный bounded TranscriptBuffer
→ live snapshot материализует только последние 256 styled lines
→ общий snapshot-tail cap
→ GPUI материализует адаптивно 64–192 строки
```

- Добавлены `styled_tail_lines`, `styled_lines_from` и `line_count`.
- `snapshot()` использует отдельный `flush_snapshot_output`, который не перестраивает весь transcript.
- Реальный retained line count по-прежнему используется для выбора cadence.
- Полная материализация завершённого блока отделена от live repaint path.
- Snapshot-wide cap снижен до 8 000 строк, per-block live tail — до 256 строк.
- Publication cadence при среднем/большом выводе: 50/125/250 мс; prompt/command lifecycle остаётся немедленным.
- При фокусе composer обычный блок материализует до 64 строк, running — до 96, выбранный/search block — до 192, обычный background block — до 128.
- IPv4 semantic reader теперь переиспользует один 32 КиБ raw buffer, а не выделяет новый `Vec` при каждом refill.
- Semantic target/IP/syntax enrichment для большого усечённого блока не запускается повторно на каждом render.

Это исправляет конкретный O(total retained output) live-snapshot path, которого не устранила iteration 43.

### 3. Терминальные переносы вместо flex/word wrapping

- Удалены `wrappable_text_chunks`, `extend_wrap_breaks` и output-level `.flex_wrap()`.
- Добавлено `terminal_hard_wrap_ranges`: перенос выполняется строго по terminal display columns с учётом Unicode width и tab stops.
- Пробелы и порядок символов сохраняются; поиск границы слова не выполняется.
- ANSI runs, selection, links, IP ranges и block-local Bash/Python tones режутся на те же строки через `styled_line_slice`.
- Высота строки определяется monospace font size/line-height, а не непредсказуемым flex layout.

### 4. Исправлено схлопывание Search Review

- Hunk и каждая source row теперь имеют `w_full + min_w_0`.
- Фиксированный line-number gutter больше не может вытеснить текстовую колонку до ширины одного символа.
- Preview использует те же deterministic hard-wrap ranges, а не набор flex-чанков.
- Match ranges нарезаются относительно каждой visual row; выделение не меняет ширину строки.
- Search Review сохраняет вертикальный scroll-owner и не добавляет горизонтальный wheel conflict.

### 5. Компактная типографика и миграция старого default

Новые defaults:

```toml
[terminal]
font_family = "Menlo"
font_size = 10.0

[appearance]
ui_font_family = ".SystemUIFont"
ui_font_size = 10.5
```

- Старый нетронутый default `12.0` автоматически мигрирует к `10.0`.
- После первого пользовательского изменения выставляется `typography_customized`, и выбранный размер больше не переписывается миграцией.
- Input, block output и terminal capture используют один monospace font config.
- Добавлен regression test для legacy/default migration и сохранения пользовательского 12 px после явной настройки.

### 6. Настройки шрифтов и zoom actions

Settings → Terminal:

- выбор monospace family: `Menlo`, `JetBrains Mono`, `Monaco`, `Fira Code`;
- размер terminal font с `− / +` и текущим значением.

Settings → Appearance:

- выбор proportional UI family: system UI, Helvetica Neue, Inter;
- размер interface font с `− / +` и текущим значением.

Изменения сохраняются и сразу передаются всем открытым `PaneView` через существующий `apply_config`.

Hotkeys:

```text
Ctrl+= / Ctrl+- / Ctrl+0
Cmd+=  / Cmd+-  / Cmd+0   (macOS)
```

Они одновременно изменяют/reset monospace и UI text size на один шаг.

### 7. Нативная иконка уведомлений

- Emoji `🔔` удалён.
- Bell собран из GPUI primitives и использует текущую theme palette.
- Unread state обозначается маленькой accent-точкой с border background, без красного числового badge.

### 8. Validation contracts и документация

- Обновлены устаревшие validators iterations 40 и 43: они теперь требуют terminal hard wrapping и актуальный bounded semantic path, а не удалённые flex helpers.
- Добавлен `scripts/validate-iteration-44.py`.
- Добавлен `docs/ITERATION_44_RENDER_VIRTUALIZATION_TYPOGRAPHY_SEARCH_REVIEW_2026-08-03.md`.
- Обновлены `CHANGELOG.md`, `config/nexus.example.toml` и полный `MANIFEST.sha256`.

## Изменённые и новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-terminal/src/transcript.rs` | Tail-only styled materialization для live snapshots; retained line count и regression test. |
| `crates/nexus-terminal/src/projection.rs` | Compile/test fixes, отдельный bounded snapshot flush, реальные retained-line cadence semantics. |
| `crates/nexus-session/src/session.rs` | Более строгая coalescing cadence для больших потоков output. |
| `crates/nexus-domain/src/session.rs` | `TerminalDimensions: Copy + Eq + PartialEq`. |
| `crates/nexus-domain/src/config.rs` | 10 px terminal default, UI font config, one-time typography migration, меньшие render budgets и tests. |
| `crates/nexus-ui/src/pane.rs` | Constructor fix, adaptive materialization, terminal hard wrapping, ANSI slicing, Search Review width/wrapping, test corrections. |
| `crates/nexus-ui/src/semantic_output.rs` | Повторное использование raw read buffer в IP color adapter. |
| `crates/nexus-ui/src/workspace.rs` | Notification compile fix, typography settings/live apply, zoom actions, native bell; удаление dead SSH helpers. |
| `crates/nexus-ui/src/actions.rs` | Ctrl/Cmd text-size actions and bindings. |
| `config/nexus.example.toml` | Актуальные typography/render defaults и Right-arrow ghost hint setting. |
| `scripts/validate-iteration-40.py` | Search Review contract переведён с flex chunks на terminal hard wrapping. |
| `scripts/validate-iteration-43.py` | Актуализированы large-block enrichment и wrapping contracts. |
| `scripts/validate-iteration-44.py` | Новый dependency-free contract. |
| `docs/ITERATION_44_RENDER_VIRTUALIZATION_TYPOGRAPHY_SEARCH_REVIEW_2026-08-03.md` | Архитектура, команды и manual acceptance. |
| `CHANGELOG.md` | Запись версии 0.3.44. |
| `MANIFEST.sha256` | Полный integrity manifest из 278 source-файлов. |

## Архитектурные решения для следующих итераций

1. **Retention и live materialization — разные бюджеты.** Transcript может хранить большой bounded history, но live snapshot не имеет права перестраивать её целиком на каждом PTY chunk.
2. **Live snapshot является tail projection.** Полная навигация по десяткам/сотням тысяч строк должна быть отдельным on-demand/virtualized page API, а не возвратом огромного `Vec<StyledLine>` в GPUI.
3. **Wrapping определяется terminal columns.** Flexbox не должен решать границы терминальных строк.
4. **Styling следует ANSI runs.** Дополнительная semantic/syntax обработка допустима только на bounded visible tail.
5. **Typography разделена на terminal monospace и application UI.** Оба класса меняются независимо в Settings, а global zoom action меняет их синхронно.
6. **Старые настройки мигрируются только до пользовательской кастомизации.** Нельзя постоянно перезаписывать явно выбранный 12 px.
7. **Notification controls не используют platform-dependent emoji glyphs.** Иконка должна быть theme-owned GPUI element.

## Проверки

| Команда | Результат | Детали |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 647 files; workspace manifest 71d84d77ca9f`. |
| `python3 scripts/validate-iteration-33.py` … `validate-iteration-44.py` | **passed** | Все актуальные dependency-free contracts 33–44 прошли. |
| `git diff --check` | **passed** | Whitespace/diff errors отсутствуют. |
| `python3 -m compileall -q scripts tools` | **passed** | Python validators/tools syntactically valid. |
| Bash syntax для `*.sh`, `*.bash`, `*.zsh` | **passed** | Все найденные scripts прошли `bash -n`. |
| TOML parsing | **passed** | 34 файла. |
| JSON parsing | **passed** | 3 файла. |
| plist parsing | **passed** | 1 файл. |
| `sha256sum -c MANIFEST.sha256` | **passed** | 278 entries существуют и совпадают. |
| `cargo fmt --all -- --check` | **failed** | `bash: cargo: command not found`, exit 127. |
| `cargo check --workspace --all-targets --all-features` | **failed** | `bash: cargo: command not found`, exit 127. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **failed** | `bash: cargo: command not found`, exit 127. |
| `cargo test --workspace --all-features` | **failed** | `bash: cargo: command not found`, exit 127. |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | **failed** | `bash: cargo: command not found`, exit 127. |
| macOS GPUI/Instruments | **not-run** | Среда не является macOS и не содержит AppKit/Metal target runtime. |

## Как собрать и запустить

На целевом macOS:

```bash
cd /path/to/nexus-terminal
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

После первого зелёного цикла:

```bash
cargo check --workspace --all-targets --all-features --locked
cargo test --workspace --all-features --locked
```

Dependency-free suite:

```bash
python3 scripts/static-validate.py
for n in $(seq 33 44); do
  python3 "scripts/validate-iteration-$n.py"
done
```

## Ручная проверка

1. Запустить fixtures на 1 000, 10 000 и 100 000 строк. Во время непрерывного вывода печатать в composer, двигать cursor, открывать sidebar/notifications и прокручивать timeline. Снять Instruments Time Profiler и Allocations.
2. Проверить, что `ProjectionEngine::snapshot` больше не растёт линейно по retained lines: в trace не должно быть повторной materialization всего transcript на каждом publish.
3. Проверить длинные строки с пробелами, без пробелов, Unicode wide chars и tabs. Каждая visual row должна начинаться ровно после terminal column boundary, без word-wrap и потери пробелов.
4. Изменять ширину окна и side panel; wrapping должен пересчитываться по новым PTY columns.
5. Открыть Search Review на JS/Python-файле с длинными строками и несколькими match ranges. Text column должна занимать всю ширину справа от line numbers.
6. Проверить legacy config с `terminal.font_size = 12.0`: до ручной настройки он должен перейти к 10.0. Затем выставить 12.0 через Settings и убедиться, что после restart значение сохраняется.
7. Проверить monospace и UI family selectors и `−/+`; все открытые panes должны обновляться без restart.
8. Проверить Ctrl/Cmd `+`, `-`, `0`, включая фокус внутри composer.
9. Создать unread notification: должна отображаться theme-native bell и маленькая accent dot, без emoji.
10. Повторить existing SSH/local/history/search/viewer regression matrix после изменения font metrics.

## Известные ограничения

- Кандидат не прошёл `rustc`, rustfmt, Clippy или Rust tests в этой среде. Source/static validators не доказывают GPUI API/type correctness.
- Реальная latency не измерена. Исправлен конкретный O(total transcript) live-snapshot path, но нельзя честно заявить Warp-level 100k/100k-lines performance без Instruments trace на целевом Mac.
- UI snapshot сознательно содержит recent tail. Полный bounded transcript остаётся в projection, но on-demand paging/continuous virtualized browsing всех 100 000 строк в block timeline ещё не реализованы.
- Полная materialization завершённого очень большого блока всё ещё выполняется один раз при command completion. Она работает вне UI thread, но может создать memory spike; следующий слой должен передавать completed output в paged archive без промежуточного полного `Vec<StyledLine>`.
- `ui_font_size` задаёт inherited application typography, однако некоторые precision controls имеют собственные явные sizes. Для полного пропорционального масштабирования icon/control geometry потребуется отдельный UI-scale pass; текущие hotkeys гарантированно меняют terminal text и базовый UI text.
- Список font families является curated выбором. Произвольный ввод имени системного шрифта и проверка его наличия пока не добавлены.
- Search Review использует bounded 96-column presentation, а не pixel-perfect dynamic column calculation; главное исправление этой итерации — отсутствие flex-collapse.
- Future-incompat notices транзитивных `block 0.1.6` и `proc-macro-error2 2.0.1` не решались без отдельного GPUI/dependency-upgrade цикла.

## Что важно для следующей итерации

1. Первым действием прогнать полный `fmt/check/clippy/test` на macOS и устранить фактические diagnostics без `allow`-маскировки.
2. Снять Instruments traces до/после на одинаковых 1k/10k/100k fixtures: projection snapshot duration, GPUI render/layout, TerminalView parsing, text shaping, allocations и input-to-paint.
3. Добавить instrumented latency counters и automated benchmark gates, а не оценивать responsiveness только визуально.
4. Реализовать paged/virtualized BlockOutputStore: visible range requests, stable line IDs, selection across pages и archive-backed old rows.
5. Убрать полную completed-block materialization через передачу/замораживание transcript pages.
6. После измерений решить, оставлять ли live IPv4 terminal adapter включённым по умолчанию или сделать его настройкой; текущая итерация только убрала per-read allocation.
7. Выполнить отдельный UI-scale pass, если пользователь ожидает масштабирования не только текста, но и высоты tabs/buttons/icons.

## Артефакт

- ZIP: `nexus-terminal-iteration-44-result.zip`
- SHA-256: `49ca072e1fa8cb766c56d6678c82921d936bca4cb987f22e7ee5e31ae49e9274`
