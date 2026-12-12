# Iteration 142 — GPUI moves to the `gpui-pre` 0.3.9 line

**Status: PARTIAL (2026-11-12).** The whole application now builds on `gpui-pre 0.3.9` (imported as `gpui`, so every `use gpui::…` is untouched), `gpui-platform 0.3.9` for the process entry point, and `gpui-component 0.7.3` + `gpui-base 0.7.3`; the previous pins were `gpui 0.2.2` and `gpui-component 0.5.1`. `gpui-terminal 0.1.0` is deleted because it was built against `gpui 0.2.2` and would have linked a second framework instance; its two framework-free modules (PTY key encoding, SGR 1006 mouse reporting) are vendored into `nexus-ui` as `terminal_keys`/`terminal_mouse` with their upstream attribution and tests. The semantic-input patch moved from `gpui-component 0.5.1` to `gpui-base 0.7.3` — the engine `gpui-component 0.7.3` re-exports — with the same `custom_highlights`/`nexus_*` contract and unchanged call sites. The composer, `ai_prompt` and `ai_system_prompt` are `TextareaState`/`Textarea`, because `auto_grow` and `multi_line` only exist on the 0.7.3 multi-line mode. Shift-Enter was repaired to the new `Enter { secondary, shift }` action shape, and the per-frame semantic paint TRACE was removed rather than ported, since `gpui-base` has no logging dependency; the change-driven `nexus::composer_semantics` DEBUG log remains the semantic evidence. Native gates on the pinned 1.99.1 toolchain: `check`, `clippy -D warnings`, `test --workspace` (719 passed / 0 failed / 57 suites), `static-validate.py` and `verify-gpui-base-resolution.sh` all pass, and the dependency graph carries exactly one `gpui-pre`. Live GUI acceptance (fonts, Textarea caret/auto-grow, semantic colours, alternate-screen capture) and a Windows build of the new platform entry point remain required before SUCCESS. Details: `docs/iteration_reports/nexus-terminal-iteration-142-report.md` and ADR 0033.

---

**Status: PARTIAL (2026-08-14).** Iteration 118 replaces the dual live-output architecture with one authoritative `alacritty_terminal::Term`, metadata-only running semantic projection, capacity-1 latest-wins terminal wakeups and one-revision active frame snapshots. The 2 ms settle/shrink quarantine are removed. A deterministic minimal Hack Nerd Font + Noto Color Emoji + Noto Sans Symbols 2 fallback contract is added; handoff payload slots are intentionally empty until the user inserts the downloaded fonts. Dependency-free architecture gates pass, but native macOS Rust/Clippy/release, frame-by-frame Rich acceptance and matched Instruments CPU remain required before SUCCESS. Details: `docs/ITERATION_118_AUTHORITATIVE_TERMINAL_SURFACE_2026-08-14.md`.

# Iteration 117 — Rich frame atomicity and deterministic glyph fallback

**Status: PARTIAL (2026-08-13).** The v116 renderer already had row-stable live caches, direct selection and a 60 Hz presentation gate, but an ordinary progress redraw could still be snapshotted after one PTY read while later bytes from the same logical frame were queued or milliseconds behind it. Iteration 117 coalesces bounded queued raw reads before DEC/projection, adds a 2 ms unsynchronized settle window with a 17 ms force deadline, removes per-row selection allocation in the direct canvas, and resolves terminal symbol/emoji/Nerd fallback families explicitly. The stale Hack placeholder manifest is corrected to the actual non-empty Hack 3.003 payload in the authoritative archive. Dependency-free contracts pass; native Rust/macOS compile, exact Rich visual acceptance and matched Instruments CPU remain required before promotion. Details: `docs/ITERATION_117_RICH_FRAME_ATOMICITY_AND_GLYPH_FALLBACK_2026-08-13.md`.

# Iteration 112 — Workspace Search variants and compact Search Review

**Status: PARTIAL (2026-08-12).** Iteration 111 is confirmed by the tester to compile on the target Mac. `Cmd+Shift+F` path-provider matching is now scoped to the leaf file/directory name instead of the full relative path, eliminating ancestor-path fuzzy false positives such as `func` matching a `service.py` only because parent components supply the letters. The picker projects one row per path without dropping bounded content matches: repeated locations stay as ordered variants, `n/total` appears before the provider badge, and plain `Tab` cycles the selected file's variants while the composer remains untouched. Search Review chrome is collapsed to one 40 px header with short `Open`, `Folder`, `Full/Matches`, `Esc` controls; the sidebar remains hidden by default. Group projection is one-pass over bounded results and iteration-111 worker/`uniform_list` preview boundaries are preserved. Native Rust/Clippy and live GPUI acceptance remain required for this exact iteration before promotion. Details: `docs/ITERATION_112_SEARCH_VARIANTS_AND_COMPACT_REVIEW_2026-08-12.md`.

# Iteration 110 — SSH welcome recovery and workspace-search picker polish

**Status: PARTIAL (2026-08-12).** The target-Mac SSH-history compile fix is incorporated, Enhanced SSH now recovers the common Ubuntu/Debian cached login MOTD through the existing bounded startup-output seam without running remote MOTD generators, and `Cmd+Shift+F` rows now present highlighted content excerpts or leaf path names with path/location metadata beneath. The stale 220 px inner picker cap that hid the last materialized results is removed. Dependency-free validation passes; native Rust/GPUI/OpenSSH acceptance remains required because the packaging host has no Rust toolchain or macOS GUI runtime. Details: `docs/ITERATION_110_SSH_WELCOME_SEARCH_PICKER_2026-08-12.md`.

# Iteration 109 — SSH host history, remote welcome and desktop completion notifications

**Status: PARTIAL (2026-08-12).** Fresh SSH panes now carry their real `PaneKind::Ssh`/remote identity before history prefetch, and Up/Down augments persistent `ssh:<host-id>` history with the existing bounded hot cache for that same host so sibling tabs see new commands without mixing local/other-host entries. OpenSSH ControlMaster Banner bytes plus successful Enhanced Bash-probe prelude are retained as bounded startup output and projected through the existing `Remote server welcome` card before command blocks. Structured block completion now emits a bounded asynchronous system notification only when GPUI reports the owning window inactive; notification payloads omit command/output text and request sound on supported backends. No new Rust dependency or prompt heuristic was added. Native Rust compilation plus live SSH/macOS/Linux/Windows notification acceptance remain required.

See `docs/ITERATION_109_SSH_HISTORY_WELCOME_NOTIFICATIONS_2026-08-12.md`.

---

# Iteration 108 — fullscreen capture PTY geometry handoff

