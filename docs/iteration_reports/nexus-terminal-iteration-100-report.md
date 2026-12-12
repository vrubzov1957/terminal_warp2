# Nexus Terminal — Отчет об итерации 100

## Статус

**PARTIAL**

Кандидат iteration 100 реализует корректную многострочную state machine истории composer и симметричный AutoGrow grow/shrink. Все доступные на packaging-host dependency-free/source/model/tooling проверки проходят. Нативные Rust/macOS gates на этом хосте выполнить невозможно: отсутствуют `cargo`, `rustc`, `rustfmt`, `clippy-driver`, `just` и `zsh`. Поэтому `current` не продвигался; требуется target-Mac acceptance.

## Входные данные / источник истины

- Авторитетный текущий снимок: `archive_v99.zip`.
- SHA-256: `131b9a85503b24c439ac650ed509d27fedb7de8f76a77c0e39620970b5d55af1`.
- Пользователь явно указал этот архив как точку отсчета после форматирования и правок другого разработчика.
- Старые result-архивы не накладывались поверх `archive_v99.zip`.
- Сохраненный исследовательский документ semantic input: `docs/NEXUS_SEMANTIC_INPUT_HIGHLIGHTING_RESEARCH_TZ_2026-08-11.md`.

## Наблюдаемые проблемы

1. Composer увеличивался при soft-wrap/multiline, но после удаления текста не возвращался надежно к высоте одной строки.
2. Предыдущая попытка поддержать multiline отключила старую shell-like историю для любого `visual_rows > 1`.
3. Старое поведение history preview должно сохраняться для multiline-кандидатов:
   - первый `Up` от текущего draft ищет newest-first prefix-match;
   - дальнейшие `Up/Down` листают кандидаты независимо от числа визуальных строк;
   - `Down` за самым новым кандидатом возвращает исходный draft и исходный cursor;
   - `Right` принимает preview как новый draft;
   - `Left`/клик мыши прекращают browse-state и передают caret обратно нативному editor;
   - после выхода из browse-state `Up/Down` снова являются навигацией caret внутри multiline, а history может быть активирована только с подходящей границы.

## Выполнено

### 1. Введена явная state machine истории composer

В `crates/nexus-ui/src/pane.rs` косвенное состояние на основе `prompt_history_index`/draft заменено на `PromptHistoryNavigation`:

- `Editing` — обычное редактирование, native caret владеет вертикальными стрелками внутри текста;
- `Browsing { values, index, draft, draft_cursor_byte }` — frozen prefix-search session.

Переходы отделены от отображения через `PromptHistoryStep`:

- `Preview(value)`;
- `RestoreDraft { value, cursor_byte }`;
- `Noop`.

Это исключает зависимость history UX от текущей высоты preview-кандидата.

### 2. Первый Up замораживает исходный draft и UTF-8 cursor

При входе в browsing сохраняются:

- полный исходный draft;
- точный cursor byte offset;
- newest-first уникальные prefix matches из уже существующего history source.

Сам источник истории, порядок и prefix matching не переписывались.

### 3. Многострочные кандидаты листаются как единые history records

Пока state = `Browsing`:

- `Up` всегда означает older candidate;
- `Down` всегда означает newer candidate;
- количество hard/soft-wrap строк кандидата не влияет на переключение;
- `Down` после newest candidate восстанавливает frozen draft и cursor и возвращает state в `Editing`.

### 4. Редактор и история получили четкую ownership boundary

В `Editing`:

- `Up` начинает history только при caret на верхней **визуальной soft-wrap строке** и без выделения;
- `Up` на остальных visual rows остается native editor navigation;
- `Down` у свежего draft остается native editor action: более нового history record относительно live draft не существует.

В `Browsing` обе стрелки принадлежат history независимо от visual row.

Если есть selection, history не крадет `Up`; selection/caret остается собственностью `InputState`.

### 5. Right / Left / mouse / Escape имеют детерминированную семантику

