//! Ghostty-backed terminal surface (iteration 150, ADR 0043).
//!
//! This is the second implementation of the frame contract in [`crate::terminal_surface`]. It owns
//! one `libghostty-vt` terminal per pane and derives block frames from engine scrollback instead of
//! a live row capture:
//!
//! - a block anchor is one monotone absolute row id (`trimmed_total + screen_y`);
//! - the active extent grows from cursor/damage rows, exactly like the alacritty path;
//! - a completed block is materialized once from `anchor..max` via the grid-reference API;
//! - `LiveOutputCapture` is not used: the archive is written from the engine rows at completion.
//!
//! Reflow is engine-owned. A resize freezes the still-resolvable running block into the reflow
//! carry-over, resizes the engine, and re-anchors at the cursor, mirroring the shipping semantics.

use std::collections::HashMap;
use std::sync::Arc;

use nexus_domain::{
    BlockId, MouseTracking, StyledLine, StyledRun, TerminalColor, TerminalDimensions,
    TerminalModes, TerminalPalette, TextStyle,
};
use nexus_vt_engine::{VtColor, VtDirty, VtModes, VtStyle};
use nexus_vt_ghostty::{GhosttyPalette, GhosttyRgb, GhosttyTrackedRef, GhosttyVt};
use parking_lot::Mutex;

use crate::terminal_surface::{
    enter_grid_surface, grid_budget_epoch_now, grid_budget_share, leave_grid_surface,
    reserved_grid_cells,
};
use crate::{
    GridBudget, TerminalCursorPosition, TerminalDamageRow, TerminalDamageSnapshot,
    TerminalGridStats, TerminalSurfaceFrame,
};

/// Maximum number of materialized rows cached per pane while a block is live.
const GHOSTTY_ROW_MEMO_LIMIT: usize = 8 * 1024;

/// Rows per tracked write. Small enough that the tracked bottom row survives pruning even with a
/// modest scrollback, large enough that a fast `seq` does not pay one FFI round-trip per line.
const GHOSTTY_WRITE_CHUNK_LINES: usize = 256;

/// Matches the alacritty path's bounded reply queue.
const GHOSTTY_REPLY_LIMIT: usize = 64;

fn newline_chunks(bytes: &[u8], lines: usize) -> Vec<&[u8]> {
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut seen = 0usize;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            seen += 1;
            if seen >= lines {
                chunks.push(&bytes[start..=index]);
                start = index + 1;
                seen = 0;
            }
        }
    }
    if start < bytes.len() {
        chunks.push(&bytes[start..]);
    }
    if chunks.is_empty() {
        chunks.push(bytes);
    }
    chunks
}

#[derive(Clone)]
pub(crate) struct GhosttySurface {
    inner: Arc<Mutex<GhosttySurfaceState>>,
    replies: Arc<Mutex<Vec<Vec<u8>>>>,
    pty_writer: Option<flume::Sender<Vec<u8>>>,
    /// Test seam: an explicit durable store. The app leaves this unset and uses the process-wide
    /// store installed by `nexus_output_store::install_default`.
    output_store: Option<Arc<nexus_output_store::OutputStore>>,
}

#[derive(Clone, Copy, Debug)]
struct BlockAnchor {
    /// First logical output row. A trusted OSC 133;C boundary may move it down to the exact
    /// output row, but it can never move above [`Self::floor_absolute_line`].
    absolute_line: i64,
    /// Furthest row reached while the block is live.
    max_absolute_line: i64,
    /// Earliest row touched. Bounded below by [`Self::floor_absolute_line`]: the prompt and the
    /// PTY echo of the submitted command are never block output, even when a scroll makes the
    /// engine mark every viewport row dirty.
    min_absolute_line: i64,
    /// First row after the prompt/command row at submit time. Warp models the command as block
    /// chrome, so output can only start at or below this row; without the floor a viewport-wide
    /// damage batch (a screen scroll) collapses the active extent onto the whole visible screen
    /// and the next block "steals" every command above it.
    floor_absolute_line: i64,
    confirmed: bool,
    /// Row of the next prompt recorded at a trusted `OSC 133;A` boundary.
    prompt_absolute_line: Option<i64>,
}

impl BlockAnchor {
    fn at(absolute_line: i64, confirmed: bool) -> Self {
        Self {
            absolute_line,
            max_absolute_line: absolute_line,
            min_absolute_line: absolute_line,
            floor_absolute_line: absolute_line,
            confirmed,
            prompt_absolute_line: None,
        }
    }
}

#[derive(Clone, Debug)]
struct ReflowCarryover {
    block_id: BlockId,
    lines: Vec<StyledLine>,
    truncated_before: bool,
}

/// Streams a running block's rows into the durable output store as they leave the visible grid.
///
/// The ghostty engine keeps only `scrollback_lines` rows, so a block longer than the ring used to
/// lose its whole body: completion could freeze at most the tail, while the timeline still
/// claimed the full line count and painted blank rows for the gap. Capturing history rows as they
/// appear mirrors the alacritty `LiveOutputCapture` and makes the store the only owner of the
/// block's full output.
struct GhosttyLiveCapture {
    block_id: BlockId,
    /// First absolute grid row attributed to the block (the prompt/echo row is excluded).
    anchor_absolute: i64,
    /// First absolute grid row not yet handed to the store.
    next_absolute: i64,
    /// Logical rows handed to (or buffered for) the store. Kept independent of grid coordinates
    /// so a re-anchor or resize cannot restart the block's line numbering.
    next_logical: usize,
    columns: u16,
    pending_start: usize,
    pending: Vec<StyledLine>,
    store: Arc<nexus_output_store::OutputStore>,
}

const LIVE_CAPTURE_FLUSH_LINES: usize = 256;

impl GhosttyLiveCapture {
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
            next_logical: 0,
            columns,
            pending_start: 0,
            pending: Vec::new(),
            store,
        }
    }

    fn captured_lines(&self) -> usize {
        self.next_logical
    }

    fn reanchor(&mut self, anchor_absolute: i64, columns: u16) {
        if anchor_absolute != self.anchor_absolute {
            self.flush();
            self.pending.clear();
            self.anchor_absolute = anchor_absolute;
            // Mirror the alacritty capture: the new anchor defines the window. A downward move
            // (ConPTY submit floor) leaves `next_absolute` ahead of the old rows and the `push`
            // filter still rejects them; an upward move (Unix `C`) starts capturing the rows the
            // old anchor had excluded.
            self.next_absolute = anchor_absolute;
            self.pending_start = self.next_logical;
        }
        self.columns = columns;
    }

    fn push(&mut self, absolute: i64, line: StyledLine) {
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

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let lines = std::mem::take(&mut self.pending);
        self.store
            .append_rows(self.block_id, self.pending_start, self.columns, lines);
    }
}

struct GhosttySurfaceState {
    vt: GhosttyVt,
    /// Requested line ceiling before the global fair share is applied.
    line_limit: usize,
    /// Byte ceiling applied at construction.
    byte_budget: usize,
    budget: GridBudget,
    /// Cells this surface currently owns in the process-wide [`GridBudget`].
    budget_cells: usize,
    /// Last budget epoch applied; a matching epoch skips the rebalance.
    budget_epoch_seen: usize,
    /// History ceiling currently pushed into the engine.
    applied_history_limit: usize,
    /// Rows dropped from the front of scrollback by explicit trims, resize resets or the engine.
    trimmed_total: i64,
    revision: u64,
    active_block: Option<BlockId>,
    anchors: HashMap<BlockId, BlockAnchor>,
    carryover: Option<ReflowCarryover>,
    /// Durable capture for the active block while the output store is enabled.
    live_capture: Option<GhosttyLiveCapture>,
    row_memo: HashMap<i64, Arc<StyledLine>>,
    damage: TerminalDamageSnapshot,
    /// Palette the memoized rows were materialized with; a theme switch clears the memo.
    palette: GhosttyPalette,
    /// Row of the most recent trusted `OSC 133;A` prompt. The command echo and the typed command
    /// share this row in the common shells, so the first output row is `prompt + 1` even when the
    /// block is created after the echo has already scrolled the cursor down.
    last_prompt_absolute_line: Option<i64>,
    /// See `TerminalSurfaceState::boundary_clamps_to_submit_floor`.
    boundary_clamps_to_submit_floor: bool,
}

impl Drop for GhosttySurfaceState {
    fn drop(&mut self) {
        if let Some(mut capture) = self.live_capture.take() {
            capture.flush();
        }
        self.budget.release(self.budget_cells);
        if self.budget.is_global() {
            leave_grid_surface();
        }
    }
}

