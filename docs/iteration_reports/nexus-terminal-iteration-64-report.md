# nexus-terminal — iteration 64 report

## Статус

**PARTIAL**

Исходный срез: `nexus-terminal-iteration-63-result.zip` / сохранённый `iteration-63-work`, который пользователь проверил на target macOS. Итерация не продвинута в `/workspace/projects/nexus-terminal/current`, потому что packaging-host не содержит Rust toolchain и не может выполнить macOS GPUI/Metal runtime-проверку.

## Что сделано

- Найдена общая причина трёх exact-tail симптомов: GPUI `ListState` на самом нижнем краю может перейти в item-count sentinel, после чего live bounds видимых элементов временно недоступны. Это одновременно ломало hit-testing текста/блоков, делало three-dot menu нестабильным и уводило thumb position scrollbar за корректную геометрию.
- Exact-tail sentinel нормализуется на последний реальный item через `scroll_to_reveal_item(item_count - 1)`. Кэш последних layout-подтверждённых видимых bounds больше не очищается на sentinel frame и используется как ограниченный fallback для pointer hit-testing.
- Позиционный scrollbar остаётся привязан к тому же `ListState`, но получает адаптер `ScrollbarHandle`, который ограничивает только отображаемый pixel offset измеренным `max_offset_for_scrollbar`; отдельная scroll-модель не вводится.
- Text selection отделён от block selection. Drag выделяет только текст. Обычный click выделяет один блок; Command-click переключает отдельные блоки; Shift-click выбирает диапазон; Command+Shift добавляет диапазон.
- Right-click и three-dot на уже выбранном блоке сохраняют multi-selection. Three-dot mouse-down изолирован от родительского timeline handler, чтобы открытие меню не участвовало в dismiss-гонке.
- Контекстное копирование упрощено до `Copy` и `Copy commands`. `Copy` сначала использует явное text selection, иначе копирует command+output выбранного блока/блоков. `Copy commands` копирует только команды выбранного набора.
- Удаление блока и очистка visual history также очищают связанные transient block-selection состояния.
- Filter popover уменьшен до 296 px / 18 px controls / 9 px input text. Активный валидный фильтр определяется непосредственно RAM query/matcher state и держит funnel accent-filled даже при закрытом popover.
- Удалена жёлтая строка о количестве retained output lines, связанных с block filter.
- Обновлены исторические dependency-free contracts 60/63 так, чтобы они принимали более новый совместимый ListState adapter/компактную геометрию, и добавлен validator iteration 64.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → exact-tail ListState repair, стабильный scrollbar/hit-testing, отдельная block selection state machine, multi-select, simplified copy menu, three-dot isolation, filter polish.
- `scripts/validate-iteration-60.py` → исторический контракт scrollbar допускает совместимый ListState-backed adapter без ослабления требования единственного scroll source of truth.
- `scripts/validate-iteration-63.py` → исторический compact-filter контракт допускает дальнейшее уменьшение размеров и следующую candidate iteration.
- `scripts/validate-iteration-64.py` → новые source contracts exact-tail, selection/copy и filter UX.
- `scripts/check.sh` → iteration-64 validator включён в стандартный workflow.
- `docs/ITERATION_64_TAIL_SELECTION_AND_BLOCK_ACTIONS_2026-08-07.md` → архитектурное описание и target-Mac acceptance matrix.
- `.llm/project.json` → iteration/source/candidate path/checks/limitations обновлены до 64.
- `.llm/decisions.md` → зафиксированы exact-tail и selection/copy invariants.
- `.llm/reports/nexus-terminal-iteration-64-report.md` → отчёт текущей итерации.
- `CHANGELOG.md` → запись 0.3.64.
- `BUILD_AND_VALIDATION_NOTE.md` → validation/runtime note iteration 64.
- `MANIFEST.sha256` → пересобран после финального состояния репозитория.

## Архитектурные решения, важные для следующих итераций

