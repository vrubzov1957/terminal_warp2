# Nexus Terminal — отчёт по итерации 118

**Статус: PARTIAL**  
**Дата:** 2026-08-14  
**Источник:** `nexus-terminal-iteration-117-result.zip` (SHA-256 `60ea101a76f176a6969c19d8bd789ae54079c1de5b4e4b1ae4762420205c759c`)  
**Архитектурное задание:** `nexus-terminal-iteration-118-research-architecture.md` (SHA-256 `f534fdde327608cc4b1556654fe4712a9fbdaa167f4da7fa4f393726a48575b3`)

## Статус

Кодовая часть архитектурного разворота iteration 118 выполнена: live terminal output больше не строится как второй transcript/framebuffer, session владеет одной `alacritty_terminal::Term`, UI получает latest consistent terminal revision через bounded wakeup, а завершённый block materialize/freeze выполняется отдельно. Реализована детерминированная Warp-подобная fallback policy и подготовлен минимальный набор из шести font slots.

Статус не повышается до SUCCESS, потому что текущая packaging-среда не содержит `cargo/rustc/rustfmt/clippy-driver/zsh` и не является macOS. Поэтому обязательные native gates, frame-by-frame Rich acceptance, Instruments и matched CPU Nexus/Warp здесь физически не выполнялись. Кроме того, шесть fallback TTF по просьбе пользователя оставлены zero-byte placeholders до подстановки реальных скачанных файлов. Нельзя честно заявить visual/CPU parity с Warp до этих проверок.

## Что сделано

### 1. Один источник terminal truth

Добавлен `TerminalSurfaceHandle`, владеющий единственным `alacritty_terminal::Term<SurfaceEvents>` и одним VTE parser. PTY output сначала применяется к этой модели, после чего тот же released byte stream наблюдает semantic parser. Старый hidden `gpui_terminal::TerminalView` больше не создаётся для mirror live state.

Terminal surface хранит revision, damage, modes, active block anchor и умеет выдавать snapshot active range/viewport. Один `TerminalSurfaceFrame` соответствует одной model revision.

### 2. Running projection больше не framebuffer

`ProjectionEngine` сохранён как semantic/lifecycle observer, но ordinary running characters/cursor/style больше не накапливаются в `active_transcript` и не публикуются как high-frequency live `StyledLine` deltas. `ProjectionSnapshot` остаётся для metadata/completed history/startup contracts.

На completion текущий retained active range из authoritative terminal surface один раз переносится в `BlockRecord.output` через `set_materialized_output`. После этого history снова immutable и работает через существующую virtualized timeline architecture.

### 3. Rich frame gate вместо 2 ms угадывания

Удалены iteration-117 `2 ms` quiet-window и `17 ms` forced settle semantics, а также UI `PendingLiveLineRewrite`/shrink quarantine и active `merge_timeline_output` reconstruction.

Добавлена capacity-1 latest-wins очередь terminal wakeup и единый ordinary output gate `16_667 µs`. Несколько producer updates могут объединяться в один paint-current request. Lifecycle/resize/synchronized-output reasons имеют приоритет. Wakeup не содержит terminal content и не превращается в ordered framebuffer queue.

DEC2026 остаётся raw-byte boundary до model presentation: synchronized bytes выпускаются coherent unit, отдельно считаются start/release/watchdog/cap metrics.

### 4. Block anchors и completion freeze

`begin_block` создаёт conservative pre-output anchor. Trusted OSC 133 `C` reanchors active block на текущую строку — без пропуска первой строки output. На completion/child-exit authoritative range materialize-ится до semantic completion.

При geometry epoch change iteration 118 не притворяется, что старый physical anchor можно безопасно reflow-ить: prefix помечается `truncated_before`. Это сохраняет ownership correctness и не присваивает блоку чужую историю.

### 5. Terminal-generated PTY reply path

`SurfaceEvents` имеет bounded reply queue; `Event::PtyWrite` уходит в PTY writer после освобождения terminal model lock. Добавлен DSR regression contract `CSI 5 n -> CSI 0 n`. Очередь ограничена количеством событий и байтами.

### 6. CPU hot-path restructuring и paint batch boundary

