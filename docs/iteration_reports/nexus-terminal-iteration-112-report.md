# nexus-terminal — iteration 112 report

## Статус: PARTIAL

Итерация 112 продолжает полное состояние iteration 111 из `nexus-terminal-iteration-111-result.zip` (SHA-256 `a0c96dcec4ac40ddf0eff3b13a39cd9c29a7863834b669a8679dadc3c286a111`). Пользователь подтвердил, что iteration 111 компилируется на target macOS. Новый основной архив не предоставлялся, поэтому iteration-111 result ZIP является однозначным continuation source. `curr-111-1.png` (SHA-256 `2085e2b99f6b07d766de785dd7613a9d49a71b763420a9f599898cca6c77345f`) использован как UI/runtime reference для ложных `path` результатов и текущей геометрии Workspace Search/Search Review.

Статус `PARTIAL`: dependency-free repository/architecture validators и доступные Bash/Python gates проходят, но packaging host — Linux без `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`. Поэтому именно изменения iteration 112 не могут считаться прошедшими native `fmt/check/clippy/test/build` или live GPUI acceptance. `/workspace/projects/nexus-terminal/current` не обновлялся.

## Что сделано

- Исправлена причина ложных `path` результатов в `Cmd+Shift+F`: path provider больше не использует полный relative path как fuzzy evidence. Сопоставление выполняется только по leaf имени файла/директории. Родительские директории остаются контекстом отображения и не могут «собрать» `func` из букв разных компонентов пути.
- Path-row теперь сохраняет требуемый двухстрочный контракт: первая строка — только имя найденного файла/директории с подсветкой fuzzy-match; вторая muted-строка — только parent directory без query-highlight.
- Переделана file-level дедупликация Workspace Search: одна строка по-прежнему соответствует одному path, но последующие content matches больше не теряются. Bounded raw results остаются source для вариантов этой строки.
- Если для одного файла есть несколько content locations, строка показывает `n/total` непосредственно слева от provider badge (`rg`/`scan`). Вариант влияет на первую строку excerpt и вторую path/line/column строку.
- Plain `Tab` в активном Workspace Search циклически переключает только варианты выбранного файла: `1/N → 2/N → … → N/N → 1/N`. Выбранный файл не меняется, composer text не мутируется и команда не исполняется.
- Если у файла нет второго варианта, `Tab` всё равно поглощается Workspace Search, чтобы не проваливаться в обычный composer indentation/completion/Cactus/history-suggestion path.
- Добавлен выделенный Workspace Search key context/action, а также fallback interception на GPUI Input `IndentInline` и raw composer key path. Это закрывает несколько путей доставки Tab, не меняя поведение Tab вне `Cmd+Shift+F`.
- При наличии content matches они становятся presentation variants и имеют приоритет над одноимённым path-match. Path match не добавляется искусственным «лишним вариантом» в `n/total`.
- Projection одной строки на path реализован как one-pass aggregation по bounded match set. На batch update/Tab не выполняется rescan всего массива один раз для каждого path, чтобы не получить квадратичную деградацию на больших выдачах.
- Search Review верхний chrome свёрнут из двух высоких полос в одну 40 px строку. Слева один compact/ellipsized context (`Search · query · path[:line:column] · N files`), справа короткие `Open`, `Folder`, `Full`/`Matches`, `Esc`; `Esc` — крайняя правая кнопка.
- Удалён второй selected-file toolbar; preview начинается сразу под единственным header. Result sidebar остаётся скрытым по умолчанию и по-прежнему раскрывается отдельным left rail control.
- Проверена архитектура iteration-111 highlight path: file read, line split, statistics и range construction остаются в preview worker; Full mode остаётся на GPUI `uniform_list`; render helper не читает filesystem, не пересканирует query и не инициирует unconditional `cx.notify()`. Iteration 112 не переносит search/highlight работу в frame path.
- Search Review при открытии получает активный Tab-вариант как selected location, но preview worker по-прежнему получает все bounded matches того же файла, поэтому экран подсветки не теряет остальные найденные области.
- Добавлены Rust regression tests для leaf-only path search и grouped file variants/active-variant preservation.
- Добавлен dependency-free iteration-112 validator и wiring в canonical `scripts/check.sh`; historical iteration-111 validator сделан forward-compatible с новым compact header без ослабления его worker/virtualization контрактов.
- Новых Rust dependencies и новых search engines/indexes не добавлено.

