# Iteration 150 report: libghostty-vt behind the conformance seam

**Project:** Nexus Terminal · **Date:** 2026-12-07 · **Working document:**
`docs/working/nexus-terminal-iteration-150-working.md`
**ADR:** `docs/adr/0043-ghostty-engine-selection.md`

## Status

**DONE for the structured conformance contract, the Ghostty frame path, runtime selection with
fallback, the 149 compatibility set and macOS evidence. PARTIAL for the cross-OS runtime matrix and
for full-length live archiving on the Ghostty path.**

The C library is selected per session (`terminal.vt_engine` or `NEXUS_VT_ENGINE=ghostty`) in a build
with the `vt-ghostty` feature. The default build is unchanged: no C dependency, no second compiled
codepath, automatic fallback on init failure. Blocks are materialized from engine scrollback at
completion; the 149 row model, exact tail, reflow and theme switching hold. The extended corpus
passes on macOS. Linux/Windows staging is unchanged from 146, but this iteration did not re-run the
runtime matrix on those hosts.

## What was done

1. **Neutral contract widened — done.** `nexus-vt-engine::VtEngine::snapshot()` returns
   `VtSnapshot`: viewport rows of styled runs with grapheme widths, resolved colors, cursor, modes
   (`VtModes`), dirty state and scrollback/total rows. `viewport_lines()` stays for diagnostics.
2. **Corpus extended — done.** 14 cases: plain text, soft wrap, wide cells, `CR` progress, scroll,
   scroll region, cursor/erase, colors/attributes, 256-color and truecolor, combining marks/wide
   glyphs, hyperlinks, alternate screen, input/mouse modes, growing resize. Comparison is
   cursor + modes + per-row runs (`text`, widths, style, hyperlink), not strings.
3. **Ghostty structured adapter — done.** Grid-reference traversal (`cell`, `style`, `row`,
   `graphemes`, `hyperlink_uri`), wide-spacer handling, palette resolution, mode queries, persistent
   render-state dirty tracking, tracked grid references, scrollback limits.
4. **Ghostty surface — done.** Absolute row space, cursor+1/confirmed anchors, extent tracking,
   active/completed/viewport frames, alt-screen guard, resize carry-over + engine reflow,
   explicit `trim_history`, absolute-id row memo, live theme palette refresh, and terminal-generated
   PTY replies (DSR/DA/mode queries) forwarded through a bounded queue outside the model lock.
5. **Scroll guessing removed — done.** The Ghostty path does not use `LiveOutputCapture`;
   `freeze_surface_output` gets `frame_for_completed_block` rows from engine scrollback and appends
   them to the SQLite archive. Capped-ring trims are counted exactly with a tracked bottom row and
   256-line write chunks.
6. **Runtime selection — done.** `VtEngineKind` in config, `NEXUS_VT_ENGINE` override, feature chain
   `nexus-session/vt-ghostty` → `nexus-vt-ghostty/libghostty-vt`, wrapper `TerminalSurfaceHandle`
   dispatch, warning + alacritty fallback.
7. **149 compatibility — done.** Exact 200k tail, running 4M tail, 900×620 resize, split and theme
   switch all captured on the Ghostty path.
8. **Static contract — added.** `iteration_150_contracts()` guards the snapshot/corpus markers, the
   Ghostty surface entry points, the optional feature, the config selector and the absence of
   `vt-ghostty` in the default feature set. The Cargo.lock check now skips optional dependencies,
   which are legitimately absent from a default resolution.

## Parity matrix

| Case | alacritty | ghostty | Notes |
|---|---|---|---|
| plain_text | ✓ | ✓ | |
| soft_wrap | ✓ | ✓ | |
| wide_cells | ✓ | ✓ | width 2 head, spacer skipped |
| carriage_return_progress | ✓ | ✓ | |
| scroll | ✓ | ✓ | |
| scroll_region | ✓ | ✓ | |
| cursor_and_erase | ✓ | ✓ | |
| colors_and_attributes | ✓ | ✓ | bold/faint/italic/underline/inverse/strike |
| palette_and_truecolor | ✓ | ✓ | 256-color + `38;2` |
| grapheme_clusters | ✓ | ✓ | `e◌́`, ⚡, 日本語 |
| hyperlinks | ✓ | ✓ | OSC 8 URI |
| alternate_screen | ✓ | ✓ | returns to primary |
| modes | ✓ | ✓ | bracketed paste, app cursor, mouse 1002/SGR, focus |
| grow_resize_reflow | ✓ | ✓ | |
| shrink_resize_reflow | ✓ | documented difference | viewport anchor differs (146 test) |
| ZWJ / regional indicators | ✓ text | ✓ text | alacritty advances codepoints; ghostty clusters (widths differ) |

## Verification

### Corpus and unit tests

- `cargo test -p nexus-vt-ghostty --features libghostty-vt`: 5 adapter tests + 2 differential tests.
- `cargo test -p nexus-session --features vt-ghostty`: 79 tests (6 Ghostty surface + 1 explicit
  engine selection + the 72 shipping tests unchanged).
- Default workspace tests unchanged.

### Visual runs (real window, isolated HOME, `NEXUS_VT_ENGINE=ghostty`)