Убрана дублированная live transcript materialization. Performance telemetry теперь явно сообщает целевые invariants `active_live_transcript_materializations=0`, `running_output_projection_deltas=0`, `hidden_terminal_mirror_bytes=0`, а также PTY/model/wakeup/revision/damage counters.

Добавлен `TerminalPaintBatch` boundary и telemetry `glyph_instances/glyph_groups`. В доступном pinned GPUI public path отрисовка всё ещё проходит через `window.paint_glyph`/`paint_emoji`; без target Instruments и исходников/подтверждённого bulk API собственный Metal renderer не добавлялся. Это соответствует research rule «не строить custom Metal без profiler proof», но означает, что финальный CPU gate должен быть подтверждён на Mac.

### 7. Warp-подобная glyph/fallback policy

Добавлен отдельный `font_fallback_map`:

- U+23E9..U+23F3 и emoji presentation -> `Noto Color Emoji`;
- Braille U+2800..U+28FF и technical symbols -> `Noto Sans Symbols 2`;
- PUA -> `Hack Nerd Font`;
- VS15 -> text/symbol presentation;
- VS16/ZWJ/keycap -> emoji presentation;
- перед fallback всегда сначала проверяется, действительно ли выбранная base terminal family содержит glyph.

Fallback artwork не меняет terminal cell occupancy: placement следующей ячейки по-прежнему следует model-owned widths.

### 8. Минимальный font pack

Из предложенных пользователем файлов выбраны только нужные Warp-подобному policy:

- `HackNerdFont-Regular.ttf`
- `HackNerdFont-Bold.ttf`
- `HackNerdFont-Italic.ttf`
- `HackNerdFont-BoldItalic.ttf`
- `NotoColorEmoji-Regular.ttf`
- `NotoSansSymbols2-Regular.ttf`

`HackNerdFontMono-*` и `HackNerdFontPropo-*` не добавлены и не регистрируются, чтобы не раздувать package и не смешивать family/spacing semantics.

Все шесть новых файлов сейчас zero-byte placeholders. Runtime проверяет SFNT header/минимальный размер и никогда не объявляет placeholder зарегистрированным font. Пока реальные payloads не подложены, startup честно логирует degraded visual parity.

Bundled обычный Hack 3.003 восстановлен четырьмя реальными faces; их размер и SHA-256 соответствуют manifest.

### 9. Fixtures/telemetry

Добавлены:

- deterministic tiny-write multi-row fixture с top->bottom/bottom->top порядком, erase/rewrite и Braille spinner;
- опциональный DEC2026 режим;
- exact glyph fallback fixture;
- TRACE-off matched performance helper;
- dependency-free architecture validator iteration 118.

## Изменённые/новые файлы

