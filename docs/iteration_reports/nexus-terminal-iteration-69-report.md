# nexus-terminal iteration 69 report

## Статус

**PARTIAL**

Кандидат iteration 69 подготовлен на основе **точно выданного `nexus-terminal-iteration-68-result.zip`** и результатов target-Mac тестирования пользователя. Iteration 68 визуально стабилизировала Python/Rich-подобный animated output, но при таком workload Nexus занимает около 20% CPU против примерно 10% у Warp. При этом обычный скроллинг огромной истории и статичный серверный workload уже находятся близко к референсу, поэтому в этой итерации намеренно не менялись общие cadence, виртуализация списка, chunk size, cache limits или direct renderer.

Переданный `warp_v1_big.zip` использован только как **архитектурный референс**. Его код не смешивался с Nexus и не копировался. В Warp подтверждён полезный общий принцип: terminal transport/wakeup изменения обрабатываются, но последовательные wakeup-события коалесцируются так, чтобы не строить лишний кадр на каждое внутреннее уведомление.

Найден локальный аналог лишней работы в Nexus: iteration 68 уже могла принять промежуточный erase/partial-redraw snapshot, обновить bounded pending live state и получить `changed_from = None`, то есть визуальное представление фактически не изменилось. Несмотря на это, если viewport находился у live tail, pane всё равно делал `cx.notify()`. В результате GPUI строил и красил лишний кадр для каждой такой промежуточной публикации.

Исправление делает coalescing именно на границе **model update -> GPUI repaint**. Каждый ordered terminal snapshot по-прежнему принимается и мержится в semantic virtual model. Кадр пропускается только если после merge presentation не изменился и нет lifecycle/semantic/interaction причины для немедленного repaint. Все доступные dependency-free проверки проходят. Нативный Rust/GPUI gate на packaging-host выполнить невозможно: отсутствуют Cargo/rustc/rustfmt/Clippy/zsh, а хост не macOS. Поэтому `current` не заменён.

## Входные материалы и их роль

- `nexus-terminal-iteration-68-result.zip` -> **основной источник истины** iteration 69.
- Runtime-наблюдение пользователя -> **acceptance input**: визуальная стабильность iteration 68 устраивает, animated Python/Rich workload около 20% CPU, Warp около 10%; остальные performance-пути нельзя деградировать.
- `warp_v1_big.zip` -> **дополнительный архитектурный референс**, не patch и не источник файлов для Nexus. Исследованы terminal wakeup/throttle и bounded viewport принципы. Код Warp не переносился.
- Архитектурные решения iterations 59-68 -> обязательные correctness/performance инварианты.

## Что сделано

- Проведён узкий performance audit от PTY snapshot publication до GPUI `cx.notify()` без переписывания renderer/list architecture.
- Сопоставлен подход Warp к terminal wakeup coalescing с текущим Nexus pipeline. Перенесён только общий принцип: **lossless state progression, fewer redundant frames**.
- `sync_timeline_virtual_model` теперь возвращает `bool presentation_changed`:
  - `true`, если GPUI-visible virtual presentation/geometry реально изменилась;
  - `false`, если snapshot был принят, но iteration-68 quarantine оставил отображение прежним.
- Snapshot всегда присваивается и мержится до решения о repaint. PTY/terminal delta не выбрасывается и не пропускается.
- Для output-only snapshot у live tail `cx.notify()` больше не вызывается только потому, что viewport находится внизу. Tail repaint теперь требуется, когда `presentation_changed == true`.
- Lifecycle/semantic и явные interaction причины сохранили немедленный repaint:
  - session/block lifecycle;
  - clipboard/history/workspace/catalog/Git semantic refresh;
  - pending scroll-to-tail;
  - активное text selection;
  - активный block search.
- True no-op model publication больше не вызывает `recalculate_item_starts()`. Это убирает лишнюю variable-list geometry работу на промежуточном erase/partial-redraw кадре.
- Добавлена performance telemetry `snapshot_unchanged_presentation_updates`, чтобы на target Mac было видно, сколько ordered publications реально поглощено без лишнего GPUI frame.
- Добавлены Rust regression tests для repaint state-machine: unchanged live presentation at tail не repaint-ится, lifecycle/semantic/scroll/selection/search продолжают его форсировать.
- Добавлен dependency-free validator iteration 69, который фиксирует lossless merge-before-suppress, repaint policy, telemetry, неизменность snapshot cadence и iteration-59 performance invariants.
- Historical iteration-68 release metadata guard обновлён только для поддержки более поздней candidate iteration; его собственные архитектурные проверки не ослаблены.
- Перепроверены критичные performance constants и routing:
  - `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
  - `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
  - GPUI `ListState` остаётся единым scroll model;
  - display-first direct renderer остаётся normal path;
  - `SNAPSHOT_PUBLISH_NORMAL/MEDIUM/LARGE/HUGE` остаются 32/64/125/250 ms.