- `Right` в `Browsing` принимает видимый preview, оставляет текст и переводит state в `Editing`. Следующий history search использует уже принятый текст как новый prefix.
- `Left` выходит из `Browsing`, но не останавливает native action: после state transition `InputState` реально двигает caret влево.
- Left mouse click сначала завершает browse-state, затем native `InputState` размещает caret в выбранном месте.
- `Escape` отменяет preview, возвращая frozen draft + точный cursor.
- `Enter`, `Shift+Enter`, `Tab` сначала коммитят видимый history preview как текущий draft, затем выполняют свою обычную composer-семантику.
- `Cmd+Enter`/`Ctrl+Enter` не перехватываются этим механизмом.

### 6. Реальное редактирование инвалидирует browsing state

Непрограммный `InputEvent::Change` переводит state в `Editing`. Программная подмена history-preview помечается `programmatic_history_change`, поэтому показ следующего кандидата не уничтожает browsing session.

### 7. Добавлен exact visual-row seam в pinned `gpui-component 0.5.1`

Nexus patcher добавляет узкие read-only helpers поверх существующего `InputState`/`TextWrapper`:

- `nexus_cursor_visual_row()` — визуальная soft-wrap строка caret;
- `nexus_has_selection()` — есть ли реальное selection.

Перенос текста не пересчитывается второй независимой реализацией в Nexus UI: используется уже существующий `TextWrapper` pinned editor dependency.

### 8. AutoGrow shrink снова симметричен grow

Host geometry для AutoGrow теперь получает visible row truth из текущего wrapped buffer, с native min/max clamp, вместо доверия потенциально устаревшему сохраненному `mode.rows()`.

Добавлен idempotent `nexus_reconcile_auto_grow_rows()`:

- вызывает native `InputMode::update_auto_grow(&TextWrapper)`;
- уведомляет GPUI только если row count реально изменился;
- вызывается на каждом composer `InputEvent::Change` до host geometry read;
- также вызывается для programmatic `set_value` путей — history preview, clear, submit/reset.

Таким образом одна и та же схема покрывает grow и shrink, включая возврат к одной строке.

### 9. Сохранен half-window cap и один internal-scroll owner

Dynamic AutoGrow `max_rows` по-прежнему ограничивает composer примерно половиной текущей высоты окна. При overflow не добавлялся второй scroll container: внутренний scroll остается у native `InputState`, а cursor-navigation/wheel используют его существующую модель.

### 10. UTF-8 cursor restoration защищен

Programmatic helper устанавливает cursor через byte offset, предварительно приводя его к допустимой UTF-8 char boundary. Добавлены/сохранены regressions с `Документы` и emoji, включая Escape/Down restore исходного cursor.

### 11. Build graph iteration 99 сохранен

В authoritative `archive_v99.zip` отсутствовали repo-level `[patch.crates-io]` / target-local resolver entries, хотя iteration-99 build invariant требует одинаковый exact `gpui-component 0.5.1` graph для raw Cargo и wrapper. Они восстановлены в `.cargo/config.toml`; wrapper-based graph не удалялся.

### 12. Подчищены forward-compatibility и Clippy hazards

- восстановлены `.gitignore` правила для local intent corpora/venv/staging;
- новый history path использует `clone_into`, чтобы не создавать `clippy::assigning_clones` hazard;
- исторические validators обновлялись только там, где они фиксировали устаревшую форму исходника/lineage, а не продуктовый runtime invariant;
- iteration 72 принимает новую формулировку сохраненной Right-history semantics;
- validators 91–96 принимают явно предоставленный `archive_v99.zip` / iteration-100 candidate lineage.

## Измененные / новые файлы относительно `archive_v99.zip`

Изменены:

- `.cargo/config.toml`
- `.gitignore`
- `.llm/decisions.md`
- `.llm/project.json`
- `BUILD_AND_VALIDATION_NOTE.md`
- `CHANGELOG.md`
- `README.md`
- `crates/nexus-ui/src/pane.rs`
- `docs/IMPLEMENTATION_STATUS.md`
- `scripts/check.sh`
- `scripts/patch-gpui-component-semantic-input.py`
- `scripts/validate-iteration-72.py`
- `scripts/validate-iteration-91.py`
- `scripts/validate-iteration-92.py`
- `scripts/validate-iteration-93.py`
- `scripts/validate-iteration-94.py`
- `scripts/validate-iteration-96.py`
- `scripts/validate-iteration-97.py`
- `scripts/validate-iteration-98.py`
- `scripts/validate-iteration-99.py`

Новые:

- `docs/ITERATION_100_COMPOSER_HISTORY_STATE_MACHINE_AUTOGROW_SHRINK_2026-08-11.md`
- `docs/iteration_reports/nexus-terminal-iteration-100-report.md`
- `scripts/validate-iteration-100.py`

## Архитектурные решения

1. History browsing — явное состояние, а не побочный эффект индекса/высоты editor.
2. Frozen draft/prefix/cursor живут ровно одну browse session.
3. В `Browsing` record navigation имеет приоритет над visual-line navigation; в `Editing` — наоборот.
4. Shell history можно начать с `Up` только на верхней visual row; свежий draft не имеет «newer history», поэтому `Down` не начинает browse session.
5. Right = accept; Left/mouse = keep preview but return caret ownership; Escape/Down-past-newest = restore frozen draft/cursor.
6. Selection никогда не должно случайно активировать shell history.
7. Soft-wrap truth принадлежит pinned `TextWrapper`; Nexus не внедряет второй line-wrap engine.
8. AutoGrow host geometry читает current wrapped rows и использует idempotent native reconciliation.
9. Half-window cap остается native `InputMode::AutoGrow.max_rows`; внутренний overflow scroll не дублируется внешним ScrollView.
10. Реальный edit завершает history session; программное отображение preview не считается пользовательским edit.
11. Semantic highlighting/path cache/UTF-8 PTY/history architecture предыдущих итераций не откатывается.

## Проверки на packaging-host

### Source / historical contracts

- `python3 scripts/static-validate.py` — passed (`582 files` на финальном очищенном дереве, включая `MANIFEST.sha256`).
- Все dependency-free validators **58–100** прошли.
- Недавние точные результаты:
  - iteration 91: `17/17`
  - iteration 92: `17/17`
  - iteration 93: `10/10`
  - iteration 94: `12/12`
  - iteration 95: `16/16`
  - iteration 96: `17/17`
  - iteration 97: `18/18`
  - iteration 98: `18/18`
  - iteration 99: `18/18`
  - iteration 100: `19/19`

### Intent/model gates

- Family router holdout:
  - all accuracy `0.8848920863309353`, top3 `0.9928057553956835`;
  - EN `0.9 / 1.0`;
  - RU `0.9333333333333333 / 0.9777777777777777`;
  - multilingual `0.8333333333333334 / 1.0`.
- Action router: top1 `0.8947368421052632`, top3 `1.0`, critical `16/16`, leakage `0`.
- TipGate: accuracy `0.8696`, visible precision `1.0`, leakage `0`.
- TipPolicy: failures `0`, reviewed visible precision `1.0`.
- Model bundle: `1,148,499` bytes / `1.095 MiB` < `4 MiB`.

### Tooling / syntax

- `python3 -m compileall -q scripts tools/intent-training` — passed.
- TOML parse via Python `tomllib`:
  - `Cargo.toml` — passed;
  - `.cargo/config.toml` — passed.
- Bash `-n` по repository shell scripts / Bash integration — passed.

После compileall generated `__pycache__` / `.pyc` удалены перед packaging.

### Native gates — реально запущены, но toolchain отсутствует

