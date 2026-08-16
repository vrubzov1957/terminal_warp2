# Nexus Terminal — отчёт по итерации 120

**Статус: PARTIAL**  
**Дата:** 2026-08-16  
**Проект:** `nexus-terminal`  
**Итерация:** `120`

## Статус

Iteration 120 выполнена поверх **`nexus-terminal-iteration-119-result.zip`**, который является единственным authoritative code baseline этой итерации. `archive_v108(1).zip` использован только как визуальная/палитровая справка: старый renderer/session code из него не переносился и не смешивался с актуальной веткой. `warp-119-1.png`, `warp-119-2.png`, `warp-119-3.png` использованы как visual acceptance reference; `curr-119-1.png` и `curr-119-2.png` — как evidence текущей регрессии.

Найдена конкретная причина сразу трёх наблюдаемых симптомов после перехода на authoritative `alacritty_terminal` surface: бледность части текста, неожиданное появление курсива и «неправильное ощущение» веса текста. Проблема была **не в самих цветах**. В `style_from_cell()` composite bitflag aliases `BOLD_ITALIC` и `DIM_BOLD` использовались через `intersects()`. Поскольку это комбинации primitive bits, маска фактически смешивала `BOLD`, `DIM` и `ITALIC`:

- обычный `SGR 1` (bold) мог одновременно становиться `faint + italic`;
- `SGR 2` (dim) мог ошибочно становиться bold;
- `SGR 3` (italic) мог ошибочно становиться bold;
- реальная ANSI-покраска визуально выглядела «бледной», потому что ошибочно выставленный `faint` затем действительно применял opacity `0.68` в terminal painter.

Исправление сделано на правильной границе — при переводе authoritative alacritty cell в domain `TextStyle`: теперь `BOLD`, `DIM` и `ITALIC` читаются как три независимых primitive bits через `contains()`. Архитектура iteration 118/119 не откатывается: второй transcript framebuffer не возвращён, palette/wrap/emoji fixes iteration 119 сохранены.

Статус **PARTIAL**, потому что текущая packaging-среда не содержит `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`; target-macOS GPUI запуск и visual comparison здесь физически не выполняются. Поэтому persistent `current` не продвигался; подготовлен candidate/result archive для проверки на Mac.

## Что сделано

### 1. Исправлена декодировка SGR bold / dim / italic

В `crates/nexus-session/src/terminal_surface.rs` заменена ошибочная логика:

- `intersects(Flags::BOLD | Flags::BOLD_ITALIC | Flags::DIM_BOLD)`;
- `intersects(Flags::DIM | Flags::DIM_BOLD)`;
- `intersects(Flags::ITALIC | Flags::BOLD_ITALIC)`.

Теперь mapping соответствует независимым terminal attributes:

- `Flags::BOLD` → `TextStyle.bold`;
- `Flags::DIM` → `TextStyle.faint`;
- `Flags::ITALIC` → `TextStyle.italic`.

Комбинации (`bold+italic`, `bold+dim`) естественно получаются наличием нескольких primitive bits, без composite-mask ambiguity.

### 2. Цвета не «перекрашивались» повторно

`archive_v108(1).zip` проверен только как reference. Полный набор ANSI 0–15 в iteration 119 уже совпадает с теми значениями, которые использовались в v108:

- background `#2a3b4d`;
- default terminal foreground `#9fa3a7`;
- ANSI green `#5ee561`;
- ANSI cyan/blue product accent `#17e1dc`;
- bright yellow `#e7d36f`;
- bright white `#d7dde4`;
- остальные ANSI 0–15 также совпадают один-в-один.

Поэтому менять `TerminalPalette` было бы неверно: это маскировало бы style bug и снова разошлось бы с исторически нормальным Nexus palette contract.

### 3. Добавлен unit regression test на composite bitflags

Новый тест `sgr_text_attributes_do_not_cross_contaminate_composite_bitflags` проверяет:

- `BOLD` не включает `faint/italic`;
- `DIM` не включает `bold/italic`;
- `ITALIC` не включает `bold/faint`;
- `BOLD_ITALIC` даёт ровно `bold + italic`;
- `DIM_BOLD` даёт ровно `dim + bold`, без italic.

Это непосредственно защищает место, которое породило visual regression после one-terminal-model migration.

### 4. Добавлен ручной SGR visual fixture

`tests/fixtures/terminal-sgr-style-120.py` выводит рядом:

- plain;
- bold only;
- dim only;
- italic only;
- bold + italic;
- bold + dim;
- ANSI green/cyan/bright white.

На target Mac его можно запустить в Nexus и Warp/другом reference terminal и быстро увидеть, что атрибуты больше не «перетекают» друг в друга.

### 5. Добавлен iteration-120 validator

`scripts/validate-iteration-120.py` фиксирует source contracts:

- primitive bit mapping;
- отсутствие старых composite `intersects()` выражений;
- наличие unit regression test;
- сохранность iteration-119 palette values;
- наличие visual fixture;
- сохранность one-authoritative-terminal-model architecture;
- iteration metadata/check wiring.

### 6. Historical validators сделаны совместимыми с user-facing archive без font binaries

Поскольку result archives не содержат сами `.ttf` payloads, но сохраняют точный font manifest, historical checks 118/119 раньше неизбежно падали на доставленном ZIP даже при корректном source tree.

Теперь:

- если managed font payloads присутствуют локально — проверяется полный набор и exact size/SHA-256;
- если все payloads отсутствуют в delivery archive — проверяется exact manifest metadata и отсутствие частично смешанного набора;
- Mono/Propo variants по-прежнему запрещены;
- на target checkout с восстановленными fonts строгая проверка реальных файлов остаётся активной.