| Путь | Что и зачем |
|---|---|
| `.llm/project.json` | iteration 118, source hashes, native commands и честные ограничения среды. |
| `.llm/decisions.md` | архитектурное решение one authoritative terminal surface и font policy. |
| `Cargo.lock` | direct dependency `alacritty_terminal` для `nexus-session` синхронизирован с Cargo.toml. |
| `crates/nexus-session/Cargo.toml` | `alacritty_terminal.workspace = true`. |
| `crates/nexus-session/src/terminal_surface.rs` | новый владелец единственного terminal model, revision/damage/anchors/snapshot/reply path. |
| `crates/nexus-session/src/session.rs` | единый model ingest, semantic observer fanout, capacity-1 wakeup, 60 Hz gate, DEC metrics, freeze completion. |
| `crates/nexus-session/src/lib.rs` | экспорт terminal surface API. |
| `crates/nexus-session/src/io.rs` | старый `ChannelReader` помечен legacy compatibility; больше не описывает hidden mirror. |
| `crates/nexus-terminal/src/projection.rs` | running projection metadata-only; active transcript/framebuffer удалён; freeze completed output API. |
| `crates/nexus-terminal/src/synchronized_output.rs` | счётчик DEC2026 activations для telemetry. |
| `crates/nexus-domain/src/block.rs` | explicit materialized completed output contract. |
| `crates/nexus-domain/src/session.rs` | snapshot documentation: running cells не transport authority. |
| `crates/nexus-ui/src/pane.rs` | active rows из terminal surface, one-revision frame, убраны live rewrite/merge hacks, новые paint/wakeup metrics. |
| `crates/nexus-ui/src/terminal_batch.rs` | explicit terminal paint batch grouping boundary/metrics. |
| `crates/nexus-ui/src/font_fallback_map.rs` | deterministic Warp-compatible fallback ranges и tests. |
| `crates/nexus-ui/src/font_support.rs` | base-font-first shaping, VS15/VS16 и deterministic family selection. |
| `crates/nexus-ui/src/lib.rs` | подключение fallback module. |
| `crates/nexus-app/src/main.rs` | регистрация Hack и минимального fallback pack с SFNT validation. |
| `assets/fonts/fallback/*` | шесть выбранных placeholder slots + manifest/README. |
| `assets/fonts/hack/*.ttf` | реальные Hack 3.003 faces восстановлены в result tree. |
| `scripts/rich-frame-coherence-fixture.py` | multi-row tiny-write/DEC diagnostic fixture. |
| `scripts/iteration-118-performance.sh` | matched target-Mac performance protocol с TRACE-off guard. |
| `scripts/validate-iteration-118.py` | 23 architecture contracts iteration 118. |
| `scripts/static-validate.py` | terminal-core contract обновлён с `TerminalView` на `TerminalSurfaceHandle`. |
| `scripts/validate-iteration-60.py`, `67.py`, `68.py`, `69.py` | historical invariants адаптированы к superseding one-model architecture, без возврата удалённых live hacks. |
| `scripts/check.sh` | iteration 118 validator добавлен до native gates. |
| `tests/fixtures/terminal-glyph-fallback.txt` | problematic glyph/variation/PUA regression fixture. |
| `docs/ITERATION_118_AUTHORITATIVE_TERMINAL_SURFACE_2026-08-14.md` | актуальный architecture note. |
| `docs/IMPLEMENTATION_STATUS.md` | iteration 118 status/remaining target gates. |
| `CHANGELOG.md`, `BUILD_AND_VALIDATION_NOTE.md` | release/build notes. |
| `docs/iteration_reports/nexus-terminal-iteration-118-report.md` | этот отчёт. |

## Архитектурные решения, важные для следующих итераций

1. Running cells имеют одного владельца — `TerminalSurfaceHandle/Term`; semantic projection не может снова стать live framebuffer.
2. Wakeup может быть lossy/coalescible, terminal model bytes/state — нет.
3. Один painted frame не должен смешивать row snapshots разных revisions.
4. DEC2026 остаётся protocol-level atomicity; non-DEC smoothness строится на paint-latest, а не quiet-window эвристиках.
5. Completed history materialize/freeze отделён от active presentation.
6. Не возвращать `PendingLiveLineRewrite`, active `merge_timeline_output`, transcript-size FPS tiers или второй hidden terminal grid.
7. Fallback font решает artwork, но никогда не terminal width.
8. Не добавлять Mono/Propo Nerd payloads без нового конкретного требования.
9. Не вводить custom Metal renderer до Instruments proof на target Mac после one-model refactor.
10. Resize/reflow active block anchors требуют отдельной reflow-stable logical mapping, если продукту понадобится полное сохранение pre-resize prefix без truncation.

## Проверки

