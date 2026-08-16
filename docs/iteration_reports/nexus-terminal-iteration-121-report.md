# Nexus Terminal — отчёт по итерации 121

**Статус: PARTIAL**  
**Дата:** 2026-08-16  
**Проект:** `nexus-terminal`  
**Итерация:** `121`

## Статус

Iteration 121 выполнена поверх **`nexus-terminal-iteration-120-result.zip`** как единственного authoritative code baseline. `curr-120-1.png` использован как evidence оставшейся Rich-регрессии, `warp-120-1.png` — как visual acceptance reference. Старые срезы проекта не смешивались с текущим кодом.

Найдена архитектурно конкретная причина оставшегося лишнего переноса: после iteration 118/119 running output уже приходит из одного authoritative `alacritty_terminal` surface как **готовые физические terminal rows**, однако direct GPUI scene builder всё ещё пропускал эти строки через общий hard-wrap алгоритм, предназначенный для completed/synthetic history. То есть iteration 119 начал использовать правильное `frame.columns`, но второй layout stage полностью не отключил.

Это особенно заметно в Rich progress: Rich строит адаптивные строки около полной доступной terminal width и использует padding/динамические колонки. Любая пограничная trailing cell при повторном wrap могла создать второй visual row без видимых glyphs — именно «пустой перенос». Так как progress постоянно перерисовывается, наличие этого синтетического continuation row могло меняться между кадрами и визуально давать подёргивание.

Исправление сделано в renderer ownership, а не через Rich-specific padding, sleep/settle timer или изменение глобальных отступов. Running unfiltered rows с authoritative `terminal_columns` теперь помечаются как physical/layout-final и **никогда не создают второй visual row в GPUI**. Completed/restored/synthetic output по-прежнему умеет reflow при изменении UI width.

Статус **PARTIAL**, потому что packaging environment не содержит Rust toolchain/`zsh`, а финальное доказательство именно пользовательской Rich-анимации требует запуска на target macOS. Persistent `current` поэтому не продвигался.

## Что сделано

### 1. Убран второй hard-wrap для live authoritative terminal rows

В `crates/nexus-ui/src/pane.rs` введён явный layout contract `physical_rows` для terminal scene source/cache key.

Для running block без filter, когда доступен `TerminalSurfaceFrame.columns`:

- source считается физическими terminal rows;
- scene builder не создаёт continuation row при достижении/пограничном превышении terminal margin;
- следующая реальная terminal row берётся только из следующего `StyledLine`, сформированного authoritative grid;
- row cache различает physical и synthetic layout, поэтому старый reflowed cache entry не может быть переиспользован в новом режиме.

Для completed/restored/filter/synthetic lines правило не применяется: существующий hard-wrap остаётся.

### 2. Paint, selection и hit-test теперь используют один layout invariant

Раньше даже после исправления paint selection/hit-test могли продолжить считать `styled_line_hard_wrap_ranges()` и получить другую высоту/номер visual row.

Добавлен общий `styled_line_visual_ranges(...)`:

- physical row → ровно один byte range / один visual row;
- synthetic line → прежний hard-wrap по columns.

Этот же выбор используется в output hit-testing и selection spans. Тем самым UI больше не имеет двух геометрий для одной live строки.

### 3. Правый отступ не маскировался глобальной константой

По supplied Warp source terminal program layout определяется terminal column geometry, а block renderer рисует уже получившийся grid. В Nexus глобальный `padding` не менялся специально: обычные logs у пользователя уже имеют корректный placement, поэтому увеличение общего right inset сдвинуло бы/сузило все terminal workloads ради одной Rich-регрессии.

Rich отличается от обычных logs тем, что сам адаптирует progress columns к сообщённой ширине и заполняет строку padding cells. Поэтому правильный fix — не повторять layout готовой physical row. После target-Mac проверки, если останется именно стабильная разница в **reported PTY columns**, её нужно измерять отдельно (`frame.columns` против Warp columns), а не вводить Rich-only magic padding.

### 4. Добавлен unit regression на double-wrap

Новый regression test моделирует строку, где после видимой полной ширины остаётся trailing padding cell:

- synthetic/history mode закономерно получает 2 visual rows;
- physical live mode остаётся ровно 1 visual row;
- selection geometry для physical row также остаётся single-row.

### 5. Проверена сама authoritative terminal surface граница

В `crates/nexus-session/src/terminal_surface.rs` добавлен test `exact_width_crlf_does_not_create_a_phantom_physical_row`.

Он отделяет terminal-core semantics от UI regression: exact-width terminal row + CRLF в authoritative alacritty surface должен оставаться нормальными физическими строками. Это не новый emulator workaround — только regression proof вокруг существующего one-model core.

### 6. Добавлен Rich-like exact-width manual fixture

`tests/fixtures/rich-exact-width-121.py` без внешних Python dependencies:

- получает реальную terminal width;
- строит восемь строк ровно этой ширины;
- обновляет их 30 FPS в течение ~4 секунд;
- повторяет основное pressure condition Rich progress — full-width adaptive rows + cursor redraw.

На target Mac в Nexus между task rows не должно появляться пустых visual rows и вертикальная геометрия не должна дёргаться.

### 7. Добавлен iteration-121 validator

`scripts/validate-iteration-121.py` защищает:

- explicit physical-row mode;
- cache ownership;
- отсутствие повторного continuation row;
- сохранение reflow для history;
- selection/hit-test parity;
- unit/terminal-surface/manual fixtures;
- отсутствие Rich-specific global padding hack;
- metadata/check wiring.

