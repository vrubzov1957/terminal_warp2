# Iteration 142 report: the UI moves to the `gpui-pre` 0.3.9 line, and the semantic seam moves under the components

**Project:** Nexus Terminal · **Date:** 2026-11-12 · **Working document:**
`docs/working/nexus-terminal-iteration-142-working.md`

## Status

**SUCCESS for the move — and the first live run found one real regression, now fixed.**

The program builds, lints and tests entirely on the new framework: `gpui-pre 0.3.9` (imported as
`gpui`), `gpui-platform 0.3.9`, `gpui-component 0.7.3` and `gpui-base 0.7.3`. `cargo check`,
`clippy -D warnings`, `test --workspace` (**719 passed / 0 failed / 57 suites**) and
`scripts/static-validate.py` are green on the pinned 1.99.1 toolchain, and the dependency graph carries
exactly one framework.

The program was then started on the target Mac. Everything that iteration revises at the framework level
held up, and one graphical regression became visible immediately: the typed composer text and its caret
sat slightly lower and further right than the prompt column, the placeholder and the completion hint.
That was diagnosed by measurement, not by eye (see *Repair after the first live run* below), fixed, and
re-confirmed visually in the running app. What remains unverified is the Windows build, and the semantic
colours on a live IME session.

## What was done

1. **Item 1 — the framework moves to the `gpui-pre` 0.3.9 line — done.**
   - `gpui = { package = "gpui-pre", version = "=0.3.9" }`. The rename key keeps every `use gpui::…` in
     the tree valid, so the framework move is a dependency change, not an import rewrite.
   - `gpui-pre-platform = "=0.3.9"` carries `font-kit`/`x11`/`wayland` and the process entry point:
     `nexus-app` goes through `gpui_platform::application()` instead of `Application::new()`.
   - `Cargo.lock` was regenerated **from outside the workspace** (`cd /tmp && cargo metadata
     --manifest-path …`), because `.cargo/config.toml` points `resolver.lockfile-path` at
     `target/nexus-third-party/Cargo.lock`, a generated file.
   - `grep 'name = "gpui"' Cargo.lock` is empty; the graph has `gpui-pre 0.3.9` once.

2. **Item 2 — the component layer moves to the release that pins it — done.**
   - `gpui-component = { version = "=0.7.3", default-features = false }` + `gpui-base = "=0.7.3"`.
     0.7.3's own manifest pins `gpui-pre =0.3.9`, which is what makes the triple a single version.
   - The semantic-input patch is **re-ported, not dropped**: it moved from `gpui-component 0.5.1`
     (`src/input/{state,element}.rs`) to `gpui-base 0.7.3` (`src/input/base/{state,element}.rs`), i.e.
     from the widget crate to the engine it re-exports. Same contract — `custom_highlights`,
     `set_custom_highlights`, the `nexus_*` queries, `nexus_semantic_styles` with full range coverage
     and a `debug_assert_eq!` over the painted list.
   - Scripts renamed with the crate: `prepare-gpui-base-semantic-patch.sh`,
     `patch-gpui-base-semantic-input.py`, `verify-gpui-base-resolution.{sh,py}`; every caller
     (`cargo-nexus.sh`, `.cargo/config.toml`, `check.sh`, `native-rust-gates.sh`,
     `bootstrap-macos.sh`, `Justfile`, the portable-pty prepare script) follows.

3. **Item 3 — `gpui-terminal` is replaced — done.** `0.1.0` is the only published version and it depends
   on `gpui 0.2.2`, so keeping it would have linked a second copy of the framework. Nexus used two
   framework-free modules of it, so `nexus-ui` now owns `terminal_keys` and `terminal_mouse`, with the
   upstream MIT/Apache-2.0 attribution in the headers and their tests. The key encoding and the SGR 1006
   wire format are unchanged, so PTY input and TUI mouse reporting cannot silently drift.

4. **Item 4 — graphical and input code follows the new API — done.**
   - The composer, `ai_prompt` and `ai_system_prompt` are `TextareaState` (element `Textarea`,
     `form_textarea` for the fields): in 0.7.3 `auto_grow`/`multi_line` exist only on the multi-line
     mode. The generic helpers are generic over `InputModeKind`, so single-line inputs did not change.
   - Shift-Enter was **repaired**: 0.2.2's `Enter` had no fields, 0.3.9's is `{ secondary, shift }`, so
     the handler now matches `PressEnter { secondary: false, shift: false }` for submit and every other
     shape for newline. Porting the old match would have made Enter always submit.
   - `PixelsExt` (gone in 0.7.3) → `f32::from(..)`/`.into()`; `Timer::after(..)` →
     `cx.background_executor().timer(..)`; `window.focus(cx)` is infallible; `ScrollbarMode::Always`
     replaces the old visibility flag; `UniformList`'s max offset is a `Point<Pixels>`; the scrollbar
     handle needs `viewport_bounds` + `track_scroll`; `Menu` carries `disabled: false`; the
     window-closed callback has the 0.3.9 signature.