- Не введены новые timers, background queues, fixed FPS cap, whole-transcript materialization или `measure_all`.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` -> presentation-aware snapshot repaint policy, no-op geometry skip, performance telemetry и regression tests.
- `scripts/validate-iteration-68.py` -> historical project metadata guard допускает iteration > 68.
- `scripts/validate-iteration-69.py` -> dependency-free contracts для repaint coalescing и сохранения performance invariants.
- `scripts/check.sh` -> iteration-69 validator включён в стандартный pipeline.
- `docs/ITERATION_69_LIVE_PRESENTATION_REPAINT_COALESCING_2026-08-08.md` -> root cause, Warp architectural reference, границы изменения и target acceptance.
- `.llm/project.json` -> iteration/source/candidate/tests/limitations обновлены на 69.
- `.llm/decisions.md` -> зафиксирован принцип merge every PTY delta, repaint only changed presentation.
- `.llm/reports/nexus-terminal-iteration-69-report.md` -> этот отчёт внутри полного candidate tree.
- `CHANGELOG.md` -> запись `0.3.69`.
- `BUILD_AND_VALIDATION_NOTE.md` -> validation/release note iteration 69.
- `MANIFEST.sha256` -> пересчитан после окончательного формирования candidate tree.

## Архитектурные решения, важные для следующих итераций

- Authoritative terminal state и ordered snapshot stream не throttled и не dropped ради CPU. Coalescing допускается только после merge, на presentation/repaint boundary.
- Не следует снижать `SNAPSHOT_PUBLISH_*` cadence без target profiling. Эти интервалы уже ниже Warp wakeup ceiling и участвуют в responsiveness/large-output backpressure.
- Iteration-68 live-row quarantine остаётся механизмом визуальной стабильности. Iteration 69 лишь не repaint-ит промежуточное состояние, которое quarantine уже признала невидимым.
- `presentation_changed` должен означать реальное изменение GPUI-visible virtual model. Нельзя превращать его в proxy для факта прихода PTY bytes.
- Lifecycle, semantic side effects и явные interactive states имеют приоритет над CPU coalescing и должны wake pane немедленно.
- `ListState`, 24-row chunks, bounded cache 256 и direct renderer являются performance baseline iteration 59. Любые дальнейшие CPU-оптимизации должны сначала профилироваться и не обходить эти механизмы.
- Если после этой оптимизации CPU останется существенно выше Warp, следующий шаг должен быть Instruments attribution по frame build / canvas paint / shaping / projection, а не вслепую более агрессивный throttle.
- Warp source остаётся внешним reference material. Никакие исходники/лицензионно-зависимые реализации Warp не должны попадать в Nexus candidate tree.

## Проверки

| Команда / проверка | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | static repo contracts, 416 files финального candidate tree до manifest-пересчёта |
| `python3 scripts/validate-iteration-58.py` | passed | historical renderer contract |
| `python3 scripts/validate-iteration-59.py` | passed | 12/12, performance baseline |
| `python3 scripts/validate-iteration-60.py` | passed | 12/12 |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-62.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-63.py` | passed | 11/11 |
| `python3 scripts/validate-iteration-64.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-65.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-66.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-67.py` | passed | 10/10 |
| `python3 scripts/validate-iteration-68.py` | passed | 10/10 после historical metadata guard |
| `python3 scripts/validate-iteration-69.py` | passed | 10/10 |
| `python3 -m py_compile scripts/validate-iteration-68.py scripts/validate-iteration-69.py` | passed | Python syntax; generated `__pycache__` удалён перед packaging |
| `bash -n scripts/check.sh` | passed | check-runner syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | все dependency-free validations проходят; затем `cargo: command not found`, exit 127 |
| `cargo fmt --all -- --check` | not-run | cargo/rustfmt отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain отсутствует |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | Rust toolchain + target macOS GPUI runtime отсутствуют |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | zsh отсутствует |
| Source audit Warp reference | passed | reference archive распакован отдельно; в Nexus tree код Warp не копировался |
| Source-use audit новых helper/metrics | passed | новые production helper/metric имеют реальные call/read sites; warning suppression не добавлялся |
| `sha256sum -c MANIFEST.sha256` | passed | финальный candidate tree проверен после пересчёта manifest |
| Повторная распаковка итогового ZIP + `sha256sum -c MANIFEST.sha256` | passed | полный archive tree проверен повторно; build/cache/log-мусор отсутствует |

