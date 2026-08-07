# nexus-terminal — iteration 62 report

## Статус

**PARTIAL**

Кандидат доработан по наблюдениям из target-macOS теста iteration 61 и прошёл все доступные dependency-free проверки. Нативные Rust/GPUI проверки на packaging host не запускались: `cargo`, `rustc`, `rustfmt` и `zsh` отсутствуют, host Linux. Поэтому `/workspace/projects/nexus-terminal/current` намеренно не обновлён.

## Источник итерации и материалы

- Основной срез: `nexus-terminal-iteration-61-result.zip`. Это именно сборка, которую пользователь тестировал перед этой итерацией.
- `current-61-1.png`: визуальный baseline команды в нижнем composer до Enter.
- `current-61-2.png`: визуальный baseline той же команды сразу после перехода в running block.
- `warp-61-filter.png`: референс funnel/filter interaction внутри блока.
- Текст текущего сообщения: target warning по `PRIVATE_SURFACE_HEX/private_surface` и runtime-наблюдения по Private mode, focus, exact-tail selection и filter UX.

Материалы не смешивались с более старыми архивами как с source of truth.

## Что сделано

### Private mode

- Privacy теперь фиксируется на semantic block **в момент submission**, через `BlockFlags::private_submission`, а не определяется позднее текущим состоянием UI-toggle.
- Private block остаётся видимым в текущем transcript, но полностью пропускается при `HistoryService::record` и `HistoryService::complete`.
- Private blocks исключены из session-local Up/Down history и из fallback history suggestions.
- Private rerun также идёт через private submission path, если Private включён в момент rerun.
- PTY transport для private submission получает один ведущий пробел, при этом `BlockRecord.command` остаётся исходным. Bundled Zsh использует `HIST_IGNORE_SPACE`; bundled Bash и Enhanced Remote Bash обеспечивают `HISTCONTROL=...ignorespace`.
- Активная кнопка `Private` теперь использует существующий `Palette::private_surface()`. Это одновременно визуализирует включённый режим и устраняет присланный dead-code warning для private palette.

### Focus ownership

- Обычный click/drag по terminal timeline больше не должен оставлять composer без keyboard focus.
- После завершения обычного timeline interaction фокус возвращается в NativePrompt composer.
- Фокус не перехватывается обратно, когда текстовый ввод явно принадлежит picker overlay, block-filter field, mini-app panel или foreground terminal process.
- Programmatic focus restoration больше не очищает terminal transcript selection.
- `Cmd/Ctrl+C` при существующем timeline selection копирует terminal selection даже при сохранённом composer focus; без terminal selection copy остаётся у InputState.

### Exact-bottom text selection

- Найден проблемный архитектурный участок: GPUI `ListState` в точной нижней позиции может представлять logical top индексом `item_count`, а в отдельном event frame `bounds_for_item` для видимых tail-items временно не даёт пригодного hit-test результата.
- `TimelineViewportPipeline` теперь сохраняет bounded список bounds, которые были доказанно видимы предыдущим layout pass.
- Hit testing использует текущий requested/materialized range, затем ограниченный logical-tail fallback и только затем layout-proven visible bounds.
- Bounds очищаются/обрезаются вместе с virtual cache, поэтому отдельный неограниченный geometry cache не появился.
- Добавлен Rust regression test для exact-tail layout-proven bounds и сохранён предыдущий logical-tail range test.

### Warp-like composer → running transition

По двум supplied screenshots видно одновременно две геометрические причины скачка: draft начинался заметно правее `$ command`, а после Enter running command опускался примерно на величину отсутствующего card-margin.

- Убран лишний горизонтальный padding с composer editor surface и Input.
- Prompt column уменьшен до отдельного `COMPOSER_PROMPT_COLUMN_WIDTH = 16 px`, чтобы typed text приблизился к левому inset running block.
- Для virtual Warp running block введён `WARP_RUNNING_FOOTER_RESERVE = 32 px`. Он компенсирует отсутствующий в virtual path legacy `mt_3` и удерживает нижне-привязанный active command ближе к baseline composer.
- Добавлен Rust geometry contract test.

### Block output filter

