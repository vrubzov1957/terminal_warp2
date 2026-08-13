# nexus-terminal — iteration 113 report

## Статус: PARTIAL

Iteration 113 реализует весь согласованный scope из `nexus-terminal-next-iteration-research-architecture.md` поверх полного состояния iteration 112. Runtime-код не продвигается в `/workspace/projects/nexus-terminal/current`, потому что на packaging-host отсутствует Rust/macOS toolchain и поэтому обязательные native Rust/GPUI gates не могут быть подтверждены здесь.

### Входы итерации

- Основная база: `nexus-terminal-iteration-112-result.zip` (`SHA-256 a7ea15a811cac1954e8c9274f3689404a8d47a96b82c60f7f0ceb38b27569d9d`).
- Обязательный архитектурный план: `nexus-terminal-next-iteration-research-architecture.md` (`SHA-256 c761b9cf3daf23580c82fd20c7fe4f7d63f59ffcd5972e10c7bc1df375244ef1`).
- UI/runtime свидетельство: `current-112-1.png` (`SHA-256 9afdafcf1a4f320a5b4cb25e932e60102faa9bb9aa1870834e67ec67f820e371`).
- Warp source tree использован только как reference architecture; код из него не переносился как патч.

## Что сделано

1. **Workspace Search path semantics.** Path provider по-прежнему работает только по leaf-name, но arbitrary subsequence fuzzy fallback удалён. Поиск стал case-insensitive contiguous-token matching: `func` может находить `function_*`, а `drea` больше не собирается из разрозненных букв имени. Parent directory остаётся только вторичной строкой и не участвует в path matching/ranking.
2. **Workspace Search `TAB` affordance.** Для строки с несколькими in-file matches добавлен компактный accent `TAB` badge непосредственно перед `n/N`; существующая modal Tab-навигация не заменена и не запускает повторный filesystem search.
3. **Next Command lifecycle.** Transient `DraftBusy` и `PromptUnavailable` больше не делают completed block безвозвратно consumed. Prediction re-arm привязан к semantic editor/prompt lifecycle, без polling loop. Постоянные suppressions (private/incognito/sensitive/non-user/disabled) остаются terminal.
4. **Next Command persistence.** History schema поднята до v5 и получила derived contextual `A → B` transition statistics. Счётчики переживают restart, разделяют local/remote и lineage/context, очищаются вместе с history scope и не строятся из приватных/исключённых команд.
5. **Terminal grapheme/cell geometry.** `StyledRun` переносит authoritative per-grapheme cell widths из terminal model в UI. Renderer shape-ит полный grapheme/emoji sequence, но terminal wrapping больше не переоценивается по bitmap/shaped width. Отдельно обработан late VS16 на правой границе строки.
6. **Emoji/fallback diagnostics.** Добавлен opt-in `NEXUS_TERMINAL_GLYPH_TRACE`, который логирует codepoints/model width/font selection без сырых terminal strings; это позволяет на macOS отличить width defect от platform font fallback.
7. **Rich high-frequency redraw.** DEC private mode `?2026` используется как synchronized-output presentation boundary: PTY bytes продолжают немедленно менять authoritative model, промежуточные snapshots подавляются, close публикует coherent frame, а 100 ms watchdog не позволяет зависнуть при повреждённом producer. Нормальная snapshot cadence выровнена до 16/24/33/33 ms по классам нагрузки.
8. **Running block selection.** Общий predicate запрещает whole-block selection для текущего running block во всех mouse/range/modifier paths; обычное text selection внутри terminal output не запрещено.
9. **System monospace font catalog.** Hard-coded список terminal fonts заменён на кэшируемый catalog renderer-доступных system families. Monospace probing идёт инкрементально небольшими batches вне render path, а Settings selector стал searchable.
10. **Hack default/font slots.** Добавлены четыре стабильных bundle slots `Hack-Regular/Bold/Italic/BoldItalic.ttf`. На packaging-host реальные TTF скачать не удалось, поэтому в соответствии с явным разрешением пользователя они оставлены нулевыми placeholders. Empty payload никогда не передаётся font loader. Неизменённая пользователем конфигурация предпочитает `Hack`; если Hack реально недоступен, runtime использует Menlo fallback без записи этой подмены как manual choice. После замены placeholders на реальные Hack или появления системного Hack дефолт автоматически становится Hack. Manual font selection помечается `font_family_customized=true` и сохраняется.
11. **Line height.** Существующая доменная настройка получила Settings stepper `±0.05` в bounded range и explicit reset к 1.18; изменение распространяется на открытые panes через существующий config-apply path.
12. **Coherent `Cmd+=` / `Cmd+-` zoom.** Shortcut теперь изменяет общий appearance zoom, а не только пару font-size полей. Terminal/UI typography, GPUI rem и основные размеры top bar/tabs/icons/mascot масштабируются из одного zoom. PTY geometry продолжает пересчитываться обычным bounded resize path после изменения конфигурации.
13. **Updater foundation.** Добавлен отдельный crate `nexus-update` с typed manifest/state machine/source/installer boundaries, platform+arch/channel/schema/downgrade/hash/signature gates, staging/cleanup и managed-package policy. Production endpoint не выдуман, auto-apply не включён, default policy — Manual, а Settings показывает disabled foundation state при пустом signed endpoint.
14. **Regression/observability fixtures.** Добавлены regression cases для contiguous path matching, transition persistence, VS16/right-edge/multi-emoji geometry и representative Rich synchronized-output fixture. Historical source validators, затронутые изменением архитектурных контрактов, обновлены только на forward-compatible формы без ослабления соответствующих инвариантов.