5. **Item 5 — nothing else breaks — done for the code, bounded for the validators.**
   - `check --workspace --all-targets` and `clippy --workspace --all-targets -- -D warnings` are clean,
     `test --workspace` is 719/0, `static-validate.py` passes over the whole tree.
   - 71 of the `scripts/validate-iteration-*.py` validators were **already red on `27b1a17`**; they were
     compared against a clean `git worktree` of HEAD, so this iteration adds no new failure. The four
     that describe the live seam (91, 96, 102, 103) were re-anchored to the new crate and keep their
     substance.

6. **Item 6 — docs and config follow the code — done.** ADR 0033, CHANGELOG entry, this report, the
   working notes, `README.md` (stack table, bootstrap, wrapper explanation, diagnostics section),
   `docs/IMPLEMENTATION_STATUS.md`, `.llm/project.json` and `MANIFEST.sha256`.

## Decisions

1. **`gpui-pre` 0.3.9 + `gpui-component` 0.7.3, not 0.3.12 + 0.9.1.** The reference project already
   documents the eleven 0.2.2→0.3.9 API changes, and 0.7.3 pins 0.3.9 exactly. 0.9.1/0.3.12 is a second
   undocumented delta on top of an already large migration, for no feature this iteration needs.
2. **Patch the engine, not the widget.** `gpui-base` is where the input engine lives; patching it means
   one patched crate at the layer that paints, and any `gpui-component` widget gets the seam for free.
3. **Delete `gpui-terminal`, vendor two modules.** A dependency cannot be pinned out of a framework
   instance, and the two modules are pure functions.
4. **Remove the per-frame paint TRACE instead of porting it.** `gpui-base` has no `tracing` dependency,
   and the patch is a presentation seam. The change-driven `nexus::composer_semantics` DEBUG log stays
   and now names `renderer = "gpui-custom-byte-ranges"`; the old TRACE was documented as unusable for
   latency measurement anyway. `NEXUS_SEMANTIC_PAINT_TRACE` is gone from `nexus-logging`'s detail list,
   from `run-dev.sh`, from the `Justfile` and from the README; validator 96 asserts the new contract.
5. **`clippy::assert_is_empty` is allowed workspace-wide**, with a comment. It fires on a test assertion
   that exists on the base commit; the alternatives were to weaken the assertion or to leave the
   `-D warnings` gate red for a reason unrelated to this iteration. No assertion changed.

## Files

| File | Change |
|---|---|
| `Cargo.toml` | `gpui` → `gpui-pre =0.3.9`, `+gpui-pre-platform`, `gpui-component =0.7.3`, `+gpui-base =0.7.3`, `−gpui-terminal`; `assert_is_empty` allowed |
| `Cargo.lock` | regenerated from outside the workspace |
| `.cargo/config.toml` | `[patch.crates-io] gpui-base` points at `target/nexus-third-party/gpui-base-0.7.3` |
| `crates/nexus-app/Cargo.toml`, `src/main.rs` | `gpui-platform`; `gpui_platform::application()`; new `on_window_closed` signature; `Menu { disabled: false }` |
| `crates/nexus-ui/Cargo.toml` | `gpui-base` added, `gpui-terminal` removed |
| `crates/nexus-ui/src/pane.rs` | composer `TextareaState` + `Textarea`; `PressEnter` shapes; `Pixels`/timer/focus/scrollbar/uniform-list ports; `renderer` in the DEBUG log |
| `crates/nexus-ui/src/workspace.rs` | AI prompt fields → `TextareaState`/`form_textarea`; generic input helpers; timers; `PixelsExt` removed |
| `crates/nexus-ui/src/actions.rs` | `Enter { secondary: false, shift: true }` |
| `crates/nexus-ui/src/lib.rs` | `mod terminal_keys; mod terminal_mouse;` |
| `crates/nexus-ui/src/terminal_keys.rs`, `terminal_mouse.rs` | new — vendored encoders + their tests, MIT/Apache-2.0 attribution |
| `crates/nexus-logging/src/lib.rs` | `NEXUS_SEMANTIC_PAINT_TRACE` removed from the detail-variable list |
| `scripts/patch-gpui-base-semantic-input.py`, `prepare-gpui-base-semantic-patch.sh`, `verify-gpui-base-resolution.{sh,py}` | new (replace the `-gpui-component-` trio) |
| `scripts/cargo-nexus.sh`, `check.sh`, `native-rust-gates.sh`, `bootstrap-macos.sh`, `prepare-portable-pty-windows-patch.sh`, `Justfile` | follow the new crate and drop the paint-trace recipe |
| `scripts/run-dev.sh` | paint TRACE variable removed |
| `scripts/static-validate.py` | resolves the `gpui` → `gpui-pre` package rename; checks the vendored modules instead of the `gpui-terminal` dependency |
| `scripts/validate-iteration-{91,96,102,103}.py` | re-anchored to `gpui-base 0.7.3` / `Textarea::new` / change-driven evidence |
| `README.md`, `docs/IMPLEMENTATION_STATUS.md`, `.llm/project.json` | stack, commands, scripts and limitations |
| `MANIFEST.sha256` | new/deleted files recorded, and **59 stale hashes refreshed** — the list had already drifted from the tree before this iteration, so it was reconciled instead of being left half-wrong (see §Not done) |
| `docs/adr/0033-gpui-pre-migration-and-semantic-seam-relocation.md`, `CHANGELOG.md`, this report, `docs/working/…-142-working.md` | new / updated |