**Status: PARTIAL (2026-08-12).** The supplied current-vs-Ghostty screenshots expose a terminal-core handoff bug rather than a Vim-specific issue. Native/block mode resized the real PTY from the measured timeline viewport while the hidden `TerminalView` mirror retained an independent grid; visible capture then relied on a `gpui-terminal` callback that fires only when that internal grid changes. Capture-issued PTY dimensions were also not reflected back into `PaneView`, so leaving a TUI could skip the return resize. Iteration 108 shares the latest issued winsize across both geometry owners and keeps the hidden mirror aligned with block-mode rows/columns. `TerminalView` remains the sole geometry owner while capture is visible. A true alternate-screen capture also temporarily suppresses the persistent side-panel overlay without changing its saved open/closed state, so the TUI gets an unobstructed pane and the panel returns after exit. No native/block layout, shell or dependency architecture is replaced. Native Rust/macOS runtime proof remains required on the target Mac.

See `docs/ITERATION_108_FULLSCREEN_CAPTURE_PTY_GEOMETRY_2026-08-12.md`.

---

# Iteration 106 — editable startup composer / deferred adornments

**Status: PARTIAL (2026-08-12).** `it105run.md` resolves the startup regression attribution: PTY/process work is ~9–20 ms and first terminal snapshots arrive in ~12–188 ms, but Nexus waits ~2087–2701 ms from integration load to the first user zsh `precmd`. The post-prompt batched shell catalog then commits in ~0.81–0.96 ms, so alias discovery is already off the critical prompt path. Iteration 106 makes the existing native draft editor usable throughout local startup, keeps Enter/PTY writes gated until verified `Ready`, and defers path/history/semantic/Cactus adornments until that transition. Identical global shell catalogs are no-op replacements, but every pane still reclassifies its own draft when its catalog generation arrives. Native Rust/zsh/macOS GPUI validation remains required.

See `docs/ITERATION_106_STARTUP_DRAFT_DEFERRED_ADORNMENTS_2026-08-12.md`.

---

# Iteration 105 — startup/catalog batching audit

**Status: PARTIAL (2026-08-12).** `it104run.md` confirms the alias repair is working: `github-backup` resolves as `KnownAlias` and paints `CommandExact`. Hot-path performance samples remain sub-millisecond. The PTY/backend path is also fast (~6 ms backend, ~162 ms first terminal snapshot), but bootstrap reaches `Ready` at ~2.403 s. The log has no timestamp at the start of `precmd`, so the 2.2 s gap before catalog frames cannot yet be assigned to user `.zshrc` startup versus pre-catalog integration lifecycle. Iteration 105 adds one startup-only `bootstrap-precmd-ready` marker to make that split observable.

The four catalog kinds are now one optional atomic generation, eliminating three redundant completion-catalog rebuilds and catalog-driven snapshot/semantic refresh cycles. Empty/non-diagnostic composers do not republish semantic highlights on catalog arrival. No keypress-time lookup, debounce, subprocess or path work was added. Native target-Mac verification remains required.

---

# Iteration 104 — zsh alias catalog lifecycle repair

**Status: PARTIAL (2026-08-12).** Target-Mac `it103run.md` contains two definitive `github-backup -> Missing` classifications and zero `composer shell catalog refreshed` / zero final catalog-frame events. The failure is therefore before alias resolution. Nexus sources its zsh integration from the managed `.zshenv` before user `.zshrc`; iteration 103 scheduled catalog discovery only from ZLE `line-init`, which can be replaced later by Oh My Zsh/plugins. Iteration 104 schedules the same guarded one-shot background catalog from `precmd`, which runs after startup configuration and sees the final alias/function tables. `line-init` remains a secondary trigger.

The shared `KnownAlias -> CommandExact` resolver, chunked background transport, AutoGrow/history/UTF-8/semantic renderer and path-validation hot path remain unchanged. Added semantic DEBUG diagnostics report only final catalog kind/count/generation. Native target-Mac proof is still required.

---

# Iteration 103 — shell alias catalog + composer hot-path audit

**Status: PARTIAL (2026-08-12).** The target-Mac iteration-102 runtime log confirms the iteration-102 AutoGrow/semantic/history repairs are visually usable, but `github-backup` is still classified as `Missing`. The resolver itself already supports `KnownAlias`; the failure is upstream catalog transport. zsh/Bash integration formerly kept only the first 500 names per symbol kind. Iteration 103 replaces that silent truncation with bounded background chunks, accumulates them inside terminal projection, and exposes exactly one catalog generation on the final chunk. No `which`, `type`, `command -v`, PATH scan, or subprocess was added to the keypress path.

The same log shows no sustained renderer bottleneck. Deep paint TRACE records every repaint/caret blink by design; weighted runtime samples remain sub-millisecond for normal render/direct-paint work. Two concrete avoidable work sources were repaired: duplicate semantic publication after synchronous programmatic value changes, and false-positive async filesystem validation of quoted program bodies such as Python `MB/s` / division expressions. Existing Warp-style command/subcommand/path roles, complete AutoGrow TextRun coverage, multiline history browsing, UTF-8 handling, half-window cap and native internal scrolling remain unchanged.

Native Rust/Clippy/zsh gates still require the target Mac because the packaging host has no Rust toolchain or zsh. `/workspace/projects/nexus-terminal/current` is not promoted.

---

# Implementation status
## 0.3.102 — 2026-08-11

- Iteration 101 compiled and visually exposed a renderer-contract bug rather than a classifier bug: accepting a contextual/history ghost or merely adding neutral trailing bytes could leave AutoGrow with sparse highlight ranges whose total TextRun length was shorter than the real buffer.
- AutoGrow/TextArea semantic paint now expands sparse semantic islands into a complete visible-byte cover with `HighlightStyle::default()` gaps. Command/subcommand/path colors stay positional while every neutral byte still participates in shaping, soft wrap, caret hit-testing and internal scrolling.
- Programmatic history replacement treats the synchronous `set_value` Change as an intermediate state: semantic publication is deferred until the exact frozen UTF-8 caret is restored. Automatic overlay/tip work is also skipped for that intermediate event.
- Contextual suggestion acceptance now relies on its single `InputEvent::Change` semantic publication instead of immediately reclassifying the same accepted draft a second time.
- The user-confirmed Rust compile fix in the shell-history invalid-record regression uses a UTF-8 string plus `.as_bytes()` for `мир`; non-ASCII `b"..."` literals are forbidden by the iteration-102 contract.
- Packaging remains PARTIAL because this host has no Rust/Cargo/zsh/macOS GPUI runtime. Target Mac must validate native compilation plus the Right/space/multiline/history/color interaction matrix.

## 0.3.101 — 2026-08-11

