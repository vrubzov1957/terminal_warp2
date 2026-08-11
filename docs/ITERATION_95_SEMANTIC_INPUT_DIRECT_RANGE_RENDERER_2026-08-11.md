# Nexus Terminal — iteration 95: direct semantic ranges in the native composer

**Дата:** 2026-08-11  
**Статус:** implementation candidate; native macOS acceptance required  
**Основание:** target-Mac лог iteration 94 и `NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md`.

## 1. Что показал target-Mac лог iteration 94

В пользовательском `it94run.md` composer визуально оставался однотонным. В самом логе не было строк `nexus::composer_semantics`, но это не доказывало отсутствие semantic pipeline: `NEXUS_AI_TRACE=1` в iteration 94 включал DEBUG только для AI/intent targets, а отдельный semantic target не добавлялся в `RUST_LOG`.

Это обнаружило отдельный observability defect: renderer нельзя было диагностировать по присланному trace. Iteration 95 вводит отдельный `NEXUS_SEMANTIC_TRACE=1` / `just run-semantic-trace`.

## 2. Реальная архитектурная проблема iterations 91–94

Доменный слой уже формировал `SemanticDecorationSnapshot` с UTF-8 byte ranges и semantic roles. Затем renderer bridge выбрасывал позиционную модель:

```text
SemanticDecorationSnapshot byte ranges
        ↓
range -> literal token string
        ↓
sort/dedup literals
        ↓
dynamic Bash Tree-sitter query
        ↓
reparse buffer and recover captures
        ↓
HighlightStyle
```

Таким образом renderer снова пытался угадать уже известные ranges. Два одинаковых literal в разных позициях переставали быть независимыми semantic spans. Любая проблема query/highlighter lifecycle приводила к отсутствию foreground ranges, после чего native Input естественно рисовал весь draft своим базовым `editor.foreground` — визуально серым/белым.

Iteration 93 диагностировала один lifecycle failure `set_highlighter`; iteration 94 добавила guarded rebuild. Это улучшало жизненный цикл **неправильного адаптера**, но не устраняло фундаментальную потерю byte-range semantics.

## 3. Warp-подобный принцип, который переносится в Nexus

Из Warp берётся только архитектурная идея, не AGPL implementation:

```text
editor snapshot
  -> semantic classification using completion/catalog knowledge
  -> generation-safe semantic byte ranges
  -> style ranges in the SAME editor renderer
```

Nexus сохраняет собственные правила:

- exact/prefix command -> green;
- definitively missing local command -> red;
- known subcommand -> turquoise;
- exact positively validated existing path -> pale green;
- ordinary argument/option/value -> neutral;
- loading/remote-unknown/dynamic -> neutral.

`InputState` остаётся единственным владельцем draft, caret, selection, IME, undo/redo, multiline и soft-wrap. Второго mirrored editor нет.

## 4. Узкий renderer seam для pinned gpui-component 0.5.1

Pinned `gpui-component 0.5.1` уже внутри `TextElement` строит text layout из `(Range<usize>, HighlightStyle)`, но не выставляет публичный API для произвольных host ranges. Iteration 95 добавляет минимальный source patch точной версии:

```text
InputState::set_custom_highlights(Vec<(Range<usize>, HighlightStyle)>)
```

Свойства seam:

- presentation-only;
- не меняет Rope/text;
- не меняет selection/caret;
- не меняет IME marked range;
- не пишет history/undo;
- не переключает syntax highlighter;
- `cx.notify()` вызывает только repaint;
- ranges clip-ятся к валидным UTF-8 boundaries;
- при реальном edit/IME edit старые ranges немедленно очищаются, пока Nexus не опубликует snapshot новой generation.

В `TextElement::highlight_lines()` custom ranges входят в тот же layout, что и настоящий editor text. Никакого overlay/mirror слоя нет.

## 5. Почему composer base language теперь `text`, а не Bash

ТЗ требует Warp-like **semantic** foreground, где обычные positional arguments, options и values остаются neutral. Generic Bash syntax foreground конкурировал бы с этим product contract.

Поэтому composer использует neutral `text` base. Semantic foreground наносится только на explicit ranges. Diagnostics/selection/caret/IME остаются native editor presentation layers.

