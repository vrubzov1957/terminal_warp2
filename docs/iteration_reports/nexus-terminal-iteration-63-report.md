# nexus-terminal — iteration 63 report

## Статус

**PARTIAL**

Исправлены три присланные target-macOS ошибки компиляции `String::trim`, а block-output filter доработан по runtime-наблюдениям: popup стал компактнее, закрывается по click вне него без сброса фильтра, состояние фильтра остаётся per-block в RAM, применённый фильтр постоянно подсвечивает funnel акцентным цветом, добавлен opt-in regex mode. Все доступные dependency-free проверки прошли. Нативные Rust/GPUI проверки на packaging host не запускались: `cargo`, `rustc`, `rustfmt` и `zsh` отсутствуют, host Linux. Поэтому `/workspace/projects/nexus-terminal/current` намеренно не обновлён.

## Источник итерации и материалы

- Основной срез: `nexus-terminal-iteration-62-result.zip`. Это именно candidate, который пользователь запустил и протестировал перед этой итерацией.
- Target compiler diagnostics: три `E0599` в `crates/nexus-ui/src/pane.rs` из-за `.map(String::trim)`.
- `current-62-1.png`: фактический runtime baseline слишком крупного block-filter popup.
- Текст текущего задания: compact filter UI, outside-click dismissal, per-block RAM persistence, persistent turquoise applied-state и regex toggle.

Более старые архивы не смешивались с текущим candidate как с source of truth.

## Что сделано

### Исправление target compilation diagnostics

- Все три проблемных `.map(String::trim)` заменены на корректный вызов `str::trim` через closure над `&String`: `.map(|query| query.trim())`.
- Семантика не менялась: query по-прежнему trim-ится только при чтении для matching/signature, исходное введённое значение хранится как прежде.
- Добавлен dependency-free contract, который не позволяет вернуть этот конкретный `E0599` в следующих итерациях.

### Compact block-filter popup

По присланному runtime screenshot popup был слишком высоким и типографически крупным относительно block controls.

- Ширина popup ограничена `314 px`.
- Высота input/control row приведена к `22 px`.
- Filter input получает явный размер текста `10 px`.
- Counter и mode-buttons уменьшены до `8.5 px`, clear control до `11 px`.
- Уменьшены внутренние отступы и corner radius; placeholder сокращён до `Filter output`.
- Popup остаётся absolute overlay и не влияет на высоту блока или virtual list geometry.
- Одинаковая compact geometry применяется в основном virtualized renderer и legacy fallback.

### Outside-click dismissal без потери фильтра

- `active_search_block` теперь означает только видимость/фокус popup, а не существование фильтра.
- Left click вне popup закрывает popup, но не удаляет query и mode state.
- Click внутри popup и по funnel-button останавливает propagation, поэтому сам interaction не закрывает поверхность преждевременно.
- Outside-click handler сознательно не принудительно возвращает фокус composer-у: если пользователь кликнул другое реальное text-input поле, оно должно получить focus. Для обычного timeline interaction сохраняется существующий NativePrompt focus-restoration path.
- `Escape` закрывает popup через общий overlay/cancel path и больше не очищает query автоматически.

### Per-block in-memory persistence и applied state

- Query остаётся в существующем `block_search_queries: HashMap<BlockId, String>`.
- Case mode хранится в `block_filter_case_sensitive: HashSet<BlockId>`.
- Новый regex mode хранится в `block_filter_regex: HashSet<BlockId>`.
- Эти структуры являются состоянием `PaneView`; в БД/portable config filter state не записывается и исчезает после restart приложения.
- При повторном открытии funnel того же блока `InputState` восстанавливается из сохранённого query.
- Если query непустой и matcher валиден, funnel остаётся залит `Palette::accent()` даже при закрытом popup. Иконка получает контрастный theme background color.
- Простое закрытие popup фильтр не отключает. Сброс выполняется только явным clear action.

### Regex filter mode

