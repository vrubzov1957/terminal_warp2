# nexus-terminal — iteration 114 report

## Статус: PARTIAL

Iteration 114 выполнена поверх полного состояния iteration 113. Исправлены все конкретные compiler/Clippy diagnostics из target-macOS лога `it113comp.md`, после чего повторно пройден `nexus-terminal-next-iteration-research-architecture.md` и соответствующие места Warp-reference. В ходе второго аудита закрыты дополнительные несовпадения, которые не были compiler errors, но ослабляли архитектурный замысел iteration 113.

Статус остаётся `PARTIAL`, а `/workspace/projects/nexus-terminal/current` не продвигается: packaging-host не содержит Cargo/Rust/rustfmt/Clippy/zsh и не является macOS, поэтому исправленный Rust-код невозможно честно объявить прошедшим обязательные native gates до повторного запуска на целевой машине.

## Входы итерации

- Основная база: `nexus-terminal-iteration-113-result.zip` (`SHA-256 cd0e0b23ea866683211f420bc59cc325f9ec6bd5aef5077e385e7d1386677214`).
- Compiler/Clippy diagnostics: `it113comp.md` (`SHA-256 7e4631cd4d708404981d07011ab7c04c74ac20075ffa7b24128cfaef54aac7bc`).
- Архитектурный checklist: `nexus-terminal-next-iteration-research-architecture.md` (`SHA-256 c761b9cf3daf23580c82fd20c7fe4f7d63f59ffcd5972e10c7bc1df375244ef1`).
- Warp reference: `warp_v1_big.zip` (`SHA-256 26a3e436179fa5620f0ac59a3c5547df2a1a780cfc36010f055217bce8038e05`) — только reference architecture, не патч и не источник копируемого кода.

## Что сделано

1. **Исправлены две target-macOS compile ошибки iteration 113.** Font-picker больше не передаёт несуществующий в scope `window`; `PixelsExt` явно импортирован для преобразования результата GPUI shaping probe.
2. **Исправлены все три группы Clippy diagnostics из приложенного лога.** Updater hashing buffer перенесён с 64 KiB stack array в heap-backed boxed slice; `SQLite` оформлен корректно для `doc_markdown`; transition writer использует Clippy-clean let-chain; публичный parser shell-history помечен `#[must_use]`.
3. **Workspace Search re-audit.** Provider iteration 113 уже выполнял contiguous leaf-name matching, однако UI path-highlight всё ещё использовал subsequence helper. Теперь и визуальные ranges строятся только по contiguous token matches, в том числе UTF-8-safe. Старый fuzzy helper остаётся только для тех presentation paths, где fuzzy semantics действительно предусмотрены.
4. **Next Command re-audit.** Retry lifecycle iteration 113 сохранён. Для remote prediction persistent SQL и hot-cache transition reconstruction дополнительно требуют совпадения стабильного `session_template_id` (`ssh:<host-id>`), поэтому статистика одного SSH host не повышает confidence другого хоста с похожими command/CWD.
5. **Terminal emoji/cell geometry re-audit.** `StyledRun::cell_widths` теперь сохраняет authority не только в основной terminal scene, но и в secondary presentation routes: wrap ranges, styled slices и mouse/text hit-testing. Dynamic glyph cache key включает `cell_width`, поэтому одинаковая Unicode sequence с различной terminal occupancy не может ошибочно разделить один geometry-sensitive cache entry.
6. **DEC 2026 / Rich redraw re-audit.** Сохранена модель iteration 113: PTY/model ingestion не останавливается, routine publication удерживается до synchronized close, watchdog остаётся 100 ms. Дополнительный row-delay или Rich-specific workaround не добавлен.
7. **Running-block selection re-audit.** Общий completed-block predicate теперь применяется также в keyboard block navigation и context-selection preparation, закрывая альтернативные пути обхода mouse/modifier guard. Text selection внутри running output остаётся разрешённым.
8. **Fonts re-audit.** System font catalog строится из renderer-visible GPUI names и запускает monospace shaping probes лениво при открытии picker, небольшими batches. Runtime fallback не записывается как manual choice. Невалидный configured family больше не подсовывается в discovered monospace list только ради отображения.
9. **Hack behavior сохранён.** Четыре `.ttf` остаются разрешёнными пользователем нулевыми replacement slots; empty payload никогда не передаётся GPUI. Если реальный Hack доступен system/bundle и пользователь не выбирал другой font вручную, `Hack` остаётся желаемым default. Перед реальной embedded distribution нужны verified binaries + matching notices.
10. **Line height / zoom re-audit.** Line height остаётся отдельной terminal geometry настройкой. `Cmd+=` / `Cmd+-` используют общий persisted zoom с шагом 5%, поэтому acceptance points 80/100/125/150% достижимы точно; Settings также показывает отдельный Window zoom control/reset.
11. **Updater foundation hardening.** До SHA/signature/stage теперь проверяется объявленный byte size артефакта. Это усиливает integrity boundary без включения network endpoint, silent apply или managed-package overwrite.
12. **QA wiring.** Добавлен validator iteration 114 и новый архитектурный документ. Historical validator 113 обновлён только там, где старые source-string assumptions конфликтовали с более строгим lazy font scan/runtime-fallback design.

