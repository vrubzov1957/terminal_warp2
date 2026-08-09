# Nexus Terminal — Iteration 74 report

## Статус

**PARTIAL**

Iteration 74 выполнена поверх candidate iteration 73, который пользователь реально запустил на macOS. `it73log.md` принят как дополнительный runtime-материал, а не как альтернативный срез кода. Лог локализует Cactus-регрессию однозначно: eligibility/debounce/retrieval работают и выбирают `net.ping`, но backend не находит `NEXUS_CACTUS_LIBRARY`/`NEXUS_NEEDLE_MODEL`; затем три `Unavailable` ошибочно открывают 60-секундный circuit breaker. Исправлен именно lifecycle/runtime path, а не рабочая семантическая эвристика.

Также реализованы требуемые Esc semantics для Cactus tip, красный `Interrupt` именно в pinned running-command bar и настоящий GPUI native application menu для macOS application ownership.

Статус остаётся PARTIAL, потому что packaging host Linux не содержит Rust toolchain/`just`/`zsh` и не может запустить AppKit/GPUI macOS target. Dependency-free проверки и shell-script contracts пройдены; candidate не продвигается в `/workspace/projects/nexus-terminal/current` до target-Mac `fmt/check/clippy/test/run` и визуального/manual acceptance.

## Источник и роль материалов

- **Основной исходный срез:** `/workspace/projects/nexus-terminal/iteration-73-work` — предыдущий candidate, который пользователь явно тестировал. Новый основной архив в iteration 74 не предоставлялся.
- **Доп. материал:** `it73log.md` — target-Mac лог `just run` / runtime behavior iteration 73.
  - SHA-256: `badcb2a7ef71a2a1fe330169a5507393403ffba828013af081b07a8afecdcf78`
  - Роль: локализация Cactus runtime regression и подтверждение того, что iteration-73 код собирался/запускался на пользовательском Mac.
- Предыдущие `ch_cactus.md`, roadmap и iteration-72 материалы используются только через уже принятые iteration-72/73 архитектурные решения; новый альтернативный код из них не смешивался.

## Что сделано

### 1. Починен реальный источник исчезновения Cactus tip

Проблема была не в новой Ping/SSH eligibility logic. В пользовательском логе видно последовательность:

- natural-language draft проходит debounce;
- retriever формирует `candidates=["net.ping"]`;
- worker начинает Cactus/Needle inference;
- runtime discovery отвечает, что библиотека/модель не заданы и нужно выполнить setup;
- последующие запросы уже получают `Cactus runtime is unavailable for this process`;
- после трёх таких ответов открывается 60-second circuit breaker.

Причина lifecycle-регрессии: iteration-72 setup хранил скачанный zip и Cactus source/build в `$HOME/.cache/nexus-terminal/cactus`, но финальные Needle model/runtime copies существовали только в gitignored `assets/...`. При замене исходников архивом эти working-tree artifacts исчезали, хотя пользователь уже подготавливал Cactus раньше.

Исправление:

- durable cache теперь имеет явные stable paths:
  - `.../cactus/models/needle-cq4/`;
  - `.../cactus/runtime/<platform>/<arch>/...`;
- `scripts/setup-cactus-needle.sh` после pin/hash verification пишет сначала durable copy, затем disposable gitignored staging в `assets/...`;
- новый `scripts/prepare-cactus-needle.sh` перед запуском восстанавливает staging из durable cache;
- для существующих iteration-72 caches он умеет:
  - повторно проверить pinned Needle zip SHA-256 и восстановить model;
  - проверить exact Cactus git revision старого `cactus-src` и мигрировать уже собранную native library;
- восстановление старого local cache не делает network download/build и не принимает лицензию за пользователя;
- fresh acquisition по-прежнему требует explicit `LICENSE-CACTUS` consent;
- обычный `just run` теперь идёт через `scripts/run-dev.sh`, который сначала выполняет recovery/preparation и только затем `cargo run`;
- отказ/отсутствие fresh Cactus setup не блокирует сам терминал: Nexus запускается без optional tip feature.

Таким образом пользователь, который уже готовил Cactus в iteration 72/73, не должен повторно вручную задавать `NEXUS_CACTUS_LIBRARY`/`NEXUS_NEEDLE_MODEL` после каждого source archive update.

### 2. Runtime discovery знает durable cache

`nexus-cactus-runtime` теперь ищет модель/runtime не только в env override, app bundle и repository staging, но и в persistent Nexus Cactus cache (`NEXUS_CACTUS_CACHE`, затем XDG/HOME default).

