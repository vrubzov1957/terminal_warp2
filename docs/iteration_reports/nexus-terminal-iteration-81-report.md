# Nexus Terminal — отчёт по iteration 81

## Статус: PARTIAL

Исходная реализация задания iteration 81 завершена в candidate `/workspace/projects/nexus-terminal/iteration-81-work`. Dependency-free source/contract checks проходят, включая новый iteration-81 validator `25/25`. Однако packaging host работает на Linux и не содержит Rust toolchain (`cargo`, `rustc`, `rustfmt`, `clippy`), `just` и `zsh`; попытка bootstrap через `rustup` не состоялась из-за DNS-ошибки `Could not resolve host: sh.rustup.rs`. Поэтому обязательные native Rust gates и реальная macOS/GPUI приёмка не выполнены. Candidate намеренно **не продвинут** в `/workspace/projects/nexus-terminal/current`.

## Источники и роли материалов

- **Основной архив / source of truth:** `archive_v80.zip`, SHA-256 `12af7b9aa143bbfacb6daaf8f837856ed61525edd0539857dffc49d8d3ebbf48`.
- **Дополнительный архитектурный материал:** `ch_roadmap_1-11.md`, SHA-256 `bbea9183ad587b14ca51b1d3aaafabceedb649adae764f413e463347d77f61c1`. Использован как продуктовый ориентир, не как альтернативный срез кода.
- **Визуальный reference:** `current-80-1.png`, SHA-256 `ce3677a48566882438ec19af00c8f910cbbd463054314b7968a944a84d805079`. Использован для composer/prompt alignment и titlebar/tab UX.
- Просмотрены последние отчёты iteration 71–80 и связанные архитектурные решения, чтобы не ломать уже принятые invariants Next Command, Cactus/Needle, Enhanced SSH, terminal renderer и input ownership.
- Другие архивы к candidate не применялись.

## Что сделано

### 1. Composer: wheel, placeholder и вертикальное выравнивание

- Удалено владение текстом `Run command` со стороны native `Input::placeholder`; placeholder теперь рисуется Nexus-слоем только когда draft пуст, нет Next Command/history ghost, нет Cactus tip и не активен Workspace Search.
- Исправлен конфликт, при котором `Run command` и zero-state next-command могли отображаться друг поверх друга.
- Проведён аудит pinned `gpui-component 0.5.1`: CodeEditor добавляет нижний scroll margin, из-за чего даже пустой/однострочный editor может иметь внутренний вертикальный scroll range. Bubble-handler родителя недостаточен, потому что Input может обработать wheel раньше.
- Для fitted composer (до лимита явных строк) добавлен bounds-scoped GPUI capture-phase wheel guard, который останавливает событие до Input. Draft выше row cap сохраняет native editor scrolling.
- Prompt marker и input теперь используют согласованные explicit height/font-size/line-height параметры, чтобы убрать заметный вертикальный сдвиг указателя относительно текста.

### 2. Emoji / grapheme width audit

- Production width algorithm не переписывался: iteration 70 уже использует terminal-cell width для extended grapheme cluster, а не длину UTF-8/количество Unicode scalar values.
- Сохранены и дополнительно зафиксированы dependency-free контрактом Rust regressions для нескольких сложных emoji подряд, включая ZWJ/skin-tone sequences; ожидаемые source cell columns остаются `[0, 2, 4]` и display width `6`.
- Если конкретный Python Rich case останется визуально неправильным после target-Mac проверки, следующий шаг — снять точные emitted PTY bytes/escape sequences и сравнить с эталонным fixture, не вводя второй competing width algorithm в Nexus.

### 3. Tab reorder против window drag

- Tab strip сохраняет существующий reorder state machine.
- Left mouse-down на tab теперь останавливает propagation до transparent-titlebar/native window drag и затем входит в `TabDragState`.
- Пустой `workspace-tab-gap` явно остаётся `WindowControlArea::Drag`, поэтому пустая шапка двигает окно, а tab drag переставляет tab.

### 4. Cactus online fallback