impl GhosttySurfaceState {
    /// Recompute the fair-share line ceiling after a pane was created or destroyed.
    ///
    /// Only the delta is reserved or released, mirroring the alacritty path. The engine owns the
    /// retained rows, so the accounting is based on the modelled cell count reported by
    /// [`GhosttySurface::grid_stats`]; the scrollback limit is what actually enforces it.
    fn rebalance_grid_budget(&mut self) {
        if !self.budget.is_global() {
            return;
        }
        let columns = usize::from(self.vt.columns()).max(1);
        let screen_rows = usize::from(self.vt.rows()).max(1);
        let share = grid_budget_share(self.budget.limit_cells());
        let fair_history = share
            .saturating_sub(screen_rows.saturating_mul(columns))
            .saturating_div(columns);
        let target = fair_history.min(self.line_limit).max(1);
        let target_cells = reserved_grid_cells(target, screen_rows, columns);
        let over = self.budget_cells > target_cells;
        let under = self.budget_cells < target_cells;
        let epoch = grid_budget_epoch_now();
        // A matching epoch is a cheap no-op only when this pane already sits at its fair share.
        // An under-allocated pane keeps trying on every advance, which is what lets panes created
        // while the budget was full grow as soon as an older pane releases cells.
        if self.budget_epoch_seen == epoch && !over && !under {
            return;
        }
        self.budget_epoch_seen = epoch;

        let mut applied = target;
        if over {
            self.budget
                .release(self.budget_cells.saturating_sub(target_cells));
            self.budget_cells = target_cells;
        } else if under {
            let available = self
                .budget
                .limit_cells()
                .saturating_sub(self.budget.used_cells());
            let affordable = available
                .saturating_div(columns)
                .saturating_sub(screen_rows)
                .max(1);
            let grow = target.min(affordable).max(1);
            let grow_cells = reserved_grid_cells(grow, screen_rows, columns);
            let delta = grow_cells.saturating_sub(self.budget_cells);
            if delta == 0 || self.budget.try_reserve(delta) {
                self.budget_cells = grow_cells;
                applied = grow;
            } else {
                // The process budget is full: clamp hard instead of leaving the requested
                // history unbudgeted. The next advance retries growth.
                applied = 1;
                self.budget_cells = 0;
            }
        }
        if applied != self.applied_history_limit {
            self.vt
                .set_scrollback_limits(applied, self.engine_byte_limit());
            self.applied_history_limit = applied;
        }
    }

    fn engine_byte_limit(&self) -> usize {
        if self.byte_budget == usize::MAX {
            usize::MAX / 2
        } else {
            self.byte_budget.max(1)
        }
    }
}

impl GhosttySurface {
    #[cfg(test)]
    fn with_output_store(mut self, store: Arc<nexus_output_store::OutputStore>) -> Self {
        self.output_store = Some(store);
        self
    }

    pub(crate) fn new(
        dimensions: TerminalDimensions,
        line_limit: usize,
        byte_budget: usize,
        pty_writer: Option<flume::Sender<Vec<u8>>>,
    ) -> Result<Self, nexus_vt_ghostty::GhosttyError> {
        let cols = dimensions.cols.max(2);
        let rows = dimensions.rows.max(1);
        let mut vt = GhosttyVt::new(cols, rows)?;
        let replies: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_queue = Arc::clone(&replies);
        vt.set_reply_sink(Box::new(move |bytes: &[u8]| {
            let mut queue = sink_queue.lock();
            if queue.len() >= GHOSTTY_REPLY_LIMIT {
                tracing::warn!("dropping terminal-generated reply because the queue is full");
                return;
            }
            queue.push(bytes.to_vec());
        }));
        let palette = product_palette();
        vt.set_palette(palette);
        let lines = line_limit.max(1);
        let bytes = if byte_budget == usize::MAX {
            usize::MAX / 2
        } else {
            byte_budget.max(1)
        };
        vt.set_scrollback_limits(lines, bytes);
        Ok(Self {
            replies,
            pty_writer,
            output_store: None,
            inner: Arc::new(Mutex::new(GhosttySurfaceState {
                vt,
                line_limit,
                byte_budget,
                budget: GridBudget::unlimited(),
                budget_cells: 0,
                budget_epoch_seen: 0,
                applied_history_limit: lines,
                trimmed_total: 0,
                revision: 1,
                active_block: None,
                anchors: HashMap::new(),
                carryover: None,
                live_capture: None,
                row_memo: HashMap::new(),
                damage: TerminalDamageSnapshot::default(),
                palette,
                last_prompt_absolute_line: None,
                boundary_clamps_to_submit_floor: false,
            })),
        })
    }

    pub(crate) fn with_budget(self, budget: GridBudget) -> Self {
        {
            let mut state = self.inner.lock();
            state.budget = budget;
            if budget.is_global() && state.budget_epoch_seen == 0 {
                let _epoch = enter_grid_surface();
                // Force the first rebalance: `enter_grid_surface` already bumped the epoch, so a
                // freshly stored epoch would make `rebalance_grid_budget` a no-op.
                state.budget_epoch_seen = 0;
            }
            state.rebalance_grid_budget();
        }
        self
    }

    pub(crate) fn advance(&self, bytes: &[u8]) -> u64 {
        let revision = {
            let mut state = self.inner.lock();
            state.refresh_palette();
            state.rebalance_grid_budget();
            let alt_before = state.vt.alternate_screen();
            let cursor_before = state.cursor_screen_y();
            let scrolled_rows = state.write_tracked(bytes);
            let (dirty, dirty_rows) = state.vt.dirty().unwrap_or((VtDirty::Full, Vec::new()));
            let alt_after = state.vt.alternate_screen();
            let cursor_after = state.cursor_screen_y();
            // A partial report that covers the whole viewport is a redraw/scroll in disguise; it
            // must be treated like `Full` so the block extent stays cursor-bounded.
            let damage_full =
                matches!(dirty, VtDirty::Full) || dirty_rows.len() >= usize::from(state.vt.rows());
            state.damage = damage_from_dirty(dirty, &dirty_rows, state.vt.columns());
            state.invalidate_damage(&dirty_rows);
            state.update_extent(
                dirty_rows.iter().copied(),
                cursor_after,
                alt_before,
                alt_after,
                cursor_before,
                scrolled_rows,
                damage_full,
            );
            state.revision = state.revision.wrapping_add(1).max(1);
            state.revision
        };
        self.flush_replies();
        revision
    }

    /// Drain terminal-generated replies outside the model lock, like the alacritty path.
    fn flush_replies(&self) {
        let replies = std::mem::take(&mut *self.replies.lock());
        if let Some(writer) = &self.pty_writer {
            for reply in replies {
                if writer.send(reply).is_err() {
                    break;
                }
            }
        }
    }

    pub(crate) fn begin_block(&self, block_id: BlockId) -> bool {
        let mut state = self.inner.lock();
        state.refresh_palette();
        let left_alternate_screen = if state.vt.alternate_screen() {
            // A force-killed TUI never restores the primary screen. Leave it before anchoring, the
            // same "force-leave at block completion" contract the shipping surface applies.
            state.vt.write(b"\x1b[?1049l");
            state.damage = TerminalDamageSnapshot::default();
            true
        } else {
            false
        };
        let cursor = state.cursor_screen_y();
        let cursor_absolute = state.trimmed_total.saturating_add(cursor);
        // The block starts at the first output row, i.e. the row after the prompt/echo row. The
        // cursor at submit time is not reliable: the composer writes the command into the shell's
        // line editor, so by the time the block is created the echo may already have scrolled the
        // cursor onto the first output row (or further). The last trusted `A` marker names the
        // prompt row exactly; the `C` marker confirmation can still move the anchor down to the
        // real output row for shells that echo the command on a separate line.
        let anchor_line = state
            .last_prompt_absolute_line
            .filter(|prompt| *prompt >= state.trimmed_total && *prompt <= cursor_absolute)
            .map_or(cursor_absolute.saturating_add(1), |prompt| {
                prompt.saturating_add(1)
            });
        // The prompt row is consumed by this block. A queued command submitted before the shell
        // draws its next `A` marker must fall back to the cursor, not reuse a stale prompt row.
        state.last_prompt_absolute_line = None;
        state.active_block = Some(block_id);
        state
            .anchors
            .insert(block_id, BlockAnchor::at(anchor_line, false));
        state.carryover = None;
        state.live_capture = self
            .output_store
            .clone()
            .or_else(|| nexus_output_store::global().cloned())
            .filter(|store| store.is_enabled())
            .map(|store| {
                GhosttyLiveCapture::new(
                    block_id,
                    anchor_line,
                    state.vt.columns(),
                    Arc::clone(&store),
                )
            });
        left_alternate_screen
    }

