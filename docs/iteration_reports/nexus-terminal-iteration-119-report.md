# Nexus Terminal — отчёт по итерации 119

**Статус: PARTIAL**  
**Дата:** 2026-08-15  
**Проект:** `nexus-terminal`  
**Итерация:** `119`

## Статус

Iteration 119 выполнена поверх фактически предоставленного `archive_v118.zip` (SHA-256 `8435f57be380fe25b288ff0a39032edec67d3d6d4c72767ca585f0878f4a5123`). Несмотря на текстовую строку задания про `arhive_v116.zip`, загруженный основной архив содержит состояние iteration 118 и является однозначно более свежим authoritative baseline текущей итерации; старый срез не подмешивался.

Исправлены четыре регрессии после архитектурного разворота iteration 118: проектные compile warnings из предоставленного startup log, сбившаяся ANSI-палитра, ложный дополнительный перенос/пустые строки в live Rich output и неверная emoji-подача `U+23E9..U+23F3`. При этом сохранён главный invariant iteration 118: один authoritative `alacritty_terminal::Term`, active output читается из current terminal surface revision, а semantic projection не возвращён в роль второго live framebuffer.

Статус остаётся **PARTIAL**, потому что packaging-host — Linux без `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`. Следовательно, `cargo fmt/check/clippy/test/release`, target-macOS GPUI запуск, frame-by-frame сравнение exact Rich workload и matched Instruments Nexus/Warp здесь физически подтвердить нельзя. По правилам handoff persistent `current` не продвигался.

## Роли входных материалов

- **Основной / authoritative source:** `archive_v118.zip`, SHA-256 `8435f57be380fe25b288ff0a39032edec67d3d6d4c72767ca585f0878f4a5123`.
- **Compiler/startup evidence:** `it118start.md`, SHA-256 `9a169674107d1812383df60a45daa20cba12a78e8cb4dae93ddc7f409d2c9103`.
- **Runtime/performance evidence:** `it118run.md`, SHA-256 `97ed6a572c15515b4dfdb4b02e032575c30208e341a29644d29da9a0570b2e30`.
- **Nexus visual regression evidence:** `curr-118-1.png`, SHA-256 `a7a9cf6000dc2e108c4e4ad58f9733f460e62531819fa4c202ad5e9a8db28281`.
- **Warp visual acceptance reference:** `warp-118-1.png`, SHA-256 `404adf984d3c74feb05a37e988ac06a1db97fcb2e2f97aa27bf714e51236e8b2`.
- **Обязательная архитектурная инструкция:** `nexus-terminal-iteration-118-research-architecture-1md.md`, SHA-256 `f534fdde327608cc4b1556654fe4712a9fbdaa167f4da7fa4f393726a48575b3`.
- **Warp source reference only:** `warp_v1_big(2).zip`, SHA-256 `26a3e436179fa5620f0ac59a3c5547df2a1a780cfc36010f055217bce8038e05`; исходники не копировались механически в Nexus.
- **Product/architecture reference:** `ch_roadmap_1-11(2).md`, SHA-256 `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`.
- **Repository history:** просмотрены находящиеся в архиве последние iteration reports; iteration 118 подтверждает one-authoritative-terminal-surface migration и незакрытые target-Mac gates.

## Что сделано

### 1. Восстановлена Nexus ANSI-палитра после перехода на authoritative terminal surface

Iteration 118 правильно переключила running output на `alacritty_terminal`, но новый `terminal_surface.rs` конвертировал ANSI indices `0..=15` через локальную stock xterm table. Completed/history transcript при этом продолжал использовать прежнюю продуктовую Nexus palette. В результате одна и та же программа имела разные/слишком яркие цвета в live output и в старой presentation path.

В iteration 119 первые 16 ANSI цветов вынесены в общий domain-level `TerminalPalette` в `nexus-domain`. Его теперь используют одновременно:

- authoritative `nexus-session::terminal_surface` при переводе alacritty cells в `StyledLine`;
- `nexus-terminal::transcript` для completed/history compatibility;
- UI theme для terminal background/foreground constants.

Extended xterm `16..=255` остаётся обычной xterm cube/grayscale semantics. Исправление не вводит второй renderer и не меняет PTY bytes.

### 2. Устранён лишний перенос/пустая строка в Rich output без возврата к transcript framebuffer