Historical iteration-120 metadata gate сделан future-compatible (`>= 120`), чтобы стандартный pipeline мог валидировать iteration 121 без ложного отказа.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-ui/src/pane.rs` | physical-row scene contract; cache identity; отключение второго live hard-wrap; единая геометрия paint/selection/hit-test; regression tests. |
| `crates/nexus-session/src/terminal_surface.rs` | regression test exact-width CRLF на authoritative grid. |
| `tests/fixtures/rich-exact-width-121.py` | manual Rich-like full-width redraw fixture. |
| `scripts/validate-iteration-121.py` | source/architecture contracts iteration 121. |
| `scripts/validate-iteration-120.py` | historical project metadata gate сделан future-compatible. |
| `scripts/check.sh` | iteration-121 validator включён в standard sequence. |
| `.llm/project.json` | iteration/source roles/test commands/known limits. |
| `.llm/decisions.md` | зафиксирован invariant: live physical terminal rows layout-final. |
| `docs/iteration_reports/nexus-terminal-iteration-121-report.md` | этот отчёт. |
| `MANIFEST.sha256` | пересобран под итоговое result tree. |

## Архитектурные решения, важные для следующих итераций

1. `TerminalSurfaceFrame.lines` для running/unfiltered output — **physical rows, а не logical strings для повторного reflow**.
2. Наличие authoritative `terminal_columns` является признаком physical live layout; filter/completed/restored output остаётся synthetic и может reflow.
3. Paint, item height, selection и hit-test обязаны использовать одинаковое решение physical-vs-reflow.
4. Нельзя лечить Rich blank rows глобальным дополнительным padding: это меняет PTY geometry всех приложений и скрывает ownership bug.
5. Нельзя возвращать semantic transcript как live framebuffer, `pending_live_rewrites`, 2 ms quiet-window или строковые Rich-specific эвристики.
6. Если после этой итерации на Mac останется только стабильное различие правого adaptive margin без blank rows, следующий диагностический шаг — сравнить фактическое `frame.columns` Nexus/Warp при одинаковом window/font/zoom и только после этого менять terminal size calculation.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/validate-iteration-121.py` | **passed** | `11/11`. |
| `python3 scripts/validate-iteration-120.py` | **passed** | `8/8`. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17`. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23`. |
| `python3 scripts/static-validate.py` | **passed** | `668 files`; workspace manifest accepted. |
| `python3 -m compileall -q scripts tests/fixtures` | **passed** | Python syntax; generated caches удалены. |
| `python3 tests/fixtures/rich-exact-width-121.py` | **passed** | fixture завершил 120 full-width redraw frames без Python/runtime error. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh scripts/iteration-119-performance.sh scripts/prepare-gpui-component-semantic-patch.sh` | **passed** | shell syntax. |
| `./scripts/check.sh` | **failed before native Cargo gates** | iterations 79–81 проходят; pipeline останавливается на известном baseline iteration-82 contract `shell warm-up timer logs INFO only on a real fallback`, как и ранее. |
| `cargo fmt --all -- --check` | **not-run** | `cargo/rustfmt` отсутствуют в packaging environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | native Cargo unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | native Cargo/Clippy unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | native Cargo unavailable. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | native Cargo unavailable. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` отсутствует. |
| target macOS `curr-121` vs Warp frame-by-frame Rich test | **not-run** | требуется target Mac и реальное GPUI окно. |

## Как собрать / запустить / проверить вручную

После замены source tree на target Mac:

```bash
cargo clean
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-121.py
```

Запуск:

```bash
just run
# или
./scripts/run-dev.sh
```

Изолированный visual fixture:

```bash
python3 tests/fixtures/rich-exact-width-121.py
```

Проверить вручную:

1. В fixture восемь task rows должны стоять подряд, **без пустой строки между ними**.
2. Во время 4-секундной перерисовки высота списка не должна периодически прыгать на одну строку.
3. Запустить реальный `uv run summaries ...` из `curr-120-1.png`; Rich task rows должны иметь ту же плотность по вертикали, что в `warp-120-1.png`.
4. Проверить обычный `uv run start_server --port 8001`: left/right placement обычных logs не должен измениться относительно iteration 120.
5. Проверить colors/italic/emoji regression из iterations 119–120 — эта итерация их code paths не откатывает.
6. Если blank row исчез, но останется только небольшая стабильная разница правого Rich margin, снять `cols` (`stty size` / diagnostic frame.columns) в Nexus и Warp при одинаковых font/window/zoom — это будет отдельная geometry calibration, а не повод снова менять row renderer.

## Известные ограничения

- Native Rust fmt/check/clippy/test/release не подтверждены в текущей Linux packaging environment из-за отсутствия Rust toolchain.
- Финальный Rich visual/jitter acceptance возможен только на target Mac.
- `scripts/check.sh` всё ещё имеет независимый historical iteration-82 gate failure до Cargo; iteration 121 этот legacy contract не меняет.
- Result archive сохраняет delivery policy предыдущих итераций и не содержит font binary payloads; target checkout должен иметь тот же managed font pack.
- Эта итерация намеренно не калибрует global PTY horizontal padding без измерения фактических Nexus/Warp columns.

## Что важно для следующей итерации

- Сначала проверить real Rich workload после удаления double-wrap. Не менять terminal width/padding одновременно с этой проверкой, иначе нельзя будет отделить причины.
- Если jitter полностью исчез — снять performance sample и убедиться, что `terminal_chunk_rows` теперь соответствует числу physical live rows, без удвоения.
- Если остаётся только right-margin mismatch — зафиксировать точные `frame.columns`, viewport px, cell width, UI zoom у Nexus и Warp и калибровать один geometry owner.
- Если остаётся физическая blank row уже в `TerminalSurfaceFrame`, тогда исследовать byte/terminal-core level (включая resize ordering и Rich control sequences), а не UI reflow.