При этом raw legacy `cactus-src` runtime намеренно не загружается напрямую из Rust discovery. Его сначала проверяет migration script по exact pinned git revision и только затем переносит в stable runtime cache. Это сохраняет ABI/pinning boundary.

### 3. Backend больше не «умирает навсегда» после одной пропажи runtime

Iteration 73 ставила `permanently_unavailable=true` после первого `Unavailable/Initialization`. Даже если пользователь затем восстановил runtime/model, до restart Nexus его уже не видел.

Теперь backend:

- хранит короткий rediscovery cooldown;
- повторно пробует обнаружить runtime/model;
- после появления artifacts логирует реальные paths и продолжает работу без restart;
- не создаёт concurrent model instances — existing one-worker ownership сохранён.

### 4. Missing optional runtime больше не открывает 60-секундный circuit breaker

`IntentTipResult::Unavailable` исключён из model-health strikes.

Circuit breaker остаётся для реально медленного/ошибочного inference path, но отсутствие optional installation не считается «три model failures подряд». Это прямо закрывает observed behavior из `it73log.md`, где после трёх missing-runtime запросов tip pipeline замолкал на 60 секунд.

### 5. `Esc` полностью владеет dismissal Cactus tip

Добавлен explicit dismissal latch:

- Esc при `Ready` tip закрывает его;
- Esc во время `Debouncing` / `InFlight` отменяет pending presentation, чтобы tip не появился сразу после нажатия;
- после Esc тот же текст не запускает tip заново из-за focus event или semantic/editor snapshot refresh;
- re-arm происходит только на реальном `InputEvent::Change` composer;
- async debounce/result path дополнительно проверяет latch, поэтому stale/pending result не может воскресить dismissed tip;
- footer hint при visible tip теперь явно показывает `Esc dismiss`.

Приоритет более верхних transient surfaces сохранён: открытый picker/search/menu сначала получает свой старый Escape behavior.

### 6. Исправлен именно pinned `Interrupt`

В iteration 73 был покрашен другой `Interrupt` path (`interrupt-inline-capture`), а фактически наблюдаемый pinned running-command bar всё ещё создавал кнопку через нейтральный `action_button`.

Теперь `interrupt-running-command` использует существующий `interrupt_action_button`:

- idle text — `Palette::danger()` с мягкой opacity;
- hover — `Palette::danger_soft()` + danger text;
- interrupt action/lifecycle не менялись.

### 7. macOS получает настоящий native GPUI application menu

Iteration 73 добавила только `cx.activate(true)` после открытия окна. Этого оказалось недостаточно при `cargo run`: пользователь по-прежнему видел menu bar предыдущего приложения.

Iteration 74 следует native lifecycle из GPUI 0.2.2 `set_menus` example:

1. инициализируется GPUI/component layer;
2. `cx.activate(true)` делает приложение foreground owner;
3. регистрируется native Quit action;
4. через `cx.set_menus(...)` устанавливается application menu с именем **Nexus Terminal**, системным **Services** и **Quit Nexus Terminal**;
5. только затем открывается первое окно.

Reopen activation сохранён. Raw AppKit, frameless window, custom traffic lights или новая native dependency не добавлялись.

### 8. `just dev` / macOS packaging больше не теряют подготовленный Cactus

`dev-macos.sh` и `package-macos.sh` теперь сначала вызывают recovery/preparation path, затем при наличии staged artifacts копируют model/runtime в `.app` resources вместе с license notices.

Это устраняет разницу, при которой release packaging умел bundle Cactus, а dev bundle — нет.

### 9. Не затронуто несвязанное

Сохранены:

- iteration 59: 24-line output chunks, 256-item viewport cache, GPUI `ListState`, direct renderer;
- iteration 69: ordered/lossless snapshot merge и no-op repaint coalescing;
- iteration 71: Right Arrow принимает только contextual/history ghost;
- iteration 73: Tab принимает current validated Cactus tip до completion и не выполняет command;
- Cactus typed recipe/rendering authority: Needle выбирает action/arguments, Nexus рендерит shell text;
- no cloud handoff / no Python inference sidecar / no runtime HTTP server.

## Изменённые / новые файлы

