# nexus-terminal — iteration 111 report

## Статус: PARTIAL

Итерация 111 продолжает полное состояние iteration 110 из `nexus-terminal-iteration-110-result.zip` (SHA-256 `a3b0170ef58a1e85c51fd38130097cd127dc7edd2ba04b0697f0d1708f60787c`). Новый основной архив не предоставлялся; пользователь явно тестирует iteration 110, поэтому этот result ZIP является однозначным continuation source. `it110comp.md` (SHA-256 `cb507c08c1fdb089766aa36454fc1c5e4b2d43a3b18c7f4a40f23b0210dae16d`) использован как target-macOS compiler diagnostic, `curr-110-1.png` (SHA-256 `26b53a41095d71245b0df3999956e186a152102731a3efed8b39d76d5c8b2c79`) — как UI reference для Search Review.

Статус `PARTIAL`: dependency-free validators и доступные shell/Python gates проходят, но packaging host — Linux без `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`. Поэтому native Rust type-check/fmt/Clippy/tests/build и live GPUI acceptance не могут считаться пройденными. В приложенном `it110comp.md` фактически присутствуют две ошибки `E0308` (`Rgba` → `Hsla`); текста Clippy diagnostics в файле нет, поэтому дополнительные Clippy замечания нельзя достоверно воспроизвести по материалу. `/workspace/projects/nexus-terminal/current` не обновлялся.

## Что сделано

- Исправлены обе target-Mac compile errors iteration 110 в Workspace Search overlay: `Palette::foreground()` и `Palette::muted()` теперь конвертируются в `Hsla` ровно на границе существующего `render_overlay_match_text`; palette API и общий renderer не расширялись.
- `Cmd+Shift+F` переведён на ту же bottom-anchored composer geometry, что и `Ctrl+R`: rank 1 остаётся первым в модели, но визуально находится внизу прямо над общим composer. Up/Down, page-up и wheel используют единый inversion policy, а Completion/Files остаются top-down.
- Актуализирован historical iteration-61 validator: прежний контракт был жёстко привязан к `History`; теперь он принимает общий helper для `History | WorkspaceSearch`, сохраняя edge-clamping и modal wheel isolation.
- Fullscreen Search Review теперь по умолчанию открывается без левого списка результатов. Узкий left rail остаётся видимым и позволяет явно раскрыть/скрыть sidebar.
- В toolbar перед `Open file` добавлен переключатель `Full file` / `Matches`. Он доступен только для читаемого текстового файла, не для directory/binary/oversized preview.
- Full-file preview строится на existing bounded preview worker: file I/O, UTF-8 decode, line split, character/line statistics и literal fixed-string match discovery выполняются вне UI thread.
- Полный файл хранится как immutable `Arc<[WorkspaceSearchPreviewLine]>`; UI использует GPUI `uniform_list` с фиксированной высотой строки. Материализуются только visible rows, поэтому полный файл не превращается в GPUI subtree на каждую строку.
- Render path не читает filesystem, не выполняет повторный `match_indices(query)` и не вызывает unconditional `cx.notify()`. При смене selected file действует existing preview generation guard, поэтому stale worker result не должен заменять новый preview.
- Для content search полный файл подсвечивает все literal occurrences запроса в выбранном файле, включая дополнительные occurrences на той же строке и совпадения, которые могли не попасть в глобальный result cap. Matched-context mode при этом остаётся bounded исходными search-service result lines.
- Для path-only result содержимое файла не получает искусственных query highlights, даже если та же строка случайно встречается в file body.
- Сохранена byte-range/UTF-8 boundary normalization перед сегментацией highlight. Подсветка создаётся только для реально отрисовываемых строк.
- Высота Search Review стала плотнее: hunk header — 20 px, строка context/full-file — 18 px, уменьшены вертикальные padding и typography metrics.
- Внизу Search Review добавлен фиксированный status strip: общее число строк, число Unicode characters, extension/no-extension и текущий mode (`Matched context`, `Full file`, `Path result`, `Directory`). Эти данные берутся из того же worker-read snapshot, что и preview.
- Добавлены Rust regression tests для full-file stats/all-occurrence highlighting и path-only/no-fake-highlight semantics.
- Добавлен dependency-free validator iteration 111 и wiring в canonical check chain; новых Rust dependencies нет.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → target-Mac `Rgba`/`Hsla` compile repair; inverted Workspace Search picker; hidden-by-default Search Review sidebar; full-file mode; worker-precomputed file lines/stats/highlights; virtualized rendering; compact rows/status bar; regression tests.
- `scripts/validate-iteration-61.py` → historical wheel contract принимает общий composer-inversion helper вместо literal `History` branch.
- `scripts/validate-iteration-111.py` → новый dependency-free contract для compile repair, inverted picker, worker/render boundary, full-file virtualization/highlights, compact UI и status strip.
- `scripts/check.sh` → iteration-111 validator добавлен в canonical chain.
- `docs/ITERATION_111_SEARCH_REVIEW_FULL_FILE_2026-08-12.md` → архитектурный/UX/performance contract iteration 111.
- `docs/IMPLEMENTATION_STATUS.md` → текущий implementation status.
- `BUILD_AND_VALIDATION_NOTE.md` → target-macOS native/interactive acceptance для iteration 111.
- `CHANGELOG.md` → `0.3.111` release note.
- `.llm/decisions.md` → bottom-anchored composer policy, full-file worker/virtualization boundary, path-only semantics и compile-boundary decision.
- `.llm/project.json` → iteration 111, continuation/input hashes, candidate path, commands и known limitations.
- `docs/iteration_reports/nexus-terminal-iteration-111-report.md` → этот отчёт.
- `MANIFEST.sha256` → будет пересобран после фиксации полного payload; self-file не хешируется.