## Как собрать / запустить / проверить вручную

Из корня результата на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Dependency-free suite:

```bash
python3 scripts/static-validate.py
for n in {58..69}; do python3 scripts/validate-iteration-$n.py; done
```

Manual performance acceptance:

1. Запустить **тот же** Python/Rich workload, которым сравнивались iteration 68 (~20% CPU) и Warp (~10% CPU), при том же размере окна и максимально близком состоянии системы.
2. Сначала подтвердить correctness: не должны вернуться height/width flicker, исчезновение строк или нестабильность footer/down-control.
3. Сравнивать CPU на одинаковом устойчивом интервале, а не по одиночному пику Activity Monitor. Желательно дополнительно снять Instruments Time Profiler.
4. С `RUST_LOG=nexus=info` найти `pane performance sample` и сравнить:
   - `snapshot_updates`;
   - `snapshot_repaints`;
   - `snapshot_unchanged_presentation_updates`;
   - `terminal_direct_frame_ratio_pct`;
   - render/direct-paint timings.
5. Для Rich erase/redraw workload ожидается `snapshot_unchanged_presentation_updates > 0`. Если coalescing реально срабатывает, `snapshot_repaints` должно быть меньше `snapshot_updates` на участках с transient redraw publications.
6. Meaningful progress animation должна оставаться плавной. В коде нет нового искусственного 10/15/20 FPS cap.
7. Повторить iteration-59 huge-output scrolling fixture с сотнями тысяч строк. Проверить, что scroll smoothness, memory, 24-line chunks, 256 cache bound и direct-frame ratio не деградировали.
8. Повторить статичный server workload и idle workload. CPU не должен ухудшиться относительно iteration 68.
9. Повторить exact-bottom selection/scrollbar/context-menu tests и floating scroll-to-bottom control из iterations 65-68.

## Известные ограничения

- Packaging-host не способен подтвердить Rust compilation, rustfmt, Clippy `-D warnings`, Rust unit tests или macOS GPUI/Metal runtime.
- Заявленная цель около 20% -> около 10% CPU является target acceptance, а не гарантированным результатом этой среды. Здесь невозможно измерить Activity Monitor/Instruments для Nexus.
- Архитектурная причина подтверждена по source path: redundant `cx.notify()` существовал на presentation no-op snapshots. Реальная доля CPU, приходившаяся именно на эти кадры, требует target profiling.
- Warp reference показал coalescing принцип, но его абсолютные CPU/FPS характеристики нельзя механически переносить: renderer, app architecture и workload отличаются.
- Если workload не производит iteration-68 quarantined intermediate publications, новый counter останется близким к нулю и выигрыш этой конкретной оптимизации будет небольшим.
- Candidate не заменяет `/workspace/projects/nexus-terminal/current`, пока не пройдены native Rust + target-Mac gates.

## Что важно для следующей итерации

- Прислать полный `cargo run`, а при warning/error также полный `cargo check` и `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
- Для performance результата сообщить хотя бы три значения на одном workload: iteration 68 CPU, iteration 69 CPU, Warp CPU.
- Очень полезен один `pane performance sample` iteration 69 во время Rich animation. По `snapshot_updates / snapshot_repaints / snapshot_unchanged_presentation_updates / direct_frame_ratio` можно определить, попали ли мы в реальную горячую точку.
- Если CPU всё ещё около 20%, не усиливать throttle вслепую. Следующим материалом нужен Instruments Time Profiler на 10-20 секунд во время анимации, чтобы понять, доминирует ли GPUI frame construction, direct canvas paint, shaping, terminal projection или иной path.
- Любая следующая renderer optimization должна повторно проходить iteration-59 huge-history regression и iterations 65-68 interaction regression до продвижения `current`.