| Путь | Что и зачем |
|---|---|
| `.llm/project.json` | Iteration 74 source/candidate metadata, target-Mac log lineage, updated checks/limitations. |
| `.llm/decisions.md` | Durable Cactus cache, retryable availability, Esc latch, pinned Interrupt и native GPUI menu decisions. |
| `BUILD_AND_VALIDATION_NOTE.md` | Iteration-74 acceptance gates и exact target-Mac reproduction/verification path. |
| `CHANGELOG.md` | Release entry `0.3.74`. |
| `Justfile` | `run` routed through resilient dev launcher; `setup-cactus` uses license-aware preparation path. |
| `MANIFEST.sha256` | Regenerated final repository integrity manifest after iteration-74 changes (manifest excludes itself/generated build caches). |
| `assets/models/README.md` | Durable cache vs disposable model staging documented. |
| `assets/cactus/README.md` | Durable runtime cache/staging lifecycle documented. |
| `third_party/cactus/README.md` | Normal `just run` recovery, fresh setup/license boundary and persistent paths documented. |
| `crates/nexus-cactus-runtime/src/lib.rs` | Persistent-cache discovery + clearer recovery diagnostic. |
| `crates/nexus-local-intent/src/backend.rs` | Removed process-permanent unavailability; bounded runtime rediscovery without restart. |
| `crates/nexus-local-intent/src/worker.rs` | `Unavailable` no longer counts toward slow/error circuit breaker. |
| `crates/nexus-local-intent/src/eligibility.rs` | Added explicit `Dismissed` suppress reason for Esc contract. |
| `crates/nexus-app/src/main.rs` | Native GPUI application menu/Services/Quit installed after activation and before first window. |
| `crates/nexus-ui/src/pane.rs` | Esc dismissal latch/async guards/footer hint; actual pinned `Interrupt` uses danger helper. |
| `scripts/setup-cactus-needle.sh` | Durable model/runtime cache written after existing pin/hash/license gates. |
| `scripts/prepare-cactus-needle.sh` | New recovery/migration + explicit fresh-consent orchestration. |
| `scripts/run-dev.sh` | New normal developer launcher: prepare/recover Cactus, then `cargo run`. |
| `scripts/dev-macos.sh` | Recovery + Cactus/model/license resources in dev `.app`. |
| `scripts/package-macos.sh` | Recovery before package resource decision. |
| `scripts/check.sh` | Iteration-74 validator and new shell-script syntax checks. |
| `scripts/validate-iteration-73.py` | Historical metadata check made forward-compatible for iteration >73. |
| `scripts/validate-iteration-74.py` | New dependency-free regression/architecture contracts. |
| `docs/iteration_reports/nexus-terminal-iteration-74-report.md` | Этот отчёт. |

## Архитектурные решения, важные для следующих итераций

1. **Cactus generated artifacts имеют durable cache + disposable staging.** Никогда снова не делать gitignored repository directory единственным местом prepared model/runtime.
2. **Fresh acquisition и cache recovery — разные authority events.** Recovery может быть автоматическим; download/build Cactus остаётся explicit license-gated.
3. **Optional dependency absence не является model-health failure.** Circuit breaker защищает от плохого/медленного inference, а не от отсутствующей installation.
4. **Backend availability должна быть recoverable без restart.** Особенно для optional native resources, которые могут появиться после запуска.
5. **Esc suppression привязан к text-edit boundary, а не `editor_generation`.** Generation может меняться от non-input refresh; пользовательское dismissal должно оставаться предсказуемым.
6. **macOS app identity/menu ownership решается через GPUI native menus.** Не вводить raw AppKit/custom titlebar, пока framework contract достаточен.
7. **Pinned `Interrupt` и inline-capture `Interrupt` — разные render locations, но используют один danger helper.** Проверять конкретный пользовательский surface.
8. **Candidate остаётся неповышенным без target-Mac gate.** Dependency-free/static validation не доказывает AppKit behavior или Rust compilation.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | **passed** | Static repository/TOML/plist/source sanity. |
| `python3 scripts/validate-iteration-58.py` … `python3 scripts/validate-iteration-73.py` | **passed** | Historical architecture contracts preserved before iteration metadata promotion. |
| `python3 scripts/validate-iteration-74.py` | **passed** | 12/12 iteration-74 source/lifecycle contracts. |
| `python3 -m compileall -q scripts` | **passed** | Python tooling parses; generated `__pycache__` removed before packaging. |
| `bash -n scripts/setup-cactus-needle.sh` | **passed** | Shell syntax after durable-cache changes. |
| `bash -n scripts/prepare-cactus-needle.sh` | **passed** | Shell syntax. |
| `bash -n scripts/run-dev.sh` | **passed** | Shell syntax. |
| `bash -n scripts/dev-macos.sh` | **passed** | Shell syntax. |
| `bash -n scripts/package-macos.sh` | **passed** | Shell syntax. |
| synthetic persistent-cache recovery smoke | **passed** | Temp durable model/runtime cache was restored into gitignored staging with no network/native runtime; staging fixture was removed afterwards. |
| `cargo fmt --all -- --check` | **not-run** | `cargo` unavailable on packaging host. |
| `cargo check --workspace --all-targets --all-features` | **not-run** | `cargo` unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **not-run** | `cargo`/Clippy unavailable. |
| `cargo test --workspace --all-features` | **not-run** | `cargo` unavailable. |
| `cargo build -p nexus-app --release` | **not-run** | `cargo` unavailable. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | **not-run** | `zsh` unavailable. |
| `just run` | **not-run** | `just`, Rust toolchain and macOS AppKit target unavailable on packaging host. |

