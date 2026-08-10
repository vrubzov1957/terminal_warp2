# Nexus Terminal — отчёт по итерации 89

## Статус: PARTIAL

Итерация 89 основана на живой проверке UI, референсном видео Warp и `it88test.md`. На целевом Mac итерация 88 уже прошла полный `cargo check`; `cargo test` собрал весь workspace и дошёл до выполнения тестов, где упали только два regression-теста `nexus-local-intent`; Clippy дошёл до `nexus-mcp` и остановился на семи diagnostics. В этой итерации исправлены все перечисленные проблемы и заново спроектирован UX drag-and-drop вкладок. Нативно подтвердить результат на упаковочной Linux-машине нельзя из-за отсутствия Rust toolchain/macOS runtime, поэтому статус остаётся PARTIAL.

## 1. Вкладки: browser/Warp-style drag-and-drop

Проблема итерации 88 была не в самом факте использования GPUI DnD, а в неправильном представлении drag view. Реальная вкладка имела высоту 42 px и динамическую ширину 44–244 px, а preview был отдельной карточкой `188×34`. GPUI сохраняет смещение курсора относительно исходного hitbox, поэтому несовпадающий preview закономерно «прыгал» и выглядел оторванным от strip.

В итерации 89:

- drag preview получает фактическую ширину исходной вкладки и высоту 42 px;
- отдельная rounded/accent карточка удалена;
- source tab во время drag становится прозрачным placeholder того же размера;
- placeholder переставляется внутри flex-строки, поэтому соседние вкладки освобождают старое место и формируют место вставки в новой позиции;
- лишняя `drag_over`-заливка удалена;
- движение немного левее/правее terminal strip приводит к ожидаемой вставке в первый/последний слот;
- пока идёт tab drag, пустые titlebar-зоны временно не являются `WindowControlArea::Drag`, чтобы окно не могло перехватить жест;
- состояние очищается на drop и на отпускание мыши вне tab bar;
- управление жестом остаётся за GPUI `on_drag/on_drag_move/on_drop`; `pressed_button` polling не возвращён.

## 2. Clippy: `nexus-mcp`

Исправлены все семь diagnostics из `it88test.md`:

- `doc_markdown` для `SQLite`;
- четыре `needless_pass_by_value` (`handle`, `tool`, `context_rpc_error`, `rpc_error`);
- `manual_let_else` для `UnixStream::try_clone`;
- `single_match_else` в `load_or_create_token`.

Lint policy workspace не ослаблялась и blanket `allow` не добавлялись.

## 3. `nexus-local-intent`: неполный SSH/traceroute больше не проваливается в нерелевантные команды

Target-тесты выявили, что `подключись по ssh` и `трассировка до` могли оставить обязательную сущность пустой, после чего retrieval выбирал unrelated recipes без anchors. Добавлен fail-closed guard: если explicit intent узнаваем, но обязательный entity отсутствует, neighborhood fallback прекращается. Когда `other` остаётся top-1, ведущий non-other action может использоваться только как достаточно отделённый **сигнал отказа**, а не как разрешение на генерацию команды.

Это сохраняет precision-first поведение: система скорее вернёт no-local-match, чем предложит `du`, `ps` или другую несвязанную команду для неполного SSH/traceroute запроса.

## 4. Исторические валидаторы и отчёты

- Валидаторы итераций 85/86 сделаны forward-compatible с новым presentation-only `TabDragState`: запрещённым по-прежнему остаётся старый raw `pressed_button` drag workaround, а не любое состояние UI.
- Отчёты `nexus-terminal-iteration-87-report.md` и `nexus-terminal-iteration-88-report.md` полностью переписаны на русском языке.
- Добавлен `validate-iteration-89.py`, который фиксирует новые tab/MCP/intent contracts до Cargo gates.

## Проверки на упаковочной машине

- `python3 scripts/static-validate.py` — PASS, проверено 540 файлов.
- Все dependency-free iteration validators **58–89** — PASS; новый `validate-iteration-89.py` — **19/19**.
- Family Router holdout: accuracy `0.8848920863`, top-3 `0.9928057554`; RU top-3 `0.9777777778`.
- Action Router: top-1 `0.8947368421`, top-3 `1.0`, critical top-1 `16/16`, exact phrase leakage `0`.
- TipGate: accuracy `0.8696`, reviewed visible precision `1.0`, exact phrase leakage `0`.
- Tip policy: reviewed visible precision `1.0`, failures `0`.
- Model bundle: `1.095 MiB`, ниже бюджета `4 MiB`.
- `python3 -m compileall` — PASS; созданные `__pycache__` удалены.
- Bash syntax для штатных `.sh`/bash integration — PASS.
- JSON — `11/11`, TOML — `40/40` parse PASS.
- В изменённых исходниках/отчётах trailing whitespace не найден.
- `MANIFEST.sha256` содержит 539 файлов и проходит `sha256sum -c`.

Нативные `cargo fmt/check/clippy/test` здесь недоступны и поэтому не заявляются как PASS. `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh` на упаковочной машине отсутствуют.

## Что обязательно проверить на целевом Mac

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

После запуска приложения отдельно проверить вкладки: drag первой вкладки в середину, середины в конец, последней в начало, отпускание вне strip, обычный click, закрытие вкладки и перемещение окна только за свободную область titlebar. До этой нативной проверки `/workspace/projects/nexus-terminal/current` не продвигается.

## Известный dependency debt

Предупреждения future-incompatibility для транзитивных `block 0.1.6` и `proc-macro-error2 2.0.1` остаются отдельно отслеживаемой задачей. Они не являются причиной текущих first-party ошибок и не маскируются непроверенным локальным fork/patch.