- Добавлена компактная toggle-кнопка `.*`; по умолчанию regex выключен.
- Regex mode является независимым per-block option и работает вместе с существующим `Aa` case-sensitivity toggle.
- Используется уже закреплённый в workspace `regex = 1.12.2`; в `nexus-ui` подключена workspace dependency, новая dependency family не добавлялась.
- Matcher создаётся один раз на filter/render pass, а не компилируется для каждой строки.
- При выключенном regex сохраняется прежний literal substring filter.
- При regex on + `Aa` off matching case-insensitive; при `Aa` on case-sensitive.
- Invalid regex не уничтожает/не скрывает output: block возвращается к исходному выводу, popup показывает `regex!` warning, funnel не отображается как успешно применённый.
- Query остаётся в RAM и пользователь может поправить выражение без потери введённого текста.

### Virtualization и invalidation

- Regex/case state участвуют в `timeline_structure_signature`, поэтому изменение mode инвалидирует соответствующую virtual presentation.
- Virtual block filter по-прежнему применяется до output chunking: фильтр не создаёт второй terminal transcript и не вводит отдельный source of truth.
- Legacy selection hit-test использует тот же matcher, чтобы видимые строки и text-selection offsets не расходились.
- Для regex mode не запускается literal substring highlighter по исходной regex-строке.

## Изменённые / новые файлы

- `.llm/project.json` → iteration 63, source candidate, native commands и актуальные ограничения.
- `.llm/decisions.md` → зафиксированы lifetime popup/filter state, outside-click/focus contract, regex semantics и invalid-regex policy.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-63 compile/filter acceptance и packaging limitations.
- `CHANGELOG.md` → release note `0.3.63`.
- `crates/nexus-ui/Cargo.toml` → подключён существующий workspace `regex` dependency.
- `crates/nexus-ui/src/pane.rs` → compiler repair, compact popup, outside-click dismissal, persistent applied funnel, regex matcher/state/UI, regression tests.
- `docs/ITERATION_63_COMPILE_FILTER_REGEX_2026-08-07.md` → архитектура и manual acceptance текущей итерации.
- `scripts/check.sh` → iteration-63 validator включён в стандартный workflow.
- `scripts/validate-iteration-62.py` → historical contract ослаблен только в части текущего iteration metadata и прежнего имени literal matcher, чтобы корректно валидировать последующие итерации.
- `scripts/validate-iteration-63.py` → 11 dependency-free contracts текущего изменения.
- `MANIFEST.sha256` → пересобран для полного candidate repository.

## Архитектурные решения, важные для следующих итераций

1. **Popup visibility и filter lifetime разделены.** `active_search_block` нельзя использовать как признак того, применяется ли фильтр.
2. **Filter state остаётся transient pane state.** Query/case/regex живут по `BlockId` только в RAM и не попадают в DB/session archive/config.
3. **Funnel отражает applied state, а не open state.** Акцентная заливка означает валидный непустой активный фильтр независимо от видимости popup.
4. **Invalid regex non-destructive.** Ошибка пользовательского выражения не должна превращать block в пустой output или уничтожать retained source lines.
5. **Regex компилируется вне line loop.** При дальнейшем расширении matcher нельзя переносить `Regex::new` в per-line rendering/hit-testing loop.
6. **Filter остаётся presentation transform.** Не создавать отдельный filtered transcript/source model; virtual chunks, selection и copy должны продолжать опираться на согласованную visible presentation.
7. **Outside click не равен focus composer.** Dismissal overlay не должен отбирать focus у другого явного text owner.

## Проверки

| Команда / проверка | Статус | Результат / причина |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | финальный candidate: `398 files`, workspace manifest contract passed |
| `python3 scripts/validate-iteration-58.py` | passed | все contracts passed |
| `python3 scripts/validate-iteration-59.py` | passed | `12/12` |
| `python3 scripts/validate-iteration-60.py` | passed | `12/12` |
| `python3 scripts/validate-iteration-61.py` | passed | `10/10` |
| `python3 scripts/validate-iteration-62.py` | passed | `11/11` |
| `python3 scripts/validate-iteration-63.py` | passed | `11/11` |
| `bash -n scripts/check.sh` | passed | shell syntax accepted |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax accepted |
| `python3 -m py_compile scripts/*.py` | passed | выполнено до финальной очистки generated `__pycache__`; cache удалён из candidate |
| `sha256sum -c MANIFEST.sha256` | passed | все `397` manifest entries verified |
| `unzip -t /mnt/data/nexus-terminal-iteration-63-result.zip` | passed | compressed archive verified without errors |
| extracted ZIP → `sha256sum -c MANIFEST.sha256` | passed | `397/397` manifest entries verified after round-trip packaging; `398` repository files extracted |
| result ZIP forbidden-path scan | passed | нет `target/build/dist/node_modules/.git/__pycache__`, `*.pyc`, `*.log` |
| `./scripts/check.sh` | failed | все dependency-free validators 58–63 прошли; затем `cargo: command not found`, exit `127` |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют на packaging host |
| `cargo check --workspace --all-targets --all-features` | not-run | `cargo` отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | `cargo`/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | `cargo` отсутствует |
| `cargo build -p nexus-app --release` | not-run | `cargo` отсутствует |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | `cargo` отсутствует; live GPUI/AppKit unavailable on Linux packaging host |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует |
| target-macOS filter UX | not-run | требуется реальный GPUI/AppKit runtime |