## Изменённые/новые файлы

- `Cargo.toml` → подключён workspace crate `nexus-update`.
- `Cargo.lock` → зарегистрирован локальный workspace package/dependency graph для updater foundation.
- `config/nexus.example.toml` → новые font customization/update config defaults.
- `.llm/project.json` → iteration 113, candidate/source hashes, команды проверок и ограничения.
- `.llm/decisions.md` → решения iteration 113 по search, Next Command, terminal geometry, fonts, zoom и updater.
- `BUILD_AND_VALIDATION_NOTE.md` → validation notes iteration 113.
- `CHANGELOG.md` → release note `0.3.113`.
- `assets/fonts/hack/Hack-Regular.ttf` → zero-byte replacement slot для реального Hack Regular.
- `assets/fonts/hack/Hack-Bold.ttf` → zero-byte replacement slot для реального Hack Bold.
- `assets/fonts/hack/Hack-Italic.ttf` → zero-byte replacement slot для реального Hack Italic.
- `assets/fonts/hack/Hack-BoldItalic.ttf` → zero-byte replacement slot для реального Hack Bold Italic.
- `assets/fonts/hack/manifest.toml` → стабильные face paths/metadata.
- `assets/fonts/hack/README.md` → правила замены placeholders и runtime fallback.
- `assets/fonts/hack/LICENSE-NOTICE.md` → место/требование для license notice при добавлении реальных font binaries.
- `crates/nexus-update/Cargo.toml` → manifest нового updater foundation crate.
- `crates/nexus-update/src/lib.rs` → typed state machine, manifest validation, staging/apply boundaries и unit contracts.
- `crates/nexus-ui/Cargo.toml` → dependency на `nexus-update`.
- `crates/nexus-app/src/main.rs` → безопасная optional registration bundled Hack и zoom-aware theme bootstrap.
- `crates/nexus-domain/src/config.rs` → Hack preference/customization marker, effective zoom sizes и update config.
- `crates/nexus-domain/src/style.rs` → authoritative `StyledRun.cell_widths`.
- `crates/nexus-history/src/lib.rs` → persistent contextual transition statistics schema/service/clear semantics/tests.
- `crates/nexus-session/src/session.rs` → synchronized-output snapshot publication + frame-like cadence/watchdog.
- `crates/nexus-terminal/src/projection.rs` → DEC 2026 state/use и Rich synchronized fixture contract.
- `crates/nexus-terminal/src/transcript.rs` → grapheme cell-width ownership, VS16/right-edge handling и regressions.
- `crates/nexus-ui/src/pane.rs` → TAB badge, Next Command retry, model-owned glyph width consumption/trace, running-block selection policy, effective terminal zoom.
- `crates/nexus-ui/src/workspace.rs` → cached system font catalog/search, Hack runtime fallback, line-height Settings, coherent chrome zoom, updater foundation status.
- `crates/nexus-workspace-search/src/lib.rs` → contiguous leaf-name path matching и tests.
- `tests/fixtures/rich-synchronized-emoji.ans` → representative DEC 2026 + Rich-style emoji redraw fixture.
- `docs/ITERATION_113_TERMINAL_PRESENTATION_FONTS_NEXT_COMMAND_UPDATE_FOUNDATION_2026-08-13.md` → implementation/architecture note.
- `docs/iteration_reports/nexus-terminal-iteration-113-report.md` → этот отчёт.
- `scripts/check.sh` → iteration 113 validator включён до native Rust gates.
- `scripts/static-validate.py` → forward-compatible architecture contracts для нового zoom/updater layout.
- `scripts/validate-iteration-69.py` → принимает новую frame cadence/sync watchdog и forward candidate path.
- `scripts/validate-iteration-81.py` → принимает effective terminal font size abstraction.
- `scripts/validate-iteration-113.py` → dependency-free contracts iteration 113.

