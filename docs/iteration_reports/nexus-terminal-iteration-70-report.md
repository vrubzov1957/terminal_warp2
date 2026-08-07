# nexus-terminal iteration 70 report

## Статус

**PARTIAL**

Кандидат iteration 70 подготовлен на основе точного `nexus-terminal-iteration-69-result.zip`, который является основным источником истины этой итерации. Дополнительно использован ранее переданный `warp_v1_big.zip` исключительно как архитектурный референс для grapheme/cell-width модели терминала. Код Warp в Nexus не переносился и архивы не смешивались.

Задание итерации закрыто по source-level реализации: успешный Enter из native composer теперь инициирует явный O(1) переход к настоящему хвосту timeline, а ширина сложных emoji/ZWJ/modifier sequences вычисляется как ширина terminal grapheme, а не как число Unicode scalar values. При этом не менялись итерационные performance-инварианты renderer/list pipeline.

Нативные Rust/GPUI проверки на packaging-host выполнить невозможно: отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `zsh`, и окружение не является macOS. Поэтому кандидат не продвигается в `/workspace/projects/nexus-terminal/current` до target-Mac gate.

## Что сделано

- Добавлен отдельный one-shot state `pending_submission_scroll_to_tail` для Enter из native composer.
- После успешной отправки обычной или пустой prompt-команды timeline получает явный jump к GPUI native bottom sentinel через тот же `ListState`.
- Exact submit jump использует `ListOffset.item_ix == item_count`, то есть настоящий framework tail, а не только `scroll_to_reveal_item(last)`.
- Existing `pending_scroll_to_tail` сохранён отдельно для обычного live-tail/reveal поведения; его семантика не переписана.
- Новый jump не использует `measure_all`, полное измерение history, второй scroll offset или материализацию transcript.
- В `nexus-terminal` введён дешёвый terminal-grapheme width invariant: printable grapheme занимает 1..=2 grid cells независимо от количества UTF-8 bytes/Unicode scalars.
- Тот же invariant применяется как при первом scalar grapheme, так и при последующем расширении grapheme modifier/ZWJ/variation selector символами.
- В `nexus-ui` тем же правилом пользуются:
  - live-row display width comparison;
  - terminal hard-wrap geometry;
  - direct terminal scene cell placement;
  - terminal-column → byte-offset mapping для pointer/text interaction.
- Tabs продолжают использовать column-relative tab stop, а actual glyph paint по-прежнему использует cached GPUI shaping. Font shaping не добавлен в layout hot path.
- Добавлены Rust regression tests для:
  - GPUI exact-bottom sentinel offset;
  - нескольких сложных emoji sequence, занимающих по две terminal cells каждый;
  - direct scene columns `0, 2, 4` для трёх complex emoji;
  - semantic transcript cursor/grid width complex emoji.
- По Warp reference подтверждён архитектурный принцип: terminal cell width хранится/используется отдельно от UTF-8 byte length grapheme. Nexus использует собственную существующую projection/grid архитектуру и только фиксирует тот же invariant.
- Повторно сохранены performance baseline iterations 59/69:
  - `TIMELINE_OUTPUT_CHUNK_LINES = 24`;
  - `TIMELINE_VIEWPORT_CACHE_LIMIT = 256`;
  - GPUI `ListState` как единственная timeline scroll model;
  - display-first direct renderer;
  - live output incremental merge;
  - iteration-69 repaint coalescing;
  - snapshot cadence 32/64/125/250 ms не менялась.

## Изменённые/новые файлы

- `crates/nexus-ui/src/pane.rs` → submission-specific exact-tail navigation, grapheme-cell width helper, renderer/wrap/hit-mapping integration и regression tests.
- `crates/nexus-terminal/src/transcript.rs` → 1..=2-cell grapheme invariant в semantic terminal transcript и complex-emoji regression test.
- `scripts/validate-iteration-69.py` → historical metadata gate теперь допускает последующие candidate iterations без ослабления iteration-69 архитектурных проверок.
- `scripts/validate-iteration-70.py` → dependency-free contracts iteration 70.
- `scripts/check.sh` → iteration-70 validator включён в стандартный pipeline.
- `docs/ITERATION_70_SUBMIT_TAIL_AND_GRAPHEME_WIDTH_2026-08-08.md` → архитектурное описание и target acceptance.
- `.llm/project.json` → iteration/source/candidate/tests/limitations обновлены на 70.
- `.llm/decisions.md` → зафиксированы exact-submit tail и terminal-grapheme width invariants.
- `.llm/reports/nexus-terminal-iteration-70-report.md` → этот отчёт внутри candidate tree.
- `CHANGELOG.md` → запись `0.3.70`.
- `BUILD_AND_VALIDATION_NOTE.md` → iteration-70 build/validation note.
- `MANIFEST.sha256` → пересчитывается после окончательного формирования candidate tree.

## Архитектурные решения, важные для следующих итераций