## Repair after the first live run

**Symptom.** With the new composer on screen the draft and its caret were offset by roughly one glyph
from everything else in the row: the user described it as "slightly lower and slightly to the right".

**Measurement.** The report's own rule is to not argue with pixels by eye, so the screenshot was decoded
(`PNG → BMP`, plain Python) and the glyph boxes were compared: the draft's line box started 16 device
pixels (8 logical px) below the hint's, and the caret's x was one inset right of the row's text column.
The same run was then instrumented with a temporary `NEXUS_GEOM_TRACE` probe inside the patched
element, which printed the real values: `input_bounds.origin = (34, 558.5)`, `line_height = 15px`,
caret `(62.9, 559.6)` — i.e. the *element* was placed off the row's text origin, not the text off the
element.

**Cause.** `gpui-component 0.7.3` frames every multi-line field with its own insets: `Input::render`
publishes `Size::input_px()`/`input_py()` as `editor_paddings` on the state *on every frame*. `Size`
defaults to `Medium`, i.e. 10 px horizontal and 8 px vertical — exactly the measured +10/+8. Those
insets are applied to the edited text only, so paint, caret and hit-testing all stayed internally
consistent with each other while drifting away from the prompt column, the placeholder and the ghost,
which Nexus lays out from one row box. `.px_0().py_0()` on the `Textarea` builder cannot fix it: it
zeroes the *outer* frame, and the component immediately republishes the inner padding.

**Fix.** The existing `gpui-base` seam gained one narrow opt-out, `nexus_use_unpadded_surface`:
after it, `set_editor_paddings` is a no-op for that state. The composer opts in once when it is
created, so the element's content box *is* the row box and every sibling shares one origin by
construction — no compensating offsets in `pane.rs`, no negative margins, and hit-testing follows
the same numbers. `scripts/validate-iteration-96.py` now fails if the seam disappears from the
patcher or its call site disappears from `pane.rs`.

**After the fix.** Tests (719 passed / 0 failed / 57 suites), `clippy -D warnings`, `fmt` and
`verify-gpui-base-resolution.sh` re-run green, and the alignment was confirmed in the running app.
The temporary instrumentation was removed; the prepared crate is back to exactly what the patcher
generates.

## Checks