`TerminalSurfaceFrame.lines` в iteration 118 уже являются **physical rows**, которые authoritative `alacritty_terminal` сформировал с реальным PTY column count. UI после этого повторно hard-wrap-ил эти строки по отдельно рассчитанному GPUI `wrap_columns`. При разнице даже на один столбец длинная Rich progress row могла повторно завернуться и создать дополнительную визуальную строку — именно pattern из `curr-118-1.png`.

Теперь `TerminalSurfaceFrame` несёт authoritative `columns`, а `TimelineVirtualBlock` сохраняет их для running, unfiltered output. Direct terminal scene, selection span geometry и output hit-testing используют один helper:

- running + unfiltered live physical rows → exact terminal columns;
- filtered live output → UI responsive wrap, потому что фильтр создаёт синтетический набор строк;
- completed/synthetic history → прежний responsive UI wrap.

При изменении authoritative columns live cache получает structural damage и перестраивает затронутый region. Таким образом исправлена double-wrap причина, не трогая one-model PTY/parser architecture и не вводя padding/визуальный workaround.

### 3. Исправлена подача `⏩`/`⏳`, сохранена корректная emoji semantics

Iteration 118 исследование верно потребовало deterministic fallback pack, но диапазон `U+23E9..U+23F3` был направлен в `Noto Color Emoji`. В предоставленном Warp acceptance screenshot plain `⏩` имеет компактную terminal/text presentation, тогда как Nexus показывает крупный цветной tile.

Iteration 119 вводит целевой visual compatibility override:

- plain `U+23E9..U+23F3` → `Noto Sans Symbols 2` / text-symbol artwork;
- explicit VS15 (`FE0E`) → text-symbol;
- explicit VS16 (`FE0F`), ZWJ/keycap sequences → `Noto Color Emoji`;
- Braille остаётся `Noto Sans Symbols 2`;
- PUA остаётся `Hack Nerd Font`;
- base terminal family по-прежнему проверяется первым;
- terminal cell occupancy/width по-прежнему принадлежит `alacritty_terminal`, fallback artwork не может сам сдвинуть соседнюю колонку.

Это осознанная visual-acceptance корректировка относительно generated Warp range table, а не механическое копирование source map.

### 4. Реальные fallback font payloads из authoritative archive корректно описаны

В `archive_v118.zip` шесть fallback payloads уже **не пустые**. Iteration 118 report/manifest описывали их как placeholders, поэтому состояние документации расходилось с фактическим archive.

Проверены фактические размеры и SHA-256, manifest переведён в `payload_state = "bundled"`:

- `HackNerdFont-Regular.ttf` — `2,753,768` bytes — `0b4da1253399c686cd1c060021d710dc4eebaa4a4e9d76cac9c62a287c9569ce`;
- `HackNerdFont-Bold.ttf` — `2,762,164` bytes — `b15a33b0328a17737bc736c52e7508f0f1a7c328b51cc7418fdab9a2c8f97aff`;
- `HackNerdFont-Italic.ttf` — `2,761,208` bytes — `9daf976dd2a05cd43c19c2cb5dc1f01e8c5f79b6da86049fa06ea62fbb0a0616`;
- `HackNerdFont-BoldItalic.ttf` — `2,767,840` bytes — `b502d33b1fda2253e0d908e9d08ef65edd926429fdfee317df8a57bb350af3ec`;
- `NotoColorEmoji-Regular.ttf` — `23,746,536` bytes — `105802ccd26ef5ef5ddb3bfa7ea43052d55eaaf09f74381320d044184931725a`;
- `NotoSansSymbols2-Regular.ttf` — `1,210,572` bytes — `eef366001e4ac2bbccd9833dbbf388a80d7fbd87966f5026ec2d9883263f5ee9`.

`HackNerdFontMono-*` и `HackNerdFontPropo-*` не добавлялись: минимальный pack iteration 118 сохранён.

**Artifact delivery note:** итоговый передаваемый ZIP не экспортирует font binary payloads; `assets/fonts/**/*.ttf` исключаются из delivery package. При применении result ZIP на target machine нужно сохранить/вернуть весь исходный набор TTF из authoritative `archive_v118.zip` (включая четыре base Hack и шесть fallback faces). Рабочий candidate, на котором выполнялись source validators, содержит реальные payloads; для шести fallback faces их размеры/hashes валидируются manifest-ом.

### 5. Убраны Nexus warnings из `it118start.md`

Устранены все перечисленные в предоставленном startup log project-local unused/dead-code источники:

- удалён unused import `Edges`;
- glyph base-family probe больше не связывает unused `candidate`;
- `TimelineOutputStorage::Live` удалён как невозможный после one-model migration, storage упрощён до одного shared immutable/current-row representation;
- удалены неиспользуемые `record_row` / `record_structural_reset`;
- `styled_line_display_width` оставлен только под `#[cfg(test)]`;
- legacy `IpSemanticColorReader` / `AnsiIpv4Colorizer` и связанные constants/state оставлены только как test compatibility coverage, production library их больше не компилирует;
- удалён неиспользуемый `theme::terminal_palette()` после переноса palette authority в domain.

Сопровождающий Cargo future-incompatibility note про transitive `block 0.1.6` и `proc-macro-error2 2.0.1` не маскировался. Это dependency/upstream debt pinned GPUI stack, а не Nexus `unused` warning. Обновлять GPUI/цепочку зависимостей в regression-fix iteration без отдельной совместимости было бы неоправданным архитектурным риском.

### 5.1. Убраны developer caches, которые ошибочно попали в authoritative archive

Repository docs для intent training прямо определяют `.intent-data/` как local cloned-source/cache/generated weak-corpus area и запрещают продвигать её в result archives. В `archive_v118.zip` этот cache присутствовал, а `.gitignore` потерял соответствующие historical rules, из-за чего standard `scripts/check.sh` останавливался уже на iteration 79.

Iteration 119 восстановила ignore rules для `.intent-data/`, training venv и transactional intent build staging и удалила `.intent-data/` только из candidate/result packaging state. Authoritative `source-v118` сохранён нетронутым. После этого historical iterations 79/80 проходят, а standard pipeline продвигается дальше до независимого pre-existing iteration-82 failure.

### 6. Добавлены regression fixtures и matched performance protocol

Новый `tests/fixtures/terminal-palette-wrap-119.py` покрывает одновременно:

- ANSI 0–15 palette;
- plain и explicit-VS emoji/media-control variants;
- Braille и PUA;
- строки длиной `PTY columns - 1`, чтобы повторно поймать UI-side rewrap/double-row regression.

Новый `scripts/iteration-119-performance.sh` требует target-macOS release run с выключенным semantic/glyph TRACE, exact Rich workload, iteration-119 fixture, existing frame-coherence fixture, 60 s CPU sample, idle, 100k cold/warm scroll и selection. Target из research сохранён: sustained Rich CPU `<= 1.3x Warp`, без искусственного снижения FPS и без custom Metal renderer до Instruments proof.

### 7. One-terminal-model architecture iteration 118 сохранена

Iteration 119 намеренно не возвращает ни один механизм, запрещённый research architecture:

- нет второго active `TranscriptBuffer` framebuffer;
- нет hidden `TerminalView` mirror;
- нет `2 ms` settle heuristic;
- нет `pending_live_rewrites` shrink quarantine;
- нет transcript-size FPS tiers;
- нет новой unbounded output queue;
- active terminal rows всё так же читаются из `TerminalSurfaceHandle` current revision;
- completed history всё так же materialize/freeze-ится отдельно;
- per-glyph GPUI path не заменён custom Metal renderer без target profiler proof.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `.gitignore` | явно исключает `.intent-data`, training venv и transactional intent build staging; эти developer caches не попадают в result archive. |
| `.llm/project.json` | iteration 119, authoritative source roles, native commands и ограничения среды. |
| `.llm/decisions.md` | зафиксированы shared palette, authoritative live columns, media-control fallback и production warning cleanup. |
| `crates/nexus-domain/src/style.rs` | общий `TerminalPalette`, чтобы session/transcript/UI не расходились по ANSI 0–15. |
| `crates/nexus-session/src/terminal_surface.rs` | frame теперь несёт authoritative columns; ANSI 0–15 берутся из shared Nexus palette; добавлен regression test. |
| `crates/nexus-terminal/src/transcript.rs` | completed/history ANSI palette использует тот же domain authority. |
| `crates/nexus-ui/src/pane.rs` | live physical rows используют terminal columns; selection/hit-test geometry синхронизированы; удалён dead storage variant/methods/helper warning. |
| `crates/nexus-ui/src/font_fallback_map.rs` | plain U+23E9..U+23F3 → Symbols2, explicit VS16 остаётся Emoji; тесты обновлены. |
| `crates/nexus-ui/src/font_support.rs` | tests/intent приведены к новой plain-media-control visual policy; unused base probe binding удалён. |
| `crates/nexus-ui/src/semantic_output.rs` | устаревший byte-stream IPv4 colorizer ограничен `#[cfg(test)]`, production warnings удалены. |
| `crates/nexus-ui/src/theme.rs` | удалён dead gpui-terminal palette builder; terminal constants получают shared domain palette. |
| `assets/fonts/fallback/manifest.toml` | реальные bundled payload sizes/SHA-256 вместо placeholder metadata. |
| `assets/fonts/fallback/README.md` | актуализирована роль minimal deterministic fallback pack. |
| `tests/fixtures/terminal-palette-wrap-119.py` | новый regression fixture palette/wrap/glyph. |
| `scripts/iteration-119-performance.sh` | target-Mac matched regression/performance protocol с TRACE-off guard. |
| `scripts/validate-iteration-119.py` | 17 source/architecture regression contracts iteration 119. |
| `scripts/validate-iteration-118.py` | historical architecture check принимает iteration `>=118`, не замораживая metadata на старом номере. |
| `scripts/static-validate.py` | historical palette contract обновлён на shared `TerminalPalette`. |
| `scripts/check.sh` | iteration-119 validator включён в standard check sequence. |
| `docs/iteration_reports/nexus-terminal-iteration-119-report.md` | этот отчёт. |
| `MANIFEST.sha256` | integrity manifest пересобирается после cache/font-delivery filtering для фактически передаваемого tree. |