Это изменение не влияет на runtime font policy и не добавляет/заменяет шрифты.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | исправлен primitive SGR flags mapping; добавлен unit regression test. |
| `tests/fixtures/terminal-sgr-style-120.py` | ручной visual fixture для `SGR 1/2/3` и комбинаций. |
| `scripts/validate-iteration-120.py` | source/architecture contracts iteration 120. |
| `scripts/check.sh` | новый validator добавлен в standard sequence. |
| `scripts/validate-iteration-119.py` | metadata future-compatible (`>=119`); font manifest check работает и в stripped delivery shape, сохраняя strict hash check при наличии payloads. |
| `scripts/validate-iteration-118.py` | historical font-set check принимает либо полный managed pack, либо полностью stripped delivery pack; partial pack остаётся ошибкой. |
| `.llm/project.json` | authoritative source roles, iteration 120, команды проверки. |
| `.llm/decisions.md` | зафиксирована причина composite-bitflag regression и запрет возвращать старый renderer. |
| `docs/iteration_reports/nexus-terminal-iteration-120-report.md` | этот отчёт. |
| `MANIFEST.sha256` | пересобран для итогового result tree. |

## Архитектурные решения, важные для следующих итераций

1. `alacritty_terminal` cell flags нужно декодировать по primitive bits. Composite aliases вида `BOLD_ITALIC` / `DIM_BOLD` нельзя использовать с `intersects()` для определения независимых атрибутов.
2. `faint` — семантически реальный SGR attribute. Нельзя глобально убрать opacity для dim text ради визуального исправления: проблема была в ложном выставлении `faint`, а не в самом renderer rule.
3. `TerminalPalette` iteration 119 не менять без отдельного visual/theme requirement: она уже совпадает с accepted v108 palette.
4. `archive_v108(1).zip` не является source baseline. Его роль заканчивается на сравнении palette/visual behavior.
5. One-authoritative-terminal-model invariant iteration 118 остаётся обязательным: active cells идут из `TerminalSurfaceHandle`, semantic projection не становится вторым framebuffer.
6. Visual acceptance после этой итерации нужно делать именно на mixed Rich/log output, где одновременно встречаются bold/dim/italic ANSI sequences — это быстрее всего проявляет cross-contamination.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/validate-iteration-120.py` | **passed** | `8/8`. |
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 665 files; workspace manifest ef3c9dd835c3`. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23` после delivery-font validator repair. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17` после future-metadata/delivery-font repair. |
| `python3 tests/fixtures/terminal-sgr-style-120.py` | **passed** | fixture запускается и печатает все 9 style/color cases. |
| `python3 -m compileall -q scripts tests/fixtures` | **passed** | Python syntax; generated `__pycache__` удалены. |
| `bash -n scripts/check.sh scripts/run-dev.sh scripts/cargo-nexus.sh scripts/iteration-119-performance.sh` | **passed** | shell syntax. |
| `./scripts/check.sh` | **failed before native Cargo gates** | pipeline проходит iterations 78–81 и останавливается на pre-existing iteration-82 contract `shell warm-up timer logs INFO only on a real fallback`; это существующее historical check failure из baseline, не изменение iteration 120. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found` в packaging environment. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | native Cargo unavailable. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | native Cargo/Clippy unavailable. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | native Cargo unavailable. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | native Cargo unavailable. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh: command not found`. |
| target macOS GPUI visual comparison vs Warp | **not-run** | требуется target Mac; именно эта проверка должна подтвердить, что bold больше не становится faint+italic. |

## Как собрать / запустить / проверить вручную

На target macOS после замены исходников обязательно очистить старый build state, раз это уже подтвердилось полезным при переходе 118→119:

```bash
cargo clean
```

Затем native gates:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-118.py
python3 scripts/validate-iteration-119.py
python3 scripts/validate-iteration-120.py
```

Запуск:

```bash
just run
# или
./scripts/run-dev.sh
```

Быстрый визуальный regression fixture:

```bash
python3 tests/fixtures/terminal-sgr-style-120.py
```

Проверить вручную:

1. `bold-only` — жирный, но **не** курсивный и **не** бледный.
2. `dim-only` — действительно приглушённый, но **не** жирный и **не** курсивный.
3. `italic-only` — только курсив, без fake bold/dim.
4. `bold+italic` и `bold+dim` — только заявленные комбинации.
5. Запустить те же реальные `uv run start_server --port 8001` и `uv run summaries ...` из screenshots 119: INFO/DEBUG/SUCCESS/WARNING должны снова различаться по задуманному цвету/весу, а не массово становиться бледно-курсивными.
6. Сравнить с `warp-119-*` при одинаковом font/size/window geometry.

## Известные ограничения

- Native Rust build/check/clippy/test не подтверждены в этой Linux packaging-среде из-за отсутствия toolchain.
- Итоговый visual acceptance возможен только после запуска на target Mac/GPUI.
- User-facing result archive не содержит font binary payloads; target checkout должен сохранять/восстановить тот же managed font pack, который использовался в iteration 119.
- Pre-existing iteration-82 validator failure в full `scripts/check.sh` не исправлялся, потому что не связан с текущей renderer regression.
- Future-incompat warnings transitive `block 0.1.6` / `proc-macro-error2 2.0.1` остаются отдельным dependency-upgrade debt.

## Что важно для следующей итерации

- Сначала проверить iteration 120 на Mac на exact screenshots/workloads, а не менять palette «на глаз».
- Если после SGR mapping fix останется конкретный color mismatch, фиксировать его по точному ANSI index / truecolor sequence и сравнивать с Warp, не глобально повышать saturation/brightness.
- Отдельно проверить selection/search overlay: они не должны менять `TextStyle` или font variant при активном выделении.
- Performance/Rich frame-coherence work iteration 118/119 не трогать без новых runtime counters/Instruments evidence.