- Существующая per-block search state не дублировалась новым subsystem. Она превращена в реальный **display filter**.
- В header блока добавлена funnel-кнопка и в virtualized path, и в legacy fallback.
- Popup абсолютный, не увеличивает высоту block/list item.
- По мере ввода query выбранный block показывает только output lines, содержащие query.
- Matching case-insensitive по умолчанию; `Aa` переключает case-sensitive режим.
- Popup показывает `matches/source-lines`, имеет clear action и после case-toggle возвращает focus в filter input.
- Filtering применяется на boundary отображаемого virtual block output, поэтому virtual chunks, selection, copy и rich rendering работают с теми же отфильтрованными строками.
- Legacy hit-test также учитывает фильтр, чтобы selection offsets не расходились с видимыми строками.
- Wheel event popup-а останавливается внутри него, сохраняя modal-scroll isolation из iteration 61.
- Добавлен Rust test базовой filter semantics.

## Изменённые / новые файлы

- `.llm/project.json` → iteration 62, source slice, команды проверок и ограничения.
- `.llm/decisions.md` → зафиксированы архитектурные решения privacy/focus/tail/filter/geometry.
- `BUILD_AND_VALIDATION_NOTE.md` → native acceptance и packaging limitations iteration 62.
- `CHANGELOG.md` → release note `0.3.62`.
- `crates/nexus-domain/src/block.rs` → durable submission-time private flag.
- `crates/nexus-session/src/session.rs` → privacy policy передаётся в projection вместе с существующим PTY history-suppression transport.
- `crates/nexus-terminal/src/projection.rs` → private flag прикрепляется к semantic block в момент submit; regression test.
- `crates/nexus-ui/src/pane.rs` → history exclusion, Private button state, focus ownership, exact-tail hit testing, Warp transition geometry, funnel/filter model/UI, regression tests.
- `docs/ITERATION_62_PRIVATE_FOCUS_SELECTION_WARP_FILTER_2026-08-07.md` → архитектура и manual acceptance matrix.
- `scripts/check.sh` → iteration-62 validator включён в стандартный workflow.
- `scripts/validate-iteration-61.py` → historical validator больше не требует, чтобы project metadata навсегда оставались на iteration 61.
- `scripts/validate-iteration-62.py` → dependency-free contracts текущей итерации.
- `MANIFEST.sha256` → пересобран для полного candidate repository.

## Архитектурные решения, важные для следующих итераций

1. **Private является свойством конкретного submission/block.** Не использовать текущее состояние toggle при поздней persistence reconciliation.
2. **Semantic command и PTY payload разделены.** Leading space для shell-history suppression существует только в transport bytes и не загрязняет block text, rerun или UI.
3. **NativePrompt остаётся default keyboard owner.** Terminal text selection является отдельным interaction state и не требует permanent blur composer-а.
4. **Exact-tail GPUI geometry считается особым состоянием.** `item_count` sentinel нельзя интерпретировать как отсутствие видимых items; layout-proven bounds допустимы как bounded fallback.
5. **Block filter не создаёт второй transcript.** Он трансформирует displayed retained output до virtual chunking, поэтому selection/copy/render используют одну и ту же видимую модель.
6. **Filter popup является overlay geometry.** Его открытие не должно менять block height или сбрасывать scroll position.
7. **Warp running baseline связан с composer geometry.** При дальнейших изменениях composer padding/prompt column нужно проверять running footer reserve тем же visual acceptance test.

## Проверки