Это также устраняет возможность того, что generic Bash capture перекрасит ordinary argument после semantic merge.

## 6. Build integration без постоянного fork в репозитории

Чтобы не тащить целый сторонний crate и не менять глобальный Cargo registry cache:

1. `scripts/prepare-gpui-component-semantic-patch.sh` находит exact cached `gpui-component-0.5.1`; если source ещё нет — выполняет реальный `cargo fetch --locked`.
2. Exact source копируется в `target/nexus-third-party/gpui-component-0.5.1`.
3. `scripts/patch-gpui-component-semantic-input.py` идемпотентно добавляет узкий seam.
4. `scripts/cargo-nexus.sh` передаёт local-only `[patch.crates-io]` через generated Cargo config.
5. Repository `Cargo.lock` не меняется: Cargo 1.97.1 использует target-local `resolver.lockfile-path`.

stdout prepare-script содержит только путь; patch diagnostics идут в stderr, поэтому generated `path` не может быть испорчен служебным сообщением.

## 7. Новый end-to-end trace

Запуск:

```bash
just run-semantic-trace
```

или:

```bash
NEXUS_SEMANTIC_TRACE=1 ./scripts/run-dev.sh
```

Для совместимости с прежним diagnostic workflow `NEXUS_AI_TRACE=1 ./scripts/run-dev.sh` также включает `nexus::composer_semantics=debug`, если пользователь не задал собственный `RUST_LOG`.

Ожидаемая цепочка target `nexus::composer_semantics`:

1. `composer input snapshot captured for semantic classification`
2. `command classification`
3. `semantic foreground classification`
4. path classification events, когда есть path candidates
5. `composer semantic render range`
6. `gpui input accepted custom semantic highlight ranges`
7. `gpui input semantic paint pass` — логируется даже при `custom_range_count=0`
8. `gpui input semantic paint range` — для каждого реально дошедшего до text layout диапазона

Sensitive/password/token-like drafts остаются redacted.

## 8. Как локализовать следующий дефект по одному trace

| Наблюдение | Где искать |
|---|---|
| `command classification` неверный / semantic spans отсутствуют | command catalog, shell segmentation, subcommand spec, generation snapshot |
| classification правильный, но нет `composer semantic render range` | semantic merge / stale generation / byte-boundary filtering |
| render ranges есть, но setter сообщает `range_count=0` | style mapping / range clipping |
| setter принимает ranges, paint pass показывает `custom_range_count=0` | InputState storage / visible range / patched layout integration |
| paint range есть с правильным `color`, но UI однотонный | `TextRun`/style precedence/theme paint; classifier больше не подозреваем |
| после edit остаются старые ranges | stale-range clear/republication invariant |

Этот trace специально проходит границу **domain -> setter -> actual paint**, которой не было в iteration 94.

## 9. Что удалено из production hot path

Semantic foreground больше не использует:

- dynamic semantic Bash language registration;
- literal Tree-sitter query generation;
- literal deduplication;
- `InputState::set_highlighter()` на каждую semantic generation;
- same-text `set_value()` как repaint trigger;
- synthetic `InputEvent::Change` guard для renderer rebuild.

Tree-sitter остаётся полезен в других intelligence/terminal слоях, но больше не является транспортом semantic foreground composer.

## 10. Acceptance на target Mac

Обязательные cases:

```text
github-backup                 exact alias -> green
git                           exact -> green
gi                            known prefix -> green
gitx                          definitive missing -> red
git status                    green + turquoise
echo hello                    green + neutral
cargo test                    green + turquoise
uv run summaries              green + turquoise + neutral
/path/that/exists             pale green when validation is definitive
/path/that/does/not/exist     neutral when ordinary argument
```

Дополнительно:

- `git status && cargo test` — оба command segments;
- identical literal in two positions with different roles;
- rapid typing/backspace/paste;
- Unicode/quoted path;
- selection, IME, undo/redo;
- ghost suggestion, Next Command, completion, Cactus tip;
- Classic Remote unknown command must remain neutral.

Native `fmt/check/clippy/test` and live GPUI visual acceptance remain обязательными gates перед продвижением `current`.