- Online fallback встроен **после** локального Cactus/Needle pipeline как escalation path, а не перед Needle.
- Network fallback разрешён только для **явного `Ctrl+Y`**. Automatic tips остаются полностью локальными и не создают скрытый provider traffic.
- Fallback запускается при local `NoMatch`, `Unavailable`, worker rejection и закрытии local result channel; последний случай теперь также классифицируется как model unavailability вместо зависшего состояния.
- При старте online path tip сразу показывает `Cactusing...`.
- Успешный результат показывает одну команду; `Tab` вставляет её в draft и не выполняет.
- Timeout/provider error/empty/malformed response показывают `Cactus couldn't find a command.`.
- Explicit `Ctrl+Y` скрывает passive history/Next Command ghost для текущего editor generation, чтобы progress/result Cactus не маскировался старой подсказкой.
- Добавлены cancellation/stale-generation checks и bounded response accumulation.
- Local session передаёт текущую platform/shell/CWD. Remote fallback разрешён только для Enhanced SSH с уже verified remote platform; Classic SSH не угадывает Linux.

### 5. Structured LLM command request

- Добавлен отдельный typed `AiTurnRequest::command_suggestion` поверх существующего AI transport, без нового template/Jinja dependency.
- В provider уходит структурированный JSON context: user request, platform, shell, CWD.
- Instruction требует ровно один JSON object с одним string field `command`; отсутствие уверенного/полного ответа представляется пустой командой и fail-closed парсером.
- Request timeout ограничен диапазоном 5–20 секунд, output — максимум 128 tokens, накопленный response — 8 KiB.
- Для OpenRouter preset используется JSON Schema response format; generic OpenAI-compatible profile сохраняет strict prompt + local JSON validation, чтобы не предполагать поддержку schema каждым совместимым endpoint.
- Выходной parser принимает только один непустой single-line command, отбрасывает дополнительные поля, multiline/NUL и oversized output.
- Возвращается **одна** команда, потому что текущий UX имеет один deterministic `Tab` acceptance target; multi-command ranking не добавлялся без отдельного UX.

### 6. AI provider profiles и Settings

- Добавлена коллекция именованных provider profiles: `name + kind + model + endpoint metadata`; поддержаны `OpenRouter` и `OpenAI-compatible`.
- Credentials по-прежнему хранятся через OS Keychain; portable TOML не содержит API key.
- Добавлены независимые optional selectors:
  - provider для main chat;
  - provider для Cactus online fallback;
  - `None` является допустимым состоянием для обоих.
- Legacy single-provider fields оставлены только как backwards-compatible main-chat fallback для старых config, пока новый provider list пуст.
- Settings разделены на `Review & search` и `AI & Cactus`.
- `Review & search`: Git Diff Viewer, word-level differences, Workspace Search file preview.
- `AI & Cactus`: AI assistance, Cactus tips, показ/скрытие footer hint `Ctrl+Y`, online fallback, список/add/remove providers, main/Cactus selectors, system prompt.
- Добавлен отдельный `workspace_search.show_preview` toggle без отключения самого поиска.

### 7. Validation / packaging hygiene

- Добавлен `scripts/validate-iteration-81.py`; текущий результат — `25/25 PASS`.
- `scripts/check.sh` запускает iteration-81 validator до Cargo gates.
- Historical validators 72/73/74/76/80 сделаны future-compatible только в своих iteration-specific metadata/source требованиях, потому что общий `check.sh` прогоняет всю историю; их функциональные invariants не отключены.
- `scripts/static-validate.py` защищает новый overlay-owned placeholder contract.
- `.gitignore` дополнен generated Cactus/intent training cache/venv/staging paths, чтобы они не попадали в result package.
- Обновлены project metadata, decisions, changelog, validation note и отдельный architecture note iteration 81.

## Изменённые/новые файлы

- `.gitignore` → исключены generated intent-training data/venv/staging artifacts из source/result package.
- `.llm/project.json` → project iteration 81, authoritative inputs, candidate path, commands и known limitations.
- `.llm/decisions.md` → зафиксированы local-first fallback, one-command contract, provider/config ownership, composer wheel capture и tab/window drag boundaries.
- `BUILD_AND_VALIDATION_NOTE.md` → добавлены iteration-81 validation/native/manual acceptance requirements.
- `CHANGELOG.md` → release notes `0.3.81`.
- `MANIFEST.sha256` → пересобран из финального source tree после очистки transient artifacts; сам manifest и исключённые generated/cache paths в собственный hash-list не входят.
- `config/nexus.example.toml` → Cactus toggles, named provider profiles/selectors, search preview; без plaintext secrets.
- `crates/nexus-ai/src/lib.rs` → structured command request/output modes, OpenRouter JSON Schema request, strict command parser.
- `crates/nexus-domain/src/config.rs` → provider profile model/selectors, Cactus hint/fallback flags, search preview config, validation/backwards compatibility.
- `crates/nexus-ui/src/pane.rs` → placeholder/wheel/alignment fix, explicit-only online Cactus state machine, fallback context/acceptance/failure behavior.
- `crates/nexus-ui/src/workspace.rs` → settings split, provider CRUD/selectors, main-chat provider resolution, tab/titlebar drag ownership.
- `scripts/check.sh` → iteration-81 validator added before native gates.
- `scripts/static-validate.py` → overlay placeholder source invariant.
- `scripts/validate-iteration-72.py` → historical metadata check made future-compatible.
- `scripts/validate-iteration-73.py` → source requirement remains strict only for iteration 73.
- `scripts/validate-iteration-74.py` → target log/source requirement remains strict only for iteration 74.
- `scripts/validate-iteration-76.py` → historical regression marker accepts equivalent current fixture instead of superseded exact source spelling.
- `scripts/validate-iteration-80.py` → metadata/source candidate gate accepts later iterations while remaining strict for iteration 80.
- `scripts/validate-iteration-81.py` → новый dependency-free iteration contract (25 checks).
- `docs/ITERATION_81_CACTUS_ONLINE_FALLBACK_INPUT_TABS_SETTINGS_2026-08-10.md` → архитектура/исследование/границы iteration 81.
- `docs/iteration_reports/nexus-terminal-iteration-81-report.md` → этот отчёт.