| Команда / проверка | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | `396 files`, workspace manifest contract passed |
| `python3 scripts/validate-iteration-58.py` | passed | все contracts passed |
| `python3 scripts/validate-iteration-59.py` | passed | `12/12` |
| `python3 scripts/validate-iteration-60.py` | passed | `12/12` |
| `python3 scripts/validate-iteration-61.py` | passed | `10/10` |
| `python3 scripts/validate-iteration-62.py` | passed | `11/11` |
| `python3 -m py_compile scripts/*.py` | passed | выполнено до финальной очистки generated `__pycache__`; cache удалён из candidate |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax accepted |
| `sha256sum -c MANIFEST.sha256` | passed | все `395` manifest entries verified |
| `unzip -t /mnt/data/nexus-terminal-iteration-62-result.zip` | passed | compressed archive verified without errors |
| extracted ZIP → `sha256sum -c MANIFEST.sha256` | passed | `395/395` manifest entries verified after round-trip packaging; `396` repository files extracted |
| result ZIP forbidden-path scan | passed | нет `target/build/dist/node_modules/.git/__pycache__`, `*.pyc`, `*.log` |
| `./scripts/check.sh` | failed | dependency-free checks дошли до iteration 62 и passed; затем `cargo: command not found`, exit `127` |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют на packaging host |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo` отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | `cargo` отсутствует |
| `cargo build -p nexus-app --release` | not-run | `cargo` отсутствует |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | `cargo` отсутствует; live GPUI/AppKit unavailable on Linux host |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует |
| target-macOS manual UX matrix | not-run | требуется реальный GPUI/AppKit/PTY/SSH runtime |

## Как собрать / запустить / проверить вручную

Из корня репозитория на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Дополнительно:

```bash
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-62.py
sha256sum -c MANIFEST.sha256
```

Manual acceptance:

1. **Private/Nexus DB:** включить Private, выполнить уникальную команду, выключить Private. Команда видна как block, но не появляется по Up/Down и Ctrl+R, в том числе после выполнения следующих обычных команд.
2. **Private/shell history:** закрыть/reopen shell session и проверить shell history. Private command отсутствует. В block text не должно быть искусственного первого пробела.
3. **Private visual state:** при включении кнопка `Private on` получает отдельную более тёмную private surface; warning про unused `PRIVATE_SURFACE_HEX/private_surface` должен исчезнуть под `cargo check/clippy`.
4. **Focus:** click по header/output/пустому месту block, затем сразу печатать. Текст должен идти в composer без дополнительного click. Drag selection должна оставаться выделенной после mouse-up и копироваться `Cmd+C`.
5. **Exact tail:** докрутить timeline строго до нижнего упора. Попробовать выделить текст в верхнем, среднем и последнем видимом block. Затем сдвинуть scroll вверх на несколько пикселей и сравнить поведение.
6. **Warp transition:** набрать одно-line command, сделать screenshot до Enter и сразу после Enter. Левый inset и baseline `$ command` не должны заметно прыгать.
7. **Filter:** вывести много строк, нажать funnel, набрать substring. В выбранном block остаются только совпавшие output lines. Проверить `Aa`, clear, zero matches, live-running output, selection/copy filtered lines.
8. **Filter scroll isolation:** wheel/trackpad над popup не двигает основной block timeline.
9. **Regression iteration 61:** Ctrl+R, Ctrl+T, Cmd+Shift+F, mini-app, block menu, Search Review и Git Review по-прежнему не прокручивают background timeline одновременно со своей surface.

## Известные ограничения

- Нативная компиляция iteration 62 на этом host не доказана. После исправленного ранее `ScrollbarHandle` import следующую возможную Rust diagnostic можно увидеть только на target environment.
- Leading-space suppression гарантирован Nexus-managed Zsh/Bash integrations и Enhanced Remote Bash. Classic Remote shell без Nexus integration следует собственной history policy, поэтому приложение не может навязать remote shell option без изменения remote environment.
- Filter сейчас реализует literal substring matching и `Aa` case sensitivity. Regex mode из Warp reference сознательно не добавлялся, чтобы не расширять scope и execution semantics без отдельного требования.
- Visual alignment constants подобраны под supplied screenshots и существующую geometry model. Финальная пиксельная оценка требует target-Mac screenshot после сборки.
- Candidate не promoted в `/workspace/projects/nexus-terminal/current` до native gates.

## Что важно для следующей итерации

- Сначала прислать полный вывод `cargo check/clippy/test` либо следующую compiler diagnostic, если она появится.
- Отдельно сообщить результат четырёх runtime probes: Private history, exact-bottom selection, focus after block click, funnel filtering.
- Для visual transition лучше прислать такую же пару before/after screenshots после iteration 62. Тогда geometry можно докрутить по фактическому новому baseline, а не на глаз относительно iteration 61.
- Если нужен Warp-подобный `.*` regex mode в filter popup, его стоит делать отдельным typed filter option с invalid-regex state, а не смешивать с shell parsing.