## Архитектурные решения, важные для следующих итераций

1. `TerminalSurfaceFrame.lines` — physical authoritative terminal rows. Нельзя повторно hard-wrap-ить running unfiltered rows по independently computed UI width.
2. Authoritative terminal column count должен участвовать в live-row cache invalidation, selection geometry и hit-testing вместе с rendering.
3. Completed/synthetic history остаётся responsive к UI width; physical-column bypass относится только к live authoritative rows.
4. ANSI indices 0–15 принадлежат общему `nexus-domain::TerminalPalette`; нельзя снова заводить отдельную stock xterm table в session surface или отдельный UI-only builder.
5. Plain `U+23E9..U+23F3` в текущем product visual contract — text-symbol fallback; explicit VS16/ZWJ/keycap — color emoji. Artwork не меняет terminal occupancy.
6. One-authoritative-terminal-model invariant iteration 118 остаётся release gate; fixes вокруг Rich не должны снова строить semantic live framebuffer.
7. Legacy IPv4 byte colorizer не является production path после iteration 118. Если semantic output coloring понадобится live surface, реализовывать его как overlay/range metadata над authoritative model, а не как второй ANSI-mutating byte stream.
8. GPUI 0.2.2 future-incompat transitive dependencies требуют отдельной dependency-upgrade iteration с macOS compatibility matrix, а не случайного bump в renderer regression fix.
9. Fallback font pack остаётся минимальным: четыре Hack Nerd faces + Noto Color Emoji + Noto Sans Symbols 2. Mono/Propo variants не подключать без конкретного требования.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | `Static validation passed: 672 files; workspace manifest ef3c9dd835c3`. |
| `python3 scripts/validate-iteration-118.py` | **passed** | `23/23`, one-model architecture сохранена. |
| `python3 scripts/validate-iteration-119.py` | **passed** | `17/17`, palette/wrap/glyph/warning contracts. |
| `python3 -m compileall -q scripts tests/fixtures` | **passed** | Python syntax; после проверки `__pycache__` удалены. |
| `bash -n scripts/check.sh scripts/iteration-118-performance.sh scripts/iteration-119-performance.sh scripts/run-dev.sh scripts/cargo-nexus.sh` | **passed** | shell syntax. |
| `python3 tests/fixtures/terminal-palette-wrap-119.py` | **passed** | 997 bytes / 13 lines; geometry rows сохраняют ожидаемую near-column width. |
| `bash scripts/iteration-119-performance.sh` | **passed (protocol smoke)** | выводит target-Mac protocol, TRACE diagnostics явно disabled; сам macOS benchmark здесь не выполняется. |
| `./scripts/check.sh` | **failed before native gates** | после исправления cache-ignore hygiene iterations 79/80 проходят; pipeline доходит до pre-existing iteration-82 contract `shell warm-up timer logs INFO only on a real fallback`. Untouched `source-v118` тоже проваливает этот contract, поэтому это не regression iteration 119. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found` (exit 127). |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | `[nexus-semantic-input] cargo: command not found` (exit 127). |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `[nexus-semantic-input] cargo: command not found` (exit 127). |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | `[nexus-semantic-input] cargo: command not found` (exit 127). |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | `[nexus-semantic-input] cargo: command not found` (exit 127). |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh: command not found` (exit 127). |
| target macOS exact Rich/Warp screenshot + Instruments | **not-run** | Linux packaging environment; required acceptance остаётся на target Mac. |