## Как собрать / запустить / проверить вручную

### Обычный target-Mac запуск

Из корня iteration-74 repository:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features

RUST_LOG='nexus=info,nexus::cactus=debug,nexus::intent_tip=debug' just run
```

Если Cactus уже подготавливался на этой машине в iteration 72/73, дополнительных env vars быть не должно: `just run` сам восстановит pinned artifacts из persistent cache.

На полностью свежей машине recovery script объяснит license gate. После review можно явно разрешить fresh setup:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
```

После этого обычный `just run` не требует повторной ручной установки.

### Manual acceptance — Cactus

1. Запустить `just run` на машине, где iteration 72/73 Cactus ранее работал.
2. В startup/pre-inference logs убедиться, что больше нет старого `set NEXUS_CACTUS_LIBRARY/NEXUS_NEEDLE_MODEL ...` для уже подготовленной cache.
3. Ввести `пропингуй адрес 8.8.8.8`.
4. Ожидаемая цепочка: eligible → `net.ping` → runtime/model initialization/ready → `cactus_complete` → validated tip.
5. Убедиться, что три быстрых запросa при реально отсутствующем optional runtime **не** приводят к `circuit breaker opened` только из-за `Unavailable`.
6. При visible tip нажать `Esc`: tip исчезает.
7. Ничего не менять, переключить focus/подождать — tip не должен воскреснуть.
8. Изменить хотя бы один символ — после debounce новый tip снова разрешён.
9. `Tab` при visible tip по-прежнему только вставляет command; Enter выполняет отдельно.

### Manual acceptance — macOS window/application

1. Сделать активным другое приложение и запомнить его menu bar.
2. Запустить Nexus через `just run`.
3. Сразу после появления окна верхняя macOS menu bar должна показать **Nexus Terminal**, а не имя предыдущего приложения.
4. Проверить кликабельность application menu, **Services**, **Quit Nexus Terminal**.
5. Проверить native close/minimize/zoom и обычный drag/resize — они должны остаться системными.
6. Повторить reopen после закрытия последнего Nexus window.

### Manual acceptance — pinned Interrupt

1. Запустить long-running command, чтобы появился pinned command bar.
2. Проверить, что текст `Interrupt` мягко красноватый в idle.
3. Hover должен использовать soft-danger background без яркой/чужой палитры.
4. Нажатие должно по-прежнему отправлять прежний interrupt action.

## Известные ограничения

- Packaging host не имеет Rust toolchain и не может подтвердить compile/Clippy/tests для новых Rust changes.
- Packaging host не macOS; GPUI native menu ownership и фактический цвет `Interrupt` требуют target-Mac runtime acceptance.
- Реальная Cactus v2.0.1 dylib + Needle CQ4 initialization/inference не запускается здесь; iteration-74 recovery logic проверяется отдельно без native model execution.
- Model/runtime binaries остаются вне source archive по принятому license/distribution boundary. Функциональность нормального `just run` теперь зависит от persistent cache recovery или explicit fresh setup, а не от случайно сохранённых gitignored files в repo.
- Future-incompat warnings `block v0.1.6` / `proc-macro-error2 v2.0.1`, видимые в пользовательском Cargo output, относятся к upstream dependencies и не являются текущим compile failure; dependency upgrade не выполнялся без отдельного необходимости/compatibility audit.

## Что важно для следующей итерации

1. Сразу выполнить target-Mac `cargo fmt/check/clippy/test` на iteration 74 и исправить любые реальные compile/lint failures, если GPUI menu API или новые paths проявят target-specific issue.
2. Проверить `just run` именно после распаковки нового result archive на той же машине — это основной regression test durable Cactus cache.
3. Подтвердить реальные log markers `Cactus Needle model initialized` / `cactus_complete finished` и отсутствие 60-second breaker при installation absence.
4. Проверить Esc в трёх состояниях: Ready, Debouncing, InFlight.
5. Проверить macOS global menu bar ownership при запуске из terminal, при reopen и после переключения между приложениями.
6. Только после этих gates продвигать iteration 74 в `/workspace/projects/nexus-terminal/current`.
