//! Authoritative terminal presentation surface for a pane.
//!
//! Iteration 118 removes the hidden `gpui_terminal::TerminalView` mirror. PTY bytes are applied
//! exactly once to this `alacritty_terminal::Term`; semantic projection observes the same released
//! byte stream but no longer owns the live visual cells. UI snapshots are latest-wins frame views
//! of this model and never feed bytes back into a second emulator.

use alacritty_terminal::{
    event::{Event, EventListener},
    grid::{Dimensions, Row},
    index::{Column, Line},
    term::{
        Config as AlacrittyConfig, Term, TermDamage, TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{Color, Processor},
};
use nexus_domain::{
    BlockId, MouseTracking, StyledLine, StyledRun, TerminalColor, TerminalDimensions,
    TerminalModes, TextStyle, VtEngineKind,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalWakeupReason {
    Output,
    SynchronizedOutput,
    Resize,
    Lifecycle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminalWakeup {
    pub revision: u64,
    pub reason: TerminalWakeupReason,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalDamageRow {
    pub line: usize,
    pub left: usize,
    pub right: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalDamageSnapshot {
    pub full: bool,
    pub rows: Vec<TerminalDamageRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TerminalSurfaceFrame {
    pub revision: u64,
    pub block_id: Option<BlockId>,
    pub lines: Arc<Vec<StyledLine>>,
    /// Authoritative column count used by the terminal emulator for these physical grid rows.
    /// The live renderer must not rewrap the already-wrapped grid using an independently rounded
    /// UI width, otherwise a one-column geometry disagreement creates a phantom extra row.
    pub columns: u16,
    /// Zero-based logical line offset from the block's original terminal anchor to the first
    /// retained row in `lines`. Non-zero means scrollback/max-live retention truncated a prefix.
    pub output_start_line: usize,
    /// Logical line count observed for the block through the last retained non-blank row.
    pub output_total_lines: usize,
    pub modes: TerminalModes,
    /// Hardware cursor position, zero-based and viewport-relative. Alacritty keeps the grid
    /// cursor inside the screen area, so this is always a paintable cell.
    pub cursor: TerminalCursorPosition,
    pub damage: TerminalDamageSnapshot,
    pub truncated_before: bool,
    /// Rows (indices into `lines`) whose materialized content differs from the directly
    /// preceding live frame of this surface, or `None` when no trustworthy incremental
    /// lineage exists (first frame, post-resize, viewport/completion snapshots). Consumers
    /// must validate [`TerminalSurfaceFrame::parent_revision`] and
    /// [`TerminalSurfaceFrame::previous_line_count`] against their cached base before
    /// applying the delta instead of a full equality walk.
    pub changed_rows: Option<std::ops::Range<usize>>,
    /// Revision of the preceding live frame referenced by `changed_rows`.
    pub parent_revision: u64,
    /// Line count of that preceding live frame.
    pub previous_line_count: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalCursorPosition {
    pub row: u16,
    pub column: u16,
}

impl TerminalSurfaceFrame {
    /// A frame with no rows, used before the first daemon wakeup reaches a remote client.
    #[must_use]
    pub fn empty(columns: u16) -> Self {
        Self {
            revision: 0,
            block_id: None,
            lines: Arc::new(Vec::new()),
            columns,
            output_start_line: 0,
            output_total_lines: 0,
            modes: TerminalModes::default(),
            cursor: TerminalCursorPosition::default(),
            damage: TerminalDamageSnapshot {
                full: true,
                rows: Vec::new(),
            },
            truncated_before: false,
            changed_rows: None,
            parent_revision: 0,
            previous_line_count: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct TerminalSize {
    cols: usize,
    rows: usize,
}

impl From<TerminalDimensions> for TerminalSize {
    fn from(value: TerminalDimensions) -> Self {
        Self {
            cols: usize::from(value.cols.max(2)),
            rows: usize::from(value.rows.max(1)),
        }
    }
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

/// Process-wide ceiling on cells reserved by live grids.
///
/// A per-pane byte budget is not enough: six 10 000-line panes at 268 columns are still ~370 MiB
/// of cells. This is the "global cell budget" from the memory report (~12 M cells ≈ 288 MiB at
/// the 24-byte `Cell`). The budget is divided fairly between the live surfaces and rebalanced
/// whenever a surface is created or destroyed; no pane is silently starved because it happened to
/// open third.
const GLOBAL_GRID_CELL_BUDGET: usize = 12_000_000;
static GLOBAL_GRID_CELLS_IN_USE: AtomicUsize = AtomicUsize::new(0);
static GLOBAL_GRID_ACTIVE_SURFACES: AtomicUsize = AtomicUsize::new(0);
static GRID_BUDGET_EPOCH: AtomicUsize = AtomicUsize::new(0);

fn active_grid_surfaces() -> usize {
    GLOBAL_GRID_ACTIVE_SURFACES.load(Ordering::Relaxed).max(1)
}

fn grid_budget_epoch() -> usize {
    GRID_BUDGET_EPOCH.load(Ordering::Relaxed)
}

/// Register a live surface with the process-wide grid budget.
///
/// Both backends call this so the fair share counts every pane, not only the alacritty ones.
#[cfg(feature = "vt-ghostty")]
pub(crate) fn enter_grid_surface() -> usize {
    GLOBAL_GRID_ACTIVE_SURFACES.fetch_add(1, Ordering::AcqRel);
    GRID_BUDGET_EPOCH.fetch_add(1, Ordering::AcqRel);
    grid_budget_epoch()
}

/// Unregister a surface and let every other pane grow on its next rebalance.
#[cfg(feature = "vt-ghostty")]
pub(crate) fn leave_grid_surface() -> usize {
    GLOBAL_GRID_ACTIVE_SURFACES.fetch_sub(1, Ordering::AcqRel);
    GRID_BUDGET_EPOCH.fetch_add(1, Ordering::AcqRel);
    grid_budget_epoch()
}

/// Current budget epoch; unchanged epochs skip a rebalance.
#[cfg(feature = "vt-ghostty")]
pub(crate) fn grid_budget_epoch_now() -> usize {
    grid_budget_epoch()
}

/// Cells a single live surface may currently claim.
#[cfg(feature = "vt-ghostty")]
pub(crate) fn grid_budget_share(limit: usize) -> usize {
    limit.saturating_div(active_grid_surfaces())
}

/// Cell count for a retained-row model, shared by both backends.
#[cfg(feature = "vt-ghostty")]
pub(crate) fn reserved_grid_cells(
    history: usize,
    screen_rows: usize,
    row_capacity: usize,
) -> usize {
    history
        .saturating_add(screen_rows)
        .saturating_mul(row_capacity)
}

#[derive(Clone, Copy, Debug)]
pub struct GridBudget {
    limit: usize,
    global: bool,
}

impl GridBudget {
    #[must_use]
    pub const fn global() -> Self {
        Self {
            limit: GLOBAL_GRID_CELL_BUDGET,
            global: true,
        }
    }

    /// Unbounded budget for tests and embedders that own their own accounting.
    #[must_use]
    pub const fn unlimited() -> Self {
        Self {
            limit: usize::MAX,
            global: false,
        }
    }

    #[must_use]
    pub const fn limit_cells(self) -> usize {
        self.limit
    }

    /// Whether this budget participates in the process-wide fair share.
    #[cfg(feature = "vt-ghostty")]
    #[must_use]
    pub(crate) const fn is_global(self) -> bool {
        self.global
    }

    pub(crate) fn try_reserve(self, cells: usize) -> bool {
        if !self.global {
            return true;
        }
        let mut used = GLOBAL_GRID_CELLS_IN_USE.load(Ordering::Relaxed);
        loop {
            let next = used.saturating_add(cells);
            if next > self.limit {
                return false;
            }
            match GLOBAL_GRID_CELLS_IN_USE.compare_exchange_weak(
                used,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(actual) => used = actual,
            }
        }
    }

    pub(crate) fn release(self, cells: usize) {
        if self.global && cells > 0 {
            GLOBAL_GRID_CELLS_IN_USE.fetch_sub(cells, Ordering::AcqRel);
        }
    }

    #[must_use]
    pub fn used_cells(self) -> usize {
        if self.global {
            GLOBAL_GRID_CELLS_IN_USE.load(Ordering::Relaxed)
        } else {
            0
        }
    }
}

/// Live grid accounting for diagnostics.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalGridStats {
    pub rows: usize,
    pub columns: usize,
    pub history_rows: usize,
    /// Configured line ceiling before the process-wide fair share is applied.
    pub history_limit: usize,
    /// Cells this surface may use under the current fair share.
    pub budget_share_cells: usize,
    /// Modelled `Vec<Cell>` capacity per retained row. It can be twice the column count because
    /// `Vec::reserve` doubles, which is exactly why the old 256-byte-per-line budget was wrong.
    pub row_capacity: usize,
    /// `(history_rows + screen_rows) × row_capacity`.
    pub reserved_cells: usize,
    /// Materialized rows currently cached for the live frame.
    pub row_memo_entries: usize,
}

fn row_bytes(row_capacity: usize) -> usize {
    row_capacity
        .max(1)
        .saturating_mul(nexus_domain::TERMINAL_CELL_BYTES)
        .saturating_add(nexus_domain::TERMINAL_ROW_OVERHEAD_BYTES)
}

/// `Vec<T>` growth for an already allocated row: the new capacity is the larger of twice the old
/// one and the requested length. `alacritty`'s `Row::grow` ends in `resize_with`, which is exactly
/// this reserve.
fn grown_row_capacity(current: usize, columns: usize) -> usize {
    if columns <= current {
        current
    } else {
        columns.max(current.saturating_mul(2))
    }
}

fn reserved_cells(history: usize, screen_rows: usize, row_capacity: usize) -> usize {
    history
        .saturating_add(screen_rows)
        .saturating_mul(row_capacity)
}

/// Retained history that fits both the byte budget and the process-wide cell budget.
///
/// Returns the history and the exact number of cells that were reserved, so release can never
/// subtract cells this surface did not own. The cell budget is claimed here; a failed claim shrinks
/// this pane's history rather than letting the process exceed the global ceiling.
fn budgeted_history(
    line_limit: usize,
    byte_budget: usize,
    row_capacity: usize,
    screen_rows: usize,
    budget: GridBudget,
) -> (usize, usize) {
    let by_bytes = if byte_budget == usize::MAX {
        line_limit
    } else {
        byte_budget.saturating_div(row_bytes(row_capacity).max(1))
    };
    let mut history = line_limit.min(by_bytes);
    if !budget.global {
        return (history, reserved_cells(history, screen_rows, row_capacity));
    }
    // Fair share first: every live surface gets `budget / surface_count` cells, so five panes at
    // 200 columns can each keep the full 10k-line history instead of the first two taking
    // everything and the rest reporting zero. The share covers the screen rows too; only the
    // remainder is available for history.
    let share = budget.limit_cells().saturating_div(active_grid_surfaces());
    let screen_cells = screen_rows.saturating_mul(row_capacity);
    let fair_history = share
        .saturating_sub(screen_cells)
        .saturating_div(row_capacity.max(1));
    history = history.min(fair_history);
    loop {
        let cells = reserved_cells(history, screen_rows, row_capacity);
        if budget.try_reserve(cells) {
            return (history, cells);
        }
        if history == 0 {
            // Even the screen does not fit the ceiling. Reserve nothing and report an empty
            // reservation; the pane still works, it just contributes no claim it cannot back.
            return (0, 0);
        }
        history = history.saturating_sub(1);
    }
}

impl Drop for TerminalSurfaceState {
    fn drop(&mut self) {
        self.budget.release(self.budget_cells);
        if self.budget.global {
            GLOBAL_GRID_ACTIVE_SURFACES.fetch_sub(1, Ordering::AcqRel);
            GRID_BUDGET_EPOCH.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Recompute this surface's fair share after another surface was created or destroyed.
///
/// Only the *delta* is reserved or released: releasing the whole reservation first would let a
/// concurrent surface take the cells and leave this pane at zero, which is the starvation bug.
fn rebalance_grid_budget(state: &mut TerminalSurfaceState) {
    let epoch = grid_budget_epoch();
    if state.budget_epoch_seen == epoch {
        return;
    }
    state.budget_epoch_seen = epoch;
    if !state.budget.global || state.line_limit == 0 {
        return;
    }
    let share = state
        .budget
        .limit_cells()
        .saturating_div(active_grid_surfaces());
    let screen_rows = state.term.screen_lines();
    let screen_cells = screen_rows.saturating_mul(state.row_capacity);
    let fair_history = share
        .saturating_sub(screen_cells)
        .saturating_div(state.row_capacity.max(1))
        .min(state.desired_history);
    let current = state.term.grid().history_size().min(state.line_limit);
    if fair_history > current {
        let delta_cells = fair_history
            .saturating_sub(current)
            .saturating_mul(state.row_capacity);
        if !state.budget.try_reserve(delta_cells) {
            return;
        }
        state.budget_cells = state.budget_cells.saturating_add(delta_cells);
        state.surface_config.scrolling_history = fair_history;
        let config = state.surface_config.clone();
        state.term.set_options(config);
    } else if fair_history < current {
        if state.active_block.is_some() {
            // Never discard rows a running command can still show; the next frame after the block
            // finishes will apply the smaller share. Growth is always safe.
            return;
        }
        let keep_cells = reserved_cells(fair_history, screen_rows, state.row_capacity);
        let release = state.budget_cells.saturating_sub(keep_cells);
        state.budget.release(release);
        state.budget_cells = keep_cells;
        state.surface_config.scrolling_history = fair_history;
        let config = state.surface_config.clone();
        state.term.set_options(config);
    }
}

#[derive(Clone, Copy, Debug)]
struct BlockAnchor {
    absolute_line: i64,
    /// Furthest terminal row reached while the block is live. Rich/TUI redraws commonly erase
    /// the bottom rows and rebuild them a few writes later; shrinking the presentation to the
    /// last currently-nonblank row in that interval makes the block visibly lose rows. Warp keeps
    /// an active grid extent based on the maximum cursor point and truncates unused rows only at
    /// the immutable completion boundary. Keep the same invariant here.
    max_absolute_line: i64,
    /// Earliest terminal row the live block is known to have touched. Damage-driven
    /// renderers may redraw rows above the submit anchor before any newline advances
    /// the cursor (carriage-return progress bars are the common case), so the active
    /// extent grows upward from damage exactly like it grows downward.
    min_absolute_line: i64,
    /// Whether a trusted OSC 133;C boundary (or an explicit reanchor, resize or submit
    /// watchdog correction) has confirmed where the command output really starts.
    /// Between native submit and that first confirmation the PTY echoes the submitted
    /// command on the prompt row directly above the conservative anchor; folding that
    /// echo damage into `min_absolute_line` would leak the prompt row into the block's
    /// frozen extent. While unconfirmed, the extent must never grow above the anchor.
    output_boundary_confirmed: bool,
    /// First primary-grid row the alternate screen covered while this block ran a TUI.
    /// Damage observed while the alt buffer is active is expressed in alt coordinates
    /// (its history size is zero), so folding it into `min/max_absolute_line` corrupts
    /// the anchor; this boundary instead lets completion freeze the block's pre-alt
    /// output from the restored primary grid.
    alt_entry_absolute: Option<i64>,
    /// Row of the next prompt, recorded when the trusted `OSC 133;A` boundary is consumed.
    /// `None` until a fresh prompt arrives; the freeze clamp then falls back to the cell/cursor
    /// heuristic used by classic integrations.
    prompt_absolute_line: Option<i64>,
    geometry_epoch: u64,
}

/// Primary-grid output streamed for a running block before a resize reflowed the grid.
/// Reflow invalidates absolute row coordinates, so without this capture a live command's
/// block would collapse to the cursor row and report its own output as dropped. Warp never
/// hits this because each block owns its content model; the carry-over is this codebase's
/// equivalent: captured once per geometry change and prepended to every later frame of the
/// same block until it is consumed at completion.
#[derive(Clone, Debug)]
struct ReflowCarryover {
    block_id: BlockId,
    lines: Vec<StyledLine>,
    truncated_before: bool,
}

/// Streams rows into the durable output store as they leave the visible primary grid.
///
/// `anchor_absolute` is the first logical line of the block. `next_absolute` is the first row not
/// yet handed to the store; comparing against it makes repeated damage/redraws idempotent. Rows are
/// buffered here (not in the store queue) so a fast `seq` does not put one message per line on the
/// channel.
struct LiveOutputCapture {
    block_id: BlockId,
    anchor_absolute: i64,
    next_absolute: i64,
    columns: u16,
    /// Number of rows already handed to (or buffered for) the store. This counter is independent
    /// of absolute grid ids so a resize/re-anchor cannot restart logical line numbering and make
    /// the writer mistake fresh rows for duplicates.
    next_logical: usize,
    pending_start: usize,
    pending: Vec<StyledLine>,
    store: Arc<nexus_output_store::OutputStore>,
}

const LIVE_CAPTURE_FLUSH_LINES: usize = 256;

impl LiveOutputCapture {
    fn new(
        block_id: BlockId,
        anchor_absolute: i64,
        columns: u16,
        store: Arc<nexus_output_store::OutputStore>,
    ) -> Self {
        Self {
            block_id,
            anchor_absolute,
            next_absolute: anchor_absolute,
            columns,
            next_logical: 0,
            pending_start: 0,
            pending: Vec::new(),
            store,
        }
    }

    fn captured_lines(&self) -> usize {
        self.next_logical
    }

    fn reanchor(&mut self, anchor_absolute: i64, columns: u16) {
        // A trusted OSC 133;C boundary or a resize re-anchors the block. Flush the rows that are
        // already attributed to it, then move the absolute filter window. `next_logical` keeps
        // increasing: the store's line space is the block's output sequence, not grid coordinates.
        if anchor_absolute != self.anchor_absolute {
            self.flush();
            self.pending.clear();
            self.anchor_absolute = anchor_absolute;
            self.next_absolute = anchor_absolute;
            self.pending_start = self.next_logical;
        }
        self.columns = columns;
    }

    fn push_row(&mut self, absolute: i64, line: StyledLine) {
        if absolute < self.anchor_absolute || absolute < self.next_absolute {
            return;
        }
        self.push_line(absolute, line);
    }

    fn push_line(&mut self, absolute: i64, line: StyledLine) {
        if absolute < self.anchor_absolute || absolute < self.next_absolute {
            return;
        }
        if self.pending.is_empty() {
            self.pending_start = self.next_logical;
        }
        self.pending.push(line);
        self.next_logical = self.next_logical.saturating_add(1);
        self.next_absolute = absolute.saturating_add(1);
        if self.pending.len() >= LIVE_CAPTURE_FLUSH_LINES {
            self.flush();
        }
    }

    /// Feed the exact rows the emulator scrolled off this advance, in document order.
    fn push_batch(&mut self, first_absolute: i64, rows: &[Row<Cell>], columns: usize) {
        let mut absolute = first_absolute;
        for row in rows {
            self.push_row(absolute, styled_line_from_row(row, columns));
            absolute = absolute.saturating_add(1);
        }
    }

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let lines = std::mem::take(&mut self.pending);
        self.store
            .append_rows(self.block_id, self.pending_start, self.columns, lines);
    }
}

const TERMINAL_REPLY_EVENT_LIMIT: usize = 64;
const TERMINAL_REPLY_BYTES_LIMIT: usize = 64 * 1024;

/// Upper bound on memoized row materializations. Long sessions keep appending rows to
/// scrollback; past this cap the memo clears and the next frame rebuilds from scratch,
/// which is exactly today's behavior, so correctness never depends on the cap.
///
/// Iteration 143 lowered this from 128k entries: each entry owns a full `StyledLine` (runs,
/// strings and width metadata), so the old cap allowed ~50–65 MiB per pane of materialized rows
/// that only the next live frame could ever read. 8k covers the tallest realistic viewport plus
/// its damage window; the memo is also cleared when a block is frozen.
const TERMINAL_ROW_MEMO_ENTRY_LIMIT: usize = 8 * 1024;

/// Above this captured-row count the post-reflow relocation scan stops being negligible
/// during interactive drags; those carries keep the exact frozen shapes.
const RELOCATION_ROW_LIMIT: usize = 512;
/// Narrowing can grow the physical extent past the captured row count; allow this much
/// slack before giving up on relocation instead of mislocating.
const RELOCATION_ROW_SLACK: usize = 32;

/// Memoized materialization of primary-screen rows keyed by absolute line index
/// (scrollback height + grid row), which stays stable as lines scroll into history.
/// This is what makes repeated live frames cheap: an animation tick rewrites a handful of
/// damaged rows while the unchanged tail is cloned from the memo instead of re-walking
/// every grid cell. Validity is deliberately conservative:
/// - a geometry change (resize/reflow) resets everything (absolute ids are reflowed),
/// - entering or leaving the alternate screen resets everything (alt scrolling does not
///   advance history, so alt rows have no stable absolute identity),
/// - full damage clears everything,
/// - partial damage drops exactly those absolute rows so the next build rematerializes them.
struct RowMaterializationMemo {
    geometry_epoch: u64,
    alt_screen: bool,
    entries: HashMap<i64, Arc<StyledLine>>,
}

impl RowMaterializationMemo {
    fn new(geometry_epoch: u64, alt_screen: bool) -> Self {
        Self {
            geometry_epoch,
            alt_screen,
            entries: HashMap::new(),
        }
    }

    /// Drop every entry whose validity context (geometry generation or screen buffer)
    /// no longer matches the live terminal state.
    fn sync_context(&mut self, geometry_epoch: u64, alt_screen: bool) {
        if self.geometry_epoch != geometry_epoch || self.alt_screen != alt_screen {
            *self = Self::new(geometry_epoch, alt_screen);
        }
    }

    fn mark_damage(&mut self, full: bool, damaged_absolute: impl IntoIterator<Item = i64>) {
        if full {
            self.entries.clear();
            return;
        }
        for absolute in damaged_absolute {
            self.entries.remove(&absolute);
        }
        if self.entries.len() > TERMINAL_ROW_MEMO_ENTRY_LIMIT {
            // Rebuild instead of `clear()`: clearing keeps the bucket array at its high-water
            // size, which is the same retention the materialized entries had.
            self.entries = HashMap::new();
        }
    }
}

/// Lineage metadata of the most recent live incremental frame, used by the next build to
/// publish `TerminalSurfaceFrame::changed_rows` that a renderer can trust.
#[derive(Clone, Copy)]
struct LastIncrementalFrame {
    block_id: Option<BlockId>,
    geometry_epoch: u64,
    revision: u64,
    prefix_len: usize,
    line_count: usize,
    alt_screen: bool,
}

#[derive(Clone, Debug, Default)]
struct SurfaceEvents {
    replies: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl SurfaceEvents {
    fn take_replies(&self) -> Vec<Vec<u8>> {
        self.replies.lock().drain(..).collect()
    }
}

impl EventListener for SurfaceEvents {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                let bytes = text.into_bytes();
                let mut replies = self.replies.lock();
                let queued_bytes = replies.iter().map(Vec::len).sum::<usize>();
                if replies.len() < TERMINAL_REPLY_EVENT_LIMIT
                    && queued_bytes.saturating_add(bytes.len()) <= TERMINAL_REPLY_BYTES_LIMIT
                {
                    replies.push_back(bytes);
                } else {
                    tracing::warn!(
                        queued_events = replies.len(),
                        queued_bytes,
                        "dropping terminal-generated PTY reply because the bounded reply buffer is full"
                    );
                }
            }
            Event::Exit | Event::ChildExit(_) => {
                tracing::debug!(
                    ?event,
                    "authoritative terminal model observed lifecycle event"
                );
            }
            _ => {}
        }
    }
}

struct TerminalSurfaceState {
    term: Term<SurfaceEvents>,
    parser: Processor,
    /// The exact `alacritty` config the term was built with. `set_options` is how the retained
    /// history is reduced before a widening resize, so the modified config has to stay in sync.
    surface_config: AlacrittyConfig,
    /// Configured line ceiling (before the byte budget is applied).
    line_limit: usize,
    /// Per-pane byte budget for grid cells; `usize::MAX` for unbudgeted constructors.
    byte_budget: usize,
    /// Modelled `Vec<Cell>` capacity per row, reconstructed from every resize.
    row_capacity: usize,
    budget: GridBudget,
    budget_cells: usize,
    /// Configured history before the global fair share is applied.
    desired_history: usize,
    budget_epoch_seen: usize,
    revision: u64,
    geometry_epoch: u64,
    /// Monotone count of rows that have ever scrolled off the top of the visible grid.
    ///
    /// Every absolute row id in this module is `scroll_total + grid_row`. `history_size()` cannot
    /// serve that role: it stops growing once the scrollback is full, while the grid keeps
    /// rotating, so ids derived from it silently start pointing at different content. A block
    /// anchored before saturation then reports a range that no longer contains its output — the
    /// "one line that keeps changing" collapse. With this counter the ids stay stable for the
    /// lifetime of the pane, which is what Warp's per-block line ids give for free.
    scroll_total: i64,
    active_block: Option<BlockId>,
    anchors: HashMap<BlockId, BlockAnchor>,
    /// Rows already handed to the durable output store for the active block.
    capture: Option<LiveOutputCapture>,
    reflow_carryover: Option<ReflowCarryover>,
    row_memo: RowMaterializationMemo,
    last_incremental_frame: Option<LastIncrementalFrame>,
    /// Windows `ConPTY` may deliver `OSC 133;C` before the echoed command rows. There the
    /// submit-time floor keeps the prompt/echo out of the block. Unix shells emit the marker
    /// after the line editor is finished, so the cursor at `C` is the authoritative output row
    /// even when a transient prompt redraw moved it above the submit anchor.
    boundary_clamps_to_submit_floor: bool,
}

#[derive(Clone)]
pub struct AlacrittySurface {
    inner: Arc<Mutex<TerminalSurfaceState>>,
    pty_writer: Option<flume::Sender<Vec<u8>>>,
    events: SurfaceEvents,
}

/// Leave the alternate screen when the program that owned it is gone.
///
/// A TUI that is force-killed never emits `\x1b[?1049l`, so the emulator keeps the alt buffer
/// forever: its grid has no scrollback at all, every later command scrolls a screen whose
/// `history_size()` stays at zero, and the block window degrades to the single row under the
/// cursor. A new command can only be submitted after the previous program exited, so at that
/// point the alt buffer is provably dead weight — this is the same "force-leave the alternate
/// screen" contract Warp applies at block completion.
fn leave_dead_alternate_screen(state: &mut TerminalSurfaceState) -> bool {
    if !state.term.mode().contains(TermMode::ALT_SCREEN) {
        return false;
    }
    // `swap_alt` on an active alt buffer restores the primary grid and clears `ALT_SCREEN`.
    state.term.swap_alt();
    state.term.reset_damage();
    tracing::debug!("left a stale alternate screen before starting the next block");
    true
}

fn anchor_block_at_cursor_locked(
    state: &mut TerminalSurfaceState,
    block_id: BlockId,
    clamp_to_submit_floor: bool,
) {
    let cursor_line = i64::from(state.term.grid().cursor.point.line.0);
    let cursor_absolute = state.scroll_total.saturating_add(cursor_line);
    // The trusted C boundary is the output start. ConPTY can deliver the marker before the
    // echoed command row, so the cursor is still on the prompt when C arrives; accepting that
    // row would freeze the prompt and command echo into the block. Only that backend keeps the
    // conservative `begin_block` row as a floor. On Unix a transient prompt redraw can move the
    // cursor above the submit anchor before C, and the marker is still the exact output row.
    let anchor_absolute = state
        .anchors
        .get(&block_id)
        .map_or(cursor_absolute, |anchor| {
            if clamp_to_submit_floor {
                cursor_absolute.max(anchor.absolute_line)
            } else {
                cursor_absolute
            }
        });
    state.active_block = Some(block_id);
    let geometry_epoch = state.geometry_epoch;
    state.anchors.insert(
        block_id,
        BlockAnchor {
            absolute_line: anchor_absolute,
            max_absolute_line: anchor_absolute,
            min_absolute_line: anchor_absolute,
            output_boundary_confirmed: true,
            alt_entry_absolute: None,
            prompt_absolute_line: None,
            geometry_epoch,
        },
    );
    let columns = u16::try_from(state.term.columns()).unwrap_or(u16::MAX);
    if let Some(capture) = state
        .capture
        .as_mut()
        .filter(|capture| capture.block_id == block_id)
    {
        capture.reanchor(anchor_absolute, columns);
    }
}

/// Feed one PTY chunk to the authoritative emulator.
///
/// The emulator itself reports the exact rows that left the top of the primary screen (see the
/// `alacritty_terminal` line-scroll patch). That makes capture independent of how a program draws:
/// line feeds, carriage-return redraws, `CSI S`, scroll regions and a saturated scrollback ring all
/// produce one ordered batch, so a row can never be stored twice or skipped.
///
/// The previous implementation split the chunk at every `\n` and inferred scrolls from
/// `history_size()` and cursor movement. That guess was wrong for cursor-addressed renderers such
/// as `brew upgrade` and `rich.Live`: a redraw carries many line feeds but zero scrolls, which
/// inflated the counter and duplicated rows in the running block.
fn advance_observing_scroll(
    term: &mut Term<SurfaceEvents>,
    parser: &mut Processor,
    bytes: &[u8],
    capture: Option<&mut LiveOutputCapture>,
    scroll_base: i64,
) -> i64 {
    // Only clone rows when a durable consumer is attached; the count is always maintained so the
    // monotone absolute line space stays exact even when the store is unavailable.
    term.set_scroll_capture(capture.is_some());
    parser.advance(term, bytes);
    let (scrolled, rows) = term.take_scrolled_rows();
    if let Some(capture) = capture {
        let dropped = scrolled.saturating_sub(rows.len());
        let first_absolute = scroll_base.saturating_add(i64::try_from(dropped).unwrap_or(i64::MAX));
        let columns = usize::from(capture.columns);
        capture.push_batch(first_absolute, &rows, columns);
    }
    i64::try_from(scrolled).unwrap_or(i64::MAX)
}

impl std::fmt::Debug for AlacrittySurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.inner.lock();
        f.debug_struct("AlacrittySurface")
            .field("revision", &state.revision)
            .field("active_block", &state.active_block)
            .finish_non_exhaustive()
    }
}

impl AlacrittySurface {
    #[must_use]
    pub fn new(dimensions: TerminalDimensions, scrollback_lines: usize) -> Self {
        Self::new_inner(
            dimensions,
            scrollback_lines,
            usize::MAX,
            GridBudget::unlimited(),
            None,
        )
    }

    #[must_use]
    pub fn new_with_writer(
        dimensions: TerminalDimensions,
        scrollback_lines: usize,
        pty_writer: flume::Sender<Vec<u8>>,
    ) -> Self {
        Self::new_inner(
            dimensions,
            scrollback_lines,
            usize::MAX,
            GridBudget::unlimited(),
            Some(pty_writer),
        )
    }

    /// Budgeted constructor used by real sessions.
    ///
    /// `line_limit` is the configured line ceiling and `byte_budget` the scrollback MiB budget.
    /// The surface owns the arithmetic from here: it models the per-row `Vec<Cell>` capacity and
    /// reserves cells from the process-wide [`GridBudget`], so both limits are enforced at
    /// creation and again before every resize.
    #[must_use]
    pub fn new_budgeted_with_writer(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        budget: GridBudget,
        pty_writer: flume::Sender<Vec<u8>>,
    ) -> Self {
        Self::new_inner(
            dimensions,
            line_limit,
            byte_budget,
            budget,
            Some(pty_writer),
        )
    }

    fn new_inner(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        budget: GridBudget,
        pty_writer: Option<flume::Sender<Vec<u8>>>,
    ) -> Self {
        let size = TerminalSize::from(dimensions);
        let row_capacity = size.columns();
        if budget.global {
            GLOBAL_GRID_ACTIVE_SURFACES.fetch_add(1, Ordering::AcqRel);
            GRID_BUDGET_EPOCH.fetch_add(1, Ordering::AcqRel);
        }
        let desired_history = {
            let by_bytes = if byte_budget == usize::MAX {
                line_limit
            } else {
                byte_budget.saturating_div(row_bytes(row_capacity).max(1))
            };
            line_limit.min(by_bytes)
        };
        let (history, budget_cells) =
            budgeted_history(line_limit, byte_budget, row_capacity, size.rows, budget);
        let config = AlacrittyConfig {
            scrolling_history: history,
            ..AlacrittyConfig::default()
        };
        let events = SurfaceEvents::default();
        let mut term = Term::new(config.clone(), &size, events.clone());
        // A freshly built grid reports Full damage once for state nobody observed. Reset it
        // here so the first live chunk yields Partial rows for the active-extent tracker.
        term.reset_damage();
        Self {
            inner: Arc::new(Mutex::new(TerminalSurfaceState {
                term,
                parser: Processor::new(),
                surface_config: config,
                line_limit,
                byte_budget,
                row_capacity,
                budget,
                budget_cells,
                desired_history,
                budget_epoch_seen: grid_budget_epoch(),
                revision: 1,
                geometry_epoch: 1,
                scroll_total: 0,
                active_block: None,
                anchors: HashMap::new(),
                capture: None,
                reflow_carryover: None,
                row_memo: RowMaterializationMemo::new(1, false),
                last_incremental_frame: None,
                boundary_clamps_to_submit_floor: false,
            })),
            pty_writer,
            events,
        }
    }

    /// Apply one already-released presentation unit to the single terminal emulator.
    /// The returned revision is advisory: callers observe updates through wakeups, so
    /// ignoring it is the norm rather than a bug.
    #[allow(clippy::must_use_candidate)]
    pub fn advance(&self, bytes: &[u8]) -> u64 {
        let revision = {
            let mut state = self.inner.lock();
            rebalance_grid_budget(&mut state);
            let mut capture = state.capture.take();
            let scroll_base = state.scroll_total;
            let TerminalSurfaceState { term, parser, .. } = &mut *state;
            let alt_screen_before = term.mode().contains(TermMode::ALT_SCREEN);
            let cursor_line_before = i64::from(term.grid().cursor.point.line.0);
            let observed_scroll =
                advance_observing_scroll(term, parser, bytes, capture.as_mut(), scroll_base);
            let alt_screen_after = state.term.mode().contains(TermMode::ALT_SCREEN);
            let cursor_row = i64::from(state.term.grid().cursor.point.line.0);
            // Advance the monotone row-id space. The emulator's scroll batch is exact: it counts
            // every row that left the top of the primary screen, including a scroll region, a
            // saturated ring and a `CSI S` that produced no line feed. Alternate-buffer scrolling
            // is excluded by the patch itself, so a TUI never shifts primary ids.
            let scrolled = observed_scroll;
            state.scroll_total = state.scroll_total.saturating_add(scrolled);
            let scroll_total = state.scroll_total;
            let cursor_absolute = scroll_total.saturating_add(cursor_row);
            // Rich and other cursor-addressed renderers may finish a PTY chunk by moving the
            // cursor back to the top of the region. Use the terminal's parser-owned damage rows
            // as well as the final cursor so the live extent records rows touched anywhere in the
            // chunk without rescanning the whole grid or inventing a second terminal parser.
            let mut damaged_min_absolute: Option<i64> = None;
            let mut damaged_max_absolute: Option<i64> = None;
            let (damage_full, damaged_rows_absolute) = {
                let mut absolutes = Vec::new();
                let full = match state.term.damage() {
                    TermDamage::Full => true,
                    TermDamage::Partial(rows) => {
                        for bounds in rows {
                            let absolute = scroll_total
                                .saturating_add(i64::try_from(bounds.line).unwrap_or(i64::MAX));
                            absolutes.push(absolute);
                            damaged_min_absolute = Some(match damaged_min_absolute {
                                Some(current) => current.min(absolute),
                                None => absolute,
                            });
                            damaged_max_absolute = Some(match damaged_max_absolute {
                                Some(current) => current.max(absolute),
                                None => absolute,
                            });
                        }
                        false
                    }
                };
                (full, absolutes)
            };
            // Row-memo invalidation happens exactly where mutations happen: parser chunks here,
            // reflow in `resize`. A context flip (geometry epoch or screen buffer) already wiped
            // every entry, and damage recorded in the same chunk as the flip is expressed in the
            // NEW context while the wipe covers it wholesale, so folding is skipped there.
            let alt_screen_flipped = state.row_memo.alt_screen != alt_screen_after;
            let current_geometry_epoch = state.geometry_epoch;
            let geometry_epoch_changed = state.row_memo.geometry_epoch != current_geometry_epoch;
            state
                .row_memo
                .sync_context(current_geometry_epoch, alt_screen_after);
            if !alt_screen_flipped && !geometry_epoch_changed {
                state
                    .row_memo
                    .mark_damage(damage_full, damaged_rows_absolute.iter().copied());
            }
            let reached_absolute = if scrolled > 0 || damage_full {
                // Every visible row is dirty after a scroll or a full redraw. Folding that batch
                // into the extent would make the block own the blank rows below the cursor and
                // the rows that had already scrolled above it; the cursor covers everything this
                // write produced.
                cursor_absolute
            } else {
                damaged_max_absolute.map_or(cursor_absolute, |damaged| damaged.max(cursor_absolute))
            };
            let reached_min_absolute = damaged_min_absolute
                .map_or(cursor_absolute, |damaged| damaged.min(cursor_absolute));
            if let Some(block_id) = state.active_block
                && let Some(anchor) = state.anchors.get_mut(&block_id)
            {
                if !alt_screen_before && alt_screen_after && anchor.alt_entry_absolute.is_none() {
                    // The alternate screen replaced the primary display starting at the row
                    // the cursor occupied before the swap. Record that boundary in primary
                    // coordinates (read pre-advance) so completion can still attribute the
                    // block's pre-alt output after the buffer is restored.
                    anchor.alt_entry_absolute = Some(
                        scroll_total
                            .saturating_sub(scrolled)
                            .saturating_add(cursor_line_before),
                    );
                }
                // While the alt buffer is active, damage and cursor rows are expressed in
                // alt-grid coordinates (its history size is zero). Folding them into the
                // primary-coordinate anchor is what used to corrupt finished alt-screen
                // blocks into "N older lines dropped" with nothing materialized.
                if !alt_screen_after {
                    anchor.max_absolute_line = anchor.max_absolute_line.max(reached_absolute);
                    // Before the first trusted OSC 133;C boundary the only rows above the
                    // conservative anchor are the prompt and the PTY's echo of the submitted
                    // command; they never belong to the block's output. Keep the extent from
                    // growing upward past the anchor until the boundary confirms real output.
                    let reached_min_output = if anchor.output_boundary_confirmed {
                        reached_min_absolute
                    } else {
                        anchor.absolute_line
                    };
                    // A screen scroll or a full damage report marks every viewport row dirty. Rows
                    // that merely moved up (or are blank below the cursor) are not output of this
                    // block, and folding them into the extent makes a running command absorb every
                    // earlier command still on screen. Partial, in-place damage may still grow
                    // upward.
                    if !damage_full && scrolled == 0 {
                        anchor.min_absolute_line = anchor
                            .min_absolute_line
                            .min(reached_min_output)
                            .min(anchor.absolute_line);
                    }
                }
            }
            state.capture = capture;
            state.revision = state.revision.wrapping_add(1).max(1);
            state.revision
        };

        // DSR/DA and other terminal-generated replies are produced by the authoritative emulator.
        // Drain them only after releasing the model lock so a slow PTY writer cannot stall paint
        // snapshots or recursively deadlock terminal parsing. The event-side queue itself is
        // bounded to keep hostile output from creating an unbounded reply backlog.
        let replies = self.events.take_replies();
        if let Some(writer) = &self.pty_writer {
            for reply in replies {
                if writer.send(reply).is_err() {
                    break;
                }
            }
        }

        revision
    }

    /// Start a new block at the cursor.
    ///
    /// Returns `true` when a dead alternate screen had to be left first, so the caller can tell
    /// the semantic projection the same thing (see [`leave_dead_alternate_screen`]).
    #[must_use]
    pub fn begin_block(&self, block_id: BlockId) -> bool {
        let mut state = self.inner.lock();
        let left_alternate_screen = leave_dead_alternate_screen(&mut state);
        let cursor_line = i64::from(state.term.grid().cursor.point.line.0);
        // Native submit happens while the prompt/command echo still owns the current row. Until a
        // trusted OSC 133;C boundary arrives, the conservative output anchor is the next row.
        let anchor_line = state
            .scroll_total
            .saturating_add(cursor_line)
            .saturating_add(1);
        let anchor = BlockAnchor {
            absolute_line: anchor_line,
            max_absolute_line: anchor_line,
            min_absolute_line: anchor_line,
            output_boundary_confirmed: false,
            alt_entry_absolute: None,
            prompt_absolute_line: None,
            geometry_epoch: state.geometry_epoch,
        };
        state.active_block = Some(block_id);
        state.anchors.insert(block_id, anchor);
        if let Some(mut previous) = state.capture.take() {
            previous.flush();
        }
        let columns = u16::try_from(state.term.columns()).unwrap_or(u16::MAX);
        state.capture = nexus_output_store::global()
            .filter(|store| store.is_enabled())
            .map(|store| LiveOutputCapture::new(block_id, anchor_line, columns, Arc::clone(store)));
        // A new lifecycle never inherits another command's reflow carry-over.
        state.reflow_carryover = None;
        // Anchor points are lifecycle boundaries: damage observed before them belongs to the
        // prompt/echo phase, not to this block's output extent. Drop it so the next advance
        // tracks only rows written under the new anchor.
        state.term.reset_damage();
        left_alternate_screen
    }

    /// Move an already-active block to the exact trusted command-output boundary. OSC 133;C is
    /// emitted by the shell at the row where command output starts, so unlike pre-submit anchoring
    /// this must not skip one additional row.
    pub fn reanchor_block_at_cursor(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        let clamp_to_submit_floor = state.boundary_clamps_to_submit_floor;
        anchor_block_at_cursor_locked(&mut state, block_id, clamp_to_submit_floor);
        // Same lifecycle-boundary rule as `begin_block`: pre-reanchor damage (the echoed
        // command line above the trusted output boundary) must not extend this block upward.
        state.term.reset_damage();
    }

    /// Declare whether trusted `C` markers can arrive before the echoed command rows.
    ///
    /// Only `ConPTY` does that today; every Unix shell emits `C` after the line editor has
    /// finalized the prompt, so the cursor at the marker is the exact output row.
    pub fn set_boundary_clamps_to_submit_floor(&self, value: bool) {
        self.inner.lock().boundary_clamps_to_submit_floor = value;
    }

    /// Whether this surface keeps the `ConPTY` submit floor (Windows local shells).
    #[must_use]
    pub fn boundary_clamps_to_submit_floor(&self) -> bool {
        self.inner.lock().boundary_clamps_to_submit_floor
    }

    /// Confirm the active block's output boundary at the current cursor exactly once.
    /// The terminal-model worker calls this while consuming the trusted private C marker,
    /// before any later bytes from the same PTY batch can move the cursor past short output.
    #[must_use]
    pub fn confirm_active_block_output_boundary_at_cursor(&self) -> bool {
        let mut state = self.inner.lock();
        let Some(block_id) = state.active_block else {
            return false;
        };
        if state
            .anchors
            .get(&block_id)
            .is_some_and(|anchor| anchor.output_boundary_confirmed)
        {
            return false;
        }
        let clamp_to_submit_floor = state.boundary_clamps_to_submit_floor;
        anchor_block_at_cursor_locked(&mut state, block_id, clamp_to_submit_floor);
        state.term.reset_damage();
        true
    }

    /// Record the row of the next prompt at a trusted `OSC 133;A` boundary.
    ///
    /// The byte scanner calls this after consuming the marker, before the PS1 text is parsed.
    /// The row is the hard upper bound for the block's frozen output: the prompt row itself is
    /// chrome, never output, even when the completing batch delivered output, `D`, `A` and the
    /// next PS1 in one coalesced read.
    pub fn note_prompt_row_at_cursor(&self) {
        let mut state = self.inner.lock();
        let Some(block_id) = state.active_block else {
            return;
        };
        let cursor_line = i64::from(state.term.grid().cursor.point.line.0);
        let prompt_absolute = state.scroll_total.saturating_add(cursor_line);
        if let Some(anchor) = state.anchors.get_mut(&block_id) {
            anchor.prompt_absolute_line = Some(prompt_absolute);
        }
    }

    /// Rows the live capture has already handed to the durable store for this block, plus the
    /// column width used for those rows. Flushes the pending buffer first.
    #[must_use]
    pub fn capture_progress(&self, block_id: BlockId) -> Option<(usize, u16)> {
        let mut state = self.inner.lock();
        let capture = state
            .capture
            .as_mut()
            .filter(|capture| capture.block_id == block_id)?;
        capture.flush();
        Some((capture.captured_lines(), capture.columns))
    }

    pub fn finish_block(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        if let Some(mut capture) = state.capture.take() {
            if capture.block_id == block_id {
                capture.flush();
            } else {
                state.capture = Some(capture);
            }
        }
        if state.active_block == Some(block_id) {
            state.active_block = None;
        }
        state.anchors.remove(&block_id);
        if state
            .reflow_carryover
            .as_ref()
            .is_some_and(|carry| carry.block_id == block_id)
        {
            state.reflow_carryover = None;
        }
        // The block's output is frozen in the projection now. Memoized rows existed only to make
        // live frames cheap; keeping up to 8k materialized lines per pane after completion is the
        // "row memo" retention the report calls out.
        state.row_memo.entries.clear();
        state.last_incremental_frame = None;
    }

    /// The returned revision is advisory, like [`AlacrittySurface::advance`].
    ///
    /// A resize must never collapse a running command's block: Warp keeps block content in a
    /// per-block model, so reflowing the shared grid cannot lose it. The equivalent guarantee
    /// here is captured in two steps — the still-resolvable output range is frozen into the
    /// block's carry-over before the reflow, and afterwards the block is re-anchored at its
    /// cursor so newly streamed rows resolve under the new geometry instead of reporting loss.
    #[allow(clippy::must_use_candidate)]
    pub fn resize(&self, dimensions: TerminalDimensions, max_live_lines: usize) -> u64 {
        let mut state = self.inner.lock();
        let size = TerminalSize::from(dimensions);
        if state.term.columns() == size.columns()
            && state.term.screen_lines() == size.screen_lines()
        {
            return state.revision;
        }
        // Capture the running block's still-resolvable output *before* the retention budget may
        // shrink the scrollback: losing those rows here would silently truncate a live command.
        let planned_carryover = plan_reflow_carryover(&mut state, max_live_lines);
        // The resize ratchet fix (report §10.1.1, variant B): `Row::grow` ends in
        // `Vec::resize_with`, so growing 200 → 268 columns doubles each row's capacity to 400.
        // Model that capacity and cut the retained history *before* applying the new width, so the
        // step happens against the byte budget instead of on top of it. A 100k-line pane can no
        // longer gain half a gigabyte from one column of drag.
        let new_capacity = grown_row_capacity(state.row_capacity, size.columns());
        state.budget.release(state.budget_cells);
        let (new_history, budget_cells) = budgeted_history(
            state.line_limit,
            state.byte_budget,
            new_capacity,
            size.rows,
            state.budget,
        );
        state.budget_cells = budget_cells;
        state.row_capacity = new_capacity;
        if state.surface_config.scrolling_history != new_history {
            state.surface_config.scrolling_history = new_history;
            let config = state.surface_config.clone();
            // Also updates the inactive grid while an alternate-screen program owns the display,
            // which is the hidden primary history that used to double during a resize.
            state.term.set_options(config);
        }
        state.term.resize(size);
        // Reflow marks the whole grid damaged; no observer saw that state, so reset it to
        // keep the next chunk's Partial rows meaningful for the active-extent tracker.
        // `Term::resize` also resets the damage tracker's cursor baseline to row 0, so
        // re-sync it here: without that the next `damage()` publishes a phantom hit on row
        // 0, which drags the block anchor above its carry-over seam and duplicates rows in
        // every post-resize frame.
        sync_damage_tracker_baseline(&mut state.term);
        // The reflowed grid is authoritative for everything still adjacent to the cursor:
        // relocate the captured rows there so widening takes effect for already-streamed
        // content too (a real terminal unwraps history), falling back to the frozen shapes
        // only when the sequence cannot be found unambiguously.
        let carryover = materialize_reflow_carryover(&mut state, planned_carryover);
        merge_reflow_carryover(&mut state, carryover, max_live_lines);
        state.geometry_epoch = state.geometry_epoch.wrapping_add(1).max(1);
        if let Some(block_id) = state.active_block
            && !state.term.mode().contains(TermMode::ALT_SCREEN)
        {
            let clamp_to_submit_floor = state.boundary_clamps_to_submit_floor;
            anchor_block_at_cursor_locked(&mut state, block_id, clamp_to_submit_floor);
            state.term.reset_damage();
        }
        state.revision = state.revision.wrapping_add(1).max(1);
        state.revision
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.inner.lock().revision
    }

    #[must_use]
    pub fn active_block(&self) -> Option<BlockId> {
        self.inner.lock().active_block
    }

    #[must_use]
    pub fn dimensions(&self) -> TerminalDimensions {
        let state = self.inner.lock();
        TerminalDimensions {
            cols: u16::try_from(state.term.columns()).unwrap_or(u16::MAX),
            rows: u16::try_from(state.term.screen_lines()).unwrap_or(u16::MAX),
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    /// Live grid accounting for the diagnostics snapshot.
    #[must_use]
    pub fn grid_stats(&self) -> TerminalGridStats {
        let state = self.inner.lock();
        TerminalGridStats {
            rows: state.term.screen_lines(),
            columns: state.term.columns(),
            history_rows: state.term.grid().history_size(),
            history_limit: state.desired_history,
            budget_share_cells: state
                .budget
                .limit_cells()
                .saturating_div(active_grid_surfaces()),
            row_capacity: state.row_capacity,
            reserved_cells: reserved_cells(
                state.term.grid().history_size(),
                state.term.screen_lines(),
                state.row_capacity,
            ),
            row_memo_entries: state.row_memo.entries.len(),
        }
    }

    /// Release cached row materializations without touching grid content.
    ///
    /// Called on memory-pressure warnings and after a block is frozen; the next frame simply
    /// re-materializes the visible rows.
    pub fn clear_row_memo(&self) {
        let mut state = self.inner.lock();
        state.row_memo.entries.clear();
        state.last_incremental_frame = None;
    }

    /// Reduce retained history to `keep_lines` (never below zero) and re-account the budget.
    ///
    /// Used by the memory-pressure reaction for panes that are not visible. The scrollbar reads
    /// only the screen (`frame_for_viewport`), so this cannot blank the transcript: completed
    /// output lives in the block projection.
    #[must_use]
    pub fn trim_history(&self, keep_lines: usize) -> usize {
        let mut state = self.inner.lock();
        let history = state
            .term
            .grid()
            .history_size()
            .min(keep_lines)
            .min(state.line_limit);
        if state.surface_config.scrolling_history == history {
            return history;
        }
        state.surface_config.scrolling_history = history;
        let config = state.surface_config.clone();
        state.term.set_options(config);
        state.budget.release(state.budget_cells);
        let cells = reserved_cells(history, state.term.screen_lines(), state.row_capacity);
        state.budget_cells = if !state.budget.global || state.budget.try_reserve(cells) {
            cells
        } else {
            0
        };
        history
    }

    /// Snapshot only the currently relevant visual tail. Completed history is frozen once from
    /// this authoritative terminal range at lifecycle completion; it is not copied every frame.
    #[must_use]
    pub fn frame_for_active_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        self.frame_for_block(max_live_lines, false)
    }

    /// Materialize the authoritative block at its immutable lifecycle boundary. Active output
    /// deliberately retains its maximum reached row so erase/redraw phases cannot collapse the
    /// block. Completion is the one safe point to trim trailing blank rows, matching Warp's
    /// active-grid/finished-grid split.
    ///
    /// Finished blocks keep only primary-screen content, exactly like Warp: on command
    /// completion it force-leaves the alternate screen and never copies the TUI buffer into
    /// the transcript, so a quit vim or htop leaves just the command's pre-TUI output in the
    /// block instead of a frozen program interface. A program that dies while still owning
    /// the alternate screen leaves that primary grid unreachable; the block then freezes only
    /// what the reflow carry-over preserved from its primary phase and reports the rest as
    /// bounded rather than inventing ownership of alt-screen pixels.
    #[must_use]
    pub fn frame_for_completed_block(
        &self,
        max_live_lines: usize,
        prompt_cells: Option<usize>,
        prompt_under_cursor: bool,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let alt_screen_active = state.term.mode().contains(TermMode::ALT_SCREEN);
        let anchor = state
            .active_block
            .and_then(|block_id| state.anchors.get(&block_id).copied());
        let ran_tui = anchor.is_some_and(|anchor| anchor.alt_entry_absolute.is_some());
        if !alt_screen_active && !ran_tui {
            return frame_for_block_locked(
                &mut state,
                max_live_lines,
                true,
                prompt_cells,
                prompt_under_cursor,
            );
        }

        let (mut lines, mut truncated_before) = match state.reflow_carryover.take() {
            Some(carry) if Some(carry.block_id) == state.active_block => {
                (carry.lines, carry.truncated_before)
            }
            _ => (Vec::new(), false),
        };
        let mut output_start_line = 0usize;

        if alt_screen_active {
            // Crash path: the primary grid is unreachable behind the active alt buffer, so
            // the carried prefix is everything attributable to this block. The TUI surface
            // itself is deliberately not transcript content (Warp force-leaves the screen at
            // completion), which still counts as bounded output.
            truncated_before = true;
        } else if let Some(anchor) = anchor
            && let Some(entry_absolute) = anchor.alt_entry_absolute
            // A mismatched epoch means the reflow happened while the TUI owned the display;
            // the pre-alt range cannot be re-resolved. The carried prefix stays authoritative
            // and no synthetic truncation count is invented for the unreachable range.
            && anchor.geometry_epoch == state.geometry_epoch
        {
            let (start_relative, anchor_truncated) = resolve_anchor_line(&state, anchor);
            let scroll_total = state.scroll_total;
            let end_relative = entry_absolute
                .saturating_sub(scroll_total)
                .saturating_sub(1);
            let pre_budget = max_live_lines.max(1).saturating_sub(lines.len());
            let has_prefix = !lines.is_empty();
            if end_relative >= i64::from(start_relative) && pre_budget > 0 {
                let (pre_lines, first_grid_line) = snapshot_rows(
                    &state.term,
                    start_relative,
                    i32::try_from(end_relative).unwrap_or(i32::MAX),
                    pre_budget,
                    true,
                );
                let first_absolute = scroll_total.saturating_add(i64::from(first_grid_line));
                let front_loss =
                    usize::try_from(first_absolute.saturating_sub(anchor.absolute_line).max(0))
                        .unwrap_or(usize::MAX);
                // With a carry-over prefix every line in front of the resolvable range
                // already materialized; only an unprefixed freeze reports a front gap.
                if !has_prefix {
                    output_start_line = front_loss;
                }
                truncated_before |= anchor_truncated || (!has_prefix && front_loss > 0);
                lines.extend(pre_lines);
            } else if end_relative >= i64::from(start_relative) {
                truncated_before = true;
            }
        }

        let output_total_lines = output_start_line.saturating_add(lines.len());
        let modes = terminal_modes(*state.term.mode());
        let cursor = terminal_cursor_position(&state.term);
        let damage = take_damage(&mut state.term);
        TerminalSurfaceFrame {
            revision: state.revision,
            block_id: state.active_block,
            lines: Arc::new(lines),
            columns: u16::try_from(state.term.columns()).unwrap_or(u16::MAX),
            output_start_line,
            output_total_lines,
            modes,
            cursor,
            damage,
            truncated_before,
            // Completion freezes once from authoritative state; there is no delta lineage.
            changed_rows: None,
            parent_revision: 0,
            previous_line_count: 0,
        }
    }

    fn frame_for_block(
        &self,
        max_live_lines: usize,
        trim_trailing_blank_rows: bool,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        rebalance_grid_budget(&mut state);
        frame_for_block_locked(
            &mut state,
            max_live_lines,
            trim_trailing_blank_rows,
            None,
            false,
        )
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        rebalance_grid_budget(&mut state);
        viewport_frame_locked(&mut state)
    }

    /// Non-blocking variant of [`Self::frame_for_active_block`].
    ///
    /// The PTY resize worker holds the same mutex while it reflows history. A UI paint must never
    /// wait behind that work: returning `None` lets the pane keep its cached frame and retry on
    /// the next presented animation frame.
    #[must_use]
    pub fn try_frame_for_active_block(
        &self,
        max_live_lines: usize,
    ) -> Option<TerminalSurfaceFrame> {
        let mut state = self.inner.try_lock()?;
        rebalance_grid_budget(&mut state);
        Some(frame_for_block_locked(
            &mut state,
            max_live_lines,
            false,
            None,
            false,
        ))
    }

    /// Non-blocking variant of [`Self::frame_for_viewport`].
    #[must_use]
    pub fn try_frame_for_viewport(&self) -> Option<TerminalSurfaceFrame> {
        let mut state = self.inner.try_lock()?;
        rebalance_grid_budget(&mut state);
        Some(viewport_frame_locked(&mut state))
    }
}

fn viewport_frame_locked(state: &mut TerminalSurfaceState) -> TerminalSurfaceFrame {
    let lines = Arc::new(snapshot_viewport_rows(&state.term));
    let modes = terminal_modes(*state.term.mode());
    let cursor = terminal_cursor_position(&state.term);
    let damage = take_damage(&mut state.term);
    TerminalSurfaceFrame {
        revision: state.revision,
        block_id: state.active_block,
        output_start_line: 0,
        output_total_lines: lines.len(),
        lines,
        columns: u16::try_from(state.term.columns()).unwrap_or(u16::MAX),
        modes,
        cursor,
        damage,
        truncated_before: false,
        // Capture-mode snapshots have their own single-entry revision cache upstream.
        changed_rows: None,
        parent_revision: 0,
        previous_line_count: 0,
    }
}

fn frame_for_block_locked(
    state: &mut TerminalSurfaceState,
    max_live_lines: usize,
    trim_trailing_blank_rows: bool,
    prompt_cells: Option<usize>,
    prompt_under_cursor: bool,
) -> TerminalSurfaceFrame {
    let active_block = state.active_block;
    // Peek, don't consume: live rendering rebuilds this frame many times per second, so the
    // carry-over must survive until completion freezes it (or the next lifecycle clears it).
    // The prefix clone is bounded by the retention budget and only exists between a mid-run
    // resize and this block's completion.
    let carried = state
        .reflow_carryover
        .as_ref()
        .filter(|carry| Some(carry.block_id) == active_block);
    let carry_truncated = carried.is_some_and(|carry| carry.truncated_before);
    let carried_lines = carried.map_or(Vec::new(), |carry| carry.lines.clone());
    let has_prefix = !carried_lines.is_empty();
    let anchor = active_block.and_then(|block_id| state.anchors.get(&block_id).copied());
    let (start_line, anchor_truncated) =
        anchor.map_or((0, false), |anchor| resolve_anchor_line(state, anchor));
    // Absolute ids are `scroll_total + grid_row`; `history_size()` alone would stop tracking the
    // content as soon as the scrollback is full (see `TerminalSurfaceState::scroll_total`).
    let scroll_total = state.scroll_total;
    // Freeze-time tail guard: when the completing batch carried a fresh trusted
    // OSC 133;A, the projection counted every printable cell since that marker.
    // If the live cursor column equals that count, the row under the cursor holds
    // nothing but text emitted after the prompt start (typically the next
    // prompt's PS1 in a coalesced D+A+PS1 chunk), so the frozen extent must stop
    // one row above the cursor. Only this frame's anchor copy is clamped — the
    // persistent extent keeps its conservative maximum — and only when the clamp
    // target stays at or above the extent floor, so renderers that park the
    // cursor mid-output and completions without a fresh A stay unaffected.
    //
    // `prompt_under_cursor` states the same thing without relying on that cell arithmetic: the
    // projection saw the block complete and the marker stream says the shell has already drawn its
    // next prompt on the row the cursor occupies. Windows `ConPTY` delivers the OSC 133 markers ahead
    // of the screen rows holding the command's output, so by the time those rows arrive the only
    // prompt signal left is that the row under the cursor is the shell's own prompt row.
    let clamps_prompt_row = prompt_under_cursor
        || prompt_cells.is_some_and(|cells| state.term.grid().cursor.point.column.0 == cells);
    let cursor_absolute =
        scroll_total.saturating_add(i64::from(state.term.grid().cursor.point.line.0));
    let anchor = match anchor {
        Some(anchor) if anchor.geometry_epoch == state.geometry_epoch => {
            let mut anchor = anchor;
            if prompt_under_cursor {
                // The deferred settle path is the only one where the output rows arrive after
                // the trusted markers. Damage from those late rows can lower `min` onto the
                // prompt/echo row that sits above the submit anchor; the block must start at the
                // output boundary, never above it.
                anchor.min_absolute_line = anchor.min_absolute_line.max(anchor.absolute_line);
            }
            // `prompt_under_cursor` is the deferred-completion settle path. Windows ConPTY
            // delivers the markers before the output rows, so the A row recorded earlier is
            // stale; by settle time the row under the cursor is the prompt the shell drew after
            // the rows landed, and it must win over the stored anchor. Without this override the
            // unconditional clamp below would drop the whole output body. Otherwise the trusted
            // A row is exact, and the cell-count fallback names the cursor row.
            let prompt_absolute = if prompt_under_cursor {
                Some(cursor_absolute)
            } else {
                anchor
                    .prompt_absolute_line
                    .or_else(|| clamps_prompt_row.then_some(cursor_absolute))
            };
            if let Some(prompt_absolute) = prompt_absolute {
                anchor.prompt_absolute_line = Some(prompt_absolute);
                // Clamp unconditionally, including below the extent floor: an empty-output
                // one-line command (`true`, a silent builtin) anchors C and A on the same row,
                // and the block must freeze with no body rather than keep the prompt row because
                // the floor was not reached. The floor still protects unterminated output only
                // when there is no prompt signal at all.
                anchor.max_absolute_line = anchor
                    .max_absolute_line
                    .min(prompt_absolute.saturating_sub(1));
            }
            Some(anchor)
        }
        Some(anchor) if clamps_prompt_row => {
            let clamped_max = cursor_absolute.saturating_sub(1);
            let mut anchor = anchor;
            if clamped_max >= anchor.min_absolute_line {
                anchor.max_absolute_line = anchor.max_absolute_line.min(clamped_max);
            }
            Some(anchor)
        }
        anchor => anchor,
    };
    let start_line = match anchor {
        Some(anchor) if anchor.geometry_epoch == state.geometry_epoch => {
            let relative_min = anchor.min_absolute_line.saturating_sub(scroll_total);
            let candidate = i32::try_from(relative_min).unwrap_or(if relative_min.is_negative() {
                i32::MIN
            } else {
                i32::MAX
            });
            start_line.min(candidate)
        }
        _ => start_line,
    };
    let end_line = anchor.map_or(state.term.grid().cursor.point.line.0, |anchor| {
        if anchor.geometry_epoch == state.geometry_epoch {
            i32::try_from(anchor.max_absolute_line.saturating_sub(scroll_total)).unwrap_or(
                if anchor.max_absolute_line < scroll_total {
                    i32::MIN
                } else {
                    i32::MAX
                },
            )
        } else {
            // A stale epoch cannot resolve rows above the cursor; `resolve_anchor_line` already
            // widened the start to the top of the retained screen, so end at the cursor.
            state.term.grid().cursor.point.line.0
        }
    });
    let grid_budget = max_live_lines.max(1).saturating_sub(carried_lines.len());
    // Live frames rebuild many times per second while an animation ticks, so reuse memoized
    // rows for everything the parser has not damaged since their last materialization and
    // rebuild only the rest. The published changed-row range lets the renderer replace its
    // full O(N) equality walk with a direct delta whenever its cached base chains up.
    let previous_incremental = state.last_incremental_frame.take();
    let alt_screen_active = state.term.mode().contains(TermMode::ALT_SCREEN);
    state
        .row_memo
        .sync_context(state.geometry_epoch, alt_screen_active);
    // A screen-buffer flip resets the memo wholesale, so the first frame on each side of a
    // transition rebuilds everything and publishes no delta lineage.
    let lineage_valid = previous_incremental.as_ref().is_some_and(|previous| {
        previous.block_id == active_block
            && previous.geometry_epoch == state.geometry_epoch
            && previous.alt_screen == alt_screen_active
            && !trim_trailing_blank_rows
    });
    let (grid_lines, first_grid_line, grid_changed) = if anchor.is_some_and(|anchor| {
        anchor.geometry_epoch == state.geometry_epoch
            && anchor
                .prompt_absolute_line
                .is_some_and(|prompt| prompt.saturating_sub(1) < anchor.min_absolute_line)
    }) {
        // The trusted prompt row is the first row after the output boundary, so the block has
        // no body at all (e.g. `true`). Snapshotting would force `end >= start` and re-include
        // the prompt row, so produce an explicitly empty range instead.
        (Vec::new(), end_line, None)
    } else {
        snapshot_rows_incremental(
            state,
            start_line,
            end_line,
            grid_budget,
            trim_trailing_blank_rows,
        )
    };
    let first_absolute = scroll_total.saturating_add(i64::from(first_grid_line));
    let anchor_absolute = anchor.map_or(first_absolute, |anchor| anchor.absolute_line);
    let front_loss = usize::try_from(first_absolute.saturating_sub(anchor_absolute).max(0))
        .unwrap_or(usize::MAX);
    // With a carry-over prefix every line in front of the resolvable range already
    // materialized; only an unprefixed frame reports a numeric front gap.
    let output_start_line = if has_prefix { 0 } else { front_loss };
    let prefix_len = carried_lines.len();
    let mut lines = carried_lines;
    lines.extend(grid_lines);
    let total_line_count = lines.len();
    let output_total_lines = output_start_line.saturating_add(total_line_count);

    let changed_rows = if lineage_valid {
        let previous = previous_incremental.expect("lineage_valid guarantees a predecessor");
        let mut changed_start = usize::MAX;
        let mut changed_end = 0usize;
        // The carry-over is frozen within one geometry generation, so an unchanged prefix
        // length means byte-identical leading rows. A length change means a new capture.
        if previous.prefix_len != prefix_len {
            changed_start = 0;
            changed_end = prefix_len;
        }
        if let Some((start, end)) = grid_changed {
            changed_start = changed_start.min(prefix_len.saturating_add(start));
            changed_end = changed_end.max(prefix_len.saturating_add(end));
        }
        if previous.line_count > total_line_count {
            // The retained window slid forward; index-shifted bases cannot consume deltas.
            Some(0..total_line_count)
        } else if changed_start == usize::MAX {
            Some(0..0)
        } else {
            let start = changed_start.min(total_line_count);
            let end = changed_end.min(total_line_count).max(start);
            Some(start..end)
        }
    } else {
        None
    };
    let (parent_revision, previous_line_count) = if changed_rows.is_some() {
        previous_incremental.map_or((0, 0), |previous| (previous.revision, previous.line_count))
    } else {
        (0, 0)
    };
    if !trim_trailing_blank_rows {
        state.last_incremental_frame = Some(LastIncrementalFrame {
            block_id: active_block,
            geometry_epoch: state.geometry_epoch,
            revision: state.revision,
            prefix_len,
            line_count: total_line_count,
            alt_screen: alt_screen_active,
        });
    }
    let truncated_before = anchor_truncated || carry_truncated || (!has_prefix && front_loss > 0);
    let modes = terminal_modes(*state.term.mode());
    let cursor = terminal_cursor_position(&state.term);
    let damage = take_damage(&mut state.term);
    TerminalSurfaceFrame {
        revision: state.revision,
        block_id: active_block,
        lines: Arc::new(lines),
        columns: u16::try_from(state.term.columns()).unwrap_or(u16::MAX),
        output_start_line,
        output_total_lines,
        modes,
        cursor,
        damage,
        truncated_before,
        changed_rows,
        parent_revision,
        previous_line_count,
    }
}

/// Freeze the active block's still-resolvable primary output before a resize reflows the
/// grid. Rows at and below the cursor are excluded on purpose: they hold the in-flight
/// partial line that reflow keeps under the re-anchored cursor, so capturing them here
/// would duplicate the seam once rendering resumes.
///
/// The capture runs in three phases inside [`AlacrittySurface::resize`]: plan (read the
/// still-resolvable range off the pre-reflow grid), reflow, then relocate — the same logical
/// sequence is searched directly above the reflowed cursor and re-materialized from the NEW
/// grid, so widening applies to already-streamed content exactly like a real terminal.
/// When the sequence cannot be found unambiguously the frozen pre-reflow shapes are kept,
/// which is always content-correct and merely width-stale.
struct PlannedCarryover {
    block_id: BlockId,
    lines: Vec<StyledLine>,
    truncated_before: bool,
}

fn plan_reflow_carryover(
    state: &mut TerminalSurfaceState,
    max_live_lines: usize,
) -> Option<PlannedCarryover> {
    let block_id = state.active_block?;
    if state.term.mode().contains(TermMode::ALT_SCREEN) {
        // Alt-grid rows are never transcript content; an earlier primary carry-over stays valid.
        return None;
    }
    let anchor = state.anchors.get(&block_id).copied()?;
    if anchor.geometry_epoch != state.geometry_epoch {
        // A previous carry-over in this same block already covers everything resolvable.
        return None;
    }
    let scroll_total = state.scroll_total;
    let cursor_row = i64::from(state.term.grid().cursor.point.line.0);
    let start_relative = anchor.min_absolute_line.saturating_sub(scroll_total);
    let end_relative = anchor
        .max_absolute_line
        .saturating_sub(scroll_total)
        .min(cursor_row.saturating_sub(1));
    let Ok(start_line) = i32::try_from(start_relative) else {
        return None;
    };
    let end_line = i32::try_from(end_relative).unwrap_or(i32::MAX);
    if end_line < start_line {
        return None;
    }
    let (captured, first_grid_line) = snapshot_rows(
        &state.term,
        start_line,
        end_line,
        max_live_lines.max(1),
        true,
    );
    let truncated_before = first_grid_line > start_line;
    Some(PlannedCarryover {
        block_id,
        lines: captured,
        truncated_before,
    })
}

/// Concatenate physical rows into logical-line texts using the grid's wrap flag: a row
/// marked wrapped continues into the next row, so the same logical content yields the same
/// unit sequence no matter how reflow distributed it across physical rows.
fn logical_unit_texts(rows: &[StyledLine]) -> Vec<String> {
    let mut units = Vec::new();
    let mut current = String::new();
    for line in rows {
        current.push_str(&line.plain_text());
        if !line.wrapped {
            units.push(current.trim_end().to_owned());
            current.clear();
        }
    }
    if !current.is_empty() {
        // A chain whose final row still claims continuation ran out of captured rows;
        // its partial text still participates in the comparison.
        units.push(current.trim_end().to_owned());
    }
    units
}

/// Re-materialize the planned rows from the reflowed grid when their exact logical sequence
/// sits flush above the cursor there. Reflow moves content with the cursor, so the block tail
/// stays adjacent to it; matching the full logical sequence makes a false positive require
/// foreign content duplicating the whole captured block.
fn materialize_reflow_carryover(
    state: &mut TerminalSurfaceState,
    planned: Option<PlannedCarryover>,
) -> Option<PlannedCarryover> {
    let planned = planned?;
    if state.term.mode().contains(TermMode::ALT_SCREEN) {
        // Alt-grid rows are never transcript content; keep the primary shapes as captured.
        return Some(planned);
    }
    let term = &mut state.term;
    if planned.lines.is_empty() || planned.lines.len() > RELOCATION_ROW_LIMIT {
        return Some(planned);
    }
    // Reflow changes how many physical rows the same logical lines occupy (widening merges
    // soft-wrapped rows, narrowing splits them), so sequences are compared as LOGICAL units:
    // consecutive physical rows chained by the wrap flag concatenate into one unit.
    let expected_text = logical_unit_texts(&planned.lines).join("\u{1}");
    let cursor_row = i64::from(term.grid().cursor.point.line.0);
    // Never scan into scrollback rows alacritty has not allocated; indexing those panics.
    let lowest_line = i64::from(term.grid().topmost_line().0);
    let scan_rows = planned.lines.len().saturating_mul(2) + RELOCATION_ROW_SLACK;
    let Ok(scan_limit) = i64::try_from(scan_rows) else {
        return Some(planned);
    };
    let mut window: Vec<StyledLine> = Vec::with_capacity(scan_rows);
    let mut matched_extent: Option<i64> = None;
    for offset in 1..=scan_limit {
        let raw_line = cursor_row.saturating_sub(offset);
        if raw_line < lowest_line {
            break;
        }
        let grid_line = i32::try_from(raw_line).unwrap_or(i32::MIN);
        window.insert(0, styled_line_from_grid(term, grid_line));
        // The window only grows, so once its text exceeds the target no further extension
        // can match.
        let joined = logical_unit_texts(&window).join("\u{1}");
        if joined == expected_text {
            matched_extent = Some(offset);
            break;
        }
        if joined.len() > expected_text.len() {
            break;
        }
    }
    let Some(extent) = matched_extent else {
        return Some(planned);
    };
    let first_row = i32::try_from(cursor_row.saturating_sub(extent)).unwrap_or(i32::MIN);
    let relocated = (first_row..i32::try_from(cursor_row).unwrap_or(i32::MAX))
        .map(|grid_line| styled_line_from_grid(term, grid_line))
        .collect::<Vec<_>>();
    Some(PlannedCarryover {
        block_id: planned.block_id,
        lines: relocated,
        truncated_before: planned.truncated_before,
    })
}

fn merge_reflow_carryover(
    state: &mut TerminalSurfaceState,
    carryover: Option<PlannedCarryover>,
    max_live_lines: usize,
) {
    let Some(carryover) = carryover else {
        return;
    };
    match state.reflow_carryover.take() {
        Some(mut carry) if carry.block_id == carryover.block_id => {
            carry.lines.extend(carryover.lines);
            if carry.lines.len() > max_live_lines.max(1) {
                let excess = carry.lines.len() - max_live_lines.max(1);
                carry.lines.drain(..excess);
                carry.truncated_before = true;
            }
            carry.truncated_before |= carryover.truncated_before;
            state.reflow_carryover = Some(carry);
        }
        _ => {
            if carryover.lines.is_empty() && !carryover.truncated_before {
                return;
            }
            state.reflow_carryover = Some(ReflowCarryover {
                block_id: carryover.block_id,
                lines: carryover.lines,
                truncated_before: carryover.truncated_before,
            });
        }
    }
}

/// Realign alacritty's damage bookkeeping after operations that invalidate it. `Term::resize`
/// resets the tracker's cursor baseline to row 0 and `reset_damage` does not restore it, so
/// the next `damage()` would publish a phantom hit on row 0; reading and clearing once here
/// makes subsequent Partial damage start from the real cursor position.
fn sync_damage_tracker_baseline(term: &mut Term<SurfaceEvents>) {
    let _ = term.damage();
    term.reset_damage();
}

fn resolve_anchor_line(state: &TerminalSurfaceState, anchor: BlockAnchor) -> (i32, bool) {
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let earliest_line = history.saturating_neg();
    if anchor.geometry_epoch != state.geometry_epoch {
        // Alacritty reflow can move physical rows. Until a stable reflow anchor API is available,
        // never reinterpret unrelated pre-command history as block output. Retain the whole
        // visible screen above the cursor and mark the prefix truncated.
        //
        // This used to retain only the cursor row, which turned any stale epoch into a permanent
        // one-line frame — the reported "output collapses to a single changing line". The visible
        // screen is bounded by the pane height, so this degrades to a classic terminal instead of
        // to a frame that cannot be read at all, and it never materializes a whole scrollback that
        // the block cannot prove it owns.
        return (0, true);
    }

    let relative = anchor.absolute_line.saturating_sub(state.scroll_total);
    if relative < earliest_line {
        (i32::try_from(earliest_line).unwrap_or(i32::MIN), true)
    } else {
        (
            i32::try_from(relative).unwrap_or(if relative.is_negative() {
                i32::MIN
            } else {
                i32::MAX
            }),
            false,
        )
    }
}

fn snapshot_rows(
    term: &Term<SurfaceEvents>,
    start_line: i32,
    end_line: i32,
    max_lines: usize,
    trim_trailing_blank_rows: bool,
) -> (Vec<StyledLine>, i32) {
    if max_lines == 0 {
        return (Vec::new(), start_line);
    }
    let history = i32::try_from(term.grid().history_size()).unwrap_or(i32::MAX);
    let earliest = history.saturating_neg();
    let last_visible = i32::try_from(term.screen_lines().saturating_sub(1)).unwrap_or(i32::MAX);
    let requested_start = start_line.clamp(earliest, last_visible.max(earliest));
    let requested_end = end_line
        .clamp(earliest, last_visible.max(earliest))
        .max(requested_start);
    let bounded_start = requested_end
        .saturating_sub(i32::try_from(max_lines.saturating_sub(1)).unwrap_or(i32::MAX))
        .max(requested_start)
        .max(earliest);

    let mut lines = (bounded_start..=requested_end)
        .map(|line| styled_line_from_grid(term, line))
        .collect::<Vec<_>>();

    if trim_trailing_blank_rows {
        while lines
            .last()
            .is_some_and(|line| line.runs.iter().all(|run| run.text.trim().is_empty()))
        {
            lines.pop();
        }
    }
    (lines, bounded_start)
}

/// Memo-aware variant of [`snapshot_rows`] for the hot live-frame path. Rows whose memo
/// entry survived since their last materialization are cloned instead of re-walked; the
/// returned range reports which positions were rebuilt (relative to the returned vec,
/// after any trailing-blank trim clamps it back into bounds).
fn snapshot_rows_incremental(
    state: &mut TerminalSurfaceState,
    start_line: i32,
    end_line: i32,
    max_lines: usize,
    trim_trailing_blank_rows: bool,
) -> (Vec<StyledLine>, i32, Option<(usize, usize)>) {
    if max_lines == 0 {
        return (Vec::new(), start_line, None);
    }
    // Memo keys are absolute row ids, so they must use the same monotone space as the anchors:
    // `history_size()` starts aliasing rows once the scrollback is full.
    let absolute_history = state.scroll_total;
    let term = &state.term;
    let history = i32::try_from(term.grid().history_size()).unwrap_or(i32::MAX);
    let earliest = history.saturating_neg();
    let last_visible = i32::try_from(term.screen_lines().saturating_sub(1)).unwrap_or(i32::MAX);
    let requested_start = start_line.clamp(earliest, last_visible.max(earliest));
    let requested_end = end_line
        .clamp(earliest, last_visible.max(earliest))
        .max(requested_start);
    let bounded_start = requested_end
        .saturating_sub(i32::try_from(max_lines.saturating_sub(1)).unwrap_or(i32::MAX))
        .max(requested_start)
        .max(earliest);

    let mut lines = Vec::with_capacity(
        usize::try_from(requested_end.saturating_sub(bounded_start)).map_or(0, |count| count + 1),
    );
    let mut changed: Option<(usize, usize)> = None;
    for grid_line in bounded_start..=requested_end {
        let absolute = absolute_history.saturating_add(i64::from(grid_line));
        if let Some(cached) = state.row_memo.entries.get(&absolute) {
            lines.push((**cached).clone());
            continue;
        }
        let line = styled_line_from_grid(term, grid_line);
        state
            .row_memo
            .entries
            .insert(absolute, Arc::new(line.clone()));
        if state.row_memo.entries.len() > TERMINAL_ROW_MEMO_ENTRY_LIMIT {
            state.row_memo.entries = HashMap::new();
        }
        let index = lines.len();
        match &mut changed {
            Some((_, end)) => *end = index + 1,
            None => changed = Some((index, index + 1)),
        }
        lines.push(line);
    }

    if trim_trailing_blank_rows {
        while lines
            .last()
            .is_some_and(|line| line.runs.iter().all(|run| run.text.trim().is_empty()))
        {
            lines.pop();
        }
        if let Some((_, end)) = &mut changed {
            *end = (*end).min(lines.len());
        }
    }
    (lines, bounded_start, changed)
}

fn snapshot_viewport_rows(term: &Term<SurfaceEvents>) -> Vec<StyledLine> {
    (0..term.screen_lines())
        .map(|line| styled_line_from_grid(term, i32::try_from(line).unwrap_or(i32::MAX)))
        .collect()
}

fn styled_line_from_grid(term: &Term<SurfaceEvents>, line: i32) -> StyledLine {
    let row = &term.grid()[Line(line)];
    styled_line_from_row(row, term.columns())
}

/// Materialize one grid row into the presentation model.
///
/// The same function is used for rows read from the live grid and for rows the emulator handed to
/// the durable store, so a stored row is byte-for-byte the line the user saw.
fn styled_line_from_row(row: &Row<Cell>, columns: usize) -> StyledLine {
    let mut runs = Vec::<StyledRun>::new();
    let mut wrapped = false;

    // Trailing cells only disappear visually when they carry no paint of their own. Blank
    // unpainted filler after the last written cell is dropped before run construction, while
    // a TUI status bar drawn as background-colored or inverse spaces survives the trim and
    // keeps its fill to the right margin.
    let mut visible_end = 0usize;
    for column in 0..columns {
        let cell = &row[Column(column)];
        if cell.flags.contains(Flags::WRAPLINE) {
            wrapped = true;
        }
        let rendered_blank =
            cell.flags.contains(Flags::HIDDEN) || (cell.c == ' ' && cell.zerowidth().is_none());
        let carries_paint = !rendered_blank
            || style_from_cell(cell) != TextStyle::default()
            || cell.hyperlink().is_some();
        if carries_paint {
            visible_end = column + 1;
        }
    }

    for column in 0..visible_end {
        let cell = &row[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        wrapped |= cell.flags.contains(Flags::WRAPLINE);
        let mut text = String::new();
        if cell.flags.contains(Flags::HIDDEN) {
            text.push(' ');
        } else {
            text.push(cell.c);
            if let Some(zerowidth) = cell.zerowidth() {
                text.extend(zerowidth.iter().copied());
            }
        }
        // The grid is the single source of layout truth, exactly like Warp: every cell
        // contributes its emulator width (wide pairs count both halves even though the
        // spacer half is skipped as text), so programs that padded lines against their
        // own width tables keep their columns aligned here. Presentation concerns —
        // which font draws a glyph, or whether it may overhang — never rewrite layout.
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let style = style_from_cell(cell);
        let hyperlink = cell.hyperlink().map(|link| link.uri().to_owned());
        if let Some(last) = runs.last_mut()
            && last.style == style
            && last.hyperlink == hyperlink
        {
            last.text.push_str(&text);
            last.cell_widths.push(width);
        } else {
            runs.push(StyledRun {
                text,
                style,
                hyperlink,
                cell_widths: vec![width],
            });
        }
    }

    for run in &mut runs {
        run.compact_cell_widths();
    }
    StyledLine { runs, wrapped }
}

fn style_from_cell(cell: &Cell) -> TextStyle {
    let foreground = terminal_color(cell.fg);
    let background = terminal_color(cell.bg);
    let inverse = cell.flags.contains(Flags::INVERSE);
    TextStyle {
        foreground,
        background,
        // `BOLD_ITALIC` and `DIM_BOLD` in alacritty_terminal are composite bitflag aliases,
        // not independent bits. Using `intersects` with those aliases broadens the mask and makes
        // a single BOLD bit look italic+faint (and a single ITALIC/DIM bit look bold). Read the
        // primitive attribute bits directly so SGR 1/2/3 remain independent, like a real terminal.
        bold: cell.flags.contains(Flags::BOLD),
        faint: cell.flags.contains(Flags::DIM),
        italic: cell.flags.contains(Flags::ITALIC),
        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        inverse,
        strikethrough: cell.flags.contains(Flags::STRIKEOUT),
    }
}

/// Preserve palette indices. The daemon must not resolve them: a client can use a different
/// theme, so `0..=15` stay indices and only truecolor becomes RGB here.
fn terminal_color(color: Color) -> Option<TerminalColor> {
    match color {
        Color::Spec(rgb) => Some(TerminalColor::Rgb {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
        }),
        Color::Indexed(index) => Some(TerminalColor::Indexed { index }),
        Color::Named(named) => {
            let index = named as usize;
            (index < 16).then(|| TerminalColor::Indexed {
                index: u8::try_from(index).unwrap_or(0),
            })
        }
    }
}

fn terminal_modes(mode: TermMode) -> TerminalModes {
    TerminalModes {
        alternate_screen: mode.contains(TermMode::ALT_SCREEN),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        application_cursor: mode.contains(TermMode::APP_CURSOR),
        application_keypad: mode.contains(TermMode::APP_KEYPAD),
        mouse_reporting: mode.intersects(TermMode::MOUSE_MODE),
        // `1003` implies `1002` implies `1000` in alacritty's flag set, so test the most
        // specific first: the encoder must know whether plain hover is reportable.
        mouse_tracking: if mode.contains(TermMode::MOUSE_MOTION) {
            MouseTracking::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            MouseTracking::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseTracking::Click
        } else {
            MouseTracking::Off
        },
        mouse_sgr: mode.contains(TermMode::SGR_MOUSE),
        focus_reporting: mode.contains(TermMode::FOCUS_IN_OUT),
        synchronized_output: false,
        // alacritty_terminal does not model DECTCEM; the projection layer refines this
        // from the same byte stream, so the surface-side default stays "visible".
        cursor_visible: true,
    }
}

/// Zero-based viewport-relative grid cursor cell, clamped into the screen like a renderer
/// would clamp a pending-wrap cursor sitting one column past the margin.
fn terminal_cursor_position(term: &Term<SurfaceEvents>) -> TerminalCursorPosition {
    let cursor = &term.grid().cursor.point;
    let last_row = i32::try_from(term.screen_lines().saturating_sub(1)).unwrap_or(i32::MAX);
    let row = cursor.line.0.clamp(0, last_row);
    let column = cursor.column.0.min(term.columns().saturating_sub(1));
    TerminalCursorPosition {
        row: u16::try_from(row).unwrap_or(u16::MAX),
        column: u16::try_from(column).unwrap_or(u16::MAX),
    }
}

fn take_damage(term: &mut Term<SurfaceEvents>) -> TerminalDamageSnapshot {
    let damage = match term.damage() {
        TermDamage::Full => TerminalDamageSnapshot {
            full: true,
            rows: Vec::new(),
        },
        TermDamage::Partial(iter) => TerminalDamageSnapshot {
            full: false,
            rows: iter
                .map(|bounds| TerminalDamageRow {
                    line: bounds.line,
                    left: bounds.left,
                    right: bounds.right,
                })
                .collect(),
        },
    };
    term.reset_damage();
    damage
}

/// Runtime-selectable terminal surface.
///
/// The alacritty implementation is the shipping default and keeps its full frame/capture
/// behaviour. The Ghostty implementation (feature `vt-ghostty`) implements the same frame contract
/// and is selected per session from [`nexus_domain::config::VtEngineKind`] or the
/// `NEXUS_VT_ENGINE` environment override. Any failure to construct it logs and falls back to
/// alacritty, so the default build never depends on the C library.
#[derive(Clone)]
pub struct TerminalSurfaceHandle {
    inner: SurfaceHandleInner,
    engine: VtEngineKind,
}

#[derive(Clone)]
enum SurfaceHandleInner {
    Alacritty(AlacrittySurface),
    #[cfg(feature = "vt-ghostty")]
    Ghostty(crate::ghostty_surface::GhosttySurface),
}

impl std::fmt::Debug for TerminalSurfaceHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TerminalSurfaceHandle")
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

impl TerminalSurfaceHandle {
    #[must_use]
    pub fn new(dimensions: TerminalDimensions, scrollback_lines: usize) -> Self {
        Self::new_inner(
            dimensions,
            scrollback_lines,
            usize::MAX,
            GridBudget::unlimited(),
            None,
            VtEngineKind::Alacritty.with_environment_override(),
        )
    }

    #[must_use]
    pub fn new_with_writer(
        dimensions: TerminalDimensions,
        scrollback_lines: usize,
        pty_writer: flume::Sender<Vec<u8>>,
    ) -> Self {
        Self::new_inner(
            dimensions,
            scrollback_lines,
            usize::MAX,
            GridBudget::unlimited(),
            Some(pty_writer),
            VtEngineKind::Alacritty.with_environment_override(),
        )
    }

    /// Budgeted constructor used by real sessions.
    #[must_use]
    pub fn new_budgeted_with_writer(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        budget: GridBudget,
        pty_writer: flume::Sender<Vec<u8>>,
    ) -> Self {
        Self::new_budgeted_with_writer_for_engine(
            dimensions,
            line_limit,
            byte_budget,
            budget,
            pty_writer,
            VtEngineKind::Alacritty,
        )
    }

    /// Budgeted constructor with an explicit engine preference.
    #[must_use]
    pub fn new_budgeted_with_writer_for_engine(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        budget: GridBudget,
        pty_writer: flume::Sender<Vec<u8>>,
        engine: VtEngineKind,
    ) -> Self {
        Self::new_inner(
            dimensions,
            line_limit,
            byte_budget,
            budget,
            Some(pty_writer),
            engine.with_environment_override(),
        )
    }

    fn new_inner(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        budget: GridBudget,
        pty_writer: Option<flume::Sender<Vec<u8>>>,
        engine: VtEngineKind,
    ) -> Self {
        if engine == VtEngineKind::Ghostty {
            #[cfg(feature = "vt-ghostty")]
            {
                match crate::ghostty_surface::GhosttySurface::new(
                    dimensions,
                    line_limit,
                    byte_budget,
                    pty_writer.clone(),
                ) {
                    Ok(surface) => {
                        tracing::info!("libghostty-vt terminal surface selected");
                        return Self {
                            inner: SurfaceHandleInner::Ghostty(surface.with_budget(budget)),
                            engine: VtEngineKind::Ghostty,
                        };
                    }
                    Err(error) => {
                        tracing::warn!(%error, "libghostty-vt init failed; falling back to alacritty");
                    }
                }
            }
            #[cfg(not(feature = "vt-ghostty"))]
            tracing::warn!(
                "NEXUS_VT_ENGINE/config requested libghostty-vt, but this build has no \
                 `vt-ghostty` feature; using alacritty"
            );
        }
        let surface = match pty_writer {
            Some(writer) => {
                if line_limit == usize::MAX && byte_budget == usize::MAX {
                    AlacrittySurface::new_with_writer(dimensions, line_limit, writer)
                } else {
                    AlacrittySurface::new_budgeted_with_writer(
                        dimensions,
                        line_limit,
                        byte_budget,
                        budget,
                        writer,
                    )
                }
            }
            None => AlacrittySurface::new(dimensions, line_limit),
        };
        Self {
            inner: SurfaceHandleInner::Alacritty(surface),
            engine: VtEngineKind::Alacritty,
        }
    }

    /// The engine actually in use after fallback.
    #[must_use]
    pub fn engine(&self) -> VtEngineKind {
        self.engine
    }

    #[allow(clippy::must_use_candidate)]
    pub fn advance(&self, bytes: &[u8]) -> u64 {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.advance(bytes),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.advance(bytes),
        }
    }

    #[must_use]
    pub fn begin_block(&self, block_id: BlockId) -> bool {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.begin_block(block_id),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.begin_block(block_id),
        }
    }

    pub fn reanchor_block_at_cursor(&self, block_id: BlockId) {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.reanchor_block_at_cursor(block_id),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.reanchor_block_at_cursor(block_id),
        }
    }

    /// Declare whether a trusted `C` marker can precede the echoed command rows (`ConPTY`).
    pub fn set_boundary_clamps_to_submit_floor(&self, value: bool) {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => {
                surface.set_boundary_clamps_to_submit_floor(value);
            }
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => {
                surface.set_boundary_clamps_to_submit_floor(value);
            }
        }
    }

    /// Whether this surface keeps the `ConPTY` submit floor.
    #[must_use]
    pub fn boundary_clamps_to_submit_floor(&self) -> bool {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.boundary_clamps_to_submit_floor(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.boundary_clamps_to_submit_floor(),
        }
    }

    #[must_use]
    pub fn confirm_active_block_output_boundary_at_cursor(&self) -> bool {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => {
                surface.confirm_active_block_output_boundary_at_cursor()
            }
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => {
                surface.confirm_active_block_output_boundary_at_cursor()
            }
        }
    }

    pub fn note_prompt_row_at_cursor(&self) {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.note_prompt_row_at_cursor(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.note_prompt_row_at_cursor(),
        }
    }

    #[must_use]
    pub fn capture_progress(&self, block_id: BlockId) -> Option<(usize, u16)> {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.capture_progress(block_id),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.capture_progress(block_id),
        }
    }

    pub fn finish_block(&self, block_id: BlockId) {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.finish_block(block_id),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.finish_block(block_id),
        }
    }

    #[allow(clippy::must_use_candidate)]
    pub fn resize(&self, dimensions: TerminalDimensions, max_live_lines: usize) -> u64 {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.resize(dimensions, max_live_lines),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.resize(dimensions, max_live_lines),
        }
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.revision(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.revision(),
        }
    }

    #[must_use]
    pub fn active_block(&self) -> Option<BlockId> {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.active_block(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.active_block(),
        }
    }

    #[must_use]
    pub fn dimensions(&self) -> TerminalDimensions {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.dimensions(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.dimensions(),
        }
    }

    #[must_use]
    pub fn grid_stats(&self) -> TerminalGridStats {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.grid_stats(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.grid_stats(),
        }
    }

    pub fn clear_row_memo(&self) {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.clear_row_memo(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.clear_row_memo(),
        }
    }

    #[must_use]
    pub fn trim_history(&self, keep_lines: usize) -> usize {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.trim_history(keep_lines),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.trim_history(keep_lines),
        }
    }

    #[must_use]
    pub fn frame_for_active_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => {
                surface.frame_for_active_block(max_live_lines)
            }
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.frame_for_active_block(max_live_lines),
        }
    }

    #[must_use]
    pub fn frame_for_completed_block(
        &self,
        max_live_lines: usize,
        prompt_cells: Option<usize>,
        prompt_under_cursor: bool,
    ) -> TerminalSurfaceFrame {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => {
                surface.frame_for_completed_block(max_live_lines, prompt_cells, prompt_under_cursor)
            }
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => {
                surface.frame_for_completed_block(max_live_lines, prompt_cells, prompt_under_cursor)
            }
        }
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.frame_for_viewport(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.frame_for_viewport(),
        }
    }

    /// Non-blocking active-block frame. `None` means the surface is busy (typically a PTY
    /// resize/reflow held by the resize worker); the caller should keep its cached frame.
    #[must_use]
    pub fn try_frame_for_active_block(
        &self,
        max_live_lines: usize,
    ) -> Option<TerminalSurfaceFrame> {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => {
                surface.try_frame_for_active_block(max_live_lines)
            }
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => {
                surface.try_frame_for_active_block(max_live_lines)
            }
        }
    }

    /// Non-blocking viewport frame; see [`Self::try_frame_for_active_block`].
    #[must_use]
    pub fn try_frame_for_viewport(&self) -> Option<TerminalSurfaceFrame> {
        match &self.inner {
            SurfaceHandleInner::Alacritty(surface) => surface.try_frame_for_viewport(),
            #[cfg(feature = "vt-ghostty")]
            SurfaceHandleInner::Ghostty(surface) => surface.try_frame_for_viewport(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{CommandSource, PaneId, PreparedCommand, SessionId};
    use nexus_terminal::ProjectionEngine;

    #[cfg(feature = "vt-ghostty")]
    #[test]
    fn ghostty_engine_can_be_selected_explicitly() {
        let (writer, _reader) = flume::bounded(8);
        let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                pixel_width: 0,
                pixel_height: 0,
            },
            1_000,
            usize::MAX,
            GridBudget::unlimited(),
            writer,
            VtEngineKind::Ghostty,
        );
        assert_eq!(surface.engine(), VtEngineKind::Ghostty);
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"\r\nhello\r\n");
        let frame = surface.frame_for_completed_block(1_000, None, false);
        let lines: Vec<String> = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect();
        assert!(lines.iter().any(|line| line == "hello"), "{lines:?}");
    }

    #[cfg(feature = "vt-ghostty")]
    #[test]
    fn ghostty_surface_reserves_from_the_global_grid_budget() {
        let (writer, _reader) = flume::bounded(8);
        let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
            TerminalDimensions {
                cols: 80,
                rows: 24,
                pixel_width: 0,
                pixel_height: 0,
            },
            10_000,
            usize::MAX,
            GridBudget::global(),
            writer,
            VtEngineKind::Ghostty,
        );
        assert_eq!(surface.engine(), VtEngineKind::Ghostty);
        let stats = surface.grid_stats();
        assert!(
            stats.budget_share_cells <= GridBudget::global().limit_cells(),
            "share {} exceeded the ceiling",
            stats.budget_share_cells
        );
        assert!(stats.reserved_cells > 0, "ghostty reserved no cells");
        assert!(
            stats.reserved_cells <= stats.budget_share_cells,
            "reserved {} exceeds share {}",
            stats.reserved_cells,
            stats.budget_share_cells
        );
        assert!(
            stats.history_rows <= 10_000,
            "history {} ignored the requested line ceiling",
            stats.history_rows
        );
    }

    fn osc(value: &str) -> Vec<u8> {
        format!("\x1b]{value}\x1b\\").into_bytes()
    }

    /// Trusted 633/133 pair built from the PUBLIC session id getter, mirroring the
    /// same-crate helper in nexus-terminal's projection tests. Nexus-session cannot
    /// reach the private performer field, so the marker is reconstructed here.
    fn trusted_marker(engine: &ProjectionEngine, marker: &str) -> Vec<u8> {
        osc(&format!(
            "633;Nexus;session={};version=2;shell=zsh;event={marker};caps=osc133,osc7,catalog",
            engine.session_id()
        ))
    }

    fn advance_trusted_marker(engine: &mut ProjectionEngine, marker: &str) {
        let bytes = trusted_marker(engine, marker);
        engine.advance(&bytes);
        engine.advance(&osc(&format!("133;{marker}")));
    }

    #[test]
    fn coalesced_completion_chunk_does_not_freeze_prompt_rows_into_block() {
        // Reproduces the intermittent SSH block contamination: the PTY reader thread
        // advances the authoritative surface per frame while the projection worker
        // sees the same bytes coalesced into one chunk. When the echo of the
        // submitted command, the trusted C/D/A markers and the NEXT prompt's PS1
        // arrive inside a single chunk, no isolated trusted-C transition exists for
        // the reanchor gate, and the unguarded anchor extent absorbs both the
        // echoed-command row (head leak) and the next prompt row (tail leak).
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 100);
        let ps1 = "root@usknz-4-min:~# ";

        // Startup: paint the prompt row on the surface and reach Prompt in the engine.
        let mut startup = Vec::new();
        startup.extend(trusted_marker(&engine, "A"));
        startup.extend(osc("133;A"));
        startup.extend_from_slice(ps1.as_bytes());
        startup.extend(trusted_marker(&engine, "B"));
        startup.extend(osc("133;B"));
        surface.advance(&startup);
        advance_trusted_marker(&mut engine, "A");
        engine.advance(ps1.as_bytes());
        advance_trusted_marker(&mut engine, "B");

        // Native submit: the surface anchors the next row BEFORE the PTY echoes the
        // command text. Existing tests pair begin_block with reanchor; omitting the
        // reanchor is what makes the head leak reachable here, as it is in production.
        let command = PreparedCommand::prepare("pwd", CommandSource::Typed).expect("valid command");
        let block = engine.submit_command_with_history_policy(&command, false);
        let _ = surface.begin_block(block);

        // ONE coalesced chunk: echo + trusted C + output + trusted D + trusted A +
        // next PS1. TCP coalescing on a real SSH session produces exactly this shape.
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"pwd\r\n");
        chunk.extend(trusted_marker(&engine, "C"));
        chunk.extend(osc("133;C"));
        chunk.extend_from_slice(b"/root\r\n");
        chunk.extend(trusted_marker(&engine, "D"));
        chunk.extend(osc("133;D"));
        chunk.extend(trusted_marker(&engine, "A"));
        chunk.extend(osc("133;A"));
        chunk.extend_from_slice(ps1.as_bytes());

        // Reader-thread order: the surface consumes the chunk first, so its anchor
        // folds the echo and prompt damage before the worker can freeze the block.
        surface.advance(&chunk);
        engine.advance(&chunk);

        // D+A completed the block in the engine while the surface still names it as
        // active: this is the freeze the worker performs on the coalesced batch.
        // The cell hint mirrors what the worker captures from the engine right
        // after advancing: the PS1's printable cell count.
        let frame = surface.frame_for_completed_block(100, Some(ps1.chars().count()), false);
        assert_eq!(frame.block_id, Some(block));
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        for line in &plain {
            assert!(
                !line.contains("root@"),
                "completed block leaked a prompt row: {plain:?}"
            );
        }
        assert_eq!(
            plain,
            vec!["/root".to_owned()],
            "the frozen block must contain only the command output"
        );
    }

    /// The trusted A anchor is the hard boundary: a prompt painted after the output row must
    /// never be part of the frozen block, on either VT engine. This is the engine-level half of
    /// the coalesced SSH/ConPTY fix; the byte scanner records the row in `session.rs`.
    #[test]
    fn prompt_anchor_excludes_the_next_prompt_row_on_both_engines() {
        #[allow(unused_mut)]
        let mut engines = vec![VtEngineKind::Alacritty];
        #[cfg(feature = "vt-ghostty")]
        engines.push(VtEngineKind::Ghostty);
        for engine in engines {
            let (writer, _reader) = flume::bounded(8);
            let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
                TerminalDimensions {
                    cols: 40,
                    rows: 8,
                    ..TerminalDimensions::default()
                },
                1_000,
                usize::MAX,
                GridBudget::unlimited(),
                writer,
                engine,
            );
            let block = BlockId::new();
            // Submit happens while the prompt still owns the current row; the PTY echoes the
            // command after the anchor and output starts on the next row.
            surface.advance(b"$ ");
            let _ = surface.begin_block(block);
            surface.advance(b"pwd\r\none-line\r\n");
            // The scanner calls this after consuming the trusted A marker, before the PS1 bytes.
            surface.note_prompt_row_at_cursor();
            surface.advance(b"root@host:~# ");
            let frame = surface.frame_for_completed_block(100, None, false);
            let plain = frame
                .lines
                .iter()
                .map(|line| line.plain_text().trim_end().to_owned())
                .collect::<Vec<_>>();
            assert_eq!(plain, vec!["one-line".to_owned()], "{engine:?}: {plain:?}");
            assert!(
                plain.iter().all(|line| !line.contains("root@")),
                "{engine:?} leaked the prompt row: {plain:?}"
            );
        }
    }

    #[test]
    fn deferred_settle_prefers_the_prompt_under_the_cursor_over_a_stale_anchor() {
        // Windows ConPTY delivers the OSC 133 markers ahead of the screen rows: the trusted A is
        // recorded while the cursor is still on the command echo row, so its absolute row is
        // stale by the time the output arrives. The deferred settle path passes
        // `prompt_under_cursor = true`; the current cursor row (the freshly drawn prompt) must win
        // or the unconditional clamp freezes an empty body.
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.advance(b"$ ");
        let _ = surface.begin_block(block);
        surface.advance(b"cmd\r\n");
        // Trusted C confirms the output boundary at the echo row.
        let _ = surface.confirm_active_block_output_boundary_at_cursor();
        // Stale trusted A: still on the echo row because the rows have not arrived yet.
        surface.note_prompt_row_at_cursor();
        // Now the marker-preceded rows land, then the shell draws its prompt under the cursor.
        surface.advance(b"line1\r\nline2\r\n$ ");
        let frame = surface.frame_for_completed_block(100, Some(2), true);
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            plain,
            vec!["line1".to_owned(), "line2".to_owned()],
            "the settle path must keep the rows that arrived after the markers"
        );
    }

    #[test]
    fn unix_marker_can_move_above_the_submit_anchor() {
        // Unix shells emit C after the line editor is finished; a transient prompt redraw may
        // move the cursor above the submit anchor. The cursor at C is still the output row.
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"$ ");
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"\x1b[1A\xe2\x9d\xaf pwd\r\n");
        let _ = surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"/Users/example\r\n");
        let frame = surface.frame_for_completed_block(100, Some(1), true);
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            plain.first().map(String::as_str),
            Some("/Users/example"),
            "{plain:?}"
        );
        assert!(
            !plain.iter().any(|line| line.contains("\u{276f} pwd")),
            "{plain:?}"
        );
    }

    #[test]
    fn conpty_marker_before_echo_keeps_the_prompt_and_echo_out_of_the_block() {
        // On Windows ConPTY the trusted C can arrive before the echoed command row. The cursor is
        // still on the prompt row, so trusting it verbatim would put "PS C:\...> command" into the
        // frozen body. The submit anchor (row after the prompt) is the floor for the output start.
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 60,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.set_boundary_clamps_to_submit_floor(true);
        let block = BlockId::new();
        surface.advance(b"PS C:\\Users\\User> ");
        let _ = surface.begin_block(block);
        // C arrives before the echo rows.
        let _ = surface.confirm_active_block_output_boundary_at_cursor();
        // The rows land: prompt + echo on the submit row, then the output, then the next prompt.
        surface.advance(b"Write-Output 'one-line'\r\none-line\r\nPS C:\\Users\\User> ");
        let frame = surface.frame_for_completed_block(100, Some(2), true);
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(plain, vec!["one-line".to_owned()], "{plain:?}");
        assert!(
            plain.iter().all(|line| !line.contains("PS ")),
            "the prompt/echo row leaked into the block: {plain:?}"
        );
    }

    #[test]
    fn completion_without_fresh_prompt_marker_keeps_unterminated_output_row() {
        // A command whose output lacks a trailing newline freezes while the cursor
        // still sits ON the output row. The worker still passes the engine's cell
        // count, but without a fresh trusted A in the completing batch that count
        // is stale (startup PS1 + echo + output cells) and cannot equal the live
        // cursor column, so the freeze-time clamp must stay inert and the whole
        // unterminated output row must survive.
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 100);
        let ps1 = "root@usknz-4-min:~# ";

        let mut startup = Vec::new();
        startup.extend(trusted_marker(&engine, "A"));
        startup.extend(osc("133;A"));
        startup.extend_from_slice(ps1.as_bytes());
        startup.extend(trusted_marker(&engine, "B"));
        startup.extend(osc("133;B"));
        surface.advance(&startup);
        advance_trusted_marker(&mut engine, "A");
        engine.advance(ps1.as_bytes());
        advance_trusted_marker(&mut engine, "B");

        let command = PreparedCommand::prepare("pwd", CommandSource::Typed).expect("valid command");
        let block = engine.submit_command_with_history_policy(&command, false);
        let _ = surface.begin_block(block);

        // Completion chunk with NO fresh A: echo + trusted C + unterminated output +
        // trusted D. The next prompt is painted by a later batch.
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"pwd\r\n");
        chunk.extend(trusted_marker(&engine, "C"));
        chunk.extend(osc("133;C"));
        chunk.extend_from_slice(b"no-newline-output");
        chunk.extend(trusted_marker(&engine, "D"));
        chunk.extend(osc("133;D"));

        surface.advance(&chunk);
        engine.advance(&chunk);

        // Mirror the worker: capture the cell hint after the batch and freeze with
        // it. The hint is stale here (PS1 20 + echo 3 + output 17 = 40 cells) while
        // the live cursor column is 17, so the clamp guard fails and the row under
        // the cursor is kept as real output.
        let prompt_cells = engine.prompt_cells_since_marker();
        let frame = surface.frame_for_completed_block(100, Some(prompt_cells), false);
        assert_eq!(frame.block_id, Some(block));
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            plain,
            vec!["no-newline-output".to_owned()],
            "unterminated output must not be cut by the freeze-time clamp: {plain:?}"
        );
    }

    #[test]
    fn prompt_under_cursor_excludes_the_prompt_row_a_late_screen_diff_carried() {
        // What `ConPTY` produces on Windows: the shell's markers arrive first, the command's rows and
        // the next prompt arrive afterwards in one screen diff. The completing batch therefore has
        // no fresh trusted `A` to compare cell counts against, and the prompt row would be frozen as
        // output — unless the caller states that the row under the cursor is the shell's prompt.
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 100);
        let ps1 = "root@usknz-4-min:~# ";

        let mut startup = Vec::new();
        startup.extend(trusted_marker(&engine, "A"));
        startup.extend(osc("133;A"));
        startup.extend_from_slice(ps1.as_bytes());
        startup.extend(trusted_marker(&engine, "B"));
        startup.extend(osc("133;B"));
        surface.advance(&startup);
        advance_trusted_marker(&mut engine, "A");
        engine.advance(ps1.as_bytes());
        advance_trusted_marker(&mut engine, "B");

        let command = PreparedCommand::prepare("pwd", CommandSource::Typed).expect("valid command");
        let block = engine.submit_command_with_history_policy(&command, false);
        let _ = surface.begin_block(block);

        // Markers first: the echo, the trusted C, the trusted D and the next A/B pair — with no
        // output rows at all.
        let mut markers = Vec::new();
        markers.extend_from_slice(b"pwd\r\n");
        markers.extend(trusted_marker(&engine, "C"));
        markers.extend(osc("133;C"));
        markers.extend(trusted_marker(&engine, "D"));
        markers.extend(osc("133;D"));
        markers.extend(trusted_marker(&engine, "A"));
        markers.extend(osc("133;A"));
        markers.extend(trusted_marker(&engine, "B"));
        markers.extend(osc("133;B"));
        surface.advance(&markers);
        let empty = surface.frame_for_completed_block(100, None, false);
        assert_eq!(empty.block_id, Some(block));
        assert!(
            empty.lines.is_empty(),
            "the markers alone carry no block output: {:?}",
            empty
                .lines
                .iter()
                .map(|line| line.plain_text().trim_end().to_owned())
                .collect::<Vec<_>>()
        );

        // The screen diff that finally holds the output, with the shell's next prompt under the
        // cursor. The anchor keeps tracking the extent, so the freeze now sees everything.
        surface.advance(format!("/root\r\n{ps1}").as_bytes());
        let prompt_cells = engine.prompt_cells_since_marker();
        let frozen = surface.frame_for_completed_block(100, Some(prompt_cells), true);
        assert_eq!(frozen.block_id, Some(block));
        let plain = frozen
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            plain,
            vec!["/root".to_owned()],
            "the prompt row below the cursor must not be frozen as output: {plain:?}"
        );
    }

    #[test]
    fn sgr_text_attributes_do_not_cross_contaminate_composite_bitflags() {
        let style_for = |flags: Flags| {
            style_from_cell(&Cell {
                flags,
                ..Cell::default()
            })
        };

        let bold = style_for(Flags::BOLD);
        assert!(bold.bold);
        assert!(!bold.faint);
        assert!(!bold.italic);

        let dim = style_for(Flags::DIM);
        assert!(!dim.bold);
        assert!(dim.faint);
        assert!(!dim.italic);

        let italic = style_for(Flags::ITALIC);
        assert!(!italic.bold);
        assert!(!italic.faint);
        assert!(italic.italic);

        let bold_italic = style_for(Flags::BOLD_ITALIC);
        assert!(bold_italic.bold);
        assert!(!bold_italic.faint);
        assert!(bold_italic.italic);

        let dim_bold = style_for(Flags::DIM_BOLD);
        assert!(dim_bold.bold);
        assert!(dim_bold.faint);
        assert!(!dim_bold.italic);
    }

    #[test]
    fn authoritative_frame_preserves_terminal_columns_and_nexus_ansi_palette() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 37,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"\x1b[31mred\x1b[0m");

        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.columns, 37);
        let red = frame
            .lines
            .iter()
            .flat_map(|line| line.runs.iter())
            .find(|run| run.text.contains("red"))
            .and_then(|run| run.style.foreground);
        assert_eq!(red, Some(TerminalColor::Indexed { index: 1 }));
    }

    #[test]
    fn live_frames_publish_changed_row_lineage_for_undamaged_tails() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"alpha\r\nbeta\r\ngamma");

        let first = surface.frame_for_active_block(100);
        // No predecessor: the first frame publishes no delta lineage.
        assert_eq!(first.changed_rows, None);

        // Rich-style cursor-addressed redraw of one middle row leaves every other row
        // byte-identical, so the next frame's delta must cover only that row.
        surface.advance(b"\x1b[2;1HBETA");
        let second = surface.frame_for_active_block(100);
        let changed = second
            .changed_rows
            .clone()
            .expect("a chained live frame publishes its changed-row range");
        assert_eq!(
            second.parent_revision, first.revision,
            "the delta names the revision its base was built from"
        );
        assert_eq!(second.previous_line_count, first.lines.len());
        assert!(
            !changed.is_empty(),
            "the rewritten row must be reported: {changed:?}"
        );
        // The renderer's contract: rows OUTSIDE the published delta are byte-identical to
        // the base frame, so it may skip them entirely. Rows inside may conservatively
        // over-report.
        for index in 0..second.lines.len() {
            if !changed.contains(&index) {
                assert_eq!(
                    first.lines.get(index),
                    second.lines.get(index),
                    "row {index} changed without being reported in the delta {changed:?}"
                );
            }
        }
    }

    #[test]
    fn resize_breaks_incremental_lineage_until_the_next_frame_rebuilds() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"before resize\r\nsecond row");
        let _ = surface.frame_for_active_block(100);

        surface.resize(
            TerminalDimensions {
                cols: 20,
                rows: 6,
                pixel_width: 0,
                pixel_height: 0,
            },
            100,
        );
        let after_resize = surface.frame_for_active_block(100);
        assert_eq!(
            after_resize.changed_rows, None,
            "absolute row identities are reflowed; no trustworthy delta exists"
        );

        surface.advance(b"tail");
        let chained = surface.frame_for_active_block(100);
        assert!(
            chained.changed_rows.is_some(),
            "post-resize frames re-establish lineage for later deltas"
        );
    }

    #[test]
    fn alternate_screen_transitions_never_serve_stale_primary_memo_rows() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        // The submitted command's echo lands on the prompt row; the trusted C
        // marker then re-anchors the extent onto the first real output row.
        surface.advance(b"$ cmd\r\n");
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"primary output");
        let primary_frame = surface.frame_for_active_block(100);

        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[Halt screen content");
        let alt_frame = surface.frame_for_active_block(100);
        assert_eq!(
            alt_frame.changed_rows, None,
            "alt rows have no stable absolute identity; the memo resets on transition"
        );
        assert!(
            !alt_frame
                .lines
                .iter()
                .any(|line| line.plain_text().contains("primary output")),
            "stale primary memo rows must not leak into the alt-screen frame"
        );

        surface.advance(b"\x1b[?1049l");
        let restored = surface.frame_for_active_block(100);
        assert_eq!(
            restored.changed_rows, None,
            "leaving alt resets the memo again before any new lineage"
        );
        let plain = restored
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert!(
            plain.iter().any(|line| line.contains("primary output")),
            "the restored primary grid must show real grid content"
        );
        assert!(
            !plain.iter().any(|line| line.contains("alt screen content")),
            "alt content must not survive into the restored primary frame"
        );
        let _ = primary_frame;
    }

    #[test]
    fn scrolling_output_keeps_frames_consistent_with_the_grid() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        // The echoed command ends with CR/LF before output starts, and the trusted
        // C marker re-anchors the extent onto the first real output row.
        surface.advance(b"$ cmd\r\n");
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"one\r\n");
        let _ = surface.frame_for_active_block(100);
        surface.advance(b"two\r\n");
        let _ = surface.frame_for_active_block(100);
        surface.advance(b"three\r\n");
        let scrolled_mid = surface.frame_for_active_block(100);
        surface.advance(b"four\r\nfive");
        let final_frame = surface.frame_for_active_block(100);

        // Rows scroll into history while absolute identities stay stable; a stale-memo bug
        // would resurface old text at shifted positions. The block's live extent spans its
        // scrolled-back rows, so assert on ordered content rather than exact row counts.
        let joined = |frame: &TerminalSurfaceFrame| {
            frame
                .lines
                .iter()
                .map(|line| line.plain_text().trim_end().to_owned())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let final_text = joined(&final_frame);
        let mut cursor = 0usize;
        for token in ["one", "two", "three", "four", "five"] {
            let found = final_text[cursor..].find(token).unwrap_or_else(|| {
                panic!("token {token:?} missing or out of order in {final_text:?}")
            });
            cursor += found + token.len();
        }
        let mid_text = joined(&scrolled_mid);
        assert!(
            mid_text.contains("three"),
            "the mid frame must reflect the grid after the third line: {mid_text:?}"
        );
    }

    fn bounded_tail_keeps_the_truncation_flag(engine: VtEngineKind) {
        let (writer, _reader) = flume::bounded(8);
        let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                pixel_width: 0,
                pixel_height: 0,
            },
            100_000,
            usize::MAX,
            GridBudget::unlimited(),
            writer,
            engine,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        // Retention is bounded by max_live_lines, not by the process budget. A long stream must
        // keep the newest tail and set the flag instead of silently returning a shifted prefix.
        for line in 0..10_000 {
            surface.advance(format!("line {line}\r\n").as_bytes());
        }
        let frame = surface.frame_for_completed_block(64, None, false);
        assert!(
            frame.truncated_before,
            "{engine:?} lost the truncation flag"
        );
        assert!(
            frame.lines.len() <= 64,
            "{engine:?} returned {} rows for a 64-row budget",
            frame.lines.len()
        );
        let last = frame
            .lines
            .last()
            .map_or_else(String::new, |line| line.plain_text().trim_end().to_owned());
        assert!(
            last.contains("line 9999"),
            "{engine:?} tail ended at {last:?}"
        );
    }

    #[test]
    fn long_stream_keeps_the_bounded_local_tail() {
        bounded_tail_keeps_the_truncation_flag(VtEngineKind::Alacritty);
    }

    #[cfg(feature = "vt-ghostty")]
    #[test]
    fn long_stream_keeps_the_bounded_ghostty_tail() {
        bounded_tail_keeps_the_truncation_flag(VtEngineKind::Ghostty);
    }

    #[test]
    fn completed_alternate_screen_block_keeps_only_primary_output_like_warp() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"$ make run\r\n");
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"building project\r\n");
        surface.advance(b"\x1b[?1049h");
        surface.advance(b"\x1b[2J\x1b[HTUI FINAL FRAME");
        let _ = surface.frame_for_viewport();
        surface.advance(b"\x1b[?1049l");

        // Warp never copies the alternate-screen buffer into the finished block: quitting a
        // TUI leaves only what the command printed on the primary screen before taking over
        // the display. The frozen program interface must not survive into the transcript.
        let frame = surface.frame_for_completed_block(100, None, false);
        assert_eq!(frame.block_id, Some(block));
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(plain, vec!["building project".to_owned()]);
        assert!(
            !plain
                .iter()
                .any(|line| line.contains("TUI FINAL FRAME") || line.contains("make run"))
        );
        assert_eq!(frame.output_start_line, 0);
        assert_eq!(frame.output_total_lines, plain.len());
        assert!(!frame.truncated_before);
    }

    #[test]
    fn crashed_alternate_screen_freeze_drops_the_unreachable_tui_surface() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        // A TUI that dies without releasing the screen leaves the primary grid unreachable;
        // the freeze reports bounded output instead of presenting the dead interface.
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[HCRASHED TUI");

        let frame = surface.frame_for_completed_block(100, None, false);
        assert_eq!(frame.block_id, Some(block));
        assert!(frame.lines.is_empty());
        assert!(frame.truncated_before);

        // With a mid-run resize the carried primary output survives the crash.
        let carried_surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = carried_surface.begin_block(block);
        carried_surface.reanchor_block_at_cursor(block);
        carried_surface.advance(b"pre tui log\r\n");
        carried_surface.resize(
            TerminalDimensions {
                cols: 30,
                rows: 6,
                ..TerminalDimensions::default()
            },
            100,
        );
        carried_surface.advance(b"\x1b[?1049h\x1b[2J\x1b[HSTUCK SCREEN");
        let frame = carried_surface.frame_for_completed_block(100, None, false);
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(plain, vec!["pre tui log".to_owned()]);
        assert!(frame.truncated_before);
    }

    #[test]
    fn resize_preserves_streamed_output_of_running_block() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"first line of output\r\nsecond line\r\n");
        surface.advance(b"third line");

        surface.resize(
            TerminalDimensions {
                cols: 12,
                rows: 6,
                ..TerminalDimensions::default()
            },
            100,
        );

        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.block_id, Some(block));
        // Narrowing rewraps history like any real terminal, so logical lines may occupy more
        // physical rows than before; compare on wrap-aware logical units, not raw rows.
        let text = logical_unit_texts(&frame.lines).join("\n");
        assert!(text.contains("first line of output"), "{text}");
        assert!(text.contains("second line"), "{text}");
        assert!(text.contains("third line"), "{text}");
        assert!(!frame.truncated_before);
        assert_eq!(frame.output_start_line, 0);
    }

    #[test]
    fn resize_between_log_phases_still_freezes_full_pre_tui_output() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"early log\r\n");
        surface.resize(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            100,
        );
        surface.advance(b"late log\r\n");
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[HSCREEN UI");
        let _ = surface.frame_for_viewport();
        surface.advance(b"\x1b[?1049l");

        let frame = surface.frame_for_completed_block(100, None, false);
        let plain = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(plain, vec!["early log".to_owned(), "late log".to_owned()]);
        assert!(!plain.iter().any(|line| line.contains("SCREEN UI")));
        assert_eq!(frame.output_total_lines, 2);
        assert!(!frame.truncated_before);
    }

    #[test]
    fn alternate_screen_damage_does_not_corrupt_the_block_anchor() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"$ make run\r\n");
        surface.reanchor_block_at_cursor(block);
        // The TUI redraws deep into the alt grid; its damage rows are alt coordinates
        // (history size zero) and must never fold into the primary-coordinate anchor.
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[H\x1b[5;1HTUI ROW FIVE");

        let state = surface.inner.lock();
        let anchor = state.anchors.get(&block).expect("active anchor");
        assert_eq!(anchor.alt_entry_absolute, Some(1));
        assert_eq!(anchor.min_absolute_line, 1);
        assert_eq!(anchor.max_absolute_line, 1);
        assert_eq!(anchor.geometry_epoch, state.geometry_epoch);
    }

    #[test]
    fn block_snapshot_keeps_model_cells_for_every_glyph_class_like_the_viewport() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 16,
                rows: 4,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance("A✅B🔄C界D".as_bytes());

        // Block frames and viewport frames must agree with the emulator grid: fallback
        // fonts may change which glyph is drawn, never how many cells it occupies. A
        // program padding its rows against modern width tables (rich, Python wcwidth)
        // otherwise loses a column after every fallback-armed emoji.
        let block_widths = surface.frame_for_active_block(100).lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(block_widths.starts_with(&[1, 2, 1, 2, 1, 2, 1]));

        let viewport_widths = surface.frame_for_viewport().lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(viewport_widths.starts_with(&[1, 2, 1, 2, 1, 2, 1]));
    }

    #[test]
    fn completed_block_freeze_keeps_model_cells_too() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 8,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance("A⚡B\r\n".as_bytes());

        let widths = surface.frame_for_completed_block(100, None, false).lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(widths.starts_with(&[1, 2, 1]));
    }

    #[test]
    fn wide_emoji_mid_line_keeps_following_columns_on_the_grid() {
        use unicode_width::UnicodeWidthChar;

        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 12,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        // Grid layout: A@0, 🔥@1(+spacer@2), B@3, |@4 — the pipe must stay at the
        // emulator's column 4, matching what a program assuming a 2-cell emoji expects.
        surface.advance("A🔥B|".as_bytes());

        let line = &surface.frame_for_active_block(100).lines[0];
        let mut columns = Vec::new();
        let mut col = 0usize;
        for run in &line.runs {
            let mut widths = run.cell_widths.iter();
            for (_off, cluster) in
                unicode_segmentation::UnicodeSegmentation::grapheme_indices(run.text.as_str(), true)
            {
                let cells = cluster
                    .chars()
                    .filter(|c| c.width().unwrap_or(0) > 0)
                    .count()
                    .max(1);
                let span: usize = (0..cells)
                    .map(|_| widths.next().map_or(1, |&v| usize::from(v)))
                    .sum();
                if cluster == "|" {
                    columns.push(col);
                }
                col += span;
            }
        }
        assert_eq!(columns, vec![4]);
        assert_eq!(line.plain_text(), "A🔥B|");
    }

    #[test]
    fn exact_width_crlf_does_not_create_a_phantom_physical_row() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 6,
                rows: 4,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"123456\r\nabcdef");

        let frame = surface.frame_for_viewport();
        let rows = frame
            .lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>();
        assert_eq!(rows[0], "123456");
        assert_eq!(rows[1], "abcdef");
        assert!(rows[2].trim().is_empty());
    }

    #[test]
    fn progress_carriage_return_mutates_one_authoritative_row() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        // The echoed command ends with CR/LF before output starts, and the trusted
        // C marker re-anchors the extent onto the first real output row.
        surface.advance(b"$ cmd\r\n");
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"progress 10%\rprogress 90%");
        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.block_id, Some(block));
        assert!(
            frame
                .lines
                .iter()
                .any(|line| line.plain_text().contains("progress 90%"))
        );
        assert!(
            !frame
                .lines
                .iter()
                .any(|line| line.plain_text().contains("progress 10%"))
        );
    }

    #[test]
    fn active_rich_extent_does_not_collapse_during_erase_redraw_phase() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"one\r\ntwo\r\nthree");
        assert_eq!(surface.frame_for_active_block(100).lines.len(), 3);

        // Rich-style refreshes erase rows before writing their replacements. The active block
        // must retain its maximum reached grid extent instead of disappearing for this transport
        // intermediate state.
        surface.advance(b"\r\x1b[2K\x1b[1A\r\x1b[2K");
        let active = surface.frame_for_active_block(100);
        assert_eq!(active.lines.len(), 3);
        assert_eq!(active.lines[0].plain_text(), "one");

        // The immutable boundary is allowed to discard those now-unused blank tail rows.
        let completed = surface.frame_for_completed_block(100, None, false);
        assert_eq!(completed.lines.len(), 1);
        assert_eq!(completed.lines[0].plain_text(), "one");
    }

    #[test]
    fn active_extent_uses_damage_when_chunk_returns_cursor_to_region_top() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"one\r\ntwo\r\nthree\x1b[2A\r");

        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.lines.len(), 3);
        assert_eq!(frame.lines[2].plain_text(), "three");
    }

    #[test]
    fn frame_reports_the_hardware_cursor_cell() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 20,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"hello");
        let frame = surface.frame_for_viewport();
        assert_eq!(frame.cursor, TerminalCursorPosition { row: 0, column: 5 });

        // Crossing the right margin must land the cursor on the wrapped row, still inside
        // the grid — a TUI paints its cursor from this cell verbatim.
        surface.advance(&[b'x'; 25]);
        let wrapped = surface.frame_for_viewport();
        assert_eq!(
            wrapped.cursor,
            TerminalCursorPosition { row: 1, column: 10 }
        );
    }

    #[test]
    fn trailing_painted_spaces_survive_row_trim() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 4,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        // A TUI status bar is drawn as background-colored spaces to the right margin.
        surface.advance(b"hi\x1b[44m   \x1b[0m");
        let frame = surface.frame_for_viewport();
        let last = frame.lines[0].runs.last().expect("painted run");
        assert!(last.text.chars().all(char::is_whitespace));
        assert_eq!(
            last.style.background,
            Some(TerminalColor::Indexed { index: 4 })
        );

        // Unpainted trailing spaces keep disappearing like before.
        surface.advance(b"\r\nplain   ");
        let trimmed = surface.frame_for_viewport();
        let plain = &trimmed.lines[1];
        assert_eq!(
            plain.runs.last().map(|run| run.text.as_str()),
            Some("plain")
        );
    }

    #[test]
    fn trusted_output_reanchor_keeps_the_first_output_row() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 32,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.advance(b"echo command\r\n");
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"first output\r\nsecond output");

        let frame = surface.frame_for_active_block(100);
        let text = frame
            .lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>();
        assert!(text.iter().any(|line| line.contains("first output")));
        assert!(text.iter().any(|line| line.contains("second output")));
        assert!(!text.iter().any(|line| line.contains("echo command")));
    }

    #[test]
    fn terminal_generated_dsr_reply_uses_the_authoritative_model_writer() {
        let (tx, rx) = flume::bounded(4);
        let surface = AlacrittySurface::new_with_writer(TerminalDimensions::default(), 1_000, tx);
        surface.advance(b"\x1b[5n");
        let reply = rx
            .recv_timeout(std::time::Duration::from_millis(50))
            .expect("terminal DSR reply");
        assert_eq!(reply, b"\x1b[0n");
    }

    #[test]
    fn active_frame_is_one_revision_and_reports_truncated_prefix() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 24,
                rows: 3,
                ..TerminalDimensions::default()
            },
            64,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        for index in 0..10 {
            surface.advance(format!("line {index}\r\n").as_bytes());
        }

        let frame = surface.frame_for_active_block(3);
        assert_eq!(frame.revision, surface.revision());
        assert_eq!(frame.block_id, Some(block));
        assert!(frame.truncated_before);
        assert!(frame.output_start_line > 0);
        assert!(frame.lines.len() <= 3);
    }

    #[test]
    fn resize_without_active_block_stays_loss_free_for_the_next_lifecycle() {
        let surface = AlacrittySurface::new(TerminalDimensions::default(), 1_000);
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.resize(
            TerminalDimensions {
                cols: 80,
                rows: 24,
                ..TerminalDimensions::default()
            },
            100,
        );
        // Nothing streamed before the resize, so there is no carry-over and the freshly
        // re-anchored block starts empty instead of reporting dropped lines.
        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.block_id, Some(block));
        assert!(!frame.truncated_before);
        assert_eq!(frame.output_start_line, 0);
    }

    fn frame_plain_lines(surface: &AlacrittySurface, max_live_lines: usize) -> Vec<String> {
        surface
            .frame_for_active_block(max_live_lines)
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect()
    }

    // A streaming program (tail -f, a build log) keeps printing while the user drags the
    // window edge wider. Warp widens the live output immediately; nothing may keep serving
    // rows wrapped at the stale width, and the frozen prefix must not duplicate or drop the
    // seam row that was still in flight when the pty resized.
    #[test]
    fn streaming_output_follows_a_widened_grid_without_stale_clipping() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"marker-before-resize\r\n");
        let _ = surface.frame_for_active_block(200);

        surface.resize(
            TerminalDimensions {
                cols: 80,
                rows: 6,
                pixel_width: 0,
                pixel_height: 0,
            },
            200,
        );
        surface.advance(b"marker-after-resize\r\n");
        let plain = frame_plain_lines(&surface, 200);

        assert!(
            plain
                .iter()
                .any(|line| line.contains("marker-after-resize")),
            "output streamed after widening must appear in frames: {plain:?}"
        );
        assert_eq!(
            plain
                .iter()
                .filter(|line| line.contains("marker-before-resize"))
                .count(),
            1,
            "the carry-over seam must not duplicate pre-resize rows: {plain:?}"
        );
    }

    // Real terminals (and Warp) re-wrap history when the window widens: a line that was
    // hard-wrapped at 40 columns becomes a single physical row at 80. Freezing the old
    // wrap into the transcript is exactly the “clipped at the stale width” regression the
    // user observes against Warp during interactive drags.
    #[test]
    fn widening_unwraps_pre_resize_wrapped_history_like_a_real_terminal() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        let long_line = format!("{}\r\n", "A".repeat(45));
        surface.advance(long_line.as_bytes());
        surface.advance(b"tail-marker\r\n");
        let before = frame_plain_lines(&surface, 200);
        let wrapped_rows = before.iter().filter(|line| line.contains('A')).count();
        assert!(
            wrapped_rows >= 2,
            "the 45-char line must be wrapped at 40 columns first: {before:?}"
        );

        surface.resize(
            TerminalDimensions {
                cols: 80,
                rows: 8,
                pixel_width: 0,
                pixel_height: 0,
            },
            200,
        );
        let after = frame_plain_lines(&surface, 200);
        let unwrapped_rows = after.iter().filter(|line| line.contains('A')).count();
        assert_eq!(
            unwrapped_rows, 1,
            "after widening to 80 columns the same line is one physical row: {after:?}"
        );
        let full_row = after
            .iter()
            .find(|line| line.contains('A'))
            .expect("the long line survives the reflow");
        assert_eq!(
            full_row.len(),
            45,
            "no content may stay clipped at the stale width: {full_row:?}"
        );
    }

    /// Long-lived panes reach the configured scrollback limit; from that point on
    /// `history_size()` stops growing while the grid keeps rotating. Absolute row ids derived
    /// from it then alias different content, and a block anchored before saturation reported a
    /// window that collapsed to the single row under the cursor — the reported "one line that
    /// keeps changing instead of the program log".
    #[test]
    fn saturated_scrollback_keeps_the_running_block_output_visible() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            // Small on purpose: the same state a 100k-line pane reaches after a long session.
            20,
        );
        for index in 0..60 {
            surface.advance(format!("filler line {index:02}\r\n").as_bytes());
        }
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        for index in 0..30 {
            surface.advance(format!("log line {index:02} payload\r\n").as_bytes());
        }

        let plain = frame_plain_lines(&surface, 1_000);
        assert!(
            plain.len() >= 20,
            "a saturated scrollback must not collapse the block window: {} rows ({plain:?})",
            plain.len()
        );
        assert!(
            plain
                .iter()
                .any(|line| line.contains("log line 29 payload")),
            "the newest output row must stay visible: {plain:?}"
        );
        assert!(
            plain
                .iter()
                .any(|line| line.contains("log line 05 payload")),
            "rows streamed earlier in the same block must stay visible: {plain:?}"
        );
        assert!(
            !plain.iter().any(|line| line.contains("filler line")),
            "the block must not claim the previous command's rows: {plain:?}"
        );
    }

    /// A TUI that is force-killed never restores the alternate screen. The next command used to
    /// inherit that alt grid, which has no scrollback at all, so its output collapsed to one row.
    #[test]
    fn a_dead_alternate_screen_does_not_poison_the_next_block() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"before the tui\r\n");
        // The TUI grabs the screen and dies without ever sending `\x1b[?1049l`.
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[H");

        let block = BlockId::new();
        let left_alternate_screen = surface.begin_block(block);
        assert!(
            left_alternate_screen,
            "starting a block on a dead alternate screen must force-leave it"
        );
        surface.reanchor_block_at_cursor(block);
        for index in 0..30 {
            surface.advance(format!("log line {index:02} payload\r\n").as_bytes());
        }

        let frame = surface.frame_for_active_block(1_000);
        assert!(
            !frame.modes.alternate_screen,
            "the primary grid must be active again"
        );
        assert!(
            frame.lines.len() >= 20,
            "the next block must render on the primary grid: {} rows",
            frame.lines.len()
        );
    }

    /// Resizing while a TUI owns the alternate screen reflows the primary grid underneath the
    /// block anchor. The anchor keeps its old geometry epoch, and that stale epoch used to pin
    /// the frame to the single row under the cursor for the rest of the block's life.
    #[test]
    fn resize_during_the_alternate_screen_does_not_collapse_the_running_frame() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"first\r\nsecond\r\nthird\r\n");
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[H");
        surface.advance(b"tui line\r\n");
        surface.resize(
            TerminalDimensions {
                cols: 41,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"\x1b[?1049l");
        for index in 0..30 {
            surface.advance(format!("log line {index:02} payload\r\n").as_bytes());
        }

        let frame = surface.frame_for_active_block(1_000);
        assert!(
            frame.lines.len() > 1,
            "a stale geometry epoch must not collapse the window to {} row(s)",
            frame.lines.len()
        );
        assert!(
            frame.truncated_before,
            "the pre-resize rows are unrecoverable and must be reported as such"
        );
    }

    /// Rich's `Live`/`Progress` redraws its region in place: erase the line, move the cursor up,
    /// rewrite. Such a chunk carries many line feeds and scrolls nothing, but the previous
    /// measurement turned every feed above the last screen row into a scrolled row. With a
    /// saturated scrollback (a tab that has been open for a while) `scroll_total` ran ahead of the
    /// grid, the block window slid up into the scrollback and the running block re-displayed rows it
    /// had already emitted — the reported duplicated rich output. A fresh tab never shows it because
    /// the window has no scrollback to slide into.
    #[test]
    fn a_redrawn_live_region_does_not_repeat_its_rows() {
        use std::fmt::Write as _;

        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 40,
                rows: 12,
                ..TerminalDimensions::default()
            },
            8,
        );
        // Saturate the scrollback exactly like a long-lived pane.
        let mut filler = String::new();
        for index in 0..40 {
            write!(filler, "history-{index}\r\n").expect("writing to a String cannot fail");
        }
        surface.advance(filler.as_bytes());
        let block = BlockId::new();
        let _ = surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);

        // A six-row live region pinned to the bottom of the screen, redrawn twelve times. Each
        // redraw starts on the region's first row and leaves the cursor on the last screen row,
        // which is what made the old chunk-level estimate report five scrolls per redraw.
        for frame_index in 0..12 {
            let mut chunk = String::from("\x1b[7;1H");
            for row in 0..6 {
                chunk.push_str("\x1b[2K");
                write!(chunk, "frame-{frame_index:02} row-{row}").expect("infallible");
                chunk.push_str(if row == 5 { "\r" } else { "\r\n" });
            }
            surface.advance(chunk.as_bytes());
        }

        let frame = surface.frame_for_active_block(1_000);
        let texts: Vec<String> = frame.lines.iter().map(StyledLine::plain_text).collect();
        assert!(
            texts.len() <= 7,
            "the block must hold one live region, not its redraw history: {} rows {texts:?}",
            texts.len()
        );
        let mut seen = std::collections::HashSet::new();
        for text in texts.iter().filter(|text| !text.trim().is_empty()) {
            assert!(
                seen.insert(text.as_str()),
                "a redrawn row was emitted twice: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|text| text.contains("frame-11")),
            "the newest redraw must be the visible one: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("history-")),
            "the block must not claim rows from before its own anchor: {texts:?}"
        );

        // Completion freezes the same extent, so the duplicated rows must not survive into the
        // finished block either.
        let frozen = surface.frame_for_completed_block(1_000, None, false);
        let frozen_texts: Vec<String> = frozen.lines.iter().map(StyledLine::plain_text).collect();
        assert!(
            frozen_texts.len() <= 7,
            "the finished block must freeze one live region: {frozen_texts:?}"
        );
        assert!(
            frozen_texts.iter().any(|text| text.contains("frame-11")),
            "the finished block must keep the last redraw: {frozen_texts:?}"
        );
    }

    #[test]
    fn row_capacity_growth_models_vec_doubling() {
        // These numbers come from `alacritty_terminal`'s `Row::grow` → `Vec::resize_with`.
        assert_eq!(grown_row_capacity(200, 201), 400);
        assert_eq!(grown_row_capacity(200, 268), 400);
        assert_eq!(grown_row_capacity(268, 269), 536);
        assert_eq!(grown_row_capacity(270, 271), 540);
        // Narrowing never releases capacity, which is why the model keeps the high-water value.
        assert_eq!(grown_row_capacity(400, 300), 400);
    }

    #[test]
    fn widening_resize_cuts_history_before_it_costs_more() {
        let budget = 8 * 1024 * 1024;
        let (narrow, _) = budgeted_history(10_000, budget, 200, 50, GridBudget::unlimited());
        let (wide, _) = budgeted_history(10_000, budget, 400, 50, GridBudget::unlimited());
        assert!(wide < narrow, "history must shrink when capacity doubles");
        assert!(narrow * (200 * 24 + 32) <= budget);
        assert!(wide * (400 * 24 + 32) <= budget);
    }

    #[test]
    fn grid_stats_report_capacity_not_just_columns() {
        let surface = AlacrittySurface::new(
            TerminalDimensions {
                cols: 200,
                rows: 40,
                pixel_width: 0,
                pixel_height: 0,
            },
            10_000,
        );
        let before = surface.grid_stats();
        // `resize` keeps the surface unbudgeted here, but the capacity model still moves.
        surface.resize(
            TerminalDimensions {
                cols: 268,
                rows: 40,
                pixel_width: 0,
                pixel_height: 0,
            },
            10_000,
        );
        let after = surface.grid_stats();
        assert_eq!(after.columns, 268);
        assert_eq!(after.row_capacity, 400);
        assert!(after.row_capacity > before.row_capacity);
    }

    #[test]
    #[allow(clippy::format_collect)]
    fn five_wide_panes_all_get_scrollback_instead_of_the_last_three_getting_zero() {
        let mut surfaces = Vec::new();
        let dimensions = TerminalDimensions {
            cols: 200,
            rows: 51,
            pixel_width: 0,
            pixel_height: 0,
        };
        for _ in 0..5 {
            let (writer, _reader) = flume::unbounded();
            surfaces.push(AlacrittySurface::new_budgeted_with_writer(
                dimensions,
                10_000,
                96 * 1024 * 1024,
                GridBudget::global(),
                writer,
            ));
        }
        let payload = (0..2_000)
            .map(|index| format!("row {index}\r\n"))
            .collect::<String>();
        for surface in &surfaces {
            surface.advance(payload.as_bytes());
        }
        let stats = surfaces
            .iter()
            .map(AlacrittySurface::grid_stats)
            .collect::<Vec<_>>();
        for (index, stats) in stats.iter().enumerate() {
            assert!(
                stats.history_rows > 0,
                "pane {index} was starved: {stats:?}"
            );
            assert!(
                stats.history_limit > 0,
                "pane {index} has a zero configured history: {stats:?}"
            );
            assert!(
                stats.reserved_cells > stats.rows * stats.columns,
                "pane {index} reserved only the screen: {stats:?}"
            );
        }
    }

    #[test]
    #[allow(clippy::format_collect)]
    fn live_capture_writes_every_scrolled_row_before_the_ring_rotates() {
        let directory = tempfile::tempdir().expect("tempdir");
        let store = nexus_output_store::OutputStore::open(
            nexus_output_store::OutputStoreConfig::at_path(directory.path().join("output.sqlite3")),
        );
        let block_id = BlockId::new();
        let mut term = Term::new(
            AlacrittyConfig {
                scrolling_history: 1_000,
                ..AlacrittyConfig::default()
            },
            &TerminalSize { cols: 80, rows: 10 },
            SurfaceEvents::default(),
        );
        let mut parser = Processor::new();
        let mut capture = LiveOutputCapture::new(block_id, 0, 80, Arc::clone(&store));
        let payload = (0..300)
            .map(|index| format!("line {index}\r\n"))
            .collect::<String>();
        let scrolled = advance_observing_scroll(
            &mut term,
            &mut parser,
            payload.as_bytes(),
            Some(&mut capture),
            0,
        );
        assert!(scrolled >= 250, "expected the output to scroll: {scrolled}");
        capture.flush();
        assert!(
            capture.captured_lines() >= 250,
            "capture stopped after {} rows",
            capture.captured_lines()
        );
        store.finish_block(
            nexus_output_store::StoredBlockMeta {
                block_id,
                status: "completed".to_owned(),
                command: "seq 1 300".to_owned(),
                ..nexus_output_store::StoredBlockMeta::default()
            },
            300,
            80,
            false,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(line) = store.line(block_id, 0) {
                assert!(
                    line.plain_text().contains("line 0"),
                    "first captured row was {:?}",
                    line.plain_text()
                );
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "captured rows never became readable"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn carriage_return_redraw_captures_only_the_settled_row() {
        // A one-row screen turns the terminating line feed into a scroll, so the progress line
        // leaves the screen exactly once. The old line-feed splitter emitted one row per `\r`
        // rewrite (the "brew upgrade duplicated every line" class); the exact emulator batch must
        // carry only the settled text.
        let directory = tempfile::tempdir().expect("tempdir");
        let store = nexus_output_store::OutputStore::open(
            nexus_output_store::OutputStoreConfig::at_path(directory.path().join("output.sqlite3")),
        );
        let block_id = BlockId::new();
        let mut term = Term::new(
            AlacrittyConfig {
                scrolling_history: 100,
                ..AlacrittyConfig::default()
            },
            &TerminalSize { cols: 80, rows: 1 },
            SurfaceEvents::default(),
        );
        let mut parser = Processor::new();
        let mut capture = LiveOutputCapture::new(block_id, 0, 80, Arc::clone(&store));
        let scrolled = advance_observing_scroll(
            &mut term,
            &mut parser,
            b"10%\r50%\r99%\r\n",
            Some(&mut capture),
            0,
        );
        assert_eq!(scrolled, 1, "only the settled row may enter history");
        capture.flush();
        assert_eq!(capture.captured_lines(), 1);
        store.finish_block(
            nexus_output_store::StoredBlockMeta {
                block_id,
                status: "completed".to_owned(),
                command: "progress".to_owned(),
                ..nexus_output_store::StoredBlockMeta::default()
            },
            1,
            80,
            false,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(line) = store.line(block_id, 0) {
                assert!(
                    line.plain_text().starts_with("99%"),
                    "captured the wrong redraw: {:?}",
                    line.plain_text()
                );
                assert!(!line.plain_text().contains("10%"));
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the settled row never became readable"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    #[allow(clippy::format_collect)]
    fn scroll_up_sequence_captures_the_exact_top_rows() {
        // Cursor-addressed redraws also scroll with `CSI n S`. The batch must be the rows the
        // emulator actually rotated out (row0 from the line feed, then row1..row5 from `CSI 5 S`).
        let directory = tempfile::tempdir().expect("tempdir");
        let store = nexus_output_store::OutputStore::open(
            nexus_output_store::OutputStoreConfig::at_path(directory.path().join("output.sqlite3")),
        );
        let block_id = BlockId::new();
        let mut term = Term::new(
            AlacrittyConfig {
                scrolling_history: 1_000,
                ..AlacrittyConfig::default()
            },
            &TerminalSize { cols: 80, rows: 10 },
            SurfaceEvents::default(),
        );
        let mut parser = Processor::new();
        let mut capture = LiveOutputCapture::new(block_id, 0, 80, Arc::clone(&store));
        let mut payload = (0..10)
            .map(|index| format!("row{index}\r\n"))
            .collect::<String>();
        payload.push_str("\x1b[5S");
        let scrolled = advance_observing_scroll(
            &mut term,
            &mut parser,
            payload.as_bytes(),
            Some(&mut capture),
            0,
        );
        assert_eq!(scrolled, 6, "one line-feed row plus five CSI-S rows");
        capture.flush();
        assert_eq!(capture.captured_lines(), 6);
        store.finish_block(
            nexus_output_store::StoredBlockMeta {
                block_id,
                status: "completed".to_owned(),
                command: "scroll-up".to_owned(),
                ..nexus_output_store::StoredBlockMeta::default()
            },
            6,
            80,
            false,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        for index in 0..6 {
            loop {
                if let Some(line) = store.line(block_id, index) {
                    let text = line.plain_text();
                    assert!(
                        text.starts_with(&format!("row{index}")),
                        "row {index} was captured as {text:?}"
                    );
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "row {index} never became readable"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}