    pub(crate) fn reanchor_block_at_cursor(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        let clamp = state.boundary_clamps_to_submit_floor;
        state.reanchor(block_id, true, clamp);
    }

    pub(crate) fn set_boundary_clamps_to_submit_floor(&self, value: bool) {
        self.inner.lock().boundary_clamps_to_submit_floor = value;
    }

    #[must_use]
    pub(crate) fn boundary_clamps_to_submit_floor(&self) -> bool {
        self.inner.lock().boundary_clamps_to_submit_floor
    }

    /// Record the next prompt's row at a trusted `OSC 133;A` boundary.
    pub(crate) fn note_prompt_row_at_cursor(&self) {
        let mut state = self.inner.lock();
        let prompt_absolute = state.trimmed_total.saturating_add(state.cursor_screen_y());
        state.last_prompt_absolute_line = Some(prompt_absolute);
        let Some(block_id) = state.active_block else {
            return;
        };
        if let Some(anchor) = state.anchors.get_mut(&block_id) {
            anchor.prompt_absolute_line = Some(prompt_absolute);
        }
    }

    pub(crate) fn confirm_active_block_output_boundary_at_cursor(&self) -> bool {
        let mut state = self.inner.lock();
        let Some(block_id) = state.active_block else {
            return false;
        };
        if state
            .anchors
            .get(&block_id)
            .is_some_and(|anchor| anchor.confirmed)
        {
            return false;
        }
        let clamp = state.boundary_clamps_to_submit_floor;
        state.reanchor(block_id, true, clamp);
        true
    }

    /// Rows of the active block already handed to the durable store, plus their column geometry.
    ///
    /// The capture is flushed first so the completion path can append only the rows the store does
    /// not have yet: the writer processes `Append` before the `Finish` that follows this call.
    pub(crate) fn capture_progress(&self, block_id: BlockId) -> Option<(usize, u16)> {
        let mut state = self.inner.lock();
        let capture = state.live_capture.as_mut()?;
        if capture.block_id != block_id {
            return None;
        }
        capture.flush();
        Some((capture.captured_lines(), capture.columns))
    }

    pub(crate) fn finish_block(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        state.anchors.remove(&block_id);
        if let Some(mut capture) = state.live_capture.take() {
            capture.flush();
        }
        if state.active_block == Some(block_id) {
            state.active_block = None;
        }
        if state
            .carryover
            .as_ref()
            .is_some_and(|carry| carry.block_id == block_id)
        {
            state.carryover = None;
        }
        state.row_memo.clear();
    }

    pub(crate) fn resize(&self, dimensions: TerminalDimensions, max_live_lines: usize) -> u64 {
        let mut state = self.inner.lock();
        let cols = dimensions.cols.max(2);
        let rows = dimensions.rows.max(1);
        if state.vt.columns() == cols && state.vt.rows() == rows {
            return state.revision;
        }
        state.plan_carryover(max_live_lines);
        // A reflow rebases every absolute row id, so the capture window cannot survive it. Flush
        // what was already attributed to the block; the completion path keeps the carry-over.
        if let Some(mut capture) = state.live_capture.take() {
            capture.flush();
        }
        if let Err(error) = state.vt.resize(cols, rows) {
            tracing::warn!(%error, "libghostty-vt resize failed");
            return state.revision;
        }
        // Reflow changes the history shape, so absolute ids are rebased for the new generation.
        state.trimmed_total = 0;
        state.last_prompt_absolute_line = None;
        state.row_memo.clear();
        state.damage = TerminalDamageSnapshot {
            full: true,
            rows: Vec::new(),
        };
        if let Some(block_id) = state.active_block
            && !state.vt.alternate_screen()
        {
            state.reanchor(block_id, false, false);
        }
        state.rebalance_grid_budget();
        state.revision = state.revision.wrapping_add(1).max(1);
        state.revision
    }

    pub(crate) fn revision(&self) -> u64 {
        self.inner.lock().revision
    }

    pub(crate) fn active_block(&self) -> Option<BlockId> {
        self.inner.lock().active_block
    }

    pub(crate) fn dimensions(&self) -> TerminalDimensions {
        let state = self.inner.lock();
        TerminalDimensions {
            cols: state.vt.columns(),
            rows: state.vt.rows(),
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    pub(crate) fn grid_stats(&self) -> TerminalGridStats {
        let state = self.inner.lock();
        let history = state.vt.scrollback_rows();
        let columns = usize::from(state.vt.columns());
        TerminalGridStats {
            rows: usize::from(state.vt.rows()),
            columns,
            history_rows: history,
            history_limit: state.line_limit,
            budget_share_cells: grid_budget_share(state.budget.limit_cells()),
            row_capacity: columns,
            reserved_cells: history
                .saturating_add(usize::from(state.vt.rows()))
                .saturating_mul(columns),
            row_memo_entries: state.row_memo.len(),
        }
    }

    pub(crate) fn clear_row_memo(&self) {
        self.inner.lock().row_memo.clear();
    }

    pub(crate) fn trim_history(&self, keep_lines: usize) -> usize {
        let mut state = self.inner.lock();
        if state.vt.alternate_screen() {
            return state.vt.scrollback_rows();
        }
        let before = state.vt.scrollback_rows();
        let keep = keep_lines.min(state.line_limit).max(1);
        if keep >= before {
            return before;
        }
        let byte_budget = state.engine_byte_limit();
        state.vt.set_scrollback_limits(keep, byte_budget);
        let after = state.vt.scrollback_rows();
        let dropped = before.saturating_sub(after);
        state.trimmed_total = state
            .trimmed_total
            .saturating_add(i64::try_from(dropped).unwrap_or(i64::MAX));
        let trimmed_total = state.trimmed_total;
        if state
            .last_prompt_absolute_line
            .is_some_and(|prompt| prompt < trimmed_total)
        {
            state.last_prompt_absolute_line = None;
        }
        state
            .row_memo
            .retain(|absolute, _| *absolute >= trimmed_total);
        after
    }

    pub(crate) fn frame_for_active_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        active_block_frame_locked(&mut state, max_live_lines)
    }

    pub(crate) fn try_frame_for_active_block(
        &self,
        max_live_lines: usize,
    ) -> Option<TerminalSurfaceFrame> {
        let mut state = self.inner.try_lock()?;
        Some(active_block_frame_locked(&mut state, max_live_lines))
    }

    pub(crate) fn frame_for_completed_block(
        &self,
        max_live_lines: usize,
        prompt_cells: Option<usize>,
        prompt_under_cursor: bool,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        state.refresh_palette();
        let damage = std::mem::take(&mut state.damage);
        let revision = state.revision;
        let block_id = state.active_block;
        let alt_active = state.vt.alternate_screen();
        let anchor = block_id.and_then(|block_id| state.anchors.get(&block_id).copied());
        let Some(anchor) = anchor else {
            let lines = state.viewport_lines();
            return state.frame_from_lines(lines, 0, false, revision, block_id, damage);
        };
        let mut anchor = anchor;
        if prompt_under_cursor {
            // Deferred-completion settle path (ConPTY): the stored A row predates the output
            // rows, so the row under the cursor is the prompt drawn after them. It must win
            // over the stale anchor, otherwise the unconditional clamp drops the whole body.
            anchor.prompt_absolute_line =
                Some(state.trimmed_total.saturating_add(state.cursor_screen_y()));
        } else if anchor.prompt_absolute_line.is_none()
            && prompt_cells.is_some_and(|cells| {
                usize::from(state.vt.cursor().unwrap_or_default().column) == cells
            })
        {
            // Fallback for classic/third-party integrations with no trusted A in this batch.
            // The row under the cursor holds the next prompt, so stop one row above it.
            anchor.prompt_absolute_line =
                Some(state.trimmed_total.saturating_add(state.cursor_screen_y()));
        }
        if let Some(prompt_absolute) = anchor.prompt_absolute_line {
            // The trusted A boundary names the next prompt row exactly. Clamp even below the
            // extent floor: a one-line empty-output command puts C and A on the same row and
            // must freeze with no body instead of keeping the prompt row.
            anchor.max_absolute_line = anchor
                .max_absolute_line
                .min(prompt_absolute.saturating_sub(1));
        }
        if alt_active {
            // Crash path: the primary grid is behind the active alternate buffer. Only the
            // carry-over captured at the last resize is attributable to this block.
            let carry = state
                .carryover
                .take()
                .filter(|carry| Some(carry.block_id) == block_id);
            let (lines, truncated) = carry.map_or((Vec::new(), true), |carry| (carry.lines, true));
            return state.frame_from_lines(lines, 0, truncated, revision, block_id, damage);
        }
        // A prompt anchor is authoritative: do not extend the range back down to the cursor,
        // which sits on the prompt row it excludes. Only the legacy no-anchor path uses the
        // cursor row to keep an unterminated output row.
        let end = if anchor.prompt_absolute_line.is_some() {
            anchor.max_absolute_line
        } else {
            anchor
                .max_absolute_line
                .max(state.trimmed_total.saturating_add(state.cursor_screen_y()))
        };
        let start = anchor.min_absolute_line;
        let (mut lines, first_absolute, mut truncated) =
            state.snapshot_range(start, end, max_live_lines, true);
        if let Some(carry) = state
            .carryover
            .take()
            .filter(|carry| Some(carry.block_id) == block_id)
        {
            let mut merged = carry.lines;
            merged.extend(lines);
            lines = merged;
            truncated |= carry.truncated_before;
        }
        let output_start_line =
            usize::try_from((first_absolute - anchor.absolute_line).max(0)).unwrap_or(usize::MAX);
        state.frame_from_lines(
            lines,
            output_start_line,
            truncated,
            revision,
            block_id,
            damage,
        )
    }

    pub(crate) fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        viewport_frame_locked(&mut state)
    }