## Архитектурные решения, важные для следующих итераций

1. `History` и `WorkspaceSearch` — composer-owned overlays: модель остаётся best-first, но paint/navigation mapping bottom-anchored. Не инвертировать standalone Completion/Files только ради визуальной унификации.
2. Full-file Search Review — отдельный presentation mode поверх существующего Workspace Search service. Не создавать второй search engine/index и не менять ranking ради viewer.
3. File I/O, statistics и full-file match discovery выполняются только в preview worker. Render должен получать immutable precomputed ranges; filesystem/query rescan во время frame запрещён.
4. Full-file view обязан оставаться virtualized через fixed-row `uniform_list` или эквивалентный viewport-only primitive. Нельзя строить GPUI element на каждую строку файла.
5. Matched-context и Full-file имеют разный scope: context отражает bounded search result set; full-file может дополнительно подсветить literal occurrences выбранного запроса. Это не должно расширять глобальный search result list.
6. Path result и content result семантически различаются. Path-only result не является основанием подсвечивать одинаковый текст в body.
7. Preview generation ID остаётся stale-result barrier при быстром переключении файлов. Любая будущая syntax highlighting/index enrichment должна сохранять эту границу.
8. Search Review sidebar — opt-in chrome и по умолчанию скрыт; основная ширина отдана preview. Bottom status bar — presentation data, не новый source of truth.
9. Palette types не следует размывать ради единичного helper: `Rgba -> Hsla` conversion выполняется на существующей GPUI API boundary.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | dependency-free repository contracts; 613 files на pre-report/pre-manifest проходе |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10 после forward-compatible composer-inversion contract |
| `python3 scripts/validate-iteration-71.py` | passed | 13/13 contextual history/privacy contracts |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13 |
| `python3 scripts/validate-iteration-108.py` | passed | existing fullscreen/capture contracts |
| `python3 scripts/validate-iteration-109.py` | passed | prior SSH history/welcome/notification contracts |
| `python3 scripts/validate-iteration-110.py` | passed | prior compile/MOTD/search row geometry contracts remain intact |
| `python3 scripts/validate-iteration-111.py` | passed | compile call-site conversion, bottom-anchored search, hidden sidebar, full-file worker/virtualization/highlight/status contracts |
| `python3 -m compileall -q scripts tools` | passed | Python syntax accepted; generated `__pycache__`/`.pyc` removed afterward |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | exit 0 |
| `bash -n scripts/*.sh` | passed | available Bash accepts repository scripts |
| `./scripts/check.sh` | failed | reaches historical iteration-79 baseline and stops on existing `.gitignore`/training-corpora policy assertion: `raw external corpora and training venv are ignored while release models are not`; native gates are not reached |
| `cargo fmt --all -- --check` | not-run | exit 127: `cargo: command not found` |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | exit 127: `[nexus-semantic-input] cargo: command not found` |
| `cargo build -p nexus-app --release` | not-run | exit 127: `cargo: command not found` |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | exit 127: `zsh: command not found` |
| `just run` | not-run | exit 127: `just: command not found` |
| `./scripts/bootstrap-macos.sh` | not-run | current host is Linux: `bootstrap-macos.sh must run on macOS` |
| `sha256sum -c MANIFEST.sha256` on final source payload | passed | 613/613 payload entries matched; manifest self-file excluded |
| final ZIP `unzip -t` | passed | archive structure/CRC valid; 614 regular files |
| clean-unpack `sha256sum -c MANIFEST.sha256` | passed | extracted payload matches manifest |
| clean-unpack `static-validate.py` + validators 108/109/110/111 | passed | final deliverable preserves dependency-free contracts |
| final archive forbidden-artifact scan | passed | no `target/build/dist/node_modules/__pycache__/.intent-data`, `*.pyc`, `*.log`, `.DS_Store` |

