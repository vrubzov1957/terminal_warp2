# Working document: iteration 150 — Ghostty engine behind the conformance seam

> **Document status: implemented.** Drafted on 2026-12-07 after iteration 148 and rewritten at the
> start of 150 against the post-149 tree and the actual `libghostty-vt 1.0.2` header surface.
> Input: `tmp/rec145.md`, `tmp/rec145-2.md`, ADR 0039, iteration 146/149 reports.
>
> Report: `docs/iteration_reports/nexus-terminal-iteration-150-report.md`.
> ADR: `docs/adr/0043-ghostty-engine-selection.md`.

## 1. Objective

Make `libghostty-vt` a selectable, conformance-gated VT backend behind the existing frame contract,
without changing the UI shell, the split model, SSH or the SQLite archive contract.

User-visible contract:

1. text, cursor, colors, wide cells and grapheme clusters match the shipping engine where the
   engines agree, and documented divergences are explicit;
2. block rows come from engine scrollback rather than a guessed live capture, so `CR`/scroll-region
   progress redraws cannot duplicate rows;
3. engine selection is config/env driven with an automatic fallback; the default build has no C
   dependency;
4. 149's row model, exact tail, theme switching and reflow still hold on the Ghostty path.

## 2. Stage 0 — revalidation against the post-149 tree

| Draft assumption | Reality after 149 | Action |
|---|---|---|
| `VtEngine` stops at parse/state and `viewport_lines` | Still true, but the app needs structured cells, styles, cursor, modes and dirty rows | Widened the trait with `snapshot()` and neutral snapshot types |
| `nexus-vt-ghostty` only exposes viewport strings | The 1.0.2 C API exposes render-state dirty rows, styles/colors, graphemes, hyperlinks, grid refs, tracked refs, scrollback/total rows and mode queries | Extended the FFI adapter; no shim needed |
| The real migration surface is `TerminalSurfaceHandle` | `TerminalSurfaceHandle` is the only type the UI/session hold; selection and mouse encoding are UI-side | Kept the public type, made it a runtime-dispatching wrapper |
| 149 row model consumes rows/cells | It consumes `StyledLine` rows (`runs` + `cell_widths`) | Ghostty materializes the same `StyledLine` shape |
| `LiveOutputCapture` must be removed, not wrapped | The archive is written in `freeze_surface_output` from `frame_for_completed_block` when `capture_progress` returns `None` | Ghostty returns `None` and feeds the archive from engine rows at completion |
| Archive is "completed blocks only" | Unchanged | No schema change |

## 3. Task table

| # | Task | Acceptance | State |
|---|---|---|---|
| 1 | Widen the neutral contract | `VtEngine::snapshot()` returns styled runs, grapheme widths, colors, cursor, modes, dirty state, scrollback/total rows | done |
| 2 | Extend the differential corpus | Colors/attributes, 256/truecolor, combining marks, wide cells, hyperlinks, alt screen, mouse/input modes, growing resize | done |
| 3 | Ghostty structured adapter | `screen_row`, `viewport_rows`, cursor, modes, dirty rows, tracked refs, scrollback limits | done |
| 4 | Ghostty frame contract | Active/completed/viewport frames, block anchors, extent tracking, alt-screen handling | done |
| 5 | Remove scroll guessing | Completed blocks materialize from `anchor..max` engine rows; no `LiveOutputCapture` on the Ghostty path | done |
| 6 | Runtime selection | Config `terminal.vt_engine` + `NEXUS_VT_ENGINE`; feature `vt-ghostty`; fallback on missing feature/init failure | done |
| 7 | 149 compatibility | Exact tail, reflow, theme refresh, per-row timeline, split | done |
| 8 | Packaging | `NEXUS_LIBGHOSTTY_VT=1` stages 1.0.2; default build unchanged; Linux/Windows notes retained | done (macOS executed) |
| 9 | Metrics | 200k tail, running 4M tail, resize, split, theme; RSS recorded | done |

## 4. Implementation

### 4.1 Neutral engine contract (`nexus-vt-engine`)

- `VtSnapshot { columns, rows, viewport: Vec<VtRow>, cursor, modes, dirty, scrollback_rows,
  total_rows }`.
- `VtRow { runs: Vec<VtRun>, wrapped }`, `VtRun { text, widths, style, hyperlink }`,
  `VtStyle { foreground/background: Option<VtColor>, ...flags }`, `VtColor::{Default, Rgb}`.
- The corpus grew to 14 cases and compares cursor, modes, runs, grapheme widths and colors.
  Normalization drops trailing unpainted spaces and dirty state (dirty granularity is renderer
  specific).
- ZWJ/regional-indicator clusters are a documented divergence: alacritty advances each codepoint,
  Ghostty keeps the cluster. A dedicated test asserts identical text and records the width policy.

### 4.2 Ghostty adapter (`nexus-vt-ghostty`)

- Full structured snapshot via `ghostty_terminal_grid_ref` + `ghostty_grid_ref_{cell,style,row,
  graphemes,hyperlink_uri}`; wide spacer heads/tails are skipped, the head contributes width 2.