## Архитектурные решения, важные для следующих итераций

1. **Online Cactus — repair/escalation path, не primary router.** Сначала local TipGate/Family/Action/Cactus/Needle, затем optional network только после explicit user intent и local abstention/unavailability.
2. **Automatic tip остаётся local-only.** Набор текста сам по себе не разрешает отправку контекста внешнему LLM.
3. **Одна команда на один `Tab`.** Пока tip surface имеет один acceptance target, provider response не должен возвращать список alternatives.
4. **Typed Rust + serde_json вместо template runtime.** Для текущего небольшого stable schema отдельный Jinja/template dependency не нужен и создавал бы новый parser/config surface без продуктовой пользы.
5. **Provider profile metadata отделены от credentials.** ID профиля связывает config с Keychain; portable config не владеет secret.
6. **OpenRouter — preset поверх existing OpenAI-compatible transport.** Не создаётся второй HTTP/provider runtime; schema enforcement включается только там, где профиль явно поддерживает этот контракт.
7. **Remote platform нельзя угадывать.** Online command generation для SSH разрешён только при verified Enhanced SSH integration.
8. **GPUI capture phase — owner fitted-composer wheel.** Нельзя чинить one-line scroll post-factum bubble handler'ом после того, как nested Input уже изменил scroll state.
9. **Tab/window drag ownership разделён hit-test boundary.** Tab останавливает native titlebar propagation; только blank header areas являются `WindowControlArea::Drag`.
10. **Iteration-70 grapheme-cell width остаётся единственным terminal width authority.** Не добавлять Rich/Python-specific width workaround без byte-level reproduction.

## Проверки

| Команда | Результат | Причина / примечание |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | TOML/plist/local-dependency/source sanity и исторические contracts проходят. |
| `python3 scripts/validate-iteration-81.py` | passed | `25/25 PASS`. |
| `bash scripts/check.sh` | failed | Все dependency-free validators, включая 58–81, проходят; затем script останавливается на `cargo fmt` с `cargo: command not found` (exit 127). |
| `python3 -m compileall -q scripts tools/intent-training` | passed | Python tooling синтаксически компилируется; generated `__pycache__` затем удаляется из package tree. |
| `bash -n scripts/setup-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/prepare-cactus-needle.sh` | passed | Shell syntax. |
| `bash -n scripts/run-dev.sh` | passed | Shell syntax. |
| `bash -n scripts/dev-macos.sh` | passed | Shell syntax. |
| `bash -n scripts/package-macos.sh` | passed | Shell syntax. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax. |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют на host. |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` отсутствуют на host. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy` отсутствуют на host. |
| `cargo test --workspace --all-features` | not-run | `cargo`/`rustc` отсутствуют на host. |
| `cargo build -p nexus-app --release` | not-run | `cargo`/`rustc` отсутствуют на host. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует на host. |
| `just run` / `just dev` | not-run | `just`, Rust toolchain и macOS GPUI runtime отсутствуют. |
| temporary `rustup` bootstrap | failed | `curl: (6) Could not resolve host: sh.rustup.rs`; toolchain скачать невозможно. |
| live OpenRouter/OpenAI-compatible fallback request | not-run | Result package не должен содержать тестовые secrets; native UI/provider acceptance оставлен target environment. |
| macOS GPUI visual/manual acceptance | not-run | Packaging host Linux, AppKit/macOS titlebar behavior недоступны. |

