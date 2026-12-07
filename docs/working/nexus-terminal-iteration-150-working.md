# Working document: iteration 150 — Ghostty engine behind the conformance seam

> **Document status: DRAFT.**
> Drafted on 2026-12-07, immediately after iteration 148 (`76c1e76`), before iteration 149 was
> executed. It is a plan, not a verified baseline. Re-read and rewrite the “Baseline facts”
> section at the start of iteration 150: 149 changes the timeline projection in `nexus-ui`, and
> its measured outcome decides whether this iteration starts with Ghostty at all or with the
> residual canvas work (Milestone A2).
> Do not treat file paths, line numbers, APIs or task states below as current truth until they
> have been re-checked in the tree.
> Input: `tmp/rec145.md`, `tmp/rec145-2.md`, ADR 0039, iteration 146 report and the “next
> iteration” notes in the 147/148/149 reports.

## 1. Objective

Replace `alacritty_terminal` as the **authoritative VT engine** with `libghostty-vt` behind the
existing `VtEngine` conformance seam, without changing the UI shell, split model, SSH flow or the
SQLite archive contract.

User-visible contract:

1. text, cursor, colors, wide cells and grapheme clusters match the current engine;
2. scrollback and resize reflow come from the engine, so completed and running blocks no longer
   depend on guessed “rows scrolled off” bookkeeping;
3. `brew upgrade`-style progress redraws never duplicate rows;
4. switching engines is a config/feature decision with a clean fallback, not a fork of the app.

## 2. Draft rules

- This document is allowed to be wrong about details; it must not be executed blindly.
- Before Stage 0, verify:
  - the `VtEngine` trait still stops at parse/state, or record what 149 added;
  - `nexus-vt-ghostty` still builds against `libghostty-vt 1.0.2` on macOS/Linux/Windows;
  - the 149 row model consumes rows/cells that Ghostty can actually expose;
  - the SQLite archive contract is still “completed blocks only”.
- If any assumption fails, update this document first, then plan the work.

## 3. Baseline facts (as of 148 — revalidate later)

| Area | State at 148 | Consequence |
|---|---|---|
| Contract | `nexus-vt-engine::VtEngine` = `write`, `resize`, `columns`, `rows`, `viewport_lines` | Enough for the spike, not for rendering/selection; the migration needs cell/grapheme/color/dirty access |
| Spike | `nexus-vt-ghostty` links 1.0.2 behind `libghostty-vt`, hidden from the app; exposes render-state row cells/graphemes | The C surface is already proven on macOS, Linux and Windows link |
| Conformance | One 8-case corpus shared by both engines | Extend it before trusting render parity |
| App engine | `nexus-session::TerminalSurfaceHandle` (alacritty) owns grid, scrollback, selection, mouse modes and OSC 133/633 | The real migration surface is this handle, not the trait |
| Capture | `LiveOutputCapture` still guesses scrolled rows; 145 patched exact scroll capture | Ghostty should remove the guesswork, not wrap it |
| Timeline | 149 target: fixed-height rows, paging by row range | Ghostty must feed row text without changing row heights |
| Build | `scripts/prepare-libghostty-vt.sh`, `NEXUS_LIBGHOSTTY_VT=1` staging, no CI matrix yet | Packaging/CI is part of this iteration |

## 4. Decisions to confirm

### 4.1 Runtime or compile-time engine selection

Preferred: compile both engines, choose at runtime from config (and env override), default remains
alacritty until the conformance + visual gates pass. The feature only controls whether the C
library is linked; it must not require two UI codepaths.

Fallback: a `vt-ghostty` Cargo feature that swaps the engine at compile time for one release, then
flip the default.

### 4.2 The seam widens from “viewport strings” to “render state”

The migration needs, per pane:

- row cells with graphemes, width, fg/bg, attributes, hyperlink id;
- cursor position/shape/visibility;
- dirty row/cell tracking for repaint;
- scrollback access by absolute line;
- selection mapping and mouse-mode state;
- OSC 133/633 block markers as anchored references.

Add these to `VtEngine` only if both engines can implement them; otherwise define a separate
`SurfaceEngine` trait in `nexus-session` and keep `VtEngine` as the parsing corpus.

### 4.3 Live scrollback vs durable archive

Ghostty owns live scrollback. The SQLite store remains the durable archive for completed blocks
(restore after restart, search, export). 149’s row projection should read live rows from the engine
and durable rows from the store; no third source.

### 4.4 Remove the scroll guessing, not just bypass it