| Команда | Результат | Причина/детали |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | 672 файла, workspace manifest parsed. |
| `python3 scripts/validate-iteration-118.py` | **passed** | 23/23. |
| `python3 -m compileall -q scripts tests/fixtures` | **passed** | после проверки `__pycache__` удалены. |
| `bash -n scripts/check.sh scripts/iteration-118-performance.sh` | **passed** | shell syntax. |
| parse `.llm/project.json` + Cargo/font TOML через `json`/`tomllib` | **passed** | metadata syntax. |
| `python3 scripts/validate-iteration-60.py` | **passed** | historical erase/history contract. |
| `python3 scripts/validate-iteration-67.py` | **passed** | historical contract с iteration-118 supersession. |
| `python3 scripts/validate-iteration-68.py` | **passed** | historical contract с iteration-118 supersession. |
| `python3 scripts/validate-iteration-69.py` | **passed** | historical repaint contract с новым frame gate. |
| `python3 scripts/rich-frame-coherence-fixture.py --frames 2 --rows 4` | **passed** | fixture генерирует ожидаемый ANSI stream. |
| `python3 scripts/rich-frame-coherence-fixture.py --frames 2 --rows 4 --dec2026` | **passed** | 2 open + 2 close DEC2026 frames. |
| `bash scripts/check.sh` | **failed (historical pre-native gate)** | останавливается на существующем iteration-79 contract `raw external corpora and training venv are ignored while release models are not`; это unrelated `.gitignore`/training-corpora policy debt, не изменение terminal iteration 118. |
| `cargo fmt --all -- --check` | **not-run** | `cargo: command not found`. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | **not-run** | packaging environment: cargo отсутствует. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | packaging environment: cargo отсутствует. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | **not-run** | packaging environment: cargo отсутствует. |
| `./scripts/cargo-nexus.sh build --release --workspace --all-features` | **not-run** | packaging environment: cargo отсутствует. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh: command not found`. |
| target macOS Rich/Warp frame capture + Instruments | **not-run** | Linux packaging environment не может выполнять GPUI/macOS profiling. |

## Как собрать / запустить / проверить вручную

### 1. Подложить реальные fallback fonts

Заменить zero-byte файлы в `assets/fonts/fallback/` ровно следующими скачанными payloads:

```text
HackNerdFont-Regular.ttf
HackNerdFont-Bold.ttf
HackNerdFont-Italic.ttf
HackNerdFont-BoldItalic.ttf
NotoColorEmoji-Regular.ttf
NotoSansSymbols2-Regular.ttf
```

Не добавлять `HackNerdFontMono-*` и `HackNerdFontPropo-*`.

### 2. Native gates на target Mac

```bash
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
./scripts/cargo-nexus.sh build --release --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-118.py
```

### 3. Diagnostic Rich/DEC test

```bash
python3 scripts/rich-frame-coherence-fixture.py --frames 240 --rows 10
python3 scripts/rich-frame-coherence-fixture.py --frames 240 --rows 10 --dec2026
```

Для glyph diagnostics на коротком прогоне можно включить `NEXUS_TERMINAL_GLYPH_TRACE=1`, но не использовать такой run для CPU comparison.

### 4. Performance run

```bash
./scripts/iteration-118-performance.sh
```

Скрипт выводит точный protocol: release/profile build, TRACE off, одинаковые dimensions/font/line-height, 60 s Rich, idle, cold/warm 100k scroll, selection и DEC/non-DEC fixtures. Снять Instruments Time Profiler и сопоставить с Warp на тех же условиях.

## Известные ограничения

- Native Rust compile/Clippy/tests/release не доказаны в этой среде.
- Six fallback payloads пустые по договорённости; до их замены glyph parity заведомо degraded.
- GPUI 0.2.2 public paint path пока всё ещё выполняет individual glyph API calls. Добавлена batching ownership/telemetry boundary, но более низкий backend должен выбираться только по target Instruments.
- Active block resize/reflow использует conservative truncation marker вместо полного logical reflow anchor migration.
- В `SurfaceEvents` iteration 118 гарантирует PTY write-back path для emulator `PtyWrite` (включая DSR fixture); более широкая frontend-owned terminal event parity (`ColorRequest`, `TextAreaSizeRequest`, clipboard/title/bell) должна быть дополнительно проверена на target integration matrix, потому что она ранее частично принадлежала `TerminalView` frontend.
- `scripts/check.sh` имеет unrelated historical iteration-79 policy failure до native gates; его нельзя использовать как доказательство failure iteration-118 terminal architecture.

## Что важно для следующей итерации

1. Первое действие — native compile repair, если Rust выявит API/type/borrow ошибки, не меняя one-model architecture назад.
2. Подложить реальные шесть fallback TTF и подтвердить фактические renderer `FontId` для U+23E9/U+23F3/Braille/PUA.
3. Снять 60 fps frame-by-frame пользовательский Rich workload. Mixed top/bottom logical frames и disappearing Braille spinner должны исчезнуть.
4. Снять Instruments после one-model refactor. Если `paint_glyph/paint_emoji` остаются dominant, исследовать pinned GPUI scene internals и только затем делать narrow batching adapter.
5. Сравнить sustained Rich CPU с Warp: acceptance <=1.3x, инженерная цель 1.0–1.15x.
6. Отдельно проверить terminal frontend events и active resize/reflow; не смешивать эти hardening задачи с возвратом второго terminal model.
7. `current` не продвигать до успешных native target gates согласно project handoff rules.