`it110comp.md` itself contains only the two `E0308` compile diagnostics and the failed recipe; no Clippy warning body is present. Поэтому конкретные Clippy fixes нельзя честно отметить как воспроизведённые/проверенные в этой среде; новый код дополнительно приведён к существующим Clippy conventions (`then_some`, no unnecessary iterator clone in the touched paths), но native `-D warnings` остаётся обязательным gate.

Финальные package-integrity проверки выполнены на зафиксированном payload: `MANIFEST.sha256` содержит 613 записей и не хеширует сам себя; итоговый ZIP содержит 614 regular files. `sha256sum -c`, `unzip -t`, clean-unpack manifest verification, clean-unpack `static-validate.py` + validators 108/109/110/111 и forbidden-artifact scan прошли. Эти проверки повторены после окончательного текста отчёта/manifest, поэтому относятся именно к выдаваемому архиву.

## Как собрать / запустить / проверить вручную

На target macOS из корня чисто распакованного результата:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
bash -n assets/shell-integration/nexus-bash-integration.bash
python3 scripts/static-validate.py
python3 scripts/validate-iteration-110.py
python3 scripts/validate-iteration-111.py
cargo build -p nexus-app --release
just run
```

Focused Workspace Search acceptance:

1. `Cmd+Shift+F`, запрос с 8+ результатами: rank `1/N` должен быть нижней строкой прямо над composer. `Up` визуально идёт вверх к rank 2; `Down` возвращает к rank 1; wheel соответствует визуальному направлению.
2. `Enter` открывает Search Review без sidebar. Нажатие стрелки слева показывает список; повторное скрывает его.
3. На content result проверить существующую highlight в `Matches`, затем нажать `Full file`: отображаются все строки выбранного text file, все literal occurrences запроса подсвечены, viewport стартует около первого match.
4. На файле около configured preview-size limit прокрутить Full file: scrolling/selection должны оставаться отзывчивыми; Instruments/trace не должны показывать filesystem I/O или query rescan на frame и не должно быть постоянного idle repaint.
5. Быстро переключать несколько результатов: stale preview от предыдущего file generation не должен появляться после нового выбора.
6. Нажать `Matches`: возвращаются только bounded context hunks вокруг исходных search results.
7. Path-only result: `Full file` можно открыть для text file, но совпадающее слово в body не должно получить синтетическую content highlight.
8. Проверить плотность строк и bottom status: `N lines · M characters · .ext`/`no extension`, а справа — mode.
9. Повторить на UTF-8/кириллице: highlighted ranges не должны ломать символы/паниковать на byte boundaries.

## Известные ограничения

- Rust source не прошёл native `fmt/check/clippy/test/build` на packaging host; именно target-Mac compile должен подтвердить, что исправлены все type/Clippy issues, а не только две ошибки из приложенного лога.
- Приложенный файл не содержит конкретных Clippy diagnostics, поэтому неизвестные дополнительные warnings не могли быть адресованы по тексту ошибки.
- Full-file viewer ограничен существующим `workspace_search.max_file_mib`, valid UTF-8 и non-binary policy. Это сознательно сохраняет bounded resource model.
- Full-file mode сейчас является text viewer, а не editor: длинные строки в fixed-height row клипуются по ширине вместо превращения viewer в variable-height tree.
- Literal all-occurrence highlighting соответствует текущему fixed-string search contract; если Workspace Search позже получит case-insensitive/regex modes, viewer должен принимать match semantics от search service, а не угадывать их отдельно.
- GPUI geometry, actual row density, sidebar transition и full-file scroll offset требуют live macOS acceptance.
- `scripts/check.sh` по-прежнему блокируется historical iteration-79 tooling debt до native gates.
- `/workspace/projects/nexus-terminal/current` не обновлён до native successful verification.

## Что важно для следующей итерации

1. На target Mac первым делом прогнать `fmt/check/clippy/test/build` и прислать полный новый diagnostic, особенно Clippy `-D warnings`; не исправлять локально между итерациями без передачи текста.
2. Проверить bottom-anchored `Cmd+Shift+F` на реальном composer: initial rank 1, Up/Down, wheel и reopen из Search Review должны сохранять selection.
3. Проверить Full file на маленьком и near-limit файле с repeated matches/UTF-8 и снять trace при scroll. Если paint/layout остаётся дорогим, оптимизировать только measured visible-row path, не увеличивать cache и не возвращаться к full tree.
4. Проверить sidebar hidden by default и bottom status на узком окне; при необходимости калибровать размеры, не добавляя независимые clipping caps.
5. После успешных native/live gates можно продвинуть `/workspace/projects/nexus-terminal/current`; до этого iteration 110 lineage сохраняется как последнее externally tested состояние.
6. Historical iteration-79 `.gitignore` validator debt по-прежнему лучше вынести в отдельную QA/tooling итерацию.