`LiveOutputCapture` may stay only for the alacritty fallback. The Ghostty path must derive captured
rows from block markers + engine scrollback so that a redraw inside a scroll region cannot be
counted twice.

## 5. Staged plan (draft)

### Stage 0 — Revalidate and freeze the UI

- Confirm 149 is merged; run the 149 visual baselines.
- Snapshot current engine outputs for the conformance corpus (text + cells + cursor).
- Decide runtime vs compile-time selection based on build size and startup cost.

### Stage 1 — Extend the conformance corpus

- Add cases for: colors, attributes, wide cells, combining marks, grapheme clusters, cursor moves,
  alternate screen, scroll regions, OSC 133 markers, mouse modes, growing/shrinking resize.
- Compare `alacritty` vs `ghostty` cell-by-cell, not just `viewport_lines`.
- CI: per-OS matrix job that stages the library and runs the corpus.

### Stage 2 — Ghostty-backed surface

- Implement the new surface trait for Ghostty inside `nexus-session` (behind the feature/runtime
  switch); keep the alacritty implementation untouched.
- Wire PTY writes, resize, mouse encoding, bracket paste, alternate screen and OSC handling through
  the same `TerminalSurfaceHandle` API the UI already calls.
- Expose render-state rows and dirty tracking to `nexus-ui`.

### Stage 3 — Feed the 149 row model

- Row text comes from the engine; the UI no longer reconstructs rows from chunks.
- Running block tail = live grid; completed block = archive rows.
- Selection/hit-testing uses engine cell coordinates.

### Stage 4 — Remove duplicate sources on the Ghostty path

- Disable `LiveOutputCapture` guessing and physical-row freezing for Ghostty.
- Keep the archive writer, but feed it from engine rows once per completed block (bounded).

### Stage 5 — Packaging, fallback, metrics

- Stage the library through `scripts/cargo-nexus.sh`; Windows/Linux notes in the build script.
- Fallback path: if the library fails to load/initialise, log and run alacritty.
- Measure: startup, per-frame paint, memory per pane, 200k-line scroll, resize reflow.

## 6. Acceptance checklist (draft)

- [ ] Both engines pass the extended conformance corpus on macOS, Linux and Windows.
- [ ] Text/cursor/color/wide-cell snapshots match the current engine.
- [ ] `brew upgrade`-style progress output has no duplicate rows on the Ghostty path.
- [ ] Resize reflows completed output through the engine and does not jump the scroll position.
- [ ] The default build still has a working fallback and no hard dependency on the C library.
- [ ] 149’s row model and scroll exactness still hold with Ghostty.
- [ ] Startup/frame/memory numbers recorded in the report.

## 7. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| C ABI ownership/lifetime | A double-free or leaked terminal per pane is fatal | Wrap in RAII, valgrind/ASan run, one terminal per pane |
| Render state is iteration-based | Wrong iterator lifetime = stale cells | Copy cells into owned rows per frame; no pointers kept across frames |
| Selection/mouse semantics differ | Clicking and TUI mouse break silently | Conformance cases for mouse encoding and selection mapping |
| Two engines = two truth sets | A bug may exist only in the fallback | Keep the corpus mandatory on every OS; never ship one engine untested |
| Packaging | Users without the library cannot start | Runtime fallback + clear logs; library staging documented |
| 149 changes the seam | Rework if the row model differs | Revalidate at Stage 0; adjust this document before coding |

## 8. Verification plan (draft)

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
scripts/cargo-nexus.sh test -p nexus-vt-engine
scripts/cargo-nexus.sh test --workspace
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py

# engine-selection runs once the switch exists
NEXUS_VT_ENGINE=ghostty NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-150-ghostty --command 'seq 1 200000' --screenshot tail=8 --wait 4
```

## 9. Replan triggers

- 149 ends with a custom canvas still required → do A2 before Ghostty, move this document to 151.
- Ghostty cannot expose a needed render-state field → either extend the C shim or keep the engine
  behind for parse-only and defer the switch.
- Windows/Linux staging fails → keep the release alacritty-only and document the block.
- Extended conformance shows field-level divergence → fix the shim first; do not “approximate” in
  the UI.

## 10. Report / ADR needs (draft)

- ADR 0043 (number to confirm): Ghostty engine selection, widened surface contract, archive/live
  split, fallback policy.
- Iteration 150 report: parity matrix, performance numbers, packaging evidence, remaining gaps.
- CHANGELOG: engine selection, no duplicate progress rows, engine-owned scrollback/reflow.