## Изменённые/новые файлы

- `crates/nexus-workspace-search/src/lib.rs` → leaf-name-only path matching и regression test против ancestor-path false positive.
- `crates/nexus-ui/src/pane.rs` → grouped Workspace Search variants, `n/total`, Tab cycling/interception, leaf/parent presentation contract, one-pass grouping, compact single-row Search Review header, regression tests.
- `crates/nexus-ui/src/actions.rs` → dedicated `CycleWorkspaceSearchMatch` action и Workspace Search-specific Tab bindings/key contexts.
- `scripts/validate-iteration-111.py` → forward-compatible Search Review contract для iteration 112, сохраняя iteration-111 performance/preview invariants.
- `scripts/validate-iteration-112.py` → новый dependency-free contract для leaf-only path search, grouped variants, Tab ownership, one-pass aggregation, compact header и render/worker boundaries.
- `scripts/check.sh` → iteration-112 validator добавлен в canonical chain.
- `docs/ITERATION_112_SEARCH_VARIANTS_AND_COMPACT_REVIEW_2026-08-12.md` → архитектурный/UX/performance contract этой итерации.
- `docs/IMPLEMENTATION_STATUS.md` → актуальный implementation status iteration 112.
- `BUILD_AND_VALIDATION_NOTE.md` → точные target-macOS native и focused interactive acceptance steps.
- `CHANGELOG.md` → `0.3.112` release note.
- `.llm/decisions.md` → leaf-name evidence, grouped variants, modal Tab ownership, one-pass grouping и compact Review invariants.
- `.llm/project.json` → iteration 112, continuation source/screenshot hashes, команды и known limitations.
- `docs/iteration_reports/nexus-terminal-iteration-112-report.md` → этот отчёт.
- `MANIFEST.sha256` → пересобран для финального payload; manifest self-file не хешируется.

## Архитектурные решения, важные для следующих итераций

1. `path` result означает совпадение с leaf именем файла/директории. Parent relative path — только display context и не участвует в path fuzzy evidence.
2. File-level deduplication — presentation policy, а не потеря data. Bounded raw content matches остаются доступны; picker проецирует один active variant на path.
3. Если content matches существуют, они являются вариантами строки. Одноимённый path result не увеличивает `n/total`, поскольку это другой тип evidence, а не дополнительная content location.
4. Group derivation обязана быть O(N) по bounded match set на rebuild. Нельзя возвращаться к схеме «для каждого path заново фильтровать весь массив matches».
5. Plain `Tab` принадлежит Workspace Search, пока его composer-owned overlay активен. В этом режиме Tab не должен попадать в indentation, completion, Cactus tip/history ghost или submit. Вне Workspace Search существующие Tab semantics не меняются.
6. `Enter` остаётся границей перехода из picker в Search Review; `Tab` только меняет active in-file location.
7. Search Review — один compact header плюс preview/status. Sidebar остаётся opt-in/hidden by default; не возвращать второй selected-file toolbar без отдельного UX решения.
8. Search Review preview/highlighting продолжает использовать iteration-111 boundary: worker-owned I/O/range preparation + immutable preview + generation guard + virtualized `uniform_list`. Render-time filesystem reads/query rescans/unconditional notify запрещены.
9. Active picker variant определяет стартовую location/metadata при входе в Review, но Review подсвечивает все bounded matches выбранного файла через `all_matches`, а не только active variant.
10. Новые syntax/search presentation улучшения должны расширять существующий typed preview data, а не создавать параллельный search/index/render pipeline.

## Проверки