## Как собрать / запустить / проверить вручную

Repository pins Rust `1.97.1` с `rustfmt` и `clippy` в `rust-toolchain.toml`.

### Native gates

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

### Подготовить Cactus и запустить development build

```bash
./scripts/prepare-cactus-needle.sh
just run
```

Для native macOS development bundle:

```bash
just dev
```

Release build:

```bash
cargo build -p nexus-app --release
```

Полный repository QA:

```bash
bash scripts/check.sh
```

### Manual macOS acceptance iteration 81

1. Empty composer: wheel/trackpad над `Run command` не должен двигать внутренний input; одна введённая строка ведёт себя так же.
2. Multiline draft выше трёх строк должен сохранять внутренний editor scroll.
3. Empty draft + Next Command: видна только suggestion, `Run command` под ней отсутствует.
4. Prompt marker визуально центрирован по строке текста при штатном terminal font/line-height.
5. Drag tab через соседние tabs переставляет tab и не двигает окно; drag пустого header gap двигает окно.
6. `Ctrl+Y` + уверенный local Cactus: online provider не вызывается; `Tab` вставляет local command без execute.
7. `Ctrl+Y` + local no-match/unavailable + enabled fallback/provider: сначала `Cactusing...`, затем одна команда; `Tab` вставляет её без execute.
8. Provider timeout/empty/malformed/error: `Cactus couldn't find a command.`; никакого auto-execute/auto-failover.
9. Automatic Cactus/Next Command при обычном typing не делает network request.
10. Settings: добавить OpenRouter и OpenAI-compatible profiles, удалить один, переключить Main chat/Cactus selectors через `None`, проверить persistence после restart.
11. Toggle `Show Ctrl+Y Cactus hint` скрывает только footer affordance, не сам explicit hotkey; `Cactus command tips` отключает Cactus surface; online fallback toggle отдельно контролирует network escalation.
12. Toggle Workspace Search file preview выключает preview, но поиск остаётся работоспособным.
13. Enhanced SSH использует verified remote platform; Classic SSH не запускает online Cactus generation на guessed Linux.
14. Запустить существующий complex-emoji fixture/приложение с `🧑🏿‍🦰👩‍🦲🧔🏿‍♂️` и проверить визуальные cell positions.

## Известные ограничения

- Native Rust compiler/fmt/clippy/tests не подтверждены на этом host. Возможные compile/fmt/clippy ошибки нельзя выдавать за отсутствующие до target-Mac gate.
- Реальное GPUI поведение composer wheel capture, prompt vertical alignment и macOS titlebar/tab drag требует визуальной/interaction проверки на macOS.
- OpenRouter JSON Schema зависит от модели, поддерживающей structured output; provider/model error fail-closed в Cactus failure tip, автоматического failover на другой provider нет.
- Generic OpenAI-compatible endpoint получает strict JSON instruction и local parser, но schema transport не навязывается, потому что совместимые endpoints различаются по support `response_format`.
- Provider add UI в iteration 81 требует API key. Domain/transport уже поддерживает `require_api_key = false`, но отдельный UI switch для keyless local OpenAI-compatible endpoint ещё не добавлен.
- Online Cactus intentionally explicit-only; automatic recommendations остаются local-only даже при включённом fallback.
- Classic Remote не получает guessed OS. Online fallback для remote требует verified Enhanced SSH platform.
- Emoji algorithm не менялся; остающийся Rich/Python-specific визуальный дефект потребует exact PTY-byte reproduction перед изменением terminal width logic.
- `/workspace/projects/nexus-terminal/current` не создан/не обновлён, потому что promotion gate требует успешной native проверки.

## Что важно для следующей итерации

1. На target Mac сначала выполнить `cargo fmt/check/clippy/test`, затем `just dev` и manual acceptance выше; прислать полный output, если есть compile/Clippy/runtime deviations.
2. Не менять local-first Cactus escalation boundary при исправлении возможных provider/runtime проблем: automatic path не должен уходить в сеть.
3. Если Rich/emoji issue воспроизводится после native checks, сохранить exact command + captured PTY bytes/OSC/CSI sequence и минимальный screenshot before/after; не вводить scalar-count workaround.
4. Если нужен локальный keyless OpenAI-compatible server, добавить явный `Require API key`/authentication mode в provider form, используя уже существующий domain flag, а не special-case endpoint string.
5. После успешной target-Mac проверки можно promotion candidate в `current`; до этого iteration 81 остаётся отдельным full-source result archive.