| Command | Result |
|---|---|
| `./scripts/cargo-nexus.sh check --locked --workspace --all-targets` (baseline, before any change) | exit 0, 2m31s |
| `check --workspace --all-targets` | **passed** — 30 → 23 → 19 → 3 → 0 errors in five rounds |
| `clippy --workspace --all-targets -- -D warnings` | **passed** — 7 → 3 → 1 → 0 |
| `test --workspace` | **passed** — **719 passed / 0 failed**, 57 suites |
| `python3 scripts/static-validate.py` | **passed** — `Static validation passed` (the reported file count includes `target/`, so only the verdict is meaningful) |
| `scripts/prepare-gpui-base-semantic-patch.sh` | **passed** — `state=patched, element=patched` |
| `scripts/verify-gpui-base-resolution.sh` | **passed** — `verified gpui-base 0.7.3 path source: …/target/nexus-third-party/gpui-base-0.7.3` |
| `validate-iteration-91 / 96 / 102 / 103` | 17/17 · 14 passed + 1 pre-existing failure · 19/19 · 19/19 |
| all `scripts/validate-iteration-*.py` vs a clean worktree of `27b1a17` | no new failure; 71 red on both sides |
| `cargo fmt --all -- --check` | **passed** — clean |
| final re-run on the finished tree (`check-final`, `clippy-final`, `test-final`) | **passed** — check 0, clippy 0 with `-D warnings`, **719 passed / 0 failed**, 57 suites |
| after the composer fix: `test --workspace`, `clippy -D warnings`, `fmt --check`, `verify-gpui-base-resolution.sh` | **passed** — 719 passed / 0 failed / 57 suites, clippy exit 0, fmt exit 0, path source verified |
| `python3 scripts/validate-iteration-96.py` after adding the unpadded-surface guard | 15 passed + the same 1 pre-existing failure |
| `shasum -a 256 -c MANIFEST.sha256` | **passed** — 738 entries, 0 mismatches |
| `build -p nexus-app` | **passed** — `Finished dev profile`, i.e. the binary actually links against `gpui-pre`/`gpui-base` (a type-check does not prove that) |
| `grep 'name = "gpui"' Cargo.lock` | empty — one `gpui-pre 0.3.9` |

The build prints one pre-existing future-incompatibility warning that changed owner with this
iteration: 0.2.2's graph warned about `block 0.1.6` *and* `proc-macro-error2 2.0.1`, the new graph warns
only about `block 0.1.6`. Nothing was suppressed.

## Not done / limitations

- **Live acceptance is manual, not automated.** The app was started on the target Mac and the
  composer alignment was confirmed there, but this session cannot capture the screen (the capture API
  is not permitted here), so every visual claim in this report rests on a user screenshot plus the
  measurements taken from it. Fonts/text shaping, auto-grow rows beyond one line, the semantic
  colours and the alternate-screen capture have still not been exercised systematically.
- **No Windows build.** `gpui-pre-platform` keeps the reference project's feature split
  (`font-kit`, `x11`, `wayland`); only the macOS path was exercised, and the Windows entry point now
  goes through a crate that was never compiled there.
- **The per-frame paint TRACE is gone**, so per-paint semantic questions now need Instruments rather than
  a log switch. That was a deliberate trade, not an oversight.
- **71 iteration validators stay red.** They were red before this iteration and they encode contracts
  from iterations that were later replaced; "fixing" them would mean rewriting old history to match new
  code. Four were re-anchored because they describe the live seam.
- **`clippy::assert_is_empty` is allowed workspace-wide** for a pre-existing test assertion. No test was
  weakened.
- Two of the validators that fail here (`34`, `35`) fail only because of the untracked
  `.intent-data/sources/` archives in the working tree, which are not part of the project.
- **`MANIFEST.sha256` was reconciled, not merely extended.** Entries for the four deleted scripts were
  dropped, the nine new files were added, and 59 entries whose files no longer match their recorded
  digest were refreshed: the list had drifted from the tree over earlier iterations (for example
  `rust-toolchain.toml` and both workflows still carried pre-141 hashes). All 738 entries verify with
  `shasum -a 256 -c`; nothing else about the file changed, and no script in the repository reads it.

## What matters for the next iteration

1. **The framework version is one triple.** `gpui-pre`, `gpui-base` and `gpui-component` move together;
   the `=` pins exist to make that impossible to forget. `gpui-component 0.9.1` + `gpui-pre 0.3.12` is
   the next plausible pair, and it should be taken only with a fresh `verify-gpui-base-resolution.sh`
   plus a re-anchored patch.
2. **The semantic seam lives in `gpui-base`, not `gpui-component`.** A component upgrade that keeps
   0.7.3's `gpui-base` pin keeps the patch valid; one that moves `gpui-base` invalidates every anchor in
   `patch-gpui-base-semantic-input.py`. The prepare script fails loudly rather than silently skipping.
3. **The composer is a `TextareaState`.** Do not hand it back to `InputState`: the multi-line mode owns
   `auto_grow`, `multi_line` and the wrapped-row queries the timeline alignment depends on.
4. **`cargo-nexus.sh` is still the only correct way to build.** The committed lock is not the one Cargo
   uses from the repository root.
