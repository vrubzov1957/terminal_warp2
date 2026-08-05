# nexus-terminal — iteration 59 report

## Статус: PARTIAL

Две ошибки компиляции `E0308`, зафиксированные в `report58comp.md`, устранены на уровне исходного кода. Проведён повторный аудит direct terminal renderer относительно GPUI 0.2.2 и предоставленных исходников Warp, добавлены ограниченные изменения cold-scroll подготовки. Статус не `SUCCESS`, потому что упаковочная среда не содержит `cargo`, `rustc`, `rustfmt` и macOS GPUI/Metal runtime: невозможно подтвердить полный проход компилятора после двух исправленных ошибок, native tests/Clippy и фактические CPU/FPS.

Кандидат не продвинут в `/workspace/projects/nexus-terminal/current/`.

## Что сделано

### 1. Исправлена единая причина двух `E0308`

В iteration 58 общий resolver был объявлен как возвращающий `Hsla`, хотя `Palette::terminal_foreground`, `Palette::background`, `domain_color` и `rgba_opacity_local` работают с `gpui::Rgba`. Из-за этого:

- первая ветка `match` возвращала `Rgba` вместо заявленного `Hsla`;
- уже преобразованный `Hsla` повторно передавался в RGBA opacity helper.

В iteration 59:

- terminal color tokens разрешаются в `gpui::Rgba`;
- faint opacity применяется к RGBA;
- преобразование в `Hsla` выполняется один раз при построении foreground/background paint tables для GPUI glyph/quad paint.

Добавлены dependency-free contracts, проверяющие обе стороны этой границы.

### 2. GPUI overdraw согласован с гранулярностью output chunks

GPUI `ListState` использует overdraw для измерения элементов над и под видимой областью. Output виртуализирован по 24 terminal rows, но прежний overdraw покрывал только две строки. При быстром trackpad-scroll следующий chunk мог впервые готовиться уже после входа в viewport.

Overdraw теперь покрывает один полный output chunk на каждой стороне и ограничен диапазоном 192–640 px. Canvas по-прежнему отсекает невидимые rows через content mask, поэтому увеличивается только bounded premeasurement, а не paint всей истории.

Добавлен Rust regression test для формулы и clamp boundaries.

### 3. Убрана eager-подготовка неиспользуемых font variants

Ранее первый direct chunk формировал normal, bold, italic и bold-italic независимо от содержимого. Теперь:

- normal variant формируется первым и задаёт fixed-cell geometry;
- остальные варианты формируются только если текущий запрошенный chunk действительно содержит соответствующий style;
- typography-scoped glyph caches остаются общими между chunks;
- transcript depth не влияет на число повторных shaping операций для уже известных glyph identities.

### 4. Повторно проверена архитектура относительно GPUI

Проверены официальные рекомендации и API GPUI 0.2.2:

- `ListState` оставлен для неоднородных timeline items;
- `uniform_list` не используется для terminal timeline, поскольку он предназначен для элементов одинаковой высоты;
- direct output остаётся на `canvas` и `Window::paint_glyph` для уже shaped glyph IDs;
- видимые строки вычисляются по content mask;
- отдельный `paint_layer` на каждый chunk отсутствует;
- semantic/rich tree не является normal-scroll representation.

### 5. Повторно проверена архитектура относительно Warp

В предоставленном полном Warp source изучены:

- `app/src/terminal/block_list_element.rs`;
- `app/src/terminal/grid_renderer.rs`;
- `app/src/terminal/blockgrid_renderer.rs`;
- `app/src/terminal/model/blockgrid.rs`;
- `app/src/terminal/model/blocks.rs`;
- `crates/warpui_core/src/elements/gui/viewported_list.rs`.

Подтверждены применимые принципы: summarized heights, visible-range seek, visible-row clipping, direct scene cell emission, background-run merging и glyph identity reuse. Реализация Warp не копировалась.

Custom cumulative-height `Element` пока не внедрён: target log iteration 57/58 показывал около 132 virtual items для 1 749 lines и sub-millisecond model sync, но не содержал Instruments attribution GPUI list layout/prepaint. Введение второго height/index engine без такого профиля было бы крупным непроверенным изменением. Если после native проверки direct path активен почти всегда, а CPU остаётся высоким и Instruments указывает на list layout/prepaint, этот переход является следующим архитектурным шагом.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → исправление RGBA/HSLA boundary; chunk-sized overdraw; lazy font variants; regression test.
- `scripts/validate-iteration-59.py` → 12 контрактов compile/render архитектуры.
- `scripts/validate-iteration-58.py` → historical architecture checks больше не требуют iteration 58 быть верхней записью metadata.
- `scripts/check.sh` → добавлен current iteration-59 validator перед native Rust gates.
- `docs/ITERATION_59_COMPILE_FIX_RENDER_AUDIT_2026-08-05.md` → root cause, GPUI/Warp audit и target acceptance.
- `CHANGELOG.md` → запись `0.3.59`.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-59 compile и target-Mac gates.
- `.llm/project.json` → iteration, source, candidate, commands и ограничения.
- `.llm/decisions.md` → постоянные решения по color boundary, overdraw, shaping и custom-element gate.
- `.llm/reports/nexus-terminal-iteration-59-report.md` → этот отчёт.
- `MANIFEST.sha256` → полный manifest выдаваемого candidate.

