# Итерация 90 — владение жестом вкладки и нативным перемещением окна

## Наблюдение

После итерации 89 сама модель browser/Warp-style DnD уже работала: GPUI создавал drag preview с геометрией вкладки, исходная вкладка оставалась прозрачным placeholder, а соседние вкладки перестраивались вокруг позиции вставки. Живая проверка выявила отдельную проблему: тот же left-drag одновременно запускал перенос всего macOS-окна.

Проверка pinned GPUI 0.2.2 показала, что одного условного `WindowControlArea::Drag` недостаточно для macOS transparent titlebar. Поэтому исправление выполнено на границе владения жестом, без новой tab state machine и без изменения алгоритма reorder.

## Контракт итерации 90

- GPUI `on_drag` / `on_drag_move` / `on_drop` остаются единственными владельцами reorder вкладки.
- На macOS session tab ещё на `hover` заранее делает текущее `NSWindow` немобильным, то есть AppKit получает UI-owned состояние до начала `mouseDown`. Topbar capture повторяет запрет на левом press как защитный второй слой, не останавливая propagation и не отнимая исходный gesture у GPUI DnD.
- Две намеренно пустые области (`window-drag-area` и `workspace-tab-gap`) заранее возвращают native movability на `hover` и подтверждают её в `mouseDown`, поэтому новый жест в свободной области header по-прежнему переносит окно. Во время активного tab drag эти области не получают право заново запускать window drag.
- Любой left `mouseUp`, `mouseUp` вне strip и `drop` возвращают native movability. Обычный click вкладки и отменённый drag поэтому не оставляют окно в заблокированном состоянии.
- На немacOS платформах helper является no-op; существующие `WindowControlArea::Drag` остаются без изменений.
- `WindowOptions.is_movable` остаётся `true`: приложение не переводится в глобально немобильный режим.
- Workspace policy `unsafe_code = "forbid"` не ослабляется. Для macOS используются safe bindings `objc2`/`objc2-app-kit`, уже присутствовавшие в dependency graph; raw pointer/AppKit FFI не добавлялся.

## Почему не переписан DnD

Референс Warp подтверждает текущую presentation-модель итерации 89: при drag исходный слот освобождается визуально, соседние вкладки reflow, а floating preview следует за курсором. Поэтому итерация 90 меняет только ownership между tab gesture и native window move. Ручной polling кнопки мыши, параллельная state machine или fork GPUI не вводятся.

## Обязательная ручная проверка на macOS

1. Обычный click каждой вкладки — выбор без сдвига окна.
2. Перетащить первую вкладку в середину, среднюю в конец, последнюю в начало — двигается только вкладка/placeholder, окно остаётся на месте.
3. Во время drag провести курсор через пустую область header — уже начатый tab gesture не превращается в window drag.
4. Отпустить мышь над strip, над пустым header и вне strip — после завершения окно снова можно переносить.
5. Перетащить окно за левую пустую область и за `workspace-tab-gap` — перенос окна работает.
6. Click/drag по `+`, Settings, fullscreen, side panel и notification controls не должен инициировать перенос окна.
7. Проверить fullscreen enter/exit и последующее перемещение окна.