- Palette resolution: `Default` stays unset, palette entries resolve through the product palette,
  direct RGB passes through. `set_palette` applies fg/bg/palette to the engine too, so programs that
  query colors see the same theme.
- Modes are queried through `GHOSTTY_TERMINAL_DATA_MODE` (1, 66, 1000/1002/1003, 1006, 1004, 2004,
  2026) plus `CURSOR_VISIBLE` and `ACTIVE_SCREEN`.
- Dirty tracking uses one persistent render state (`dirty()` reports a true delta). The trait's
  `&self` snapshot reports `Full` because it cannot advance that state.
- `GhosttyTrackedRef` wraps tracked grid references: they follow content across scrolls/pruning and
  are used to separate appended rows from trimmed rows.

### 4.3 Ghostty surface (`nexus-session::ghostty_surface`)

- Absolute row space `absolute = trimmed_total + screen_y`.
- **Trim accounting:** input is written in newline-bounded chunks of at most 256 lines. Before each
  chunk a tracked reference is placed on the viewport's bottom row; after the write its screen-y
  delta gives appended rows, and `trimmed = history_before + appended - history_after`. This stays
  exact when the scrollback ring is capped (the case where `history_after - history_before` is zero
  while content rotates).
- **Anchors:** cursor+1 until an OSC 133;C boundary confirms the exact output row; live extent grows
  from cursor and dirty rows but never above the anchor while unconfirmed; alt-screen rows are
  ignored.
- **Frames:** active frame returns the bounded tail (`max_live_lines`) and reports
  `output_start_line`/`truncated_before`; completed frame materializes `anchor..max`, trims trailing
  blank rows, prepends a resize carry-over, and reports truncation when the retained/ring window
  cannot reach the anchor.
- **Reflow:** `resize` freezes the still-resolvable range into a carry-over, resizes the engine,
  rebases the absolute space, clears the memo, and re-anchors at the cursor.
- **Alt screen:** a stale alt buffer is force-left before the next block; a completion while the alt
  screen is still active returns only the carry-over and marks the block truncated (never freezes TUI
  pixels).
- **Theme:** the current product palette is compared on every advance/frame; a change is pushed into
  the engine and clears the row memo, so Horizon switches are live without restart.
- **Replies:** terminal-generated PTY replies are captured into a bounded queue by a callback and
  drained after the model lock is released, matching the alacritty reply path.
- **Retention:** created with the configured line/byte limits; `trim_history(keep)` lowers the
  engine limit and adds the observed drop to `trimmed_total`; the memo evicts rows below the floor.
- **Memo:** keyed by absolute id, only immutable history rows are cached; damaged viewport rows and
  trims invalidate entries.

### 4.4 Runtime selection

- `nexus_domain::config::VtEngineKind { Alacritty, Ghostty }`, default `Alacritty`, serialized as
  `vt_engine = "ghostty"`.
- `NEXUS_VT_ENGINE=ghostty|alacritty` overrides the config for the visual harness/packaging.
- `TerminalSurfaceHandle` is an enum wrapper. `AlacrittySurface` is the old implementation renamed;
  the public API is unchanged.
- Feature chain: `nexus-session/vt-ghostty` → `nexus-vt-ghostty/libghostty-vt`; `nexus-ui` and
  `nexus-app` re-export it. The default feature set is empty.
- Missing feature or `GhosttyVt::new` failure logs and falls back to alacritty.

### 4.5 What was deliberately not done

- The Ghostty path still materializes up to `max_live_lines` rows per frame via grid references; a
  bulk render-state cell iterator is a follow-up (A2/B2).
- The archive stores the bounded completion tail, not a live capture of every row streamed while
  the command ran (draft Stage 4 explicitly allowed "feed it once per completed block, bounded").
- `GridBudget` fair-share cell accounting is alacritty-only for now.
- Selection is still UI-side over rendered rows; Ghostty's selection API is not wired.

## 5. Verification

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-session --features vt-ghostty
NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh build -p nexus-app \
  --features visual-test-capture,vt-ghostty
NEXUS_VT_ENGINE=ghostty NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh \
  --out /tmp/nexus-visual-150-ghostty --command 'seq 1 200000' --screenshot tail=10 --wait 6
```

Evidence lives in the report: `/tmp/nexus-visual-150-{ghostty,running,resize,split,theme}`.

## 6. Risks carried forward

| Risk | Handling |
|---|---|
| C ABI ownership/lifetime | `GhosttyVt` owns terminal + render state; `GhosttyTrackedRef` frees on drop; session mutex serializes use |
| Render-state iteration validity | rows are copied into owned `StyledLine` values within the call; no pointers survive |
| Two engines diverge | mandatory structured corpus; documented ZWJ/width divergence; per-OS CI is still a follow-up |
| Capped-ring trim counting | tracked bottom-row delta per 256-line chunk; tested by `trim_history_rebases_absolute_ids` |
| Packaging | runtime fallback, default build has no C dependency; Linux/Windows staging unchanged from 146 |
| Per-frame FFI cost | absolute-id memo; bulk-cell iterator follow-up |