- `archive_v99.zip` is the authoritative current snapshot. The supplied `it100run.md` proves classification remained correct while AutoGrow paint was not applying all semantic custom ranges; the same trace reproduces zsh-history Cyrillic corruption inside the composer.
- One-row composer text/caret geometry is content-sized and centered inside the existing editor flex row, aligning it with the prompt chevron and single-line history ghost without presentation-only offsets.
- Local and SSH shell-history import is source-aware and byte-first: zsh Meta escaping is reversed before UTF-8 validation, while Bash accepts exact UTF-8 records and skips invalid legacy bytes rather than fabricating U+FFFD.
- The exact gpui-component 0.5.1 seam now paints Nexus custom semantic byte ranges in AutoGrow/TextArea as well as CodeEditor. CodeEditor syntax/diagnostics remain composable; AutoGrow returns clipped custom ranges directly.
- History preview/clear/newline text mutations no longer manually publish a second identical semantic generation after `InputEvent::Change`; no debounce was introduced.
- The previous multiline history state machine, shrink-to-one AutoGrow behavior, half-window cap and native internal scrolling are preserved on top of the supplied snapshot.
- Packaging remains PARTIAL because this host has no Rust/Cargo/zsh/macOS GPUI runtime. Native Rust/Clippy/tests and live visual/history acceptance remain required on the target Mac.

## 0.3.99 — 2026-08-11

- `archive_v98.zip` is the authoritative current snapshot; its formatting and other-developer changes are preserved.
- Target-Mac `it98compile(1).md` shows one remaining blocker class: `nexus-ui` calls the intended Nexus `InputState` extension API, but Cargo resolved an unpatched `gpui-component 0.5.1`, producing nine `E0599` missing-method errors.
- Restored checked-in `.cargo/config.toml` path patch for ordinary Cargo after preparation and restored the iteration-96/97 target-proven generated absolute-path `--config` inside `scripts/cargo-nexus.sh`, so canonical run/check/clippy/test/build cannot silently select registry `InputState`.
- Added Cargo-metadata graph verification for both raw Cargo and wrapper paths. Bootstrap and native Rust gates now fail before compiling `nexus-ui` unless exactly one `gpui-component 0.5.1` resolves to `target/nexus-third-party/gpui-component-0.5.1`.
- No semantic highlighting, AutoGrow, half-window cap, path-cache or UTF-8 runtime behavior was replaced with stubs.
- Packaging status remains PARTIAL because this Linux host lacks Cargo/Rust/macOS GPUI; post-fix target-Mac native compilation and live acceptance remain required.

## 0.3.98 — 2026-08-11

