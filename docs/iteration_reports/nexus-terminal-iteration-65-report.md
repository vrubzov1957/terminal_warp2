# nexus-terminal — iteration 65 report

## Статус

**PARTIAL**

Исходный срез: `nexus-terminal-iteration-64-result.zip` / `iteration-64-work`, дополненный target-macOS compiler diagnostics пользователя. Итерация не продвинута в `/workspace/projects/nexus-terminal/current`: packaging-host не содержит Rust toolchain и macOS GPUI/Metal runtime, поэтому обязательные `cargo fmt/check/clippy/test/build/run` здесь невозможно честно объявить пройденными.

## Что сделано

- Исправлены все четыре присланные ошибки `nexus-ui` в `TimelineScrollbarHandle`: методы `ScrollbarHandle` теперь используют `Point<Pixels>`, а максимум `Size<Pixels>` читается через `width/height`, а не несуществующие `x/y`.
- Повторно проверена архитектура iteration 64 на уровне API/семантики GPUI 0.2.2. Найдено, что предыдущая идея принудительно превращать `logical_scroll_top.item_ix == item_count` в последний реальный item была неверной: для `ListAlignment::Bottom` это штатное tail-pinned представление GPUI, и render-time нормализация боролась с владельцем scroll state.
- Удалена эта render-time нормализация. Если список уже находится на tail, Nexus сохраняет нативный GPUI sentinel и, следовательно, штатное follow-tail поведение. `scroll_to_reveal_item(last)` остаётся только для явного перехода к низу из старой позиции.
- Exact-bottom hit testing переведён со старого сохранённого `bounds_for_item` fallback на фактическую геометрию текущего кадра: каждый materialized virtual item через zero-paint `canvas` записывает свои реальные bounds во время GPUI prepaint. На следующем frame эти bounds очищаются, поэтому stale/offscreen geometry не накапливается.
- Это исправляет общий архитектурный корень ранее наблюдавшихся exact-bottom симптомов: `ListState::bounds_for_item` может быть недоступен на штатном bottom sentinel, но реальные отрисованные элементы всё равно имеют prepaint bounds, из которых теперь работают text/block hit testing и меню.
- Position scrollbar по-прежнему использует тот же `ListState`; адаптер лишь зажимает выдаваемый offset диапазоном `max_offset_for_scrollbar`, не вводя параллельную scroll-модель.
- Перепроверены предыдущие UX-контракты iteration 64: text selection отдельно от block selection, plain/Command/Shift/Command+Shift multi-select, сохранение selection при context action, только `Copy`/`Copy commands`, RAM-only block filters, accent funnel и отсутствие retained-line footer.
- Перепроверен предыдущий dead-code warning Private palette: `Palette::private_surface()` используется активной кнопкой Private в production path; `#[allow(dead_code)]` не добавлялся.
- Исторические validators 62/64 скорректированы только там, где они фиксировали опровергнутый внутренний механизм. Пользовательские поведенческие требования не ослаблены.
- Добавлен новый iteration-65 validator с контрактами compiler API, native tail sentinel, frame-local prepaint geometry, единственного `ListState`, сохранения iteration-64 UX и живого Private palette path.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → compiler repair `Point<Pixels>`/`Size<Pixels>`, удаление ошибочной sentinel normalization, frame-local prepaint bounds для exact-tail pointer interaction, regression test.
- `scripts/validate-iteration-62.py` → старый exact-tail source contract переведён с stale bounds cache на layout-proven prepaint bounds.
- `scripts/validate-iteration-64.py` → исправлены внутренние exact-tail contracts: native sentinel сохраняется, scrollbar проверяется с корректными типами, hit testing требует prepaint geometry; metadata contract допускает следующие candidate iterations.
- `scripts/validate-iteration-65.py` → новый dependency-free compiler/architecture regression contract.
- `scripts/check.sh` → iteration-65 validator включён в стандартный workflow.
- `docs/ITERATION_65_COMPILE_AND_EXACT_TAIL_PREPAINT_2026-08-07.md` → объяснение исправленной архитектуры и target-Mac acceptance matrix.
- `docs/ITERATION_64_TAIL_SELECTION_AND_BLOCK_ACTIONS_2026-08-07.md` → добавлена явная superseding note, чтобы ошибочная normalization не была восстановлена в будущей итерации.
- `.llm/project.json` → iteration/source/candidate/checks/limitations обновлены до 65.
- `.llm/decisions.md` → зафиксированы native-tail и prepaint-geometry invariants.
- `.llm/reports/nexus-terminal-iteration-65-report.md` → этот отчёт.
- `CHANGELOG.md` → запись `0.3.65`.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-65 validation/runtime note.
- `MANIFEST.sha256` → пересобран после финального состояния репозитория.

## Архитектурные решения, важные для следующих итераций