## Архитектурные решения, важные для следующих итераций

- **Terminal geometry остаётся model-owned.** UI может shape-ить glyph/emoji любым platform renderer, но не определяет terminal cell count по pixel advance.
- **DEC 2026 — presentation transaction, а не ingest buffer.** PTY stream никогда не задерживается и не складывается в новый unbounded byte buffer; ограничивается только snapshot publication.
- **Next Command transition index — derived history data.** Он наследует privacy/clear boundaries history и не хранит output. `repeated_count` отдельной команды не используется как ложная частота A→B.
- **System font discovery кэшируется.** Enumeration/probing запрещены в per-frame render path. Manual font preference отделена от runtime fallback отдельным marker.
- **Hack slots могут быть пустыми только как development/package placeholders.** Loader обязан пропускать empty payload. Для публичной дистрибуции реальные TTF должны сопровождаться проверенной лицензией/NOTICE и provenance.
- **Zoom один на application chrome.** Font size остаётся базовой terminal typography setting, а `appearance.zoom` — runtime/application scale. Shortcut `Cmd±` меняет zoom.
- **Updater не получает shell-string boundary.** Download/source, verifier и installer остаются typed abstractions. До появления подписанного release endpoint и platform signing нельзя включать production self-update/auto-apply.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | dependency-free repo/static contracts |
| `python3 scripts/validate-iteration-69.py` | passed | cadence/presentation forward contract |
| `python3 scripts/validate-iteration-71.py` | passed | Next Command baseline contracts |
| `python3 scripts/validate-iteration-72.py` | passed | history/ergonomics contracts |
| `python3 scripts/validate-iteration-81.py` | passed | font/geometry contracts |
| `python3 scripts/validate-iteration-88.py` | passed | Settings/source-style contracts |
| `python3 scripts/validate-iteration-104.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-105.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-106.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-108.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-109.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-110.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-111.py` | passed | recent regression window |
| `python3 scripts/validate-iteration-112.py` | passed | direct baseline regression window |
| `python3 scripts/validate-iteration-113.py` | passed | iteration 113 source/architecture contracts |
| `bash -n scripts/*.sh assets/shell-integration/nexus-bash-integration.bash` | passed | shell syntax |
| Python AST parse for repository `*.py` | passed | dependency-free syntax parse |
| TOML parse for repository `*.toml` | passed | Python `tomllib` parse |
| `./scripts/check.sh` | failed | canonical chain reaches historical iteration-79 `.gitignore`/training-corpora baseline debt before native gates; defect already present in incoming baseline |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует на packaging-host |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют на packaging-host |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` отсутствуют на packaging-host |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy` отсутствуют на packaging-host |
| `cargo test --workspace --all-features` | not-run | `cargo`/`rustc` отсутствуют на packaging-host |
| `cargo build --workspace --all-features` | not-run | `cargo`/`rustc` отсутствуют на packaging-host |
| `just run` | not-run | `just` отсутствует на packaging-host; кроме того host не macOS |
| macOS live GPUI/OpenSSH/Rich acceptance | not-run | packaging-host Linux, target runtime недоступен |

## Как собрать / запустить / проверить вручную

На target macOS из корня распакованного репозитория:

```bash
./scripts/bootstrap-macos.sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --workspace --all-features
./scripts/check.sh
just run
```

Для runtime acceptance iteration 113:

1. `Cmd+Shift+F`: запрос `drea` не должен находить filename по разрозненным буквам; `func` должен находить `function*`; parent directory не должен давать path-result сам по себе.
2. В строке с несколькими content matches проверить `[TAB] 1/N [rg|scan]` и циклическое переключение вариантов без попадания Tab в composer completion.
3. Для Next Command выполнить повторяемую последовательность команд `A → B` не менее двух раз, дождаться пустого NativePrompt после `A`, проверить zero-state suggestion `B`; перезапустить Nexus и повторить `A`, чтобы подтвердить persistence. Отдельно проверить local/SSH isolation и private/incognito suppression.
4. Запустить Python Rich/аналог с двумя emoji/VS16 около правой границы terminal и с быстрыми rewrites. Проверить отсутствие ложних wrap, ровную coherent публикацию и отсутствие 100 ms+ «зависшего» кадра. При необходимости включить `NEXUS_TERMINAL_GLYPH_TRACE=1` и сравнить model cell widths/font fallback.
5. Во время running command клик по whole block не должен выделять блок; text drag selection внутри output должен работать.
6. Settings → terminal font: проверить системные `Courier New`, `PT Mono`, `Andale Mono` там, где они реально установлены и renderer определяет их как monospace; поиск не должен пересканировать fonts на каждый render.
7. Пока TTF placeholders нулевые и системного Hack нет, новый профиль использует runtime Menlo fallback. После замены четырёх slots реальными совместимыми Hack TTF и restart новый/default uncustomized profile должен использовать Hack. Manual выбор другого font должен переживать restart и не перезаписываться Hack.
8. Изменить line height, проверить terminal/prompt hit geometry и reset 1.18.
9. `Cmd+=`/`Cmd+-`: проверить одновременное пропорциональное изменение terminal text, tabs, icons/chrome и отсутствие layout clipping; PTY cols/rows должны пересчитываться один раз на committed zoom change.
10. Settings updater section должен оставаться Manual/disabled без signed endpoint; никакой network/apply activity на startup происходить не должна.

## Известные ограничения

- Native Rust compile/type-check/Clippy/test/build iteration 113 не подтверждены на packaging-host из-за отсутствия Rust toolchain. Source validators не заменяют компиляцию.
- Реальные Hack TTF не удалось получить на этом host; четыре `.ttf` в release candidate — **нулевые placeholders**, явно разрешённые пользователем. Их нельзя выдавать за шрифтовые бинарники. Перед пользовательской дистрибуцией их нужно заменить реальными файлами с проверенным provenance/license notice.
- Точная macOS emoji appearance зависит от platform font fallback/shaping; iteration 113 исправляет terminal geometry и добавляет trace, но визуальное сравнение с Warp требует target Mac.
- Representative Rich fixture покрывает protocol/geometry contract, но не заменяет live Python Rich/PTY acceptance на target renderer.
- `scripts/check.sh` всё ещё останавливается на historical iteration-79 policy debt из baseline; этот несвязанный training/tooling scope не чинится «заодно».
- Update crate — foundation, а не production updater: нет signed release endpoint, production network source, background polling, silent apply или updater privilege escalation.
- При миграции старой конфигурации pre-marker ручной `Menlo` неотличим от исторического default Menlo; такой случай мигрирует к новому default Hack. После iteration 113 manual font choices имеют явный marker.

## Что важно для следующей итерации

- Сначала получить полный macOS `fmt/check/clippy/test/build` результат и исправить любые реальные compiler/Clippy/API mismatches GPUI, особенно вокруг font enumeration/registration/shaping APIs.
- Снять Rich runtime fixture/trace на конкретном приложении пользователя и сравнить glyph codepoints, model cell widths, selected FontId/emoji fallback с Warp. Если геометрия верна, а вид emoji отличается, следующий fix должен быть только в fallback/font selection, не в terminal width.
- Проверить Next Command после restart на живой SQLite базе и убедиться, что retry re-arm не создаёт duplicate prediction requests при быстрых prompt/editor transitions.
- После замены Hack placeholders проверить четыре face/style mapping и добавить точные upstream license/provenance hashes в manifest/NOTICE перед публичным релизом.
- Для updater отдельно принять release/signing ADR и определить production manifest endpoint/platform signature verification implementation до появления кнопки Check/Download/Apply.
- Historical validator-79/80 debt стоит закрыть отдельной tooling iteration, чтобы canonical `scripts/check.sh` снова доходил до native gates без baseline stop.
