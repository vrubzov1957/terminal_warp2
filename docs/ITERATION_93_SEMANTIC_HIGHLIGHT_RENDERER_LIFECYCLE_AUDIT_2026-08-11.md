# Iteration 93 — semantic input highlighting renderer lifecycle audit

**Дата:** 2026-08-11  
**Статус:** renderer blocker confirmed; production runtime fix intentionally not claimed

## 1. Что проверялось

Проверен полный путь composer: `InputState` buffer → shell segmentation → command/catalog semantics → path validation → `SemanticDecorationSnapshot` → GPUI renderer. Отдельно сверены последние итерации 88–92 и требования `NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md`.

Доменный resolver из iteration 91–92 уже различает exact/prefix/missing command, alias/function/builtin/PATH executable, известный subcommand и positively validated path. Регрессия `github-backup` покрыта как `KnownAlias → CommandExact`. Основной дефект iteration 93 находится после этой классификации, в renderer bridge.

## 2. Доказанная последовательность сбоя

В pinned `gpui-component 0.5.1` обычное изменение текста сначала обновляет существующий code-editor highlighter, после чего Nexus получает `InputEvent::Change` и пересчитывает semantic snapshot. Текущий `refresh_semantic_shell_highlighter` регистрирует новый dynamic language config и вызывает `InputState::set_highlighter`.

У `gpui-component 0.5.1` этот вызов сбрасывает внутренний live highlighter, но не ставит render-time pending rebuild flag. Поэтому тот же кадр может отрисоваться без syntax highlighter и уйти в базовый `editor.foreground`. Следующий semantic edit снова повторяет сброс. Это объясняет live-симптом «почти весь текст белый» даже при правильной semantic truth.

Отдельный audit helper `scripts/audit-gpui-component-highlighter-lifecycle.py` позволяет воспроизвести проверку на локальном source `gpui-component 0.5.1`.

## 3. Почему iteration 91–92 не надо чинить в classifier

- alias/function/builtin/PATH catalog уже является общим источником command truth;
- unknown/loading/remote-unresolved состояния fail-neutral;
- path truth generation-bound;
- `PlainText` не должен получать semantic foreground;
- ghost/Next Command/completion/Cactus не являются input parser source;
- `InputState` остаётся единственным владельцем draft, cursor, selection, IME, undo и wrapping.

Изменять эти правила, чтобы маскировать renderer lifecycle bug, означало бы портить корректный domain layer.

## 4. Отброшенные обходные пути

Не допускаются:

- `set_value`/`insert("")`/`replace` ради repaint — они затрагивают text/editor lifecycle и могут ломать selection, history, IME или LSP state;
- mirrored/overlay editor — создаёт второго владельца layout/text;
- возврат stock Bash foreground поверх semantic captures — снова создаёт capture competition;
- ещё один exact-literal query workaround — не решает occurrence-specific semantic ranges;
- process probes (`which`, `type`, `command -v`) на keypress;
- broad GPUI/git migration без отдельной compile/runtime матрицы.

Иными словами: **не мутировать draft** и **не расширять dynamic Tree-sitter literal query** ради визуального эффекта.

## 5. Правильный production fix

Следующий production-патч должен быть узким backport renderer seam в exact pinned line, а не архитектурной заменой editor:

1. Vendor exact `gpui-component 0.5.1` source с сохранением лицензии и lock discipline.
2. Backport presentation-only `TextDecoration` / `TextDecorationCollection` подхода из upstream в совместимой с GPUI 0.2.2 форме.
3. Принимать foreground spans как **UTF-8 byte ranges** рядом с layout state `InputState`; style update вызывает repaint, но не меняет Rope/text/selection/history/IME.
4. Nexus передаёт существующий `SemanticDecorationSnapshot` напрямую в эту collection.
5. Semantic foreground имеет precedence только на собственном range; базовый Bash Tree-sitter остаётся syntax layer, а не dynamic semantic transport.
6. Удалить per-edit `register_semantic_shell_language` / `set_highlighter` churn после перехода всех command/subcommand/path semantic ranges.
7. Сохранять generation + exact source-text stale rejection перед установкой decorations.

Такой seam совпадает с архитектурным ТЗ: один настоящий `InputState`, произвольные semantic ranges, никакой реконструкции editor ради цвета.

## 6. Acceptance matrix после backport

Обязательные live-кейсы:

- `github-backup` — alias exact, стабильно green на всех repaint;
- последовательное `u` → `uv` → `uvx`/definitive miss — prefix/exact/missing без белого промежуточного кадра;
- `uv run --modes` — command green, `run` turquoise, option neutral;
- `echo echo` — только первый command token получает command semantic role;
- pipelines, `&&`, `||`, wrappers и env assignments — каждый command segment классифицируется независимо;
- existing local path — pale green только после current-generation positive validation; missing ordinary path — neutral; direct executable path — command semantic;
- quoted path, escaped spaces, Unicode и multiline input — ranges попадают точно в UTF-8 boundaries;
- rapid typing/backspace/paste/completion/Ctrl+R/ghost acceptance — stale result не красит новый draft;
- selection, double-click, IME composition, undo/redo, soft wrap и internal scroll не меняются из-за style updates;
- catalog refresh на уже введённом `github-backup` меняет только foreground и не меняет editor generation/draft/cursor.

## 7. Почему эта итерация PARTIAL

В предоставленном архиве нет source fork `gpui-component 0.5.1`, а упаковочная среда не содержит `cargo`, `rustc`, `rustfmt` и `clippy-driver`. Без точного dependency source и нативной compile матрицы безопасно встраивать renderer seam нельзя. Runtime-исправление намеренно не подменено непроверяемым workaround.