    pub(crate) fn try_frame_for_viewport(&self) -> Option<TerminalSurfaceFrame> {
        let mut state = self.inner.try_lock()?;
        Some(viewport_frame_locked(&mut state))
    }
}

fn viewport_frame_locked(state: &mut GhosttySurfaceState) -> TerminalSurfaceFrame {
    state.refresh_palette();
    let damage = std::mem::take(&mut state.damage);
    let lines = state.viewport_lines();
    let revision = state.revision;
    let block_id = state.active_block;
    state.frame_from_lines(lines, 0, false, revision, block_id, damage)
}

fn active_block_frame_locked(
    state: &mut GhosttySurfaceState,
    max_live_lines: usize,
) -> TerminalSurfaceFrame {
    state.refresh_palette();
    let damage = std::mem::take(&mut state.damage);
    let revision = state.revision;
    let block_id = state.active_block;
    let alt_active = state.vt.alternate_screen();
    if alt_active || block_id.is_none() {
        let lines = state.viewport_lines();
        return state.frame_from_lines(lines, 0, false, revision, block_id, damage);
    }
    let block_id = block_id.expect("checked above");
    let anchor = state.anchors.get(&block_id).copied();
    let Some(anchor) = anchor else {
        let lines = state.viewport_lines();
        return state.frame_from_lines(lines, 0, false, revision, Some(block_id), damage);
    };
    let end = anchor
        .max_absolute_line
        .max(state.trimmed_total.saturating_add(state.cursor_screen_y()));
    let start = anchor.min_absolute_line;
    let (mut lines, first_absolute, mut truncated) =
        state.snapshot_range(start, end, max_live_lines, false);
    // A resize freezes the pre-reflow rows into the carry-over. Keep showing them while the block
    // runs; without this the live block looked truncated to the rows written after the drag.
    if let Some((carry_lines, carry_truncated)) = state
        .carryover
        .as_ref()
        .filter(|carry| carry.block_id == block_id)
        .map(|carry| (carry.lines.clone(), carry.truncated_before))
    {
        let mut merged = carry_lines;
        merged.extend(lines);
        let limit = max_live_lines.max(1);
        let excess = merged.len().saturating_sub(limit);
        if excess > 0 {
            merged.drain(0..excess);
        }
        lines = merged;
        truncated |= carry_truncated || excess > 0;
    }
    let output_start_line =
        usize::try_from((first_absolute - anchor.absolute_line).max(0)).unwrap_or(usize::MAX);
    state.frame_from_lines(
        lines,
        output_start_line,
        truncated,
        revision,
        Some(block_id),
        damage,
    )
}

impl GhosttySurfaceState {
    /// Keep the engine palette in sync with the active theme without re-materializing unchanged
    /// rows. Alacritty stores color indices and resolves them per frame; Ghostty stores colors in
    /// the style table, so a theme switch has to be pushed into the engine.
    fn refresh_palette(&mut self) {
        let palette = product_palette();
        if palette == self.palette {
            return;
        }
        self.palette = palette;
        self.vt.set_palette(palette);
        self.row_memo.clear();
    }

    /// Feed one PTY batch, splitting it at newline boundaries so a single write cannot scroll
    /// more rows than the history keeps. The tracked bottom row is an absolute screen coordinate:
    /// it only moves when rows are dropped from the front of scrollback, so its delta is the
    /// number of rows the ring trimmed. A scroll that does not trim grows `scrollback_rows`
    /// instead; at the cap every appended row evicts one, so both terms count the same scroll.
    ///
    /// Returns how many rows the primary screen scrolled during the batch. A scroll makes the
    /// engine mark the whole viewport dirty; callers must not interpret those rows as output
    /// written above the command anchor.
    fn write_tracked(&mut self, bytes: &[u8]) -> usize {
        if self.vt.alternate_screen() {
            self.vt.write(bytes);
            return 0;
        }
        let mut scrolled_total = 0usize;
        // Never write more rows in one chunk than half the history ring: a chunk that overflows
        // the ring evicts rows it just wrote, and the durable capture can no longer read them.
        let chunk_lines = GHOSTTY_WRITE_CHUNK_LINES
            .min(self.applied_history_limit.max(1).saturating_div(2).max(1));
        for chunk in newline_chunks(bytes, chunk_lines) {
            if self.vt.alternate_screen() {
                self.vt.write(chunk);
                continue;
            }
            let history_before = self.vt.scrollback_rows();
            let bottom = history_before
                .saturating_add(usize::from(self.vt.rows()))
                .saturating_sub(1);
            let total_before = self.vt.total_rows();
            let bottom = bottom.min(total_before.saturating_sub(1));
            let tracked = self.vt.track_screen_point(0, bottom).ok();
            let before_y = tracked.as_ref().and_then(GhosttyTrackedRef::screen_point);
            // Capture the rows that this chunk is about to evict while the engine still has them.
            // The ring can hold fewer rows than one chunk writes, so a post-write capture alone
            // silently dropped the head of a fast block.
            self.capture_history_rows();
            self.vt.write(chunk);
            if self.vt.alternate_screen() {
                // The chunk switched to the alternate screen (or is still in it): primary
                // history is not the active screen's row space, so trim accounting is skipped.
                continue;
            }
            let history_after = self.vt.scrollback_rows();
            let after_y = tracked.as_ref().and_then(GhosttyTrackedRef::screen_point);
            // The tracked point is the newest content row (the bottom viewport row). It only moves
            // up when rows are evicted from the front of history, so its delta *is* the evicted
            // count. History can also shrink by a whole page in the same write, and adding
            // `history_before - history_after` on top of the tracked delta double-counted every
            // page eviction: a 60 000-row `seq` advanced the trim base to ~79 000, which inflated
            // every absolute row id and made the timeline claim ~1.8x the real line count.
            let (appended, trimmed) =
                if let (Some((_, before)), Some((_, after))) = (before_y, after_y) {
                    let moved = usize::try_from(before.saturating_sub(after)).unwrap_or(usize::MAX);
                    (moved, moved)
                } else {
                    // The tracked row itself was evicted (page-granular eviction after a scroll),
                    // so the tracked delta is unavailable and the history delta is the only
                    // surviving signal. `appended` keeps its old meaning for the scroll count.
                    let added = history_after.saturating_sub(history_before);
                    (added, history_before.saturating_sub(history_after))
                };
            // A scroll grows history when the ring is below its cap, so the tracked delta alone
            // undercounts the scroll; the two terms together are the real scroll count.
            let mut scrolled = history_after
                .saturating_sub(history_before)
                .saturating_add(appended);
            if scrolled == 0 && before_y.is_some() && after_y.is_none() {
                // A page-granular eviction dropped the tracked row, which only happens after the
                // screen scrolled; the shrunken history hides the count, so record the fact.
                scrolled = 1;
            }
            scrolled_total = scrolled_total.saturating_add(scrolled);
            if trimmed > 0 {
                self.trimmed_total = self
                    .trimmed_total
                    .saturating_add(i64::try_from(trimmed).unwrap_or(i64::MAX));
                self.row_memo
                    .retain(|absolute, _| *absolute >= self.trimmed_total);
                if self
                    .last_prompt_absolute_line
                    .is_some_and(|prompt| prompt < self.trimmed_total)
                {
                    self.last_prompt_absolute_line = None;
                }
            }
            self.capture_history_rows();
        }
        scrolled_total
    }

