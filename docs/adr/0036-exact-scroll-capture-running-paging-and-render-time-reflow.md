# ADR 0036 — Exact emulator scroll capture, running-block paging, and render-time logical reflow

**Status:** Accepted for iteration 145
**Date:** 2026-12-06
**Supersedes:** the scroll estimation of ADR 0032 and the "durable blocks are never reflowed"
limitation recorded in ADR 0035

## Context

Iteration 144 moved completed output into SQLite and bounded the grid, but the pipeline still had
three independent sources of truth for the same rows:

1. **Capture guessed which rows scrolled.** `alacritty_terminal` exposes no hook for the rows that
   leave the primary screen, so iteration 140 split every PTY chunk at line feeds and derived the
   scroll count from the cursor row and `history_size()`. Cursor-addressed renderers (`brew
   upgrade`, `rich`, progress bars) move the cursor up and rewrite rows; a saturated ring reports
   no growth. Both cases produced duplicated or lost rows.
2. **A running block only knew the live grid tail.** While a command ran, the timeline read the
   in-memory frame and reported older rows as "retained lines not materialized", even though the
   writer had already committed them to SQLite.
3. **Completion made reflow impossible.** Once a block became durable, its rows were physical
   captures of the old grid width and `reflow_output_to_columns` refused them, so resizing the
   window left historical output clipped at the old width. Since every completed block with the
   store enabled becomes durable (only a 512-row preview stays in memory), this affected normal
   sessions, not only restored archives.

## Decisions

1. **Patch `alacritty_terminal 0.25.1` to report the exact scrolled rows.** A small anchored patch
   adds `Term::set_scroll_capture` / `Term::take_scrolled_rows` and records the top rows before
   `Grid::scroll_up` rotates them whenever the primary screen's region starts at line 0. The
   batch is ordered, capped at 131 072 rows per advance, and carries the exact count even when
   cloning is disabled. `advance_observing_scroll` feeds the whole chunk once and drains the batch;
   there is no per-line split and no `history_size()` comparison. The patch is applied from a
   private staged source by `scripts/prepare-alacritty-line-scroll-patch.sh`; a changed upstream
   anchor fails the build instead of silently mis-capturing.
2. **A running block pages from the store while it runs.** The writer publishes each committed
   chunk to the resident layout directory (`publish_chunk_layout`). The UI builds a
   `TimelineOutputStorage::Paged` source (`running_live`) whose resident preview is the live grid
   tail and whose older rows come from the page cache. Delta merge is compared against the
   resident tail bounds, never against the full paged height, and the paint path never walks the
   store.
3. **Reflow happens on read, not by rewriting SQLite.** `reflow_output_chunk_rows` joins rows
   chained by `StyledLine::wrapped` within a visible 24-row chunk and re-wraps the logical line at
   the current layout width. The direct terminal scene (`terminal_scene_source_with_reflow`), the
   DOM fallback and the display chunk all use the same helper. Store chunks keep their original
   offsets and physical rows, so scrolling, filtering and the writer protocol are unchanged. A
   logical unit that spans a chunk boundary keeps a hard break at that boundary; ordinary lines
   reflow immediately.
4. **Running capture rows keep their physical grid.** The direct scene still treats a running
   block's rows as authoritative physical rows (including the pre-resize carry-over prefix), so
   live output is never wrapped twice. Only completed blocks whose captured width differs from the
   live layout take the logical path.

## Consequences

- Duplicates from cursor-addressed redraws, `CSI S`, scroll regions and a saturated ring are
  removed at the source rather than filtered afterwards.
- Resize reflow now covers durable history with no store migration and no chunk rewrite. The
  remaining cosmetic limitation is a hard break every 24 source rows for a logical line longer
  than 24 rows, plus selection hit-testing over a reflowed historical chunk being approximate.
- The project carries one third-party patch more. It is host-neutral, anchored, stamped and
  rebuilt by the mandatory `scripts/cargo-nexus.sh` wrapper; `.cargo/config.toml` keeps direct
  `cargo clippy` invocations on the same source.
- The live capture path allocates only the rows the emulator actually scrolls; disabling the
  capture keeps the exact count for absolute-line accounting at zero per-row cost.

## Alternatives rejected

- **Rewrite every durable block in SQLite on each resize.** Correct but turns a drag into a
  multi-megabyte write and forces layout/cache invalidation and preview re-synchronisation.
- **Recompute scrolls from `history_size()` plus line feeds.** The failure mode that produced the
  repeats; a saturated ring and cursor-addressed redraws both defeat it.
- **Disable durable output when the store is enabled.** Fixes reflow by reintroducing the memory
  and archive growth that ADR 0035 removed.