## Как собрать / запустить / проверить вручную

Из корня репозитория на target Mac:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p nexus-app --release
RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app
```

Дополнительно:

```bash
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
python3 scripts/validate-iteration-63.py
sha256sum -c MANIFEST.sha256
```

Manual acceptance iteration 63:

1. **Compile repair:** предыдущие три `E0599` на `.map(String::trim)` должны исчезнуть. Если Rust покажет следующий diagnostic, сохранить полный compiler output.
2. **Compact popup:** открыть filter на block с output. Popup должен быть заметно компактнее iteration 62, текст и `.* / Aa / ×` должны помещаться в одну строку без clipping.
3. **Outside click:** ввести `foo`, затем click по block/output/composer/другому control вне popup. Popup закрывается, output остаётся отфильтрованным.
4. **Reopen:** снова нажать funnel того же блока. В input уже находится `foo`, режимы `.*` и `Aa` восстановлены.
5. **Applied funnel:** после закрытия popup funnel остаётся ярко бирюзовым, пока валидный непустой filter применяется. После explicit clear возвращается обычное состояние.
6. **Literal mode:** `.*` выключен. `foo.bar` ищется буквально, а не как regex.
7. **Regex mode:** включить `.*`, использовать выражение вроде `^error\\s+\\d+$`. Проверить case-insensitive default и `Aa` case-sensitive behavior.
8. **Invalid regex:** ввести `[`. Исходный output остаётся видимым, popup показывает `regex!`, funnel не притворяется успешно применённым. Исправление expression немедленно возвращает filtering.
9. **RAM lifetime:** закрыть/reopen popup в рамках работы приложения → query остаётся. Полностью перезапустить Nexus → transient filter state сбрасывается.
10. **Scroll isolation/regression:** wheel над filter popup не двигает основной timeline; Ctrl+R, Ctrl+T, Cmd+Shift+F, mini-app и review surfaces сохраняют isolation iteration 61.

## Известные ограничения

- Нативная компиляция iteration 63 на packaging host не доказана. Три известные `String::trim` ошибки устранены на уровне source, но только target `cargo check` покажет следующий скрытый diagnostic, если он существует.
- Compact values проверены source-contract тестами, но фактический GPUI glyph/layout результат требует target-Mac screenshot.
- Outside-click dismissal реализован на pane interaction boundary; controls, которые намеренно останавливают mouse propagation как отдельные overlay owners, сохраняют собственную event ownership.
- Regex использует Rust `regex` semantics, а не PCRE/backtracking extensions. Это сознательно bounded решение для UI filtering.
- Filter persistence намеренно только in-memory. После restart состояние не восстанавливается.
- Remote workspace file search остаётся намеренно отключён в SSH panes до появления настоящего remote search service.
- Candidate не promoted в `/workspace/projects/nexus-terminal/current` до native Rust и target-Mac gates.

## Что важно для следующей итерации

- Первым делом прислать полный вывод `cargo check`/`cargo run`; предыдущий compiler blocker должен быть снят.
- Если сборка проходит, проверить compact popup и прислать screenshot открытого filter после iteration 63: это даст точный visual baseline для дальнейшей подгонки без угадывания.
- Отдельно проверить outside-click → filter remains applied → reopen restores query.
- Проверить literal/regex/invalid-regex paths на большом block output и на live-running block.
- После успешных native gates iteration 63 можно будет рассматривать для promotion в `current`; до этого предыдущее состояние сохранено.