    /// Hand every history row the active block produced since the previous chunk to the durable
    /// store. History rows are immutable and already off-screen, so capturing them here cannot
    /// duplicate a row that the live frame may still rewrite.
    fn capture_history_rows(&mut self) {
        let Some(mut capture) = self.live_capture.take() else {
            return;
        };
        let trimmed = self.trimmed_total;
        let history = i64::try_from(self.vt.scrollback_rows()).unwrap_or(i64::MAX);
        let end = trimmed.saturating_add(history);
        // A trim outside the capture window (explicit history trim, reflow) can move the retained
        // start past the next row. Skip the gap instead of stalling on rows the engine no longer
        // has; the completion path reports the block as truncated when that happened.
        if capture.next_absolute < trimmed {
            capture.next_absolute = trimmed;
        }
        let start = capture.next_absolute;
        if start < end {
            let screen_start = usize::try_from(start - trimmed).unwrap_or(usize::MAX);
            let screen_end = usize::try_from(end - trimmed)
                .unwrap_or(usize::MAX)
                .saturating_sub(1);
            if let Ok(rows) = self.vt.rows_in_screen_range(screen_start, screen_end) {
                for (screen_y, row) in rows {
                    let absolute =
                        trimmed.saturating_add(i64::try_from(screen_y).unwrap_or(i64::MAX));
                    capture.push(absolute, styled_line(&row));
                }
            }
        }
        self.live_capture = Some(capture);
    }

    fn cursor_screen_y(&self) -> i64 {
        let cursor = self.vt.cursor().unwrap_or_default();
        i64::try_from(self.vt.scrollback_rows())
            .unwrap_or(i64::MAX)
            .saturating_add(i64::from(cursor.row))
    }