- Enter из native composer является явным navigation intent: пользователь ожидает оказаться на самом новом хвосте независимо от того, где читал history до отправки команды.
- Это не повод менять общую live-tail state machine. Submission jump и ordinary tail reveal должны оставаться разными состояниями.
- Exact-tail jump обязан оставаться O(1) и использовать существующий GPUI `ListState`; никаких parallel scroll models или full-list measurement.
- Terminal layout нельзя оценивать по UTF-8 length или scalar count. Extended grapheme cluster является одной layout unit, а terminal cell width ограничена 1 или 2 cells.
- Для terminal grid width не нужен font shaping. Shaping остаётся cached paint concern; layout hot path должен быть дешёвым и deterministic.
- В случае дальнейшей эволюции domain model предпочтительно сохранять cell-width metadata ближе к authoritative grid, но эта итерация намеренно не расширяет public `StyledLine/StyledRun` API ради двух точечных багов.
- Warp source остаётся reference-only. Полезный переносимый принцип: `grapheme bytes != terminal cell width`.
- Нельзя ради emoji correctness деградировать iteration-59 huge-history performance или iteration-69 Rich animation CPU path.

## Проверки

| Команда / проверка | Результат | Причина / результат |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | repository static contracts |
| `python3 scripts/validate-iteration-58.py` … `validate-iteration-69.py` | passed | historical architecture/behavior contracts сохранены |
| `python3 scripts/validate-iteration-70.py` | passed | 10/10 source contracts |
| `python3 -m py_compile scripts/validate-iteration-69.py scripts/validate-iteration-70.py` | passed | Python validator syntax; generated cache removed before packaging |
| `bash -n scripts/check.sh` | passed | check-runner syntax |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration syntax |
| `./scripts/check.sh` | failed | dependency-free validations pass, затем `cargo: command not found` |
| `cargo fmt --all -- --check` | not-run | `cargo`/`rustfmt` отсутствуют |
| `cargo check --workspace --all-targets --all-features` | not-run | Rust toolchain отсутствует |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not-run | Rust toolchain/Clippy отсутствуют |
| `cargo test --workspace --all-features` | not-run | Rust toolchain отсутствует |
| `cargo build -p nexus-app --release` | not-run | Rust toolchain отсутствует |
| `RUST_LOG=${RUST_LOG:-nexus=info} cargo run -p nexus-app` | not-run | Rust toolchain + target macOS GPUI runtime отсутствуют |
| `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` | not-run | `zsh` отсутствует |
| Warp reference source audit | passed | grapheme byte length и cell width разделены; code copy не выполнялся |
| `sha256sum -c MANIFEST.sha256` | passed | финальный candidate tree проверен после пересчёта manifest |
| Повторная распаковка result ZIP + manifest check | passed | итоговый archive tree повторно проверен после packaging |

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
for n in {58..70}; do python3 scripts/validate-iteration-$n.py; done
```

Manual acceptance:

1. Создать большую history timeline, уйти далеко вверх, в native composer набрать команду и нажать Enter. Timeline должен сразу оказаться в самом низу самого нового блока, без поэтапного пролистывания.
2. Повторить на истории с сотнями тысяч строк. Jump должен оставаться мгновенным; CPU/scroll smoothness iteration 59 не должны деградировать.
3. Запустить команду, которая печатает `A👩🏽‍💻B`, `🇷🇺`, `🧑🏿‍🦰👩‍🦲🧔🏿‍♂️` и длинную строку с этими emoji около правого края terminal width. Следующий текст и wrap должны учитывать один grapheme как 1/2 terminal cells, а не число scalars.
4. Проверить selection/copy вокруг wide emoji, чтобы mouse-column mapping не попадал внутрь UTF-8 sequence.
5. Повторить Python/Rich animated workload iteration 69 и сравнить CPU/FPS. Эта итерация не должна ухудшить repaint coalescing.
6. Повторить iteration-59 huge-output scrolling fixture и static server workload.

## Известные ограничения

- Packaging-host не подтверждает Rust compilation, rustfmt, Clippy, Rust tests или macOS GPUI runtime.
- Terminal emoji layout сознательно следует grid semantics: многие emoji занимают две terminal cells, хотя визуально являются одним user-perceived character.
- `StyledLine/StyledRun` пока не несут explicit grapheme cell-width metadata. UI дешёво восстанавливает его через Unicode grapheme segmentation + terminal 1..=2 invariant. Это соответствует текущему scope и не вводит новый public-domain API.
- Rare ANSI style changes внутри одного Unicode grapheme остаются вне нормального terminal-producer contract; эта итерация не объединяет grapheme через styled-run boundaries ценой allocation/shaping.
- Candidate не заменяет `current` до native target-Mac gate.

## Что важно для следующей итерации

- Прислать полный `cargo run`, а при любом warning/error также полный `cargo check` и `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
- Сообщить результат двух ручных acceptance-пунктов: Enter из середины большой history и complex emoji около wrap boundary.
- Если появится конкретный emoji, который всё ещё занимает неверную ширину, прислать его literal string. Это позволит добавить точный regression fixture вместо расширения hot-path логики вслепую.
- Повторно сохранить performance показатели Rich animation и huge-history scroll как release gates.