- `ListState` остаётся единственным авторитетным timeline scroll state. Exact-tail workaround не может превращаться в параллельный offset/state machine.
- Item-count sentinel считается transient representation GPUI. Приложение должно взаимодействовать с реальным tail item, а cached bounds используются только как bounded transition fallback.
- Text selection и block selection являются разными UX/state domains. Нельзя снова выводить whole-block tint из диапазона выделенного текста.
- Multi-block actions работают по timeline-ordered transient `BlockId` set. Right-click/three-dot на выбранном блоке не сбрасывает set.
- Copy UX имеет один precedence contract: явное text selection для `Copy`, иначе выбранные blocks; `Copy commands` всегда commands-only.
- Block filter state остаётся RAM-only per `BlockId`; открытость popover и применённость filter не смешиваются.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 400 source files; workspace manifest contract passed |
| `python3 scripts/validate-iteration-58.py` | passed | historical renderer contracts |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 |
| `python3 -m py_compile scripts/validate-iteration-60.py scripts/validate-iteration-63.py scripts/validate-iteration-64.py scripts/static-validate.py` | passed | modified Python validators parse successfully |
| `bash -n scripts/check.sh` | passed | shell syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `bash scripts/check.sh` | failed | all dependency-free validators passed; workflow then stops at `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | `cargo` / `rustfmt` unavailable on packaging host |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo` unavailable |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo` unavailable |
| `cargo test --workspace --all-features` | not-run | `cargo` unavailable |
| `cargo build -p nexus-app --release` | not-run | `cargo` unavailable |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | `cargo` and macOS GPUI/Metal runtime unavailable |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` unavailable on packaging host |
| final ZIP `unzip -t` + extracted `sha256sum -c MANIFEST.sha256` | passed | archive readable; 400/400 manifest-tracked files verified; forbidden build/cache dirs and `*.log` absent |

## Как собрать / запустить / проверить вручную

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Target-Mac ручная матрица:

1. Создать достаточно блоков и проскроллить строго до самого нового блока. Scrollbar thumb должен остаться видимым.
2. Не сдвигаясь вверх, drag-select текст в нескольких старых/новых блоках. Выделение должно работать во всех.
3. На exact bottom открыть three-dot menu и right-click menu у нескольких блоков. Меню не должно самозакрываться.
4. Обычный click по блоку должен подсветить блок. Drag text selection должен подсвечивать только символы, не весь block surface.
5. Command-click выбрать несколько отдельных блоков; Shift-click диапазон; Command+Shift добавить диапазон. Right-click на одном из выбранных должен сохранить selection set.
6. `Copy` при text selection копирует только выделенный текст. Без text selection копирует команды+output выбранных блоков. `Copy commands` копирует только команды.
7. Filter popup должен полностью помещаться по высоте, без нижнего clipping.
8. После non-empty valid filter закрыть popup: funnel остаётся theme-accent/turquoise. Reopen возвращает query.
9. Убедиться, что жёлтая retained/filter строка больше не появляется.

## Известные ограничения

- Нативная Rust-компиляция этой candidate не была выполнена на packaging host; следующие compiler diagnostics, если они скрывались за уже исправленными участками, может показать только target environment.
- Exact-tail GPUI behavior требует реального wheel/trackpad/scrollbar-drag теста на macOS.
- Clipboard, Command/Shift modifiers и pointer propagation требуют live GPUI acceptance.
- Remote Workspace Search в SSH по-прежнему сознательно отключён до появления настоящего remote search service.

## Что важно для следующей итерации

- Прислать полный первый compiler/runtime diagnostic, если native gates найдут проблему, без выборочного фрагмента.
- В первую очередь подтвердить exact-tail invariant: одновременно scrollbar visible + text hit-testing + stable three-dot menu.
- Если exact-tail sentinel всё ещё воспроизводится, логировать `logical_scroll_top`, `item_count`, `max_offset_for_scrollbar`, `scroll_px_offset_for_scrollbar`, `last_materialized` и `last_visible` в момент pointer event; не добавлять ещё один heuristic hit-test layer без этих данных.
- Не объединять обратно text selection и block selection ради визуального упрощения.