| Команда | Статус | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | repository contracts проходят после iteration-112 изменений |
| `python3 scripts/validate-iteration-61.py` | passed | 10/10; wheel/modal isolation и Workspace Search Review wheel contract сохранены |
| `python3 scripts/validate-iteration-71.py` | passed | 13/13; history/privacy/suggestion boundaries не затронуты |
| `python3 scripts/validate-iteration-104.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-105.py` | passed | 14/14 |
| `python3 scripts/validate-iteration-106.py` | passed | 13/13 |
| `python3 scripts/validate-iteration-108.py` | passed | prior fullscreen/capture contracts |
| `python3 scripts/validate-iteration-109.py` | passed | prior SSH history/welcome/notification contracts |
| `python3 scripts/validate-iteration-110.py` | passed | prior SSH MOTD/search row geometry contracts |
| `python3 scripts/validate-iteration-111.py` | passed | bottom-anchored picker, worker/full-file virtualization/highlight/status contracts remain valid |
| `python3 scripts/validate-iteration-112.py` | passed | leaf-only path evidence, grouped variants/counter, modal Tab routing, one-pass projection, compact Review header, worker/render boundaries |
| `python3 -m py_compile scripts/validate-iteration-112.py` | passed | validator Python syntax accepted; generated cache removed before packaging |
| `bash -n scripts/*.sh` | passed | repository Bash scripts accepted by available Bash |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | exit 0 |
| `./scripts/check.sh` | failed | canonical chain reaches historical iteration-79 validator and stops on pre-existing `.gitignore`/training-corpora policy assertion: `raw external corpora and training venv are ignored while release models are not`; iteration-112 validator is later in chain and therefore is also run separately above |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` absent on packaging host |
| `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` | not-run | `cargo`/`rustc` absent on packaging host |
| `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/`clippy-driver` absent on packaging host |
| `./scripts/cargo-nexus.sh test --workspace --all-features` | not-run | `cargo`/`rustc` absent on packaging host |
| `cargo build -p nexus-app --release` | not-run | `cargo` absent on packaging host |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` absent on packaging host |
| `just run` | not-run | `just` absent on packaging host |
| `./scripts/bootstrap-macos.sh` | not-run | packaging host is Linux, not macOS |
| final `sha256sum -c MANIFEST.sha256` | passed | 616/616 payload entries matched; manifest self-file excluded |
| final ZIP `unzip -t` | passed | archive CRC/structure valid; 617 regular files |
| clean-unpack manifest + validators | passed | clean extraction: manifest 616/616, `static-validate.py`, validators 108/109/110/111/112 passed |
| final forbidden-artifact scan | passed | no `target/build/dist/node_modules/__pycache__/.intent-data`, `*.pyc`, `*.pyo`, `*.log`, `.DS_Store` |

Финальная package-integrity проверка выполнена через отдельную чистую распаковку. Итоговый manifest содержит 616 payload-записей и не хеширует сам себя; ZIP содержит 617 regular files. После окончательной фиксации отчёта manifest/ZIP были пересобраны и те же проверки повторены на выдаваемом архиве.

Отдельно: пользователь подтвердил успешную компиляцию **iteration 111**, но это не считается доказательством компиляции iteration 112, поскольку в этой итерации изменены Rust types/actions/render code. Native target-Mac `fmt/check/clippy/test/build` остаётся обязательным gate.

## Как собрать / запустить / проверить вручную

На target macOS из корня чисто распакованного iteration-112 результата:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
cargo fmt --all -- --check
./scripts/cargo-nexus.sh check --workspace --all-targets --all-features
./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings
./scripts/cargo-nexus.sh test --workspace --all-features
python3 scripts/static-validate.py
python3 scripts/validate-iteration-111.py
python3 scripts/validate-iteration-112.py
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
bash -n assets/shell-integration/nexus-bash-integration.bash
cargo build -p nexus-app --release
just run
```

Focused Workspace Search acceptance:

1. Открыть `Cmd+Shift+F`, ввести `func` на проекте, где parent path содержит подходящие fuzzy-буквы, но leaf `service.py` не содержит `func`. Такой файл/директория не должен появляться с `path` badge только из-за parent directories.
2. Проверить настоящий path result: первая строка — только leaf name с подсветкой введённого запроса; вторая muted-строка — parent directory, без query-highlight.
3. Найти файл с 4+ content occurrences. В списке должна быть одна строка с `1/4` слева от `rg`/`scan`. Plain `Tab`: `2/4 → 3/4 → 4/4 → 1/4`; excerpt и `path · line:column` меняются, выбранный файл остаётся тем же.
4. На Workspace Search с 0/1 variant нажать Tab: он должен быть поглощён overlay. Composer не должен вставлять indent, открывать completion, принимать Cactus/history ghost или выполнять команду.
5. Проверить iteration-111 bottom anchoring после многократного Tab: initial `1/N` внизу над composer; Up/Down/wheel не меняют визуальную семантику.
6. Нажать Enter на конкретном `n/N`: Search Review должен открыться на этой location. Сверху ровно одна compact row; справа порядок `Open`, `Folder`, `Full`/`Matches`, `Esc`, `Esc` крайняя справа. Второго selected-file toolbar нет.
7. Sidebar по умолчанию скрыт; left rail раскрывает/скрывает его без повреждения preview geometry.
8. `Matches` и `Full`: все ожидаемые найденные области выбранного файла остаются подсвечены. Быстро переключать результаты и modes; stale preview generation не должен заменять active file.
9. Снять trace при scroll/toggle: filesystem read/match preparation должны оставаться в preview worker; Full rows — viewport-only `uniform_list`; не должно быть постоянного idle repaint или query rescan на frame.
10. Повторить на UTF-8/кириллице и high-result query. Highlight ranges не должны делить UTF-8 code point; быстрое Tab cycling не должно давать заметную деградацию с ростом числа разных файлов.

## Известные ограничения

- Iteration 112 не прошла native Rust `fmt/check/clippy/test/build` на packaging host. Пользовательское подтверждение относится к iteration 111, а не к этому изменённому Rust source.
- Без `rustfmt` нельзя честно объявить `cargo fmt --check` пройденным; target Mac должен быть первым источником истины по formatting gate.
- Live GPUI keybinding priority (`Tab` через key context/Input action/raw key path), compact-header geometry и actual input latency требуют target-macOS acceptance.
- Workspace Search остаётся bounded текущими `max_results`, timeout, file-size и preview-size policies. Variant count отражает bounded найденные content results, а не обещание полного индекса при truncation/timeout.
- Search Review Full mode остаётся valid-UTF-8 text viewer; binary/oversized files не рендерятся как полный текст.
- Existing search-service semantics не менялись в regex/case policy этой итерацией. Viewer не должен самостоятельно становиться вторым search engine.
- `scripts/check.sh` всё ещё блокируется historical iteration-79 tooling debt до native Rust gates.
- `/workspace/projects/nexus-terminal/current` не обновлён до успешных native gates.

## Что важно для следующей итерации

1. На target Mac первым делом прогнать exact `fmt/check/clippy/test/build` для iteration 112 и передать полный diagnostic, если он появится.
2. Проверить Tab именно через реальный gpui-component Input: variant cycling должен иметь modal priority перед IndentInline/completion/ghost actions во всех focus states.
3. Проверить false-positive case со скриншота `curr-111-1.png`: `schemas.py`/`service.py` не должны получать `path` badge, если `func` существует только как fuzzy subsequence parent directories.
4. Проверить high-result Tab latency. Если profiling покажет проблему, оптимизировать только bounded grouping/selection state; не переносить работу в render и не увеличивать materialization limits.
5. Проверить Search Review на узком окне: левый compact context должен ellipsize, но правые `Open/Folder/Full|Matches/Esc` не должны исчезать/переноситься во вторую строку.
6. После успешных native/live gates можно продвинуть `/workspace/projects/nexus-terminal/current`; до этого externally tested lineage остаётся iteration 111.
7. Historical iteration-79 validator debt остаётся отдельным QA/tooling scope и не должен смешиваться с Workspace Search UX без отдельного задания.