- Target-Mac iteration-97 compile evidence identified five `Pixels::as_f32()` failures plus a stale `DispatchPhase` import; `PixelsExt` is now explicitly imported and the unused import removed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` additionally exposed real Clippy findings plus test-only missing names. The source now fixes all findings present in the supplied log without broad lint suppression.
- Raw Cargo previously selected the crates.io `gpui-component 0.5.1` while `just run-*` selected Nexus' patched target-local copy, producing misleading missing-method errors. Checked-in Cargo config now makes both entry paths resolve one prepared patch graph and target-local lockfile after bootstrap.
- Iteration-97 semantic highlighting, AutoGrow, half-window cap, path-cache optimization, and UTF-8 integrity paths remain unchanged functionally.
- Packaging status remains PARTIAL because this host has no Rust/Cargo/zsh/macOS runtime; target Mac must rerun the native gate set on the post-fix archive.

## 0.3.97 — 2026-08-11

- Replaced the fixed three-row composer layout with one lifetime-long native `InputState` AutoGrow editor. Soft-wrap and hard-line visual rows grow the composer and push the timeline upward; the complete composer is capped at 50% of the viewport and overflow remains internally scrollable by the native input.
- Added dynamic AutoGrow `max_rows` synchronization on window resize and terminal font/line-height changes so the half-window limit participates in the input widget's own layout/scroll calculations rather than relying on parent clipping.
- Kept Up/Down inside the editor whenever the draft spans multiple wrapped visual rows; session-local prompt history only intercepts vertical movement for a truly single-visual-row draft.
- Added a short exact semantic-path validation cache so continuing to type after an already-validated path does not repeat filesystem work and a second semantic publication on every unrelated keypress.
- Isolated per-frame semantic paint evidence on a dedicated explicit TRACE target and made the local patched-dependency stamp depend on the Nexus patcher itself, preventing stale DEBUG-instrumented prepared copies.
- Audited the command path as Rust `String` → raw UTF-8 PTY bytes / SQLite text and added byte-exact Cyrillic+emoji regressions across command preparation, submission transport, block projection and SQLite history. The supplied iteration-96 trace contains correct `Документы`; the older corruption cause remains unproven.
- Native Rust/macOS gates remain required before promotion because the packaging host has no Rust toolchain, `zsh`, `just`, or macOS GPUI runtime.

# Iteration 96 status — semantic input stability / performance repair (2026-08-11)

**Packaging status: PARTIAL until native target-Mac gates and live GPUI acceptance.**

Iteration 95 established direct byte-range foreground rendering. Target-Mac traces then showed that the remaining flicker was upstream of paint: cursor-oriented path discovery classified every active plain token as a path candidate, and async `NotFound` path truth overwrote correct `KnownPrefix` / `KnownExecutable` command truth. Iteration 96 separates semantic path extraction from completion extraction, enforces path-shaped-only command override, commits incomplete prefixes to `Missing` after whitespace, clears stale path ranges before sync merge, removes redundant async repaint notification, and moves per-frame renderer diagnostics to TRACE.

Expected acceptance: live command prefixes/exact commands remain stable green without red/green oscillation; committed incomplete prefix becomes red; existing path arguments become pale green only after positive generation-matched filesystem truth; ordinary args/options remain neutral; semantic DEBUG produces change-driven events rather than per-frame paint spam.

See `docs/ITERATION_96_SEMANTIC_INPUT_STABILITY_PERFORMANCE_2026-08-11.md` for root cause and target-Mac validation.

---

# Итерация 95 — 2026-08-11

Semantic foreground composer переведён с dynamic Tree-sitter literal bridge на прямые UTF-8 byte-range styles в том же `gpui-component::InputState`. Это соответствует архитектуре research/TZ: classifier/completion/path services формируют semantic ranges, а renderer больше не пытается восстановить их через literal query. Composer использует neutral `text` base, поэтому обычные args/options остаются foreground, а Nexus semantic roles наносятся только на собственные ranges.

Для отсутствующего в pinned `gpui-component 0.5.1` public seam добавлен узкий идемпотентный exact-version source patch, материализуемый в `target/` через `scripts/cargo-nexus.sh`. Patch не меняет text/caret/selection/IME/undo; repository/global Cargo source не мутируются. `NEXUS_SEMANTIC_TRACE=1` теперь трассирует pipeline до фактического `TextElement` paint range. Native Rust и live macOS gates остаются обязательными до продвижения `current`.

# Итерация 94 — 2026-08-11

После live-feedback к iteration 93 внесено именно runtime Rust-исправление. `PaneView` больше не ограничивается `set_highlighter()`: при изменении semantic token set он регистрирует semantic-only query и, если composer сфокусирован, нет active selection и IME, повторно задаёт **тот же самый** draft через `InputState::set_value`, восстанавливает cursor и тем самым гарантированно выставляет внутренний pending highlighter rebuild `gpui-component 0.5.1` до следующего paint. Синтетический same-text `InputEvent::Change` поглощается до editor generation/completion/path/Cactus/AI, поэтому semantic repaint не становится новым пользовательским edit. Desired/applied token sets разделены; при blur/selection/IME обновление откладывается без сброса текущего highlighter в белый.

Добавлен DEBUG target `nexus::composer_semantics`: input snapshot (с redaction чувствительных draft), command validity, semantic byte ranges, path states, semantic capture (`variable.special`/`constant.special`/`function`/`string.special`), query registration, defer/apply/rebuild и palette. Для живого теста: `RUST_LOG=nexus::composer_semantics=debug,nexus_ui=info cargo run -p nexus-app`. Long-term arbitrary byte-range renderer seam остаётся желательным, но текущий pinned lifecycle теперь имеет рабочий compatibility path. Packaging host по-прежнему без Rust toolchain/macOS GPUI runtime, поэтому native compile/live acceptance остаются обязательными и `current` здесь не продвигается.

# Итерация 93 — 2026-08-11

Live-симптом iteration 92 «composer почти постоянно белый» локализован в presentation lifecycle. После обычного text edit `gpui-component 0.5.1` уже обновляет текущий syntax highlighter, но Nexus затем в semantic callback вызывает `InputState::set_highlighter` для нового dynamic query. Этот API очищает live highlighter и не ставит полный pending rebuild, поэтому semantic truth может быть правильной (`github-backup` уже `KnownAlias → CommandExact`), а следующий render всё равно падает в базовый `editor.foreground`.

Classifier iteration 91–92 не менялся. Text-mutation repaint, mirrored editor и дальнейшее расширение literal Tree-sitter query отвергнуты. Production fix требует узкого local-vendor/backport presentation-only UTF-8 byte-range decoration seam в exact `gpui-component 0.5.1`/GPUI 0.2.2 line, после чего command/subcommand/path spans должны применяться напрямую без per-edit `set_highlighter`. На packaging host нет Rust toolchain и source fork зависимости, поэтому iteration 93 остаётся PARTIAL и `current` не продвигается. См. `docs/ITERATION_93_SEMANTIC_HIGHLIGHT_RENDERER_LIFECYCLE_AUDIT_2026-08-11.md`.

# Итерация 92 — 2026-08-11

После live-теста iteration 91 устранены две причины нестабильного foreground composer. Во-первых, Nexus больше не добавляет semantic captures поверх стандартного Bash highlight query: per-pane language config сохраняет Bash grammar только как structural parser и содержит semantic-only query, поэтому generic Bash syntax больше не конкурирует с `CommandExact`/`CommandPrefix`/`CommandMissing`/`Subcommand`/`ExistingPath`. Обычный текст вообще не получает semantic capture и стабильно падает в один `editor.foreground`.

Во-вторых, изменение shell-integration `catalog_generation` теперь немедленно пересчитывает семантику уже введённого неизменённого draft после обновления aliases/functions/builtins. Regression-кейс `github-backup` фиксирует `KnownAlias -> CommandExact -> green`. Командные captures дополнительно ограничены AST `command_name`, поэтому одинаковый literal в позиции обычного аргумента (`echo echo`) не наследует command color. Ghost/Next Command/completion/Cactus/InputState ownership не менялись. Pinned `gpui-component 0.5.1` всё ещё не предоставляет arbitrary byte-range foreground API; оставшееся identical-literal ограничение относится только к non-command renderer adapter и требует target-Mac compile/live verification.

# Итерация 91 — 2026-08-11

Добавлен generation-bound semantic composer pipeline поверх единственного `gpui-component::InputState`: exact/prefix-known команды получают зелёную роль, definitive local miss — красную, известные subcommands из существующего static completion corpus — бирюзовую, exact positively validated paths — приглушённо-зелёную, а обычные positional/options остаются нейтральными. Command positions и argument ranges теперь берутся из общего `nexus-intelligence::command_segments`; `command_tokens` выведен из той же модели, поэтому UI не содержит отдельного shell tokenizer. PATH prefix lookup выполняется по уже загруженному in-memory catalog без subprocess/directory scan на keypress; dynamic/loading/remote-unresolved состояния fail-neutral.

Ghost/Next Command/Cactus/completion ownership не менялся: semantic analysis читает только реальный buffer editor, path truth остаётся async и generation-gated. Из-за отсутствия публичного arbitrary foreground-range API в pinned `gpui-component 0.5.1` presentation пока использует изолированный exact-leaf Tree-sitter bridge; domain snapshot остаётся byte-range correct, но одинаковый literal в разных semantic roles в одном draft имеет renderer-ограничение. Packaging host не содержит Cargo/Rustfmt/Clippy/Zsh, поэтому candidate не продвигается в `current` до target-Mac native gates и живой визуальной проверки.

# Итерация 90 — 2026-08-10

Browser/Warp-style tab reorder из итерации 89 сохранён без второй drag state machine. Исправлена граница владения жестом macOS transparent titlebar: любой левый press внутри topbar по умолчанию временно запрещает native `NSWindow` movement, а только две явные пустые drag-зоны возвращают его для этого press. Mouse-up, mouse-up-out и drop восстанавливают movability. На других платформах новый helper — no-op, а существующий `WindowControlArea::Drag` остаётся прежним. Workspace `unsafe_code = "forbid"` не ослаблен; platform bridge использует safe `objc2` AppKit bindings.

Упаковочная Linux-среда по-прежнему не содержит Rust toolchain/macOS AppKit runtime, поэтому candidate не продвигается в persistent `current` до target-Mac `fmt/check/clippy/test` и ручной проверки drag первой→середина, середина→конец, конец→начало, mouse-up вне strip и window drag только за пустые зоны header.

# Итерация 89 — 2026-08-10

- Target Mac для iteration 88: `cargo check --workspace --all-targets --all-features` прошёл; `cargo clippy ... -D warnings` остановился на 7 diagnostics в `nexus-mcp`; `cargo test --workspace --all-features` собрал workspace и выявил только 2 показанных regression-теста `nexus-local-intent`.
- В iteration 89 исправлен весь этот target-инвентарь и переработан DnD вкладок по живому скриншоту Nexus и референсу Warp: exact-size drag preview, прозрачный insertion placeholder, live reflow и временное отключение native window-drag зон во время tab drag.
- Отчёты iteration 87 и 88 переписаны на русском; новый iteration-89 report также русскоязычный.
- Статус остаётся PARTIAL до повторного `fmt/check/clippy/test` и live GPUI DnD acceptance на целевом Mac; `current` не продвигается.

## Iteration 88 — target compile/Clippy follow-up

The iteration-87 target-Mac run reaches `nexus-ui` and exposes one GPUI typed-drop inference blocker plus four remaining `nexus-context` Clippy findings. Iteration 88 pins the `on_drop` payload type to `&TabDragPayload`, makes the small `ContextLimits` policy snapshot `Copy`, repairs the target-reported assignment-clone patterns, and audits the same nested generic GPUI listener hazard repository-wide.

No Cactus/LLM, SSH protocol or tab-DnD architecture was changed. The packaging host still lacks Rust/macOS, so the full target `fmt/check/clippy/test` matrix remains mandatory before promotion. See `docs/ITERATION_88_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md`.

## Iteration 87 — target compile/Clippy follow-up

The iteration-86 target-Mac run exposed one compile blocker in `nexus-context` (`Option<&Path>.cloned()` attempted to clone unsized `Path`) plus a second Clippy layer in `nexus-ergonomics` and `nexus-ssh`. Iteration 87 converts borrowed paths explicitly to `PathBuf`, names the environment-PATH cache type, borrows the digest at the refresh boundary, and fixes all four unreadable SFTP octal literals without changing their values.

The same defect classes are audited repository-wide by a new dependency-free validator. The packaging host still has no Rust toolchain, so a fresh target-Mac `fmt/check/clippy/test` matrix remains required before promotion. See `docs/ITERATION_87_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md`.

## Iteration 86 — target compile and Clippy repair

The iteration-85 target-Mac run is blocked before startup by a concrete GPUI 0.2.2 type-inference error in the typed tab drag-move listener and then exposes a large `clippy::pedantic` inventory across context, ergonomics, project-workspace, AI and SSH crates. Iteration 86 types the drag callback explicitly, repairs the complete supplied lint inventory, keeps the workspace `all` + `pedantic` policy enabled, and adds dependency-free regression coverage for those exact failure classes.

The supplied Clippy run aborted while dependencies still had hard errors, so it does not prove later crates were reached. Native `fmt/check/clippy/test` plus macOS launch/tab-drag verification remain required before promotion. See `docs/ITERATION_86_NATIVE_COMPILE_CLIPPY_REPAIR_2026-08-10.md`.

## Iteration 83 — target-Mac compile preflight repair

The iteration-82 target run exposed one first-order build blocker before the application could start: `nexus-ai` used the new `tracing::` diagnostics without declaring `tracing` in that crate. The candidate now declares the workspace dependency and synchronizes `Cargo.lock`. Static validation additionally detects the same namespace/dependency mismatch and local manifest/lock drift in future source archives.

The supplied future-incompatibility report for transitive `block 0.1.6` and `proc-macro-error2 2.0.1` is recorded as dependency-stack maintenance debt; this repair does not fork crates or migrate the pinned GPUI stack without native regression evidence. Native `fmt/check/clippy/test` and live macOS launch are still required because the packaging environment has no Rust toolchain or macOS runtime. See `docs/ITERATION_83_COMPILE_PREFLIGHT_2026-08-10.md`.

# Implementation status

## Source-complete release scope

The `0.3.0` source tree contains the required implementation paths for the base MVP and the Must requirements of the ergonomics addendum:

- PTY/session lifecycle, bounded queues, resize, termination and child reap;
- real terminal capture plus semantic block projection;
- native editor and four interaction modes;
- zsh/Bash OSC integration and reversible installer;
- block lifecycle/actions/metadata and bounded materialization;
- per-pane history, completion, picker, syntax, path and Git services;
- SQLite/WAL/FTS5 history and privacy controls;
- native overlays, ghost text and tab isolation;
- configuration, theme, accessibility roles, logging constraints, stress/fuzz fixtures and CI.

## Current UI and intelligence hardening

The iteration-48 runtime pass keeps the semantic projection and 100,000-line retention model unchanged. The hidden `TerminalView` mirror remains losslessly activity-gated, while ordinary semantic progress snapshots now use a 32 ms frame budget (64 ms for medium live output) and lifecycle-critical snapshots remain immediate. Off-screen tail deltas are still merged into the virtual model without waking the occluded pane, and large ordinary one-row ANSI logs use a capability-gated direct renderer that bypasses transcript/wrap/semantic breakpoint reconstruction during scrolling. Virtual block wrapping retains the exact measured PTY columns and matching content inset, normal blocks share the session background, settings rows use non-overflowing flex contracts, and normal ANSI blue/cyan map to the Warp/Loguru turquoise reference in both terminal and transcript renderers.

The current source also uses the native transparent macOS titlebar with OS-owned traffic lights and resizable window bounds, provides visible cyclic Ctrl+R navigation plus read-only bash/zsh history sources, supports Up/Down prompt history with draft restoration, fixes local OSC 7 classification for Git context, and exposes right-click block actions plus an explicit selectable text mode. PATH executable completion is populated asynchronously from a bounded cache rather than through per-keystroke process execution.

The current source additionally anchors short block timelines at the bottom, provides browser-style SFTP navigation with stale-response protection, retries Git context safely across transient failures/CWD changes, and marks validated existing paths directly in the native editor. The authoritative terminal screen remains `gpui-terminal` backed by `alacritty_terminal`; the local `vte` parser is only a semantic metadata projection.

The latest input hardening starts the composer at one row, grows it to a three-row cap and scrolls longer drafts internally. Shift+Enter inserts explicit newlines, while recalled Ctrl+R, shell-history and Up/Down commands preserve their multiline text instead of being flattened. Cmd/Ctrl+A is focus-scoped: it selects the composer while that input owns focus and selects the terminal transcript only after timeline interaction. Whole-block focus is transient and clears when the user moves to another control. Development launches also pass the repository root explicitly into new local shell sessions so Git context is not lost when the macOS bundle inherits an unrelated process CWD.

## Approved optional or excluded scope

The following are not blockers because the source specifications classify them as Should/Post-MVP or explicitly exclude them:

- shell completion sidecar;
- fish/PowerShell support;
- deep SSH/tmux semantic blocks and remote filesystem browsing;
- split panes and process restoration;
- output persistence and terminal replay;
- Kitty/Sixel/iTerm image protocols;
- AI, cloud sync, plugin marketplace and JavaScript completion specs.

## SSH Manager stage

The current tree contains a functional Stage 3 foundation rather than the complete SSH Manager 1.0 scope:

- saved hosts and `~/.ssh/config` alias import;
- system OpenSSH capability discovery;
- dedicated ControlMaster broker with short private runtime sockets;
- native askpass/keychain routing;
- managed SSH tabs using the existing PTY/terminal path;
- structured SFTP directory listing and file transfer;
- transfer progress/cancellation models;
- local, remote and dynamic forwarding backend;
- remote browser and upload/download actions in the SSH sidebar.

The remaining Stage 3 product gaps include Quick Connect, full folders/tags/favorites CRUD, dedicated unknown/changed host-key dialogs, drag-and-drop upload, complete transfer retry/resume/queue UX, forwarding management UI, reconnect/sleep-wake orchestration and the full Enhanced Remote integration flow. These are not claimed as complete by this source archive.

## Release validation still required

This repository was assembled in an environment without Rust or a macOS runtime. Therefore cargo compilation, GPUI execution, PTY/TUI conformance, IME, Instruments budgets and the 24-hour soak are release gates rather than completed claims. See `VALIDATION_REPORT.md`.

## Iteration 7 prompt/window correction

The current candidate additionally uses a 960×600 default native macOS window with a 640×420 minimum, exposes a fullscreen-only exit action, and keeps AppKit responsible for traffic lights and edge resize. The native prompt is a bounded multiline surface capped at three visible rows; Enter submits, Shift+Enter inserts a newline, longer drafts scroll internally, and Tab/Right/Alt+Right resolve suggestion state before completion or cursor fallback.

Ctrl+R now uses the main composer as its live query, restores the original draft on cancellation/toggle, and retains cyclic visible picker selection. Ordinary single-line Up/Down navigation combines current blocks, prefetched zsh/Bash history and the bounded Nexus hot cache without performing I/O in the key event. Recalled multiline history is normalized only for insertion, not rewritten in persistence.

Git context falls back to the session launch directory until OSC 7 is available. The zsh bootstrap restores the user's real `ZDOTDIR` before loading startup files, preventing Nexus's temporary bootstrap directory from suppressing `.zprofile`, `.zshrc`, plugins, aliases or `HISTFILE` configuration.

Exact path diagnostic underlines are not claimed in AutoGrow mode with the pinned `gpui-component 0.5.1`; safe path validation and context chips remain active. Full SSH Manager 1.0, complete transfer/forwarding/reconnect flows and Enhanced Remote remain outside the completed claim.

## Iteration 8 composer and history correction

The current candidate captures plain Enter and Tab before the generic AutoGrow editor, retaining Shift+Enter as the only newline gesture. Vertical arrows are state-routed: a multi-line draft keeps native caret movement until the first/last logical line, then ordinary history or the active Ctrl+R picker takes ownership. A precise PressEnter recovery path exists for platform/IME dispatches that bypass capture.

Composer chrome, editor surface, prompt marker, input and overlay offset now share a single bounded height calculation. Conservative input coloring is restored, and ghost lookup includes current blocks, prefetched zsh/Bash history and the bounded in-memory Nexus cache without keypress-time I/O.

Ctrl+R keeps the main composer as its query and now presents its best/newest result at the bottom directly above the composer, with older results above and cyclic Up/Down semantics adjusted accordingly. Git chips retain their last successful values while a refresh is pending. Block-menu placement selects the usable horizontal and vertical side of the pointer and caps itself to the live viewport.

These changes remain source candidates until Cargo and the native macOS GPUI/AppKit acceptance matrix pass. Exact per-token coloring and path underlines are still constrained by AutoGrow support in the pinned input component.

## Iteration 14 continuous selection, bootstrap and tab strip

The current candidate replaces block-only range selection with one UTF-8-safe logical transcript range. Ordinary completed command/output blocks can be selected continuously with one mouse drag across block boundaries, and pane-owned Ctrl/Cmd+A plus Ctrl/Cmd+C copies the exact timeline text, including older virtualized blocks. The right-click block menu exposes the same exact selected-text copy operation. Running, styled and alternate-screen terminal surfaces retain terminal-core selection behavior.

Local tab bootstrap now keeps the lightweight composer visible while the PTY attaches and prompt classification is pending. Transient startup fallback/capture snapshots are suppressed for a bounded grace period, startup text is not rendered until the state is stable, and Enter during the pending phase preserves the draft rather than writing before prompt readiness. A delayed snapshot request releases a genuinely non-integrated shell into classic fallback.

The top strip now shows directory-only tab titles with equal adaptive widths, a bounded minimum and horizontal wheel/trackpad scrolling on overflow. Long titles retain their rightmost tail under edge fades while status and close controls overlay the text. Secondary-click provides Close and a hover-opened Color submenu with Standard plus six theme-compatible colors. Colors remain runtime metadata and are not persisted across application restart.

This iteration is still a source candidate. Cargo formatting/check/Clippy/tests and live macOS GPUI validation are not claimed in the assembly environment. Exact pointer-to-glyph alignment, drag-edge autoscroll and runtime tab-color persistence remain follow-up items.

## Iteration 15 archive-v14 rebase and interaction correction

The current candidate is rebased on `archive_v14.zip`. It preserves the archive's dependency lock and GPUI gradient API corrections while restoring the exact transcript-selection implementation. Selection is represented by one pane-owned UTF-8 byte range over commands and output, so a single mouse drag can cross block boundaries and the same range is used by Ctrl/Cmd+A, Ctrl/Cmd+C and the context-menu copy action.

Local-shell bootstrap retains the native composer while prompt classification is pending. Local startup lines are not materialized as a transient timeline card, and a generation-safe delayed snapshot releases genuinely non-integrated shells to classic fallback after the bounded grace period. Draft submission remains blocked only while bootstrap is pending.

Tab titles use the current directory name, retain up to the final 32 characters, align long names to the right and fade their hidden leading edge. Tab color actions resolve the target by stable `TabId`; the menu-dismiss layer is now hit-tested underneath the occluding menu, allowing color clicks to mutate the runtime tab model. Reopening the menu derives its checkmark and tint from that model. Color persistence remains process-local and does not survive an application restart.

This candidate still requires Rust formatting, compilation, Clippy, workspace tests and live macOS GPUI/PTY validation before promotion to the persistent `current` tree.

## Iteration 16 crash and interaction hardening

The current candidate fixes the reproducible cross-block selection panic reported in `backtrace15.txt`. Transcript lines now compute a checked global-to-local intersection before subtraction or UTF-8 slicing, and disjoint lines render without selection rather than evaluating an invalid unsigned offset. Unit coverage includes the before-line and after-line cases that triggered the crash.

Local-shell bootstrap no longer treats transient alternate-screen startup state as readiness. Before the first accepted command, the native composer remains authoritative until a verified prompt or a post-grace classic fallback. After a command is accepted, readiness is latched so genuine inline and alternate-screen applications retain normal terminal capture.

The tab color submenu is now a separate top-level overlay with its own pointer hitbox above the dismiss layer. Selection is committed on mouse-down to the stable `TabId` model, and reopening the menu reads that model for the current swatch, tint and checkmark. Tab color remains process-local and is not persisted across application restart.

The candidate still requires Cargo formatting/check/Clippy/tests and live macOS GPUI/PTY validation before promotion to `current`.

## Iteration 17 Infra-as-Files and Project Workspace foundation

The current candidate introduces the first production-shaped slice of the fourth and fifth specification layers. SSH host definitions now live in a user-owned Infrastructure Workspace as individual TOML files. The legacy SQLite database is read only for one-time migration; usage timestamps and migration state remain runtime data. Credential references are stored in a device-local binding file outside the Infrastructure Workspace, so shared/synchronized host files contain no keychain reference. External host-file changes are detected by a bounded polling fingerprint and flow through the existing SSH event model.

Project Workspaces now have a dedicated domain/service crate. `<project>/.nexus/workspace.toml` is the source of truth, carries a stable UUID and is indexed by a rebuildable local SQLite registry. New local sessions receive immutable resolved environment snapshots with bounded placeholder expansion and explicit unsets. Executable configuration is guarded by a local execution digest: trusted mode applies workspace environment/startup, while restricted mode opens a plain shell at the project root. Startup waits for a verified native prompt and enters the ordinary submitted-command/block lifecycle; hidden `eval` and synthetic character input are not used.

History records and Ctrl+R requests carry the stable project workspace ID and session-template ID. Bootstrap commands are excluded unless the workspace explicitly opts in. `Cmd+Shift+N` opens a unified launcher containing known Project Workspaces and SSH hosts.

This is not the complete scope of the fourth and fifth specifications. Fleet execution, snippets/runbooks, Remote Edit, full Infrastructure Workspace schemas/indexing/trust, device-local project secret resolution, event-driven Project Workspace reload, two-level Workspace Strip/session navigation, task/SSH template activation, complete restore and macOS runtime acceptance remain open. Cargo formatting/check/Clippy/tests and live GPUI/PTY validation could not be executed in the assembly environment because no Rust toolchain or AppKit runtime is installed.

## Iteration 18 unified resource panel

The current candidate moves the practical Project Workspace and SSH inventory workflows into one persistent side panel. Workspaces and SSH are explicit section tabs; the top bar uses a neutral sidebar trigger and the SSH section carries the lightning identity. The former Project Workspace modal is removed. `Cmd+Shift+N` now opens the Workspaces section for compatibility, while `Cmd+Shift+S` toggles the shared panel.

Project Workspace search, explicit minimal creation, existing-config open, existing-tab focus, authoritative file editing and local-only Forget are available in the panel. Forget is blocked while the workspace session remains open and never mutates `.nexus/workspace.toml`. Execution trust remains an explicit modal boundary. SSH host editing preserves fields outside the compact form and continues through the file-backed host store.

External operating-system file drops are accepted only on the visible SFTP directory target inside the SSH section. Workspace navigation has no drop handler, section changes preserve browser/transfer state, and a late drop is revalidated against the active SSH section. Folder upload and recursive transfer remain outside the MVP.

Cargo formatting/check/Clippy/tests and live GPUI/AppKit/SFTP drag-and-drop validation remain mandatory on the target Mac because the assembly environment has no Rust toolchain or macOS runtime.

## Iteration 19 editor/output ergonomics candidate

The current candidate makes SSH the first/default side-panel section, replaces the previous emoji-style tab symbols with GPUI-drawn icons and constrains the resource panel to a scrollable full-height layout. SFTP operating-system drops remain accepted only by the visible SSH remote-directory target.

Command validity now uses a conservative command-position resolver plus cached executable/builtin/alias/function catalogs. Project Workspace sessions build a separate PATH catalog from their immutable environment snapshot and digest; no external process is launched per input change. Missing commands and invalid direct paths use diagnostics, while loading, dynamic and Classic Remote states remain neutral.

Terminal output retains exact OSC 8 targets and adds bounded URL and source-location recognition. Cmd+Hover/Cmd+Click and target-specific block-menu actions respect existing transcript selection and resolve relative paths from the originating block's CWD. Remote targets enter the existing SFTP-based Remote Edit Phase A workflow with private temporary storage, external-editor launch, save watching and remote-change conflict protection.

This is not the complete sixth specification. A native embedded editor, complete remote diff/recovery UI, persistent full-scrollback logical target indexing and Windows/PowerShell/WSL remain deferred. Cargo formatting/check/Clippy/tests and live macOS GPUI/SFTP interaction tests are still release gates.


## Iteration 20 focus, selection and multiline correction

The current candidate turns the entire SSH and Project Workspace bodies into bounded vertical scroll areas rather than relying on a nested inventory list whose flex height could remain unconstrained. Forms, diagnostics, SFTP content and long host/workspace inventories therefore share one predictable scroll owner.

Select All is now routed by actual composer interaction state. The focused `InputState` receives its native Select All action and owns copy; clicking the terminal timeline leaves composer scope and restores pane-wide transcript selection. Focusing the composer clears stale transcript and whole-block focus. The whole-block highlight is also cleared by clicks elsewhere in the window, while the block header can immediately re-establish focus during its own click handler.

History insertion and history display are now separate projections. Recalled commands retain normalized line endings, internal newlines, indentation and continuation characters. The Ctrl+R list remains compact by rendering a one-line `↵` preview. Composer geometry grows from one through three explicit lines and then remains fixed while the `InputState` scrolls internally to the caret.

Cargo formatting/check/Clippy/tests and live GPUI validation on macOS remain release gates because the assembly environment has no Rust toolchain or AppKit runtime.

## Iteration 23 large-diff and running-composer hardening

The current candidate no longer builds a GPUI element tree for every line in a selected Git diff.
Git snapshots are shared immutably through `Arc`, selected-file rendering uses compact hunk/line
indices, and `gpui::uniform_list` materializes only fixed-height rows in the visible range. The
2,000-addition/400-deletion fixture is included as a reproducible performance gate.

The native composer now keeps the same CWD/Git/chrome geometry during local non-fullscreen command
execution. Its editor surface becomes non-focusable and shows `Command is running…`; full terminal
capture remains authoritative for alternate-screen or explicitly expanded interactive input. Blank
and whitespace-only drafts clear stale command/path diagnostics. The mascot occupies a fixed title-
bar slot without a variable-width label.

These are source-complete changes. Release-build FPS, Instruments traces, GPUI type compatibility and
macOS focus behavior remain mandatory runtime gates because the packaging environment has no Rust or
macOS runtime.

## Iteration 24 Git scrolling, PTY handoff and startup stabilization

The Git Review diff keeps its fixed-row `UniformList` virtualization but restores wheel/trackpad
scrolling by making the list the scroll owner and leaving clipping on the surrounding fixed-height
pane. The running-command experiment is now bounded: quick commands retain the stable locked command
bar, while commands that remain active for one second automatically focus the authoritative terminal
surface. `Ctrl+C`, `Ctrl+Z` and `Ctrl+\` remain available during the short handoff window.

The command editor is non-editable until the PTY and verified prompt are ready. A shell-integration
timeout no longer switches the entire pane automatically to a potentially empty classic capture;
instead the stable loading surface offers an explicit Open terminal action. A persisted General
setting can disable the short-command grace and enter terminal capture immediately.

Cargo formatting/check/Clippy/tests and live macOS GPUI/PTY testing remain mandatory release gates.

## Iteration 25 dual running-command presentation and startup path

The current candidate removes the experimental one-second automatic switch from semantic blocks to the full terminal surface. Settings now expose two explicit modes: `PersistentComposer` keeps a locked command bar and low-frequency elapsed timer, while `WarpLike` removes only the editor surface and lets the new running block occupy that space. Both modes keep CWD/Git chrome stable and use the shared `gpui-terminal` key encoder for foreground PTY input. Genuine alternate-screen applications continue to use terminal capture.

Bootstrap no longer combines the session timeout with a second six-second UI timer. The session snapshot is authoritative, the default integration timeout is one second, and expensive shell symbol discovery runs as a disowned one-shot task rather than inside the synchronous first-prompt hook. The classic fallback state is presented as usable terminal readiness rather than a shell failure.

This remains a source candidate until Rust compilation and macOS GPUI/PTY acceptance tests pass.

## Iteration 26 foreground input and Warp-style lifecycle

Foreground command input no longer depends on a disabled composer or an unmounted terminal entity. A pane-owned GPUI focus handle is active whenever a local block is submitted/running outside alternate-screen capture. The associated key context excludes timeline selection shortcuts, converts terminal keystrokes through the shared encoder, adds modified xterm navigation/F-key sequences, supports bounded bracketed paste, and retains explicit session interruption for `Ctrl+C`.

Warp-style presentation now removes the complete footer rather than only the editor. The running block replaces its initial vertical budget at the bottom and grows upward with output. Completion restores CWD/Git/input below the finished block. Pinned presentation retains the locked footer and elapsed status. Neither path performs a timed transition to the full terminal.

True alternate-screen state remains protocol-authoritative and continues to render `TerminalView`. Source-level contracts and unit tests were added, but native macOS key dispatch, fullscreen Vim behavior and Cargo gates remain mandatory before promotion.

## Iteration 28 durable session topology and remote workflow repair

The current candidate persists open local, Project Workspace and SSH tab topology in a bounded, atomic, user-private store. On application launch, tabs, drafts and bounded block history are restored as archived projections without creating PTYs, running workspace startup or opening SSH connections. Explicit activation creates a new process/connection and preserves tab lineage; old PID/PTY/socket state is never represented as alive. The MVP store is JSON rather than final SQLite topology storage, and full terminal replay remains excluded.

Workspace Search and Quick Open targets now open through a shared platform-aware local target service and empty Backspace returns to the preserved Shell draft. Remote Edit monitors editor atomic-save patterns and uploads through SFTP after remote-conflict validation. The active SFTP browser accepts bounded Finder drops across its full card, while the OpenSSH broker publishes periodic live Offline events. SSH and Project Workspace inventory views use compact full-width cards and the AI side panel is reduced to chat/preset/context controls; provider, key and optional custom system prompt are configured in Settings.

Cargo formatting/check/Clippy/tests and all live macOS GPUI, editor, OpenSSH/SFTP, Finder drag-and-drop, SSH/MCP Keychain and AI encrypted-local-store checks remain mandatory release gates.

## Iteration 29 title-bar, search activation and SSH-presence correction

The current candidate reserves the complete non-tab title-bar footprint, so a large scrollable tab set cannot displace fullscreen, mascot, side-panel or profile/settings controls. Tab activity is now selected-state aware: only meaningful block/startup activity produced while a tab is inactive creates an unread marker, and activation clears it.

Workspace Search and Quick Open retain selection while a bounded worker checks the editor/platform launcher. The overlay closes only after acknowledged success; an immediate launcher failure leaves results and selection intact. Empty or left-edge Backspace returns to the preserved Shell draft.

SSH inventory status now combines managed OpenSSH-master state with actual pane lifecycle. A host is green/connected only while a live SSH terminal exists; an exited channel becomes session ended even when the reusable master remains ready. Existing tabs can be opened, additional channels can be created explicitly, and completed uploads or Remote Edit writes refresh the matching SFTP directory. Structured IP hosts receive pastel-teal address emphasis without regex scanning or terminal-renderer work. Compact icon toolbars and the existing registry-only Project Workspace forget pipeline complete the sidebar pass.

Cargo formatting/check/Clippy/tests and live GPUI/AppKit/OpenSSH/SFTP/Finder validation remain release gates because the assembly environment does not provide the Rust 1.97.1 toolchain or macOS runtime.

## Iteration 84 target-Mac Cactus/OpenRouter response repair

`it83run.md` confirms the application launches and explicit online fallback reaches OpenRouter, but the old non-stream response path can receive HTTP 200 with a non-empty JSON body and still emit no assistant text to the Cactus parser. Iteration 84 hardens the one-command OpenRouter request (reasoning off, larger bounded output budget, required structured-parameter support), treats missing structured assistant content as an error, normalizes text-part arrays, and adds correlated response-shape/token/finish diagnostics plus bounded raw payload logging in `just run-ai-trace`. Target-Mac `fmt/check/clippy/test` and one live trace remain the release gates.

## Iteration 85 — Cactus efficiency and native tab drag candidate

Target iteration-84 trace proves the online command path is healthy and explicit-only: three external turns, three structured provider completions, and no automatic network fallback. One traceroute request unnecessarily escalated because a valid cold local Needle result took 1421 ms and exceeded the old 250 ms display deadline. The candidate now gives explicit Ctrl+Y a 2 s local budget while keeping automatic tips strict, suppresses duplicate in-flight provider turns, reduces reasoning-disabled structured output to 128–256 tokens, and expands prompt v4 to allow only short pipes/simple one-line expressions after direct commands. Trace thread-name padding is removed. Tab reorder now uses GPUI 0.2.2 typed `on_drag`/`on_drag_move`/`drag_over`/`on_drop` with a preview and live slot movement; blank header areas alone remain native window-drag regions. Native target-Mac fmt/check/clippy/test and live drag acceptance remain release gates.

## Iteration 112 — grouped Workspace Search variants and compact Review header

Target-Mac feedback confirms iteration 111 compiles. The Combined Workspace Search path provider now evaluates fuzzy evidence only against the leaf file/directory name, while parent directories are presentation context. One picker row represents one path, but all bounded content locations remain available as variants; `Tab` wraps variants in-place and updates the excerpt/location/counter without changing selected file or composer text. Search Review now uses a single compact top bar. Group derivation is linear in the bounded match set, and existing preview-worker generation guards plus virtualized full-file rendering remain unchanged. Native fmt/check/clippy/test/build and live macOS key-routing/geometry acceptance are still required.

## Iteration 111 — Search Review full-file mode and composer-order fix

Source candidate repairs the iteration-110 `Rgba`/`Hsla` compile sites and makes Workspace Search follow History's bottom-anchored composer UX. Fullscreen Search Review starts with its result list hidden, adds an explicit full-file/matched-context toggle, precomputes highlight ranges and file statistics in the preview worker, virtualizes full-file rows with `uniform_list`, compacts row geometry, and adds a bottom status strip. Dependency-free contracts are present; native Rust/Clippy and live macOS GPUI validation remain mandatory before promotion.