| Output | What it proves |
|---|---|
| `/tmp/nexus-visual-150-ghostty/tail.png` | `seq 1 200000`: last row `200000`, exact tail, no notice |
| `/tmp/nexus-visual-150-running/running.png` | Running `seq 1 4000000`: live tail (`151248` at capture), `Running`/`Interrupt`, tab title `seq` |
| `/tmp/nexus-visual-150-resize/resized.png` | 900×620 resize after `seq 1 5000`: tail `5000`, rows reflowed |
| `/tmp/nexus-visual-150-split/split.png` | Split: independent Ghostty panes, per-row timeline in both |
| `/tmp/nexus-visual-150-theme/theme.png` | Horizon theme: ANSI red/green re-rendered, no restart |
| `/tmp/nexus-visual-150-theme-bright/theme.png` | Horizon Bright: light palette, bold ALERT/OK/INFO colors |
| `/tmp/nexus-visual-150-final/tail.png` | Final build after reply/alt-guard work: tail `200000` |

The log contains `nexus_session::terminal_surface: libghostty-vt terminal surface selected` for every
run.

### Metrics (macOS, release-style dev profile)

| Run | Peak RSS | Notes |
|---|---|---|
| 200k completed | ~334 MB | vs ~352 MB for alacritty in 149 |
| running 4M | ~335 MB | vs ~427 MB in 149; engine retention dominates |
| 900×620 resize | ~292 MB | |
| split | ~292 MB | two panes |
| theme | ~280 MB | |

Session bootstrap: 13 ms workers ready, 217 ms UI attach (13 ms backend). The library selection adds
no measurable startup step in these runs.

### Gates

| Command | Result |
|---|---|
| `scripts/cargo-nexus.sh fmt --all -- --check` | clean |
| `scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features skills -- -D warnings` | pass |
| `scripts/cargo-nexus.sh clippy -p nexus-ui --all-targets --features mascot -- -D warnings` | pass |
| `NEXUS_LIBGHOSTTY_VT=1 clippy -p nexus-session -p nexus-vt-ghostty --features nexus-session/vt-ghostty` | pass |
| `scripts/cargo-nexus.sh test --workspace` | all suites pass, 0 failures |
| `python3 scripts/static-validate.py` | pass (`iteration_150_contracts()` included) |

## Not done and limitations

- **Cross-OS runtime matrix not re-run.** macOS executed. Linux/Windows staging and the 146 static
  link are unchanged; the corpus is the gate and CI is still a follow-up.
- **Ghostty archive is bounded at completion.** A block longer than `max_live_lines`/scrollback is
  archived as a tail with `truncated_before = true`. Alacritty's live capture keeps a longer prefix
  while the command runs. Draft Stage 4 allowed "once per completed block (bounded)".
- **Per-frame materialization cost.** Up to `max_live_lines` rows are read through grid references on
  a cold frame; the absolute-id memo bounds repeated work. A bulk render-state cell iterator is the
  next performance step.
- **`GridBudget` fairness is alacritty-only.** Ghostty panes do not reserve cells in the global
  budget.
- **Selection is UI-side.** Ghostty's selection API and row selection data are not wired; copy uses
  rendered transcript rows as before.
- **Shrinking-resize viewport anchor divergence** remains the known engine difference documented in
  iteration 146; the shared corpus excludes it and the dedicated test asserts the difference.
- **ALT-screen crash path** returns only the resize carry-over and marks the block truncated; a
  normal TUI exit restores the primary screen and freezes the pre-TUI rows.

## Changed and new files

Modified:

- `crates/nexus-vt-engine/src/lib.rs` — widened snapshot contract and corpus
- `crates/nexus-vt-ghostty/src/lib.rs` — structured snapshot, modes, dirty, tracked refs
- `crates/nexus-vt-ghostty/tests/conformance.rs` — structured differential + ZWJ note
- `crates/nexus-session/src/terminal_surface.rs` — `AlacrittySurface` + dispatching wrapper
- `crates/nexus-session/src/vt_engine.rs` — alacritty snapshot adapter
- `crates/nexus-session/src/session.rs` — pass the configured engine
- `crates/nexus-session/src/lib.rs` — feature-gated module
- `crates/nexus-session/Cargo.toml`, `crates/nexus-ui/Cargo.toml`, `crates/nexus-app/Cargo.toml` — feature chain
- `crates/nexus-domain/src/config.rs` — `VtEngineKind`
- `scripts/static-validate.py` — `iteration_150_contracts()`, optional-dependency lock check
- `docs/working/nexus-terminal-iteration-150-working.md`
- `CHANGELOG.md`

New:

- `crates/nexus-session/src/ghostty_surface.rs`
- `docs/adr/0043-ghostty-engine-selection.md`
- `docs/iteration_reports/nexus-terminal-iteration-150-report.md` (this file)

## Notes for the next iteration

1. Run the corpus and a visual smoke on Linux and Windows; add the CI matrix that stages
   `libghostty-vt` per OS.
2. Decide whether Ghostty becomes the default after a release of opt-in use, or keeps the
   alacritty default until the bulk-cell iterator lands.
3. Motion iteration 151 can animate split bounds independently of the engine; the 148 split-completion
   jerk is still open.
4. If long-running commands must keep their full archive, add incremental history-row appends on the
   Ghostty path (rows become immutable when they enter history).