## Изменённые/новые файлы

- `.llm/project.json` → iteration 114, authoritative source hashes, candidate path, новые test/limitation записи.
- `.llm/decisions.md` → зафиксированы compiler-correction и research-boundary решения iteration 114.
- `BUILD_AND_VALIDATION_NOTE.md` → target-macOS native commands и live acceptance iteration 114.
- `CHANGELOG.md` → запись `0.3.114`.
- `crates/nexus-app/src/main.rs` → runtime terminal font resolution после регистрации bundled Hack; compile/format cleanup.
- `crates/nexus-history/src/lib.rs` → Clippy fixes и строгая same-host SSH transition isolation для Next Command, включая regression test.
- `crates/nexus-intelligence/src/shell_history.rs` → `#[must_use]` для публичного parser API.
- `crates/nexus-ui/src/font_support.rs` → новый небольшой общий helper для renderer-visible family normalization/availability/runtime fallback, без отдельного OS font database.
- `crates/nexus-ui/src/lib.rs` → экспорт font-support helpers внутри UI/application boundary.
- `crates/nexus-ui/src/pane.rs` → runtime font fallback; contiguous path highlight; model-owned cell width в glyph cache/wrap/slice/hit-testing; running selection route hardening; regression tests.
- `crates/nexus-ui/src/workspace.rs` → compile fix font picker, `PixelsExt`, lazy bounded monospace scan, unavailable-font warning, 5% Window zoom Settings UX.
- `crates/nexus-update/src/lib.rs` → heap-backed hash buffer, byte-size integrity gate и regression test.
- `docs/ITERATION_114_COMPILER_AND_RESEARCH_HARDENING_2026-08-13.md` → архитектура/acceptance текущего corrective pass.
- `docs/iteration_reports/nexus-terminal-iteration-114-report.md` → этот отчёт.
- `scripts/check.sh` → iteration-114 validator включён до native Rust gates.
- `scripts/validate-iteration-113.py` → forward-compatible checks для refined font discovery/runtime fallback.
- `scripts/validate-iteration-114.py` → 23 dependency-free regression contracts iteration 114.

## Архитектурные решения, важные для следующих итераций

- Compiler/Clippy diagnostics не обходятся `allow`-атрибутами без необходимости: исправляется API/data-flow причина.
- Path search provider и path-highlight обязаны иметь одну contiguous leaf-name семантику; parent path не является search evidence.
- Remote Next Command confidence — host-scoped derived history; stable SSH host identity сильнее similarity CWD/command.
- Terminal model остаётся единственным владельцем cell occupancy. UI Unicode-width — fallback только для synthetic lines без terminal metadata.
- Styled slicing обязано сохранять terminal geometry metadata; иначе secondary renderer/hit-test снова создаёт скрытый второй width truth.
- DEC 2026 синхронизирует publication, а не замедляет PTY ingest и не вводит per-row animation.
- Running block whole-selection запрещён model-level policy на всех routes, а не только отсутствием border.
- Font discovery использует renderer-visible catalog и bounded lazy probes; runtime fallback не переписывает persisted choice.
- Hack placeholders — не шрифты. Они могут быть заменены только полным проверенным набором faces одного release перед distribution.
- Window zoom и terminal line height — разные settings. Zoom масштабирует application presentation, line height меняет terminal geometry ratio.
- Updater остаётся typed/manual security boundary до появления authoritative signed release source и platform installer acceptance.

## Проверки