- `cargo fmt --all -- --check` → `cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh check --workspace --all-targets --all-features` → `cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh clippy --workspace --all-targets --all-features -- -D warnings` → `cargo: command not found`, exit `127`.
- `./scripts/cargo-nexus.sh test --workspace --all-features` → `cargo: command not found`, exit `127`.
- `zsh -n assets/shell-integration/nexus-zsh-integration.zsh` → `zsh: command not found`, exit `127`.
- `just verify-gpui-patch` → `just: command not found`, exit `127`.
- `just native-rust` → `just: command not found`, exit `127`.

## Точная target-Mac проверка

Из свежей распаковки iteration 100:

```bash
./scripts/bootstrap-macos.sh
just verify-gpui-patch
just native-rust
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
just run
```

Для глубокой semantic paint диагностики только отдельно:

```bash
just run-semantic-paint-trace
```

Этот TRACE-режим не использовать для оценки input latency.

### Manual UX acceptance matrix

1. **Shrink до одной строки**
   - ввести длинную soft-wrapped команду до 3–5 строк;
   - удалить текст постепенно;
   - composer должен плавно уменьшаться 5→4→3→2→1;
   - `Cmd+A` → Backspace и submit→empty также должны сразу вернуть 1 строку.

2. **Half-window overflow**
   - довести draft выше 50% окна;
   - внешний composer больше не растет;
   - wheel и Up/Down caret navigation должны прокручивать текст внутри InputState;
   - terminal blocks остаются выше composer.

3. **Старый single-line history UX**
   - выполнить/иметь историю `uv sync`, затем `uv run summary ...`;
   - ввести `uv`;
   - `Up` → newest matching `uv run summary ...`;
   - `Up` → `uv sync`;
   - `Down` → `uv run summary ...`;
   - `Right` → принять preview;
   - следующий `Up` должен начать новый search с принятого `uv run summary ...` prefix.

4. **Multiline history record**
   - history candidate должен содержать soft-wrap либо explicit newline;
   - находясь в browsing, `Up/Down` переключают whole records, не двигают caret между строками;
   - `Down` past newest восстанавливает исходный draft и cursor.

5. **Left cancels browsing into edit**
   - открыть history preview;
   - `Left`;
   - текст preview остается;
   - caret реально сдвигается влево;
   - следующие Up/Down перемещают caret внутри multiline до boundary;
   - на верхней visual row `Up` начинает уже новый prefix-history session от текущего preview text.

6. **Mouse edit**
   - открыть multiline history preview;
   - кликнуть в середину любой строки;
   - browse-state прекращается, caret попадает в выбранную позицию;
   - vertical arrows работают как native multiline editor navigation.

7. **Escape restore**
   - в исходном UTF-8 draft поставить caret не в конец, например `echo 🦀 Документы`;
   - `Up` открыть history;
   - `Escape`;
   - должен вернуться исходный draft и тот же logical cursor.

8. **Selection ownership**
   - выделить текст на верхней visual row;
   - `Up` не должен открывать history и ломать selection.

9. **Semantic/UTF-8 regression**
   - повторить существующие semantic cases (`freeb`, `freebuff`, `uv run ... /Users/.../Документы/...`);
   - проверить Nexus DB и `~/.zsh_history` на byte-exact UTF-8.

## Известные ограничения

- Нативный build/Clippy/test не доказан на packaging-host из-за отсутствующего toolchain.
- Поведение actual GPUI event ordering между raw key capture/action capture/native InputState требует живой macOS acceptance, особенно Left/mouse переходы и soft-wrap boundary.
- Внутренний scroll должен быть проверен мышью/trackpad после достижения half-window cap.
- `current` не продвигается до target acceptance.

## Следующая итерация

Если target-Mac компиляция пройдет, следующий feedback должен содержать:

- результаты shrink 5→1;
- single-line и multiline history sequence;
- Left/Right/Escape/mouse acceptance;
- internal scroll при cap;
- при любом отклонении — `just run` лог, а `run-semantic-paint-trace` только если проблема действительно в semantic paint.
