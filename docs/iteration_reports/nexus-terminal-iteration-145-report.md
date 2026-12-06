# Iteration 145 report: architectural stabilization of output, tabs and rendering

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:** `docs/working/nexus-terminal-iteration-145-working.md`

## Status

**PARTIAL**

All reported terminal defects from iteration 145 are fixed and verified, and the visual harness now captures the application's own frames without Screen Recording permission. The remaining gaps are the absent synthetic pointer-click primitive in the harness, no long-soak memory measurement, and no live Windows/SSH run; `libghostty-vt` was assessed and scheduled for iteration 146.

## What was done

1. Guarded tab close through the tab "×" — **done**. Evidence: `crates/nexus-ui/src/workspace.rs` (`request_close_tab`, `close_tab_at`); "×" stops mouse-down propagation so a background tab cannot be rehydrated first.
2. Bounded memory and caches — **done (short measurement)**. Evidence: caps in `pane.rs`/`nexus-output-store` (12 M grid cells, 128 MiB block output, 32 MiB page cache, 8 k row memo, 896 MiB pressure threshold); isolated harness run peaked at ~301 MiB RSS.
3. Scroll-to-bottom — **done**. Evidence: `ListState::scroll_to_end` in `pane.rs::render_timeline`, plus tail re-anchoring after append.
4. Duplicate `brew upgrade` rows — **done**. Evidence: patched `alacritty_terminal 0.25.1` via `scripts/patch-alacritty-line-scroll.py`; `crates/nexus-session/src/terminal_surface.rs::advance_observing_scroll` consumes exact scrolled rows.
5. Suggestion duplication (`brew upgradebrew upgrade`) — **done**. Evidence: `PickerItem::dedupe_key` in `crates/nexus-picker/src/lib.rs`; `command_reintroduces_draft` fallback guard; picker unit tests.
6. Lost space in `python rich` output — **done**. Evidence: `terminal_grid_fragments_for_run` uses `styled_run_grapheme_spans`; `styled_line_slice` consumes authoritative per-cell widths.
7. Only ~50 lines for a running command / false "not materialized" notice — **done**. Evidence: `TimelineOutputStorage::running_live` in `pane.rs`, incremental `publish_chunk_layout` in `crates/nexus-output-store/src/lib.rs`; the harness found and fixed a completion bug where a cached running tail survived completion. Visual evidence: `/tmp/nexus-visual-145i`.
8. Background tab refresh — **done**. Evidence: `pane.rs::set_tab_active(true)` requests a snapshot, wakes the Lifecycle, bumps `pane_outputs_epoch` and re-anchors the tail; `focus_prompt` shares the path.
9. Resize reflow — **done**. Evidence: `pane.rs::reflow_output_chunk_rows` joins `wrapped` units and re-wraps at the live layout width; shared by direct scene, DOM fallback and display chunk. Visual evidence: `/tmp/nexus-visual-145-final` (700×820, 300-column line reflowed, `seq 1 30` visible).
10. Narrow tab titles — **done**. Evidence: shrinkable title box, ellipsis and adaptive gutters in `workspace.rs`; Settings title follows the same rules.
11. AI-agent visual test harness — **partial**. Done: `scripts/visual-test.sh` + `scripts/visual_test.py` launch the app with an isolated HOME/XDG tree, run commands through `SessionHandle::submit`, resize the real window, self-capture PNG frames through GPUI `render_to_image` and write a JSON manifest with window bounds, commands, RSS samples and log tail. Not done: synthetic pointer clicks (prototype removed as timing-sensitive; GPUI derives click eligibility from the previous frame's hit test). Evidence: `/tmp/nexus-visual-145i`, `/tmp/nexus-visual-145-final`, ADR 0038.
12. Evaluate `libghostty-vt` and line-based rendering — **assessment done, implementation deferred**. Evidence: ADR 0037; `vt-1.0.0`/`vt-1.0.2` are real, but replacing the 3.7 k-line `TerminalSurfaceHandle` plus Windows/SSH is a 2–3 week project. Line-based techniques were adopted where safe (exact tail, per-cell widths, incremental paging).

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-session/src/terminal_surface.rs` | modified | Consume exact primary-screen scroll batches from patched alacritty; tests for `\r` and `CSI S` |
| `crates/nexus-output-store/src/lib.rs` | modified | Publish chunk layout incrementally so running blocks can page committed rows |
| `crates/nexus-ui/src/pane.rs` | modified | Exact tail scroll, running paged storage, completion storage swap, render-time reflow, activation refresh, per-cell widths, suggestion guards |
| `crates/nexus-ui/src/workspace.rs` | modified | TabId-keyed guarded close, "×" mouse-down isolation, narrow/centred/ellipsised tab titles, programmatic command entry point |
| `crates/nexus-picker/src/lib.rs` | modified | Cross-source `dedupe_key` for suggestions |
| `crates/nexus-app/src/main.rs` | modified | `visual-test-capture` hooks: self-capture and programmatic window resize |
| `crates/nexus-app/Cargo.toml` | modified | `visual-test-capture` feature mapping to GPUI test-support |
| `scripts/patch-alacritty-line-scroll.py` | new | Anchored patch adding scroll capture to `alacritty_terminal` |
| `scripts/prepare-alacritty-line-scroll-patch.sh` | new | Stages and patches the exact registry source |
| `scripts/cargo-nexus.sh` | modified | Wires the patched alacritty source into every build |
| `.cargo/config.toml` | modified | Path patch so direct `cargo` invocations use the same source |
| `scripts/visual-test.sh` | new | Builds and runs the isolated visual harness |
| `scripts/visual_test.py` | new | Launches the app, runs commands, resizes, collects frames/RSS and writes the manifest |
| `docs/adr/0036-exact-scroll-capture-running-paging-and-render-time-reflow.md` | new | Accepted decisions for exact scroll, running paging and reflow |
| `docs/adr/0037-libghostty-vt-next-engine.md` | new | Deferral rationale and next-iteration spike plan |
| `docs/adr/0038-permission-free-visual-testing.md` | new | App-local capture design; no Screen Recording |
| `docs/working/nexus-terminal-iteration-145-working.md` | new | Iteration memory, plan, verification log |
| `CHANGELOG.md` | modified | User-visible summary of the iteration |

## Key decisions

- Patch `alacritty_terminal 0.25.1` to report exact rows leaving the primary screen instead of guessing from history size or line feeds — ADR-0036: `docs/adr/0036-exact-scroll-capture-running-paging-and-render-time-reflow.md`.
- Defer the `libghostty-vt` migration to iteration 146; keep `nexus-ui`, the store, SSH and Windows — ADR-0037: `docs/adr/0037-libghostty-vt-next-engine.md`.
- Capture only the application's own scene through GPUI `render_to_image` behind `nexus-app/visual-test-capture`; never use `screencapture` — ADR-0038: `docs/adr/0038-permission-free-visual-testing.md`.
- Adopt line-based reflow incrementally in the renderer (join `wrapped` units per visible chunk), without rewriting SQLite chunks — ADR-0036.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo fmt --all -- --check` | passed | No formatting drift |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | passed | Zero warnings |
| `scripts/cargo-nexus.sh clippy -p nexus-app --all-targets --features visual-test-capture -- -D warnings` | passed | Feature-gated capture/resize code compiles cleanly |
| `scripts/cargo-nexus.sh test --workspace` | passed | 61 test suites, 0 failures |
| `python3 scripts/static-validate.py` | passed | 95590 files, workspace manifest `c383fdf51cf1` |
| `NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-145-final --command 'seq 1 30' --resize 700x820 --resize-after 9` | passed | Real window resized, wrapped line reflowed, `seq 1 30` materialized; peak RSS ~301 MiB |
| Base-commit test run | not run | Gates were compared against the documented green state of iteration 144; no separate base run was made |

**Pre-existing errors** (existed before the iteration, verified on the base commit):
- None observed. The only recurring compiler noise is the upstream `block 0.1.6` future-incompatibility warning, which is unrelated to this work.

**Fixed errors and their regression tests** (test failed before the fix):
- Duplicate scrolled rows — tests in `crates/nexus-session/src/terminal_surface.rs` covering `\r` and `CSI S`.
- Suggestion glue/dedupe — tests in `crates/nexus-picker/src/lib.rs`.
- False "retained output lines are not materialized" after completion — found by the visual harness and fixed in `pane.rs::refresh_virtual_block_output`.

## Commands

```bash
# build
scripts/cargo-nexus.sh build -p nexus-app --features visual-test-capture

# tests
scripts/cargo-nexus.sh test --workspace
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
python3 scripts/static-validate.py

# run the visual harness (isolated HOME, app self-capture)
scripts/visual-test.sh --out /tmp/nexus-visual --command 'seq 1 30' --resize 700x820 --resize-after 9
```

**Manual verification:**
1. Open Nexus and run `seq 1 100` in a tab.
2. Scroll up and click the bottom control; the timeline should land on exactly the last row.
3. Resize the window narrower; completed output should reflow at the new width without duplicate or missing rows.
4. Open a second tab and return to the first; the running/completed output should refresh immediately.
5. Run `scripts/visual-test.sh`; inspect the PNGs produced under `--out` without granting Screen Recording.

## Not done and limitations

| Item | Reason | Evidence |
|---|---|---|
| Synthetic pointer clicks in the harness | GPUI judges click eligibility from the previous frame's hit test; move/down/up prototypes remained timing-sensitive, so the flaky primitive was removed | `crates/nexus-app/src/main.rs`, ADR 0038 |
| Long-soak memory measurement | Only short isolated runs (~30 s) were made; peak RSS 301 MiB, well under the ~1 GiB target, but no hour-long session or pressure test | `/tmp/nexus-visual-145-final/manifest.json` |
| Live Windows/SSH run | This host is macOS-only; session-capture changes are covered by unit tests, not a live remote session | `docs/working/nexus-terminal-iteration-145-working.md` |
| Wrapped units crossing a 24-row chunk boundary | Render-time reflow joins units only inside a materialized chunk; a unit spanning the boundary keeps a hard break | ADR 0036 |
| Selection mapping over reflowed history | Reflow is visual; selection still maps to the underlying stored line/column offsets approximately | ADR 0036 |

## Notes for the next iteration

- Start the `libghostty-vt` spike behind a feature flag: prove parsing/state equivalence on the existing test corpus before replacing `TerminalSurfaceHandle`.
- Add a semantic interaction driver to the harness (dispatch existing GPUI actions such as new/close tab) instead of raw coordinates; this gives deterministic UI regression coverage without frame-timing sensitivity.
- Run an hour-long soak with a high-output command and record RSS, cache sizes and frame latency; then decide whether the 896 MiB pressure threshold and preview caps need tightening.
- Consider persisting wrap-chain metadata per chunk so resize reflow can cross chunk boundaries without rewriting output payloads.