### Historical validator note

Некоторые старые validators 114–117 кодируют уже superseded renderer mechanisms и не проходят даже на untouched iteration-118 baseline. Они не использовались для обратного возврата удалённых architectures. Iteration 118 и новый iteration 119 validators являются актуальными contracts для этого refactor lineage.

## Как собрать / запустить / проверить вручную

Перед сборкой/запуском на target machine восстановить все `assets/fonts/**/*.ttf` из authoritative `archive_v118.zip`. Для шести fallback faces дополнительно проверить совпадение с hashes в `assets/fonts/fallback/manifest.toml`. В передаваемом ZIP font binary payloads намеренно отсутствуют.

Native gates на target macOS:

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-118.py
python3 scripts/validate-iteration-119.py
```

Regression fixture:

```bash
python3 tests/fixtures/terminal-palette-wrap-119.py
```

Затем запустить exact пользовательский workload в Nexus и Warp при одинаковых terminal columns/font size/line height/window geometry. Проверить:

- между Rich rows больше нет искусственной пустой строки/double-wrap;
- live ANSI colors снова совпадают с Nexus palette до one-model refactor;
- plain `⏩`/`⏳` используют компактную text-symbol presentation;
- explicit VS16 остаётся emoji;
- Braille spinner стабилен;
- startup compile не показывает 18 Nexus unused/dead-code warnings из `it118start.md`;
- Cargo future-incompat note, если остаётся, явно отделён как transitive dependency issue.

Matched performance:

```bash
bash scripts/iteration-119-performance.sh
```

Не включать `NEXUS_SEMANTIC_TRACE`, `NEXUS_SEMANTIC_PAINT_TRACE` или `NEXUS_TERMINAL_GLYPH_TRACE` во время CPU comparison. Engineering acceptance остаётся из iteration-118 research: sustained Rich CPU `<=1.3x Warp`, без deliberate 30 FPS cap; p95 PTY/model-to-visible frame `<=33 ms`; normal input-to-paint `<=16.7 ms`.

## Известные ограничения

- Native Rust formatting/type-check/Clippy/tests/release не подтверждены на этом host.
- Target macOS GPUI visual acceptance и Instruments performance не подтверждены здесь.
- Result ZIP не содержит передаваемых font binary payloads; весь исходный `assets/fonts/**/*.ttf` (base Hack + fallback pack) нужно сохранить/восстановить из authoritative `archive_v118.zip`.
- `scripts/check.sh` продолжает останавливаться на unrelated historical iteration-82 shell warm-up logging contract до native gates; тот же contract проваливается на untouched `source-v118`.
- Pinned GPUI 0.2.2 dependency graph выдаёт future-incompatibility notice для `block 0.1.6` и `proc-macro-error2 2.0.1`; upgrade требует отдельной совместимости, поэтому в iteration 119 его не форсировали.
- GPUI public renderer path всё ещё использует per-glyph `paint_glyph`/`paint_emoji`; custom backend не вводился без target profiler proof.
- Active block resize/reflow сохраняет conservative truncation semantics iteration 118 до появления reflow-stable logical anchors.

## Что важно для следующей итерации

1. Сначала выполнить target-Mac `fmt/check/clippy -D warnings/test/release`; если Rust выявит compile/API/borrow issue, чинить локально, не откатывая one-model architecture.
2. Снять exact пользовательский Rich comparison. Если extra blank rows сохранятся при идентичных PTY columns, записать authoritative `frame.columns`, computed UI width и row display widths — не добавлять padding/quiet-window workaround.
3. Проверить actual resolved `FontId` для plain U+23E9/U+23F3, VS16, Braille и PUA с коротким diagnostic run, затем выключить trace до benchmark.
4. Снять Instruments после visual correctness. Только если `paint_glyph/paint_emoji` остаются dominant, исследовать narrow GPUI batch adapter; не строить custom Metal по предположению.
5. Отдельной maintenance iteration решить transitive future-incompat dependencies только после проверки pinned GPUI/gpui-component API и target-Mac behavior.
6. Persistent `/workspace/projects/nexus-terminal/current` продвигать только после успешных обязательных native/target checks.