    fn invalidate_damage(&mut self, viewport_rows: &[u16]) {
        let history = self.vt.scrollback_rows();
        let mut damaged = Vec::with_capacity(viewport_rows.len());
        for row in viewport_rows {
            let absolute = self
                .trimmed_total
                .saturating_add(i64::try_from(history).unwrap_or(i64::MAX))
                .saturating_add(i64::from(*row));
            damaged.push(absolute);
        }
        for absolute in &damaged {
            self.row_memo.remove(absolute);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_extent(
        &mut self,
        damaged_rows: impl Iterator<Item = u16>,
        cursor_after: i64,
        alt_before: bool,
        alt_after: bool,
        cursor_before: i64,
        scrolled_rows: usize,
        damage_full: bool,
    ) {
        let Some(block_id) = self.active_block else {
            return;
        };
        let trimmed_total = self.trimmed_total;
        let history = self.vt.scrollback_rows();
        let cursor_absolute = trimmed_total.saturating_add(cursor_after);
        let mut min = cursor_absolute;
        let mut max = cursor_absolute;
        // A full damage report (startup resize/reflow or a screen clear) marks the whole viewport,
        // not the rows this write produced. A scroll does the same. In both cases the cursor is the
        // only trustworthy bound: folding the viewport in made a running block own the blank rows
        // down to the bottom of the screen, so its short output looked top-aligned and the list
        // reserved a large empty tail.
        let trust_damage_rows = !damage_full && scrolled_rows == 0;
        if trust_damage_rows {
            for row in damaged_rows {
                let absolute = trimmed_total
                    .saturating_add(i64::try_from(history).unwrap_or(i64::MAX))
                    .saturating_add(i64::from(row));
                min = min.min(absolute);
                max = max.max(absolute);
            }
        }
        // A write that scrolled necessarily reached the bottom row, but a scroll changes the
        // viewport pin, which forces the engine to report FULL damage, so the rows above cannot be
        // trusted. A bottom-anchored in-place frame (Homebrew's six-row download queue) scrolls
        // while it rewrites its own rows and then parks the cursor back on the first one; the
        // cursor alone therefore stops at the top of the frame and the rows below never enter the
        // extent. The post-write bottom row is the highest row the frame touched: extend to it,
        // but do not fold the whole viewport in — that made short blocks own a large blank tail.
        if scrolled_rows > 0 {
            let bottom = trimmed_total
                .saturating_add(i64::try_from(history).unwrap_or(i64::MAX))
                .saturating_add(i64::from(self.vt.rows()).saturating_sub(1));
            max = max.max(bottom);
        }
        let Some(anchor) = self.anchors.get_mut(&block_id) else {
            return;
        };
        let _ = (alt_before, cursor_before);
        if alt_after {
            // Alternate-screen coordinates have no primary history; folding them into the primary
            // extent is what used to corrupt finished TUI blocks.
            return;
        }
        // On a scroll the engine marks every viewport row dirty, including the blank rows below
        // the cursor; folding that range into the extent made a running block own the rest of
        // the screen. Only the cursor and the bottom row computed above are trustworthy bounds.
        anchor.max_absolute_line = anchor.max_absolute_line.max(max);
        // A screen scroll marks the entire viewport dirty. Those rows were already on screen
        // above the command; they are not output of this block. Only an in-place redraw (no
        // scroll) can legitimately have touched a row earlier than the previous minimum, and
        // even then the prompt/command row is chrome, never output.
        if scrolled_rows == 0 {
            let in_place_min = min.max(anchor.floor_absolute_line);
            anchor.min_absolute_line = anchor.min_absolute_line.min(in_place_min);
        }
        anchor.min_absolute_line = anchor
            .min_absolute_line
            .max(anchor.floor_absolute_line)
            .min(anchor.absolute_line);
    }

    fn reanchor(&mut self, block_id: BlockId, confirmed: bool, clamp_to_submit_floor: bool) {
        let cursor = self.cursor_screen_y();
        let candidate = self.trimmed_total.saturating_add(cursor);
        let existing = self.anchors.get(&block_id).copied();
        // A confirmed `C` keeps the submit floor that protects a ConPTY prompt. The unconfirmed
        // call is the reflow path: the old absolute indices are gone (`trimmed_total` resets), so
        // the new generation starts at the cursor and the pre-resize rows live in the carry-over.
        let floor = if confirmed {
            existing.map_or(candidate, |anchor| anchor.floor_absolute_line)
        } else {
            candidate
        };
        // ConPTY can deliver the marker before the echoed rows, so the submit floor keeps the
        // prompt row out. Unix shells emit `C` after the line editor is finished; there a
        // transient prompt redraw may move the cursor above the submit anchor, and the cursor at
        // the marker is still the exact first output row.
        let absolute = if clamp_to_submit_floor {
            candidate.max(floor)
        } else {
            candidate
        };
        let anchor = match existing {
            Some(mut anchor) => {
                anchor.absolute_line = absolute;
                anchor.max_absolute_line = anchor.max_absolute_line.max(absolute);
                // The start is always the confirmed boundary or, on reflow, the cursor. Keeping
                // the earlier minimum across a resize pointed it into reflowed prompt rows and
                // duplicated the carry-over at completion.
                anchor.min_absolute_line = absolute;
                anchor.floor_absolute_line = floor;
                anchor.confirmed = confirmed;
                anchor
            }
            None => BlockAnchor {
                absolute_line: absolute,
                max_absolute_line: absolute,
                min_absolute_line: absolute,
                floor_absolute_line: floor,
                confirmed,
                prompt_absolute_line: None,
            },
        };
        self.anchors.insert(block_id, anchor);
        self.active_block = Some(block_id);
        if let Some(capture) = self.live_capture.as_mut()
            && capture.block_id == block_id
        {
            capture.reanchor(anchor.absolute_line, self.vt.columns());
        }
    }

    fn plan_carryover(&mut self, max_live_lines: usize) {
        let Some(block_id) = self.active_block else {
            return;
        };
        if self.vt.alternate_screen() {
            return;
        }
        let Some(anchor) = self.anchors.get(&block_id).copied() else {
            return;
        };
        let end = anchor
            .max_absolute_line
            .max(self.trimmed_total.saturating_add(self.cursor_screen_y()));
        let (lines, _first, truncated) =
            self.snapshot_range(anchor.min_absolute_line, end, max_live_lines.max(1), false);
        // A drag resizes several times. After the first reflow the anchor starts at the cursor,
        // so each capture holds only the rows written since the previous resize; appending keeps
        // the earlier output instead of dropping it on every step.
        if let Some(carry) = self
            .carryover
            .as_mut()
            .filter(|carry| carry.block_id == block_id)
        {
            let mut merged = std::mem::take(&mut carry.lines);
            merged.extend(lines);
            let limit = max_live_lines.max(1);
            let excess = merged.len().saturating_sub(limit);
            if excess > 0 {
                merged.drain(0..excess);
            }
            carry.lines = merged;
            carry.truncated_before |= truncated || excess > 0;
            return;
        }
        self.carryover = Some(ReflowCarryover {
            block_id,
            lines,
            truncated_before: truncated,
        });
    }

    fn viewport_lines(&mut self) -> Vec<StyledLine> {
        let rows = self.vt.viewport_rows().unwrap_or_default();
        rows.iter().map(styled_line).collect()
    }

    /// Materialize an absolute row range, keeping only the tail when it exceeds `max_lines`.
    fn snapshot_range(
        &mut self,
        start: i64,
        end: i64,
        max_lines: usize,
        trim_trailing_blank_rows: bool,
    ) -> (Vec<StyledLine>, i64, bool) {
        if max_lines == 0 {
            return (Vec::new(), start, false);
        }
        let retained_start = self.trimmed_total;
        let total = i64::try_from(self.vt.total_rows()).unwrap_or(i64::MAX);
        let last_absolute = retained_start.saturating_add(total).saturating_sub(1);
        let end = end.min(last_absolute).max(retained_start);
        let earliest = retained_start;
        let truncated_start = start < earliest;
        let requested_start = start.max(earliest);
        let bounded_start = end
            .saturating_sub(i64::try_from(max_lines.saturating_sub(1)).unwrap_or(i64::MAX))
            .max(requested_start);
        let truncated = truncated_start || bounded_start > requested_start;
        let screen_start = usize::try_from(bounded_start - retained_start).unwrap_or(usize::MAX);
        let screen_end = usize::try_from(end - retained_start).unwrap_or(usize::MAX);
        let scrollback = self.vt.scrollback_rows();
        let mut lines = Vec::with_capacity(screen_end.saturating_sub(screen_start) + 1);
        // The render state captures the viewport plus up to 65 535 overscan rows above it in one
        // pass. Use that bulk path whenever the requested window is reachable; the per-row grid
        // reference path remains for ranges deeper than the overscan cap.
        let bulk_reachable = screen_end < scrollback.saturating_add(usize::from(self.vt.rows()))
            && screen_start.saturating_add(usize::from(u16::MAX)) >= scrollback;
        let mut used_bulk = false;
        if bulk_reachable
            && let Ok(rows) = self.vt.rows_in_screen_range(screen_start, screen_end)
            && !rows.is_empty()
        {
            used_bulk = true;
            for (screen_y, row) in rows {
                let absolute =
                    retained_start.saturating_add(i64::try_from(screen_y).unwrap_or(i64::MAX));
                let line = if let Some(cached) = self.row_memo.get(&absolute) {
                    (**cached).clone()
                } else {
                    let line = styled_line(&row);
                    if self.row_memo.len() >= GHOSTTY_ROW_MEMO_LIMIT {
                        self.row_memo.clear();
                    }
                    // Only rows in immutable history are safe to cache; the visible viewport is
                    // invalidated by damage above.
                    if screen_y < scrollback {
                        self.row_memo.insert(absolute, Arc::new(line.clone()));
                    }
                    line
                };
                lines.push(line);
            }
        }
        if !used_bulk {
            for screen_y in screen_start..=screen_end {
                let absolute =
                    retained_start.saturating_add(i64::try_from(screen_y).unwrap_or(i64::MAX));
                if let Some(cached) = self.row_memo.get(&absolute) {
                    lines.push((**cached).clone());
                    continue;
                }
                let Ok(row) = self.vt.screen_row(screen_y) else {
                    continue;
                };
                let line = styled_line(&row);
                if self.row_memo.len() >= GHOSTTY_ROW_MEMO_LIMIT {
                    self.row_memo.clear();
                }
                // Only rows in immutable history are safe to cache; the visible viewport is
                // invalidated by damage above.
                if absolute
                    < retained_start.saturating_add(
                        i64::try_from(self.vt.scrollback_rows()).unwrap_or(i64::MAX),
                    )
                {
                    self.row_memo.insert(absolute, Arc::new(line.clone()));
                }
                lines.push(line);
            }
        }
        if trim_trailing_blank_rows {
            while lines
                .last()
                .is_some_and(|line| line.runs.iter().all(|run| run.text.trim().is_empty()))
            {
                lines.pop();
            }
        }
        (lines, bounded_start, truncated)
    }

    fn frame_from_lines(
        &self,
        lines: Vec<StyledLine>,
        output_start_line: usize,
        truncated_before: bool,
        revision: u64,
        block_id: Option<BlockId>,
        damage: TerminalDamageSnapshot,
    ) -> TerminalSurfaceFrame {
        let modes = surface_modes(self.vt.modes());
        let cursor = self.vt.cursor().unwrap_or_default();
        TerminalSurfaceFrame {
            revision,
            block_id,
            output_start_line,
            output_total_lines: output_start_line.saturating_add(lines.len()),
            lines: Arc::new(lines),
            columns: self.vt.columns(),
            modes,
            cursor: TerminalCursorPosition {
                row: cursor.row,
                column: cursor.column,
            },
            damage,
            truncated_before,
            changed_rows: None,
            parent_revision: 0,
            previous_line_count: 0,
        }
    }
}

fn damage_from_dirty(dirty: VtDirty, rows: &[u16], columns: u16) -> TerminalDamageSnapshot {
    match dirty {
        VtDirty::Clean => TerminalDamageSnapshot::default(),
        VtDirty::Full => TerminalDamageSnapshot {
            full: true,
            rows: Vec::new(),
        },
        VtDirty::Partial => TerminalDamageSnapshot {
            full: false,
            rows: rows
                .iter()
                .map(|row| TerminalDamageRow {
                    line: usize::from(*row),
                    left: 0,
                    right: usize::from(columns),
                })
                .collect(),
        },
    }
}

fn styled_line(row: &nexus_vt_ghostty::GhosttyRowSnapshot) -> StyledLine {
    StyledLine {
        runs: row
            .runs
            .iter()
            .map(|run| StyledRun {
                text: run.text.clone(),
                style: text_style(&run.style),
                hyperlink: run.hyperlink.clone(),
                cell_widths: run.widths.clone(),
            })
            .collect(),
        wrapped: row.wrapped,
    }
}

fn text_style(style: &VtStyle) -> TextStyle {
    TextStyle {
        foreground: terminal_color(style.foreground),
        background: terminal_color(style.background),
        bold: style.bold,
        faint: style.faint,
        italic: style.italic,
        underline: style.underline,
        inverse: style.inverse,
        strikethrough: style.strikethrough,
    }
}

/// Keep palette indices on the wire; only truecolor is absolute.
fn terminal_color(color: Option<VtColor>) -> Option<TerminalColor> {
    match color {
        Some(VtColor::Palette(index)) => Some(TerminalColor::Indexed { index }),
        Some(VtColor::Rgb { r, g, b }) => Some(TerminalColor::Rgb { r, g, b }),
        Some(VtColor::Default) | None => None,
    }
}

fn surface_modes(modes: VtModes) -> TerminalModes {
    TerminalModes {
        alternate_screen: modes.alternate_screen,
        bracketed_paste: modes.bracketed_paste,
        application_cursor: modes.application_cursor,
        application_keypad: modes.application_keypad,
        mouse_reporting: modes.mouse_reporting,
        mouse_tracking: match modes.mouse_tracking {
            nexus_vt_engine::VtMouseTracking::Off => MouseTracking::Off,
            nexus_vt_engine::VtMouseTracking::Click => MouseTracking::Click,
            nexus_vt_engine::VtMouseTracking::Drag => MouseTracking::Drag,
            nexus_vt_engine::VtMouseTracking::Motion => MouseTracking::Motion,
        },
        mouse_sgr: modes.mouse_sgr,
        focus_reporting: modes.focus_reporting,
        synchronized_output: modes.synchronized_output,
        cursor_visible: modes.cursor_visible,
    }
}

fn product_palette() -> GhosttyPalette {
    let mut ansi = [GhosttyRgb::default(); 16];
    for (index, slot) in ansi.iter_mut().enumerate() {
        let color = TerminalPalette::ansi(u8::try_from(index).unwrap_or(0));
        *slot = GhosttyRgb {
            r: color.r,
            g: color.g,
            b: color.b,
        };
    }
    let foreground = TerminalPalette::foreground();
    let background = TerminalPalette::background();
    GhosttyPalette {
        ansi,
        foreground: GhosttyRgb {
            r: foreground.r,
            g: foreground.g,
            b: foreground.b,
        },
        background: GhosttyRgb {
            r: background.r,
            g: background.g,
            b: background.b,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::BlockId;
    use std::fmt::Write as _;

    fn dimensions(cols: u16, rows: u16) -> TerminalDimensions {
        TerminalDimensions {
            cols,
            rows,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    fn surface() -> GhosttySurface {
        GhosttySurface::new(dimensions(40, 6), 5_000, usize::MAX, None).expect("ghostty surface")
    }

    fn plain_lines(frame: &TerminalSurfaceFrame) -> Vec<String> {
        frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect()
    }

    #[test]
    fn block_keeps_the_first_output_row_when_begin_runs_after_the_echo() {
        let surface = surface();
        surface.advance(b"$ ");
        surface.note_prompt_row_at_cursor();
        // The composer writes the line into the shell's line editor, so the echo (and the newline
        // that follows it) is already on screen when the semantic block is created. Anchoring at
        // `cursor + 1` would skip the first output row; the trusted prompt row names it exactly.
        surface.advance(b"seq 1 40\r\n");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"1\r\n2\r\n3\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(lines.first().map(String::as_str), Some("1"), "{lines:?}");
        assert!(lines.iter().any(|line| line == "2"), "{lines:?}");
        assert!(lines.iter().any(|line| line == "3"), "{lines:?}");
    }

    #[test]
    fn unix_confirmed_boundary_can_move_above_the_submit_anchor() {
        let surface = surface();
        // No trusted `A` on the very first prompt yet, so the fallback anchor is cursor + 1.
        surface.advance(b"PS> \r\n$ ");
        let block = BlockId::new();
        surface.begin_block(block);
        // A transient prompt redraw moves the cursor back up before the shell emits `C`; the
        // first real output row is therefore above the submit anchor.
        surface.advance(b"\x1b[1A\xe2\x9d\xaf pwd\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"/Users/example\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(
            lines.first().map(String::as_str),
            Some("/Users/example"),
            "{lines:?}"
        );
    }

    #[test]
    fn confirmed_boundary_drops_the_transient_prompt_from_a_multi_line_prompt() {
        let surface = surface();
        // `A` marks the first row of a multi-line prompt; the input line is below it.
        surface.advance(b"PS> ");
        surface.note_prompt_row_at_cursor();
        let block = BlockId::new();
        surface.begin_block(block);
        // The transient prompt collapses the prompt rows and prints the command line on the
        // second row. The confirmed `C` boundary is below that chrome, on the output row.
        surface.advance(b"\r\n\xe2\x9d\xaf pwd\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"/Users/example\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(
            lines.first().map(String::as_str),
            Some("/Users/example"),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("\u{276f} pwd")),
            "{lines:?}"
        );
    }

    #[test]
    fn block_keeps_the_prompt_out_when_the_marker_precedes_the_echo() {
        let surface = surface();
        surface.set_boundary_clamps_to_submit_floor(true);
        surface.advance(b"PS> ");
        surface.note_prompt_row_at_cursor();
        let block = BlockId::new();
        surface.begin_block(block);
        // The private C marker can arrive before the echo rows (`ConPTY`). The prompt row is still
        // the trusted floor, so the echo and prompt never enter the block body.
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"cmd\r\none\r\ntwo\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(lines, vec!["one".to_owned(), "two".to_owned()], "{lines:?}");
    }

    #[test]
    fn reflow_restarts_the_running_block_at_the_cursor_and_keeps_the_carryover() {
        let surface = surface();
        surface.advance(b"PROMPT> ");
        surface.note_prompt_row_at_cursor();
        let block = BlockId::new();
        surface.begin_block(block);
        // The trusted `C` boundary is the output row: the shell has already echoed the command
        // and moved to a new line.
        surface.advance(b"\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"one\r\ntwo\r\n");
        let before: Vec<String> = plain_lines(&surface.frame_for_active_block(5_000))
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(before, vec!["one".to_owned(), "two".to_owned()]);

        // A narrower grid reflows the prompt and the old rows. The running block must not keep a
        // stale absolute start (that painted prompt fragments and duplicated the carry-over); the
        // new generation starts at the cursor and the pre-resize rows live in the carry-over.
        surface.resize(dimensions(12, 6), 5_000);
        let after: Vec<String> = plain_lines(&surface.frame_for_active_block(5_000))
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(
            after,
            vec!["one".to_owned(), "two".to_owned()],
            "post-reflow live frame lost the carry-over: {after:?}"
        );

        surface.advance(b"three\r\n");
        // A drag resizes several times; the second reflow must append to the carry-over rather
        // than replace it.
        surface.resize(dimensions(10, 6), 5_000);
        surface.advance(b"four\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines: Vec<String> = plain_lines(&frame)
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(
            lines,
            vec![
                "one".to_owned(),
                "two".to_owned(),
                "three".to_owned(),
                "four".to_owned()
            ],
            "{lines:?}"
        );
    }

    #[test]
    fn completed_block_freezes_engine_rows() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\none\r\ntwo\r\nthree\r\n");
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(frame.block_id, Some(block));
        assert!(lines.iter().any(|line| line == "one"), "{lines:?}");
        assert!(lines.iter().any(|line| line == "two"), "{lines:?}");
        assert!(lines.iter().any(|line| line == "three"), "{lines:?}");
    }

    #[test]
    fn scrolling_output_never_steals_rows_above_the_command() {
        let surface = surface();
        // Fill the visible screen with an earlier command's transcript.
        surface.advance(b"old-one\r\nold-two\r\nold-three\r\nold-four\r\nold-five\r\n");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"$ ping\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        // Enough output to scroll the whole viewport several times. The engine marks every
        // viewport row dirty when it scrolls; those rows must not extend the block upward.
        let mut output = String::new();
        for index in 0..20 {
            let _ = write!(output, "reply {index}\r\n");
        }
        surface.advance(output.as_bytes());
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert!(!lines.iter().any(|line| line.contains("old-")), "{lines:?}");
        assert!(
            !lines.iter().any(|line| line.contains("$ ping")),
            "{lines:?}"
        );
        assert!(lines.iter().any(|line| line == "reply 19"), "{lines:?}");
    }

    #[test]
    fn confirmed_boundary_cannot_move_above_the_submit_floor() {
        let surface = surface();
        surface.set_boundary_clamps_to_submit_floor(true);
        let block = BlockId::new();
        surface.begin_block(block);
        // The echo is still on the prompt row when the private C marker lands in the same
        // batch. The trusted boundary must not fold the command text into the output.
        surface.advance(b"$ ping");
        surface.confirm_active_block_output_boundary_at_cursor();
        surface.advance(b"\r\nreply one\r\nreply two\r\n");
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert!(
            !lines.iter().any(|line| line.contains("$ ping")),
            "{lines:?}"
        );
        assert_eq!(
            lines.first().map(String::as_str),
            Some("reply one"),
            "{lines:?}"
        );
    }

    #[test]
    fn carriage_return_progress_does_not_duplicate_rows() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        // One PTY batch with many CR redraws, exactly like a progress renderer.
        surface.advance(b"\r\n10%\r50%\r100%\r\n");
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(
            lines.iter().filter(|line| line.contains("100%")).count(),
            1,
            "{lines:?}"
        );
        assert_eq!(
            lines.iter().filter(|line| line.contains("10%")).count(),
            0,
            "{lines:?}"
        );
    }

    #[test]
    fn running_frame_covers_every_row_of_an_in_place_redraw() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"header one\r\nheader two\r\nprogress 0\r\n");
        // The pane samples the block once before the first progress frame.
        let _ = surface.frame_for_active_block(5_000);
        // Homebrew's download queue: three rows rewritten in place, cursor parked back on the
        // first one, all inside one synchronized-output frame.
        surface.advance(
            b"\x1b[?2026h\rprogress 1 ##########\n\rprogress 2 ##########\n\rprogress 3 ##########\x1b[2F\x1b[?2026l",
        );
        let frame = surface.frame_for_active_block(5_000);
        let lines = plain_lines(&frame);
        for expected in ["progress 1", "progress 2", "progress 3"] {
            assert!(
                lines.iter().any(|line| line.contains(expected)),
                "missing `{expected}`: {lines:?}"
            );
        }
    }

    #[test]
    fn running_frame_covers_every_row_of_a_scrolling_in_place_redraw() {
        let surface = surface();
        // Fill the viewport first so the block and its progress frame have to scroll: a
        // bottom-anchored block is the case Homebrew's download queue hits.
        surface
            .advance(b"filler 1\r\nfiller 2\r\nfiller 3\r\nfiller 4\r\nfiller 5\r\nfiller 6\r\n");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"$ brew\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        let _ = surface.frame_for_active_block(5_000);
        // Six-row in-place frame at the bottom: five line feeds scroll the screen, then the
        // cursor parks back on the first progress row (`CSI 5 F`), exactly like the probe.
        surface.advance(
            b"\x1b[?2026h\rprogress 1\n\rprogress 2\n\rprogress 3\n\rprogress 4\n\rprogress 5\n\rprogress 6\x1b[5F\x1b[?2026l",
        );
        let expected = [
            "progress 1",
            "progress 2",
            "progress 3",
            "progress 4",
            "progress 5",
            "progress 6",
        ];
        let frame = surface.frame_for_active_block(5_000);
        let lines = plain_lines(&frame);
        for row in expected {
            assert!(
                lines.iter().any(|line| line.contains(row)),
                "missing `{row}` in the live frame: {lines:?}"
            );
        }
        // Completion clamps to the same extent, so the frozen block must keep the rows too.
        let completed = surface.frame_for_completed_block(5_000, None, false);
        let completed_lines = plain_lines(&completed);
        for row in expected {
            assert!(
                completed_lines.iter().any(|line| line.contains(row)),
                "missing `{row}` in the completed block: {completed_lines:?}"
            );
        }
    }

    #[test]
    fn completed_frame_keeps_every_row_when_the_summary_is_below_the_block() {
        let surface = surface();
        surface
            .advance(b"filler 1\r\nfiller 2\r\nfiller 3\r\nfiller 4\r\nfiller 5\r\nfiller 6\r\n");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"$ brew\r\n");
        surface.confirm_active_block_output_boundary_at_cursor();
        let _ = surface.frame_for_active_block(5_000);
        surface.advance(
            b"\x1b[?2026h\rprogress 1\n\rprogress 2\n\rprogress 3\n\rprogress 4\n\rprogress 5\n\rprogress 6\x1b[5F\x1b[?2026l",
        );
        // Leave the block by line feeds, not `CSI B`: Ghostty's cursor-down clamps at the bottom
        // margin and never scrolls, so `CSI 6 B` from the first row lands on the last row and the
        // summary overwrites it. Six line feeds scroll the block up and leave a fresh row.
        surface.advance(b"\x1b[0G\n\n\n\n\n\n\rprobe-done mode=sync\r\n");
        surface.note_prompt_row_at_cursor();
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        for row in [
            "progress 1",
            "progress 2",
            "progress 3",
            "progress 4",
            "progress 5",
            "progress 6",
            "probe-done",
        ] {
            assert!(
                lines.iter().any(|line| line.contains(row)),
                "missing `{row}` in the completed block: {lines:?}"
            );
        }
    }

    #[test]
    fn running_frame_keeps_the_live_tail_and_reports_dropped_prefix() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\n");
        let mut output = String::new();
        for index in 0..1_000 {
            let _ = write!(output, "line {index}\r\n");
        }
        surface.advance(output.as_bytes());
        let frame = surface.frame_for_active_block(100);
        let lines = plain_lines(&frame);
        assert!(
            frame.output_total_lines >= 1_000,
            "total {}",
            frame.output_total_lines
        );
        assert!(lines.iter().any(|line| line == "line 999"), "{lines:?}");
        assert!(
            frame.output_start_line > 0,
            "start {}",
            frame.output_start_line
        );
        assert!(frame.truncated_before);
    }

    #[test]
    fn trim_history_rebases_absolute_ids() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\n");
        let mut output = String::new();
        for index in 0..2_000 {
            let _ = write!(output, "line {index}\r\n");
        }
        surface.advance(output.as_bytes());
        let before = surface.grid_stats().history_rows;
        assert!(before > 1_000, "history {before}");
        let after = surface.trim_history(500);
        println!(
            "before={before} after={after} stats={:?}",
            surface.grid_stats()
        );
        assert!(after <= before);
        surface.advance(b"tail\r\n");
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        println!(
            "frame start={} total={} len={} first={:?} last={:?}",
            frame.output_start_line,
            frame.output_total_lines,
            lines.len(),
            lines.first(),
            lines.last()
        );
        assert!(lines.iter().any(|line| line == "tail"), "{lines:?}");
        assert!(
            lines.last().is_some_and(|line| line == "tail"),
            "tail must stay at the logical end: {lines:?}"
        );
    }

    #[test]
    fn trim_base_matches_evicted_rows_for_a_long_stream() {
        let surface = GhosttySurface::new(dimensions(80, 24), 10_000, usize::MAX, None)
            .expect("ghostty surface");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\n");
        let mut written = 0usize;
        for batch in 0..12 {
            let mut output = String::new();
            for index in 0..5_000 {
                let _ = write!(output, "line {}\r\n", batch * 5_000 + index);
            }
            written += 5_000;
            surface.advance(output.as_bytes());
            let state = surface.inner.lock();
            println!(
                "written={written} trimmed={} history={} total_rows={}",
                state.trimmed_total,
                state.vt.scrollback_rows(),
                state.vt.total_rows()
            );
        }
        let state = surface.inner.lock();
        let trimmed = state.trimmed_total;
        let history = state.vt.scrollback_rows();
        drop(state);
        let frame = surface.frame_for_completed_block(5_000, None, false);
        println!(
            "final trimmed={trimmed} history={history} frame_start={} frame_total={} len={}",
            frame.output_start_line,
            frame.output_total_lines,
            frame.lines.len()
        );
        let grid = surface.grid_stats();
        let total_rows = grid.history_rows + grid.rows;
        let accounted = i64::try_from(total_rows).unwrap() + trimmed;
        let expected = i64::try_from(written).unwrap() + 1;
        assert!(
            (accounted - expected).abs() <= 1,
            "trim base + every retained row must equal the written row count: {accounted} vs {expected}"
        );
        assert!(
            frame.output_total_lines <= written + 2,
            "the completed frame must not claim more rows than were written: {} vs {}",
            frame.output_total_lines,
            written + 2
        );
    }

    #[test]
    fn live_capture_archives_the_head_of_a_long_block() {
        let directory = tempfile::tempdir().expect("tempdir");
        let store = nexus_output_store::OutputStore::open(
            nexus_output_store::OutputStoreConfig::at_path(directory.path().join("output.sqlite3")),
        );
        // A tiny history ring keeps only a couple of hundred rows, far less than the block.
        let surface = GhosttySurface::new(dimensions(80, 10), 200, usize::MAX, None)
            .expect("ghostty surface")
            .with_output_store(Arc::clone(&store));
        let block = BlockId::new();
        surface.advance(b"$ seq\r\n");
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        let mut output = String::new();
        for index in 0..3_000 {
            let _ = write!(output, "line {index}\r\n");
        }
        surface.advance(output.as_bytes());
        let captured = surface
            .capture_progress(block)
            .map_or(0, |(lines, _columns)| lines);
        assert!(
            captured > 2_000,
            "the capture must follow the block past the engine ring, captured {captured}"
        );
        let frame = surface.frame_for_completed_block(5_000, None, false);
        assert!(
            plain_lines(&frame)
                .last()
                .is_some_and(|line| line == "line 2999"),
            "the tail must stay at the logical end"
        );
        surface.finish_block(block);
        assert!(
            store.flush_sync(),
            "the store must commit the captured rows"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(line) = store.line(block, 0) {
                assert_eq!(
                    line.plain_text().trim_end(),
                    "line 0",
                    "the durable store must serve the first block row"
                );
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the store never served the first block row"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn writing_past_the_scrollback_cap_advances_the_trim_base() {
        // The engine trims in whole pages, so a small `line_limit` still keeps at least one page
        // of history (hundreds of rows at 40 columns). Write well past it to force real evictions.
        let surface =
            GhosttySurface::new(dimensions(40, 6), 100, usize::MAX, None).expect("ghostty surface");
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\n");
        let mut output = String::new();
        for index in 0..4_000 {
            let _ = write!(output, "line {index}\r\n");
        }
        surface.advance(output.as_bytes());
        let trimmed = surface.inner.lock().trimmed_total;
        assert!(
            trimmed > 0,
            "the scrollback cap must advance the trim base (history {})",
            surface.grid_stats().history_rows
        );
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert_eq!(
            lines.last().map(String::as_str),
            Some("line 3999"),
            "the tail must survive the trim: {lines:?}"
        );
    }

    #[test]
    fn terminal_replies_are_forwarded_to_the_pty_writer() {
        let (writer, reader) = flume::bounded(4);
        let surface = GhosttySurface::new(dimensions(20, 4), 1_000, usize::MAX, Some(writer))
            .expect("ghostty surface");
        surface.advance(b"\x1b[6n");
        let reply = reader
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("cursor position report");
        assert!(reply.starts_with(b"\x1b["), "{reply:?}");
        assert!(reply.ends_with(b"R"), "{reply:?}");
    }

    #[test]
    fn alt_screen_completion_does_not_freeze_tui_pixels() {
        let surface = surface();
        let block = BlockId::new();
        surface.begin_block(block);
        surface.advance(b"\r\nbefore\r\n");
        surface.advance(b"\x1b[?1049h");
        surface.advance(b"tui");
        surface.advance(b"\x1b[?1049l");
        let frame = surface.frame_for_completed_block(5_000, None, false);
        let lines = plain_lines(&frame);
        assert!(lines.iter().any(|line| line == "before"), "{lines:?}");
        assert!(!lines.iter().any(|line| line == "tui"), "{lines:?}");
    }
}