| Команда | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 634 source files; workspace manifest validation passed. |
| `python3 scripts/validate-iteration-69.py` | passed | 10/10. |
| `python3 scripts/validate-iteration-71.py` | passed | 13/13. |
| `python3 scripts/validate-iteration-72.py` | passed | 12/12. |
| `python3 scripts/validate-iteration-81.py` | passed | 25/25. |
| `python3 scripts/validate-iteration-88.py` | passed | 15/15. |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14. |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14. |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13. |
| `python3 scripts/validate-iteration-108.py` | passed | static contract passed. |
| `python3 scripts/validate-iteration-109.py` | passed | static contract passed. |
| `python3 scripts/validate-iteration-110.py` | passed | static contract passed. |
| `python3 scripts/validate-iteration-111.py` | passed | static contract passed. |
| `python3 scripts/validate-iteration-112.py` | passed | static contract passed. |
| `python3 scripts/validate-iteration-113.py` | passed | 30/30. |
| `python3 scripts/validate-iteration-114.py` | passed | 24/24. |
| `bash -n ...` для Nexus shell/scripts | passed | все проверенные Bash scripts syntactically valid. |
| `python3 -m compileall -q scripts tools crates` | passed | Python syntax passed; generated caches removed before packaging. |
| `./scripts/check.sh` | failed | останавливается на pre-existing iteration-79 check: `raw external corpora and training venv are ignored while release models are not`; native gates ещё не достигаются. |
| `cargo fmt --all -- --check` | not-run | `cargo: command not found` на packaging-host. |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `[nexus-semantic-input] cargo: command not found`. |
| `cargo build --workspace --all-features` | not-run | `cargo: command not found`. |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh: command not found`. |
| `sha256sum -c MANIFEST.sha256` (clean unpack) | passed | 633/633 payload files verified after clean unpack. |
| `unzip -t nexus-terminal-iteration-114-result.zip` | passed | 634 repository files; ZIP integrity passed. |

## Как собрать / запустить / проверить вручную

На target macOS из корня распакованного репозитория:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
cargo build --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-114.py
just run
```

Для диагностического запуска terminal glyph/fallback при необходимости:

```bash
NEXUS_TERMINAL_GLYPH_TRACE=1 just run
```

Ручная acceptance matrix:

1. Workspace Search: `drea` не собирается из удалённых букв leaf name; `func` находит `function_*`; path-only parent directory не матчится; визуальная подсветка соответствует только contiguous fragments.
2. Multi-match row: `TAB` chip виден только при `N > 1`; Tab циклически меняет `1/N` без shell completion и без нового filesystem search.
3. Next Command: дважды `A → B`, затем `A`; повторить после restart; повторить на local, SSH host A и SSH host B и убедиться, что host B не получает confidence host A.
4. Rich/emoji: воспроизвести исходную Python Rich программу с двумя проблемными emoji, правым краем, CR/erase redraw; проверить отсутствие лишних columns/wrap. При отличии включить `NEXUS_TERMINAL_GLYPH_TRACE=1`.
5. Rich redraw: workload с DEC `?2026h`/`?2026l`; проверить coherent frame, отсутствие half-frame и watchdog recovery при отсутствующем close.
6. Running block: click/Cmd-click/Shift-click/keyboard/context route не whole-select текущую программу; drag text selection работает; после completion блок становится selectable.
7. Fonts: открыть Settings font picker; проверить установленные Courier New/PT Mono/Andale Mono там, где они есть; ручной выбор переживает restart; отсутствующий Hack не ломает запуск.
8. Перед embedded Hack distribution заменить все четыре zero-byte files одним verified official release и добавить matching license/notices.
9. Line height: изменить ±0.05 и reset; проверить viewport/hit-testing/composer/PTY geometry.
10. Window zoom: проверить 80/100/125/150%; text, tabs, icons, hit targets и titlebar остаются согласованными, PTY resize bounded.
11. Updater: при пустом signed endpoint остаётся manual/disabled foundation и не делает network/apply самопроизвольно.

## Известные ограничения

- Исправления исходников соответствуют конкретным diagnostics из target-Mac лога, но **native recompilation iteration 114 на packaging-host невозможна**, поэтому новый compile/Clippy pass должен быть подтверждён пользователем на macOS.
- Точный PTY byte fixture исходной Python Rich программы всё ещё не предоставлен. Добавленные regression tests покрывают terminal geometry/DEC 2026 классы, но не заменяют live replay конкретной программы.
- GPUI font enumeration/fallback и macOS titlebar/window zoom требуют live target validation.
- Hack binaries не включены: четыре TTF — zero-byte replacement slots.
- `scripts/check.sh` имеет historical iteration-79 debt, существовавший до этой итерации.
- `current` не продвинут.

## Что важно для следующей итерации

1. Сначала прислать результат target-Mac `cargo fmt`, `check`, `clippy`, `test`, `build`; если появились новые diagnostics после прохождения прежнего первого барьера, исправлять их без расширения scope.
2. Для Rich issue желательно сохранить точный PTY byte stream проблемного запуска: это позволит доказать emoji/DEC behavior, а не сравнивать только screenshot.
3. После native green проверить performance counters: snapshot/repaint cadence, no byte loss, font-scan UI stalls и PTY resize count на zoom action.
4. Не включать production updater endpoint/auto-apply до отдельного signed release pipeline и platform installer acceptance.
5. Не заменять Hack placeholders непроверенными локальными TTF; все четыре faces должны происходить из одного verified release.