Изменения iteration 58 в `crates/nexus-ui/src/workspace.rs`, renderer telemetry и related docs сохранены как часть полного состояния репозитория.

## Архитектурные решения для следующих итераций

1. Color tokens и alpha остаются RGBA; HSLA принадлежит GPUI paint boundary.
2. Overdraw должен соответствовать единице виртуализации, а не произвольному числу строк.
3. Font variants и dynamic glyphs формируются по фактическому viewport demand.
4. Terminal timeline остаётся variable-height `ListState`, пока profiler не докажет стоимость list layout/prepaint.
5. Следующий допустимый крупный renderer step — один custom viewport `Element` с summarized heights и одной scene submission; увеличивать кэши вместо профилирования запрещено.
6. Warp используется только как архитектурный reference; AGPL implementation code не переносится.

## Проверки

- `python3 scripts/static-validate.py` → **passed** → clean extracted package: 375 repository files; workspace manifest fingerprint `71d84d77ca9f`.
- `python3 scripts/validate-iteration-58.py` → **passed** → 11/11 historical renderer contracts.
- `python3 scripts/validate-iteration-59.py` → **passed** → 12/12 current compile/render contracts.
- `git diff --check` → **passed**.
- `python3 -m py_compile` для Python files в `scripts/` и `tools/` → **passed**.
- `bash -n` для `.sh`/`.bash` в `scripts/`, `packaging/`, `assets/` → **passed**.
- JSON/TOML parse → **passed** → 4 JSON и 34 TOML candidates.
- `cargo fmt --all -- --check` → **not-run** → `cargo`/`rustfmt` отсутствуют.
- `cargo check --workspace --all-targets --all-features` → **not-run** → `cargo`/`rustc` отсутствуют.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → **not-run** → Rust toolchain отсутствует.
- `cargo test --workspace --all-features` → **not-run** → Rust toolchain отсутствует.
- `cargo build -p nexus-app --release` → **not-run** → Rust toolchain отсутствует.
- `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` → **not-run** → `zsh` отсутствует в packaging environment.
- target-Mac Instruments/Metal HUD → **not-run** → среда Linux без macOS GPU runtime.
- clean ZIP extraction → **passed** → 375 repository files, 460 ZIP entries, forbidden build/cache directories: 0.
- `sha256sum -c MANIFEST.sha256` → **passed** → 374/374 repository payload hashes.

## Как собрать / запустить / проверить вручную

Из корня репозитория на целевом Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=nexus=info ./target/release/nexus-terminal
```

Dependency-free проверки:

```bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-58.py
python3 scripts/validate-iteration-59.py
bash -n scripts/check.sh
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Профилирование:

```bash
MTL_HUD_ENABLED=1 RUST_LOG=nexus=info ./target/release/nexus-terminal
```

В Instruments записать Time Profiler для первого и повторного полного scroll traversal. Сопоставить:

- direct-frame ratio;
- source rejects и fallback counts;
- source/fallback/rich/direct paint average/max;
- GPUI list layout/prepaint/paint stacks;
- CPU idle и continuous fast scroll;
- Metal HUD frame pacing.

## Известные ограничения

- Полная компиляция после исправленных двух ошибок не подтверждена в этой среде; compiler может показать последующие diagnostics, ранее скрытые первым failure.
- Фактическое влияние chunk overdraw и lazy variants на CPU/FPS не измерено на macOS.
- `PaneView::render` telemetry не заменяет Instruments для GPUI layout/prepaint/Metal submission.
- Custom cumulative-height viewport не внедрён без profile attribution.
- Кандидат не продвинут в `current/`.

## Что важно для следующей итерации

1. Сначала выполнить полный native Rust gate и предоставить весь compiler output, а не только первую ошибку.
2. Затем снять новый runtime log с iteration-59 telemetry и Instruments sample при первом/повторном scroll.
3. Если direct path не доминирует — исправлять конкретную typed reject/fallback reason.
4. Если direct path доминирует, но GPUI list layout/prepaint занимает значимую долю CPU — переходить к одному custom viewport element и summarized-height seek.
5. Если CPU находится в Metal/frame scheduling, не менять transcript caches; проверять renderer submission и display-link/frame pacing.