- `ListState` остаётся единственным владельцем timeline scroll state. `logical_scroll_top.item_ix == item_count` у bottom-aligned list нельзя автоматически трактовать как ошибку и переписывать во время render.
- Exact-tail interaction geometry является производным frame-local UI metadata. Она записывается из реального GPUI prepaint, не хранится между кадрами и не является вторым scroll model.
- Scrollbar adapter имеет только presentation responsibility: читать/писать тот же `ListState` и ограничивать отображаемый offset его измеренным максимумом.
- Нельзя снова возвращаться к `last_visible_bounds` как длительно живущему fallback: при финальном scroll delta, resize или новом output такая геометрия может быть stale.
- Text selection и block selection остаются разными state domains. Multi-block actions выполняются по выбранным `BlockId` в timeline order.
- Historical validators допустимо уточнять, если они случайно зафиксировали неверный framework workaround, но acceptance behavior должен сохраняться или усиливаться.
- Новые iteration-65 типы/методы не расширяют public API. Dead-code/visibility warnings не скрываются атрибутами.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | source/workspace static validation passed |
| `python3 scripts/validate-iteration-58.py` | passed | historical renderer contracts |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 after exact-tail mechanism correction |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 after exact-tail mechanism correction |
| `python3 scripts/validate-iteration-65.py` | passed | 10/10 |
| `python3 -m py_compile scripts/static-validate.py scripts/validate-iteration-{58,59,60,61,62,63,64,65}.py` | passed | Python validator syntax |
| `bash -n scripts/check.sh` | passed | shell syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | all dependency-free validators pass; workflow then stops exactly at `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | `cargo` / `rustfmt` unavailable on packaging host |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo` unavailable |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo` / `clippy-driver` unavailable; therefore no claim of warning-free native build is made |
| `cargo test --workspace --all-features` | not-run | `cargo` unavailable |
| `cargo build -p nexus-app --release` | not-run | `cargo` unavailable |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | `cargo` and macOS GPUI/Metal runtime unavailable |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` unavailable |
| final ZIP `unzip -t` + extracted `sha256sum -c MANIFEST.sha256` | passed | archive readable; 403/403 manifest-tracked files verified; forbidden build/cache dirs and `*.log` absent |

## Как собрать / запустить / проверить вручную

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Target-Mac acceptance:

1. Сначала убедиться, что исчезли все четыре присланные ошибки `TimelineScrollbarHandle`. Если появляется следующий compiler/clippy diagnostic, сохранить полный первый вывод.
2. Создать длинную историю и проскроллить строго до newest tail. Thumb position scrollbar должен остаться видимым.
3. Не сдвигая timeline вверх, drag-select текст в нескольких разных видимых блоках. Должен работать любой блок, а не только последний.
4. В той же exact-bottom позиции открыть three-dot menu у нескольких блоков. Меню не должно открываться и сразу закрываться. Повторить правой кнопкой.
5. Проверить plain click, Command-click, Shift-click и Command+Shift-click block selection. Text drag не должен включать whole-block highlight.
6. На multi-selection проверить `Copy` и `Copy commands` по iteration-64 контракту.
7. Проверить Private: активная кнопка имеет отдельную поверхность; private command отсутствует в Nexus DB history, Up/Down, Ctrl+R и shell history.
8. Проверить filter popup: состояние RAM-only сохраняется при закрытии, applied funnel остаётся accent/turquoise, retained-line footer отсутствует.
9. После выполнения команд выше отдельно проверить wheel/trackpad и scrollbar dragging, чтобы tail sentinel не был потерян после ручного выхода из tail и возврата вниз.

## Известные ограничения

- Packaging-host не может выполнить Rust compile/Clippy, поэтому возможный следующий diagnostic после исправленных четырёх ошибок может быть обнаружен только на target Mac.
- Из-за отсутствия `cargo clippy -D warnings` нельзя честно гарантировать отсутствие всех rustc/Clippy warnings. Статически проверено, что iteration-65 код не вводит dead-code suppression, новые helpers реально используются, а ранее предупреждавшие Private palette members остаются production-used.
- Prepaint geometry требует live GPUI acceptance: dependency-level API/architecture проверены, но event ordering и final pointer behavior должны быть подтверждены реальным macOS runtime.
- Remote Workspace Search в SSH остаётся сознательно выключенным до настоящего remote search service.

## Что важно для следующей итерации

- Прислать полный `cargo run`/`cargo check`/`cargo clippy` output после этой версии, включая warnings, даже если приложение уже запускается.
- Главный runtime gate теперь не «нормализовался ли sentinel», а три одновременных свойства в штатном tail-pinned состоянии: scrollbar thumb видим, prepaint hit testing работает для любого блока, three-dot menu стабилен.
- Если exact-bottom проблема останется, следующий диагностический шаг должен измерять materialized item indexes и записанные prepaint bounds на pointer event. Не добавлять третий heuristic scroll/hit-test слой.
- Не заменять `ListState` или variable-height virtualization без отдельного profiling evidence; текущая правка сохраняет существующую архитектуру и устраняет неправильное взаимодействие с framework sentinel.
