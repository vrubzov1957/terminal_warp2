# Iteration 118 — Authoritative Terminal Surface, Rich frame coherence and deterministic fallback fonts

**Дата:** 2026-08-14  
**Статус реализации в packaging environment:** PARTIAL до target-macOS native/performance acceptance.

## Почему понадобился архитектурный разворот

Iteration 117 не устранила смешанные кадры Rich, повышенную CPU-нагрузку и отличие terminal glyph artwork. Причина — active output существовал одновременно как полноценная terminal grid и как отдельная ordered transcript/projection presentation. Таймеры 2 ms/17 ms могли лишь угадывать границу logical redraw.

Iteration 118 меняет владение: PTY-модель одна, semantic projection больше не является live framebuffer, а UI на каждом кадре читает одну ревизию текущей terminal surface. Это соответствует принятому product invariant `one source of terminal truth` и reference pattern Warp: producer мутирует model, renderer получает coalescible wakeup и красит latest consistent state.

## Новый data flow

```text
PTY read
  -> raw DEC2026 framer
  -> TerminalSurfaceHandle::advance() / one alacritty Term
       -> bounded terminal-generated PTY replies
       -> model revision + damage
  -> semantic ProjectionEngine observer
       -> lifecycle / markers / cwd / catalog / diagnostics only

TerminalFrameGate (capacity-1 latest-wins, <=60 Hz)
  -> PaneView snapshots one terminal revision
  -> direct terminal scene / selection overlays

Block completion
  -> freeze active terminal range once
  -> immutable BlockRecord.output / history
```

## Реализованные инварианты

- один `Term<SurfaceEvents>` на session surface;
- второй hidden `TerminalView` не создаётся;
- active ordinary output не накапливается в `ProjectionSnapshot.output`;
- active block имеет terminal anchor и explicit retention/truncation metadata;
- trusted OSC 133 `C` reanchors на точную строку начала output;
- capacity-1 wakeup объединяет burst updates, отдельный gate ограничивает ordinary presentation примерно 60 Hz;
- DEC2026 не публикует промежуточный synchronized content;
- 2 ms quiet-window и string-width shrink quarantine удалены;
- completion материализует terminal range один раз и возвращает его в immutable history;
- один UI frame несёт `paint_revision`, с telemetry расхождения model revision во время snapshot preparation;
- fallback artwork не владеет terminal cell width.

## Fallback font pack

В качестве минимального Warp-подобного набора используются только:

- `HackNerdFont-Regular.ttf`
- `HackNerdFont-Bold.ttf`
- `HackNerdFont-Italic.ttf`
- `HackNerdFont-BoldItalic.ttf`
- `NotoColorEmoji-Regular.ttf`
- `NotoSansSymbols2-Regular.ttf`

`HackNerdFontMono-*` и `HackNerdFontPropo-*` сознательно не используются. Они дают отдельные family/spacing semantics и не нужны для принятой fallback responsibility. Base terminal font остаётся обычным bundled Hack 3.003.

Runtime регистрирует fallback face только если payload похож на настоящий SFNT. Zero-byte slots нужны исключительно как контракт путей для package assembly; до подстановки реальных файлов startup логирует degraded fallback, а не ложный success.

Policy:

- сначала пробуется выбранная base terminal family;
- VS15 требует text/symbol presentation;
- VS16, ZWJ/keycap и Warp emoji ranges, включая U+23E9..U+23F3, направляются в Noto Color Emoji;
- Braille и technical-symbol range — Noto Sans Symbols 2;
- Nerd private-use ranges — Hack Nerd Font;
- позиция следующей terminal cell всегда вычисляется из model-owned width, а не glyph advance.

## CPU / rendering boundary

Дублированное live transcript work удалено из hot path. Добавлена `TerminalPaintBatch` boundary и telemetry glyph groups/instances. Но pinned GPUI 0.2.2 public `Window` path в этой среде нельзя доказанно заменить bulk call: собственный Metal backend не добавлялся без Instruments proof. Поэтому target Mac должен показать, является ли `paint_glyph`/`paint_emoji` dominant stack после устранения dual model. Это осознанный release gate, а не скрытая декларация об уже достигнутом Warp CPU.

## Resize/reflow

Physical row anchors Alacritty могут меняться при reflow. До появления стабильного logical-anchor mapping iteration 118 выбирает fail-safe: после geometry epoch change активный frame помечает потерянный prefix как truncated и не захватывает pre-command history как output. Это сохраняет ownership correctness, но не является финальной reflow UX.

## Диагностика

Iteration 118 telemetry различает producer/model/wakeup/paint:

- PTY reads/bytes/batches;
- terminal/semantic parse calls;
- DEC2026 start/release/timeout/cap;
- terminal wakeup requested/emitted/coalesced/reasons;
- requested/model/paint revision;
- revision change during preparation;
- output damage rows;
- `active_live_transcript_materializations=0`;
- `running_output_projection_deltas=0`;
- `hidden_terminal_mirror_bytes=0`;
- glyph instances/groups and direct paint timing.

## Target-Mac acceptance

На target macOS обязательно выполнить native fmt/check/clippy/tests/release, затем отдельно diagnostic fixture и TRACE-off matched benchmark Nexus/Warp. Требуемые продуктовые gates остаются из research document: отсутствие Nexus-specific mixed-row frames, устойчивый Braille spinner, fallback family parity, отсутствие byte/reply loss, PTY-to-frame p95 <=33 ms, input-to-paint p95 <=16.7 ms и sustained Rich CPU <=1.3x Warp.
