//! Authoritative terminal presentation surface for a pane.
//!
//! Iteration 118 removes the hidden `gpui_terminal::TerminalView` mirror. PTY bytes are applied
//! exactly once to this `alacritty_terminal::Term`; semantic projection observes the same released
//! byte stream but no longer owns the live visual cells. UI snapshots are latest-wins frame views
//! of this model and never feed bytes back into a second emulator.

use alacritty_terminal::{
    event::{Event, EventListener},
    grid::Dimensions,
    index::{Column, Line, Point},
    term::{
        Config as AlacrittyConfig, Term, TermDamage, TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{Color, Processor},
};
use nexus_domain::{
    BlockId, RgbColor, StyledLine, StyledRun, TerminalDimensions, TerminalModes, TerminalPalette,
    TextStyle, fallback_role_for_grapheme, terminal_presentation_cell_width,
};
use parking_lot::Mutex;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminalDamageRow {
    pub line: usize,
    pub left: usize,
    pub right: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminalDamageSnapshot {
    pub full: bool,
    pub rows: Vec<TerminalDamageRow>,
}

#[derive(Clone, Debug)]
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
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TerminalCursorPosition {
    pub row: u16,
    pub column: u16,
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
    /// First primary-grid row the alternate screen covered while this block ran a TUI.
    /// Damage observed while the alt buffer is active is expressed in alt coordinates
    /// (its history size is zero), so folding it into `min/max_absolute_line` corrupts
    /// the anchor; this boundary instead lets completion freeze the block's pre-alt
    /// output from the restored primary grid.
    alt_entry_absolute: Option<i64>,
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

const TERMINAL_REPLY_EVENT_LIMIT: usize = 64;
const TERMINAL_REPLY_BYTES_LIMIT: usize = 64 * 1024;
const TERMINAL_PRESENTATION_WIDTH_LOG_INTERVAL: u64 = 512;
const TERMINAL_PRESENTATION_WIDTH_TRACE_INTERVAL: u64 = 128;
static TERMINAL_PRESENTATION_WIDTH_ADJUSTMENTS: AtomicU64 = AtomicU64::new(0);
static TERMINAL_LAYOUT_TRACE_ENABLED: OnceLock<bool> = OnceLock::new();

fn terminal_layout_trace_enabled() -> bool {
    *TERMINAL_LAYOUT_TRACE_ENABLED.get_or_init(|| {
        matches!(
            std::env::var("NEXUS_TERMINAL_LAYOUT_TRACE").as_deref(),
            Ok("1")
        )
    })
}

fn trace_terminal_presentation_width_adjustment(grapheme: &str, model_width: u8, visual_width: u8) {
    if model_width == visual_width {
        return;
    }
    let count = TERMINAL_PRESENTATION_WIDTH_ADJUSTMENTS.fetch_add(1, Ordering::Relaxed) + 1;
    let explicit_trace = terminal_layout_trace_enabled();
    if count == 1
        || count.is_multiple_of(TERMINAL_PRESENTATION_WIDTH_LOG_INTERVAL)
        || (explicit_trace && count.is_multiple_of(TERMINAL_PRESENTATION_WIDTH_TRACE_INTERVAL))
    {
        let codepoints = grapheme
            .chars()
            .map(|character| format!("U+{:04X}", u32::from(character)))
            .collect::<Vec<_>>()
            .join(" ");
        tracing::debug!(
            target: "nexus::terminal_layout",
            adjustments = count,
            codepoints = %codepoints,
            model_cell_width = model_width,
            presentation_cell_width = visual_width,
            fallback_role = ?fallback_role_for_grapheme(grapheme),
            "terminal block presentation compacted a Warp-mapped fallback glyph without changing the PTY scalar"
        );
    }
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
    revision: u64,
    geometry_epoch: u64,
    active_block: Option<BlockId>,
    anchors: HashMap<BlockId, BlockAnchor>,
    reflow_carryover: Option<ReflowCarryover>,
}

#[derive(Clone)]
pub struct TerminalSurfaceHandle {
    inner: Arc<Mutex<TerminalSurfaceState>>,
    pty_writer: Option<flume::Sender<Vec<u8>>>,
    events: SurfaceEvents,
}

fn anchor_block_at_cursor_locked(state: &mut TerminalSurfaceState, block_id: BlockId) {
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let cursor_line = i64::from(state.term.grid().cursor.point.line.0);
    state.active_block = Some(block_id);
    let geometry_epoch = state.geometry_epoch;
    state.anchors.insert(
        block_id,
        BlockAnchor {
            absolute_line: history.saturating_add(cursor_line),
            max_absolute_line: history.saturating_add(cursor_line),
            min_absolute_line: history.saturating_add(cursor_line),
            alt_entry_absolute: None,
            geometry_epoch,
        },
    );
}

impl std::fmt::Debug for TerminalSurfaceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.inner.lock();
        f.debug_struct("TerminalSurfaceHandle")
            .field("revision", &state.revision)
            .field("active_block", &state.active_block)
            .finish_non_exhaustive()
    }
}

impl TerminalSurfaceHandle {
    #[must_use]
    pub fn new(dimensions: TerminalDimensions, scrollback_lines: usize) -> Self {
        Self::new_inner(dimensions, scrollback_lines, None)
    }

    #[must_use]
    pub fn new_with_writer(
        dimensions: TerminalDimensions,
        scrollback_lines: usize,
        pty_writer: flume::Sender<Vec<u8>>,
    ) -> Self {
        Self::new_inner(dimensions, scrollback_lines, Some(pty_writer))
    }

    fn new_inner(
        dimensions: TerminalDimensions,
        scrollback_lines: usize,
        pty_writer: Option<flume::Sender<Vec<u8>>>,
    ) -> Self {
        let config = AlacrittyConfig {
            scrolling_history: scrollback_lines,
            ..AlacrittyConfig::default()
        };
        let events = SurfaceEvents::default();
        let mut term = Term::new(config, &TerminalSize::from(dimensions), events.clone());
        // A freshly built grid reports Full damage once for state nobody observed. Reset it
        // here so the first live chunk yields Partial rows for the active-extent tracker.
        term.reset_damage();
        Self {
            inner: Arc::new(Mutex::new(TerminalSurfaceState {
                term,
                parser: Processor::new(),
                revision: 1,
                geometry_epoch: 1,
                active_block: None,
                anchors: HashMap::new(),
                reflow_carryover: None,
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
            let TerminalSurfaceState { term, parser, .. } = &mut *state;
            let alt_screen_before = term.mode().contains(TermMode::ALT_SCREEN);
            let history_before = i64::try_from(term.grid().history_size()).unwrap_or(i64::MAX);
            let cursor_line_before = i64::from(term.grid().cursor.point.line.0);
            parser.advance(term, bytes);
            let alt_screen_after = state.term.mode().contains(TermMode::ALT_SCREEN);
            let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
            let cursor_absolute =
                history.saturating_add(i64::from(state.term.grid().cursor.point.line.0));
            // Rich and other cursor-addressed renderers may finish a PTY chunk by moving the
            // cursor back to the top of the region. Use the terminal's parser-owned damage rows
            // as well as the final cursor so the live extent records rows touched anywhere in the
            // chunk without rescanning the whole grid or inventing a second terminal parser.
            let mut damaged_min_absolute: Option<i64> = None;
            let mut damaged_max_absolute: Option<i64> = None;
            match state.term.damage() {
                TermDamage::Full => {}
                TermDamage::Partial(rows) => {
                    for bounds in rows {
                        let absolute =
                            history.saturating_add(i64::try_from(bounds.line).unwrap_or(i64::MAX));
                        damaged_min_absolute = Some(match damaged_min_absolute {
                            Some(current) => current.min(absolute),
                            None => absolute,
                        });
                        damaged_max_absolute = Some(match damaged_max_absolute {
                            Some(current) => current.max(absolute),
                            None => absolute,
                        });
                    }
                }
            }
            let reached_absolute = damaged_max_absolute
                .map_or(cursor_absolute, |damaged| damaged.max(cursor_absolute));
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
                    anchor.alt_entry_absolute =
                        Some(history_before.saturating_add(cursor_line_before));
                }
                // While the alt buffer is active, damage and cursor rows are expressed in
                // alt-grid coordinates (its history size is zero). Folding them into the
                // primary-coordinate anchor is what used to corrupt finished alt-screen
                // blocks into "N older lines dropped" with nothing materialized.
                if !alt_screen_after {
                    anchor.max_absolute_line = anchor.max_absolute_line.max(reached_absolute);
                    anchor.min_absolute_line = anchor.min_absolute_line.min(reached_min_absolute);
                }
            }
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

    pub fn begin_block(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
        let cursor_line = i64::from(state.term.grid().cursor.point.line.0);
        // Native submit happens while the prompt/command echo still owns the current row. Until a
        // trusted OSC 133;C boundary arrives, the conservative output anchor is the next row.
        let anchor = BlockAnchor {
            absolute_line: history.saturating_add(cursor_line).saturating_add(1),
            max_absolute_line: history.saturating_add(cursor_line).saturating_add(1),
            min_absolute_line: history.saturating_add(cursor_line).saturating_add(1),
            alt_entry_absolute: None,
            geometry_epoch: state.geometry_epoch,
        };
        state.active_block = Some(block_id);
        state.anchors.insert(block_id, anchor);
        // A new lifecycle never inherits another command's reflow carry-over.
        state.reflow_carryover = None;
        // Anchor points are lifecycle boundaries: damage observed before them belongs to the
        // prompt/echo phase, not to this block's output extent. Drop it so the next advance
        // tracks only rows written under the new anchor.
        state.term.reset_damage();
    }

    /// Move an already-active block to the exact trusted command-output boundary. OSC 133;C is
    /// emitted by the shell at the row where command output starts, so unlike pre-submit anchoring
    /// this must not skip one additional row.
    pub fn reanchor_block_at_cursor(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        anchor_block_at_cursor_locked(&mut state, block_id);
        // Same lifecycle-boundary rule as `begin_block`: pre-reanchor damage (the echoed
        // command line above the trusted output boundary) must not extend this block upward.
        state.term.reset_damage();
    }

    pub fn finish_block(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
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
    }

    /// The returned revision is advisory, like [`TerminalSurfaceHandle::advance`].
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
        capture_reflow_carryover(&mut state, max_live_lines);
        state.term.resize(size);
        // Reflow marks the whole grid damaged; no observer saw that state, so reset it to
        // keep the next chunk's Partial rows meaningful for the active-extent tracker.
        state.term.reset_damage();
        state.geometry_epoch = state.geometry_epoch.wrapping_add(1).max(1);
        if let Some(block_id) = state.active_block
            && !state.term.mode().contains(TermMode::ALT_SCREEN)
        {
            anchor_block_at_cursor_locked(&mut state, block_id);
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
    pub fn frame_for_completed_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let alt_screen_active = state.term.mode().contains(TermMode::ALT_SCREEN);
        let anchor = state
            .active_block
            .and_then(|block_id| state.anchors.get(&block_id).copied());
        let ran_tui = anchor.is_some_and(|anchor| anchor.alt_entry_absolute.is_some());
        if !alt_screen_active && !ran_tui {
            return frame_for_block_locked(&mut state, max_live_lines, true);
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
            let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
            let end_relative = entry_absolute.saturating_sub(history).saturating_sub(1);
            let pre_budget = max_live_lines.max(1).saturating_sub(lines.len());
            let has_prefix = !lines.is_empty();
            if end_relative >= i64::from(start_relative) && pre_budget > 0 {
                let (pre_lines, first_grid_line) = snapshot_rows(
                    &state.term,
                    start_relative,
                    i32::try_from(end_relative).unwrap_or(i32::MAX),
                    pre_budget,
                    true,
                    true,
                );
                let first_absolute = history.saturating_add(i64::from(first_grid_line));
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
        }
    }

    fn frame_for_block(
        &self,
        max_live_lines: usize,
        trim_trailing_blank_rows: bool,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        frame_for_block_locked(&mut state, max_live_lines, trim_trailing_blank_rows)
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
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
        }
    }
}

fn frame_for_block_locked(
    state: &mut TerminalSurfaceState,
    max_live_lines: usize,
    trim_trailing_blank_rows: bool,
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
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let start_line = match anchor {
        Some(anchor) if anchor.geometry_epoch == state.geometry_epoch => {
            let relative_min = anchor.min_absolute_line.saturating_sub(history);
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
            i32::try_from(anchor.max_absolute_line.saturating_sub(history)).unwrap_or(
                if anchor.max_absolute_line < history {
                    i32::MIN
                } else {
                    i32::MAX
                },
            )
        } else {
            state.term.grid().cursor.point.line.0
        }
    });
    let grid_budget = max_live_lines.max(1).saturating_sub(carried_lines.len());
    let (grid_lines, first_grid_line) = snapshot_rows(
        &state.term,
        start_line,
        end_line,
        grid_budget,
        trim_trailing_blank_rows,
        true,
    );
    let first_absolute = history.saturating_add(i64::from(first_grid_line));
    let anchor_absolute = anchor.map_or(first_absolute, |anchor| anchor.absolute_line);
    let front_loss = usize::try_from(first_absolute.saturating_sub(anchor_absolute).max(0))
        .unwrap_or(usize::MAX);
    // With a carry-over prefix every line in front of the resolvable range already
    // materialized; only an unprefixed frame reports a numeric front gap.
    let output_start_line = if has_prefix { 0 } else { front_loss };
    let mut lines = carried_lines;
    lines.extend(grid_lines);
    let output_total_lines = output_start_line.saturating_add(lines.len());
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
    }
}

/// Freeze the active block's still-resolvable primary output before a resize reflows the
/// grid. Rows at and below the cursor are excluded on purpose: they hold the in-flight
/// partial line that reflow keeps under the re-anchored cursor, so capturing them here
/// would duplicate the seam once rendering resumes.
fn capture_reflow_carryover(state: &mut TerminalSurfaceState, max_live_lines: usize) {
    let Some(block_id) = state.active_block else {
        return;
    };
    if state.term.mode().contains(TermMode::ALT_SCREEN) {
        // Alt-grid rows are never transcript content; an earlier primary carry-over stays valid.
        return;
    }
    let Some(anchor) = state.anchors.get(&block_id).copied() else {
        return;
    };
    if anchor.geometry_epoch != state.geometry_epoch {
        // A previous carry-over in this same block already covers everything resolvable.
        return;
    }
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let cursor_row = i64::from(state.term.grid().cursor.point.line.0);
    let start_relative = anchor.min_absolute_line.saturating_sub(history);
    let end_relative = anchor
        .max_absolute_line
        .saturating_sub(history)
        .min(history.saturating_add(cursor_row).saturating_sub(1));
    let Ok(start_line) = i32::try_from(start_relative) else {
        return;
    };
    let end_line = i32::try_from(end_relative).unwrap_or(i32::MAX);
    if end_line < start_line {
        return;
    }
    let (captured, first_grid_line) = snapshot_rows(
        &state.term,
        start_line,
        end_line,
        max_live_lines.max(1),
        true,
        true,
    );
    let truncated_before = first_grid_line > start_line;
    match state.reflow_carryover.take() {
        Some(mut carry) if carry.block_id == block_id => {
            carry.lines.extend(captured);
            if carry.lines.len() > max_live_lines.max(1) {
                let excess = carry.lines.len() - max_live_lines.max(1);
                carry.lines.drain(..excess);
                carry.truncated_before = true;
            }
            carry.truncated_before |= truncated_before;
            state.reflow_carryover = Some(carry);
        }
        _ => {
            if captured.is_empty() && !truncated_before {
                return;
            }
            state.reflow_carryover = Some(ReflowCarryover {
                block_id,
                lines: captured,
                truncated_before,
            });
        }
    }
}

fn resolve_anchor_line(state: &TerminalSurfaceState, anchor: BlockAnchor) -> (i32, bool) {
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let earliest_line = history.saturating_neg();
    if anchor.geometry_epoch != state.geometry_epoch {
        // Alacritty reflow can move physical rows. Until a stable reflow anchor API is available,
        // never reinterpret unrelated pre-command history as block output. Retain the current
        // cursor row as the conservative post-resize tail and mark the prefix truncated. This is
        // loss-reporting rather than false ownership; completion keeps the same contract.
        return (state.term.grid().cursor.point.line.0, true);
    }

    let relative = anchor.absolute_line.saturating_sub(history);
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
    compact_reference_fallback: bool,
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
        .map(|line| styled_line_from_grid(term, line, compact_reference_fallback))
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

fn snapshot_viewport_rows(term: &Term<SurfaceEvents>) -> Vec<StyledLine> {
    (0..term.screen_lines())
        .map(|line| styled_line_from_grid(term, i32::try_from(line).unwrap_or(i32::MAX), false))
        .collect()
}

fn styled_line_from_grid(
    term: &Term<SurfaceEvents>,
    line: i32,
    compact_reference_fallback: bool,
) -> StyledLine {
    let grid = term.grid();
    let mut runs = Vec::<StyledRun>::new();
    let mut wrapped = false;

    // Trailing cells only disappear visually when they carry no paint of their own. Blank
    // unpainted filler after the last written cell is dropped before run construction, while
    // a TUI status bar drawn as background-colored or inverse spaces survives the trim and
    // keeps its fill to the right margin.
    let mut visible_end = 0usize;
    for column in 0..term.columns() {
        let cell = &grid[Point::new(Line(line), Column(column))];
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
        let cell = &grid[Point::new(Line(line), Column(column))];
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
        let model_width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let width = if compact_reference_fallback {
            terminal_presentation_cell_width(&text, model_width)
        } else {
            model_width
        };
        if compact_reference_fallback {
            trace_terminal_presentation_width_adjustment(&text, model_width, width);
        }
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

fn terminal_color(color: Color) -> Option<RgbColor> {
    match color {
        Color::Spec(rgb) => Some(RgbColor::new(rgb.r, rgb.g, rgb.b)),
        Color::Indexed(index) => Some(xterm_color(index)),
        Color::Named(named) => {
            let index = named as usize;
            (index < 16).then(|| xterm_color(u8::try_from(index).unwrap_or(0)))
        }
    }
}

fn xterm_color(index: u8) -> RgbColor {
    match index {
        0..=15 => TerminalPalette::ansi(index),
        16..=231 => {
            let value = index - 16;
            let r = value / 36;
            let g = (value % 36) / 6;
            let b = value % 6;
            let component = |part: u8| if part == 0 { 0 } else { 55 + part * 40 };
            RgbColor::new(component(r), component(g), component(b))
        }
        _ => {
            let level = 8u8.saturating_add(index.saturating_sub(232).saturating_mul(10));
            RgbColor::new(level, level, level)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 37,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        assert_eq!(red, Some(TerminalPalette::ansi(1)));
    }

    #[test]
    fn completed_alternate_screen_block_keeps_only_primary_output_like_warp() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let frame = surface.frame_for_completed_block(100);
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        // A TUI that dies without releasing the screen leaves the primary grid unreachable;
        // the freeze reports bounded output instead of presenting the dead interface.
        surface.advance(b"\x1b[?1049h\x1b[2J\x1b[HCRASHED TUI");

        let frame = surface.frame_for_completed_block(100);
        assert_eq!(frame.block_id, Some(block));
        assert!(frame.lines.is_empty());
        assert!(frame.truncated_before);

        // With a mid-run resize the carried primary output survives the crash.
        let carried_surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        carried_surface.begin_block(block);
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
        let frame = carried_surface.frame_for_completed_block(100);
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let text = frame
            .lines
            .iter()
            .map(StyledLine::plain_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("first line of output"), "{text}");
        assert!(text.contains("second line"), "{text}");
        assert!(text.contains("third line"), "{text}");
        assert!(!frame.truncated_before);
        assert_eq!(frame.output_start_line, 0);
    }

    #[test]
    fn resize_between_log_phases_still_freezes_full_pre_tui_output() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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

        let frame = surface.frame_for_completed_block(100);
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
    fn block_snapshot_compacts_reference_fallback_glyphs_but_viewport_keeps_model_cells() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 16,
                rows: 4,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance("A✅B🔄C界D".as_bytes());

        let block_frame = surface.frame_for_active_block(100);
        let block_line = &block_frame.lines[0];
        assert_eq!(block_line.plain_text().trim_end(), "A✅B🔄C界D");
        let block_widths = block_line
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        // Block presentation compacts plain Warp-mapped fallback glyphs; real CJK wide characters stay wide.
        assert!(block_widths.starts_with(&[1, 1, 1, 1, 1, 2, 1]));

        let viewport = surface.frame_for_viewport();
        let viewport_widths = viewport.lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        // Classic/alternate-screen painting remains a literal view of alacritty's cursor grid.
        assert!(viewport_widths.starts_with(&[1, 2, 1, 2, 1, 2, 1]));
    }

    #[test]
    fn block_snapshot_compacts_warp_nerd_lightning_without_changing_viewport_model_width() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 8,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance("A⚡B".as_bytes());

        let block_widths = surface.frame_for_active_block(100).lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(block_widths.starts_with(&[1, 1, 1]));

        let viewport_widths = surface.frame_for_viewport().lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(viewport_widths.starts_with(&[1, 2, 1]));
    }

    #[test]
    fn exact_width_crlf_does_not_create_a_phantom_physical_row() {
        let surface = TerminalSurfaceHandle::new(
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let completed = surface.frame_for_completed_block(100);
        assert_eq!(completed.lines.len(), 1);
        assert_eq!(completed.lines[0].plain_text(), "one");
    }

    #[test]
    fn active_extent_uses_damage_when_chunk_returns_cursor_to_region_top() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(b"one\r\ntwo\r\nthree\x1b[2A\r");

        let frame = surface.frame_for_active_block(100);
        assert_eq!(frame.lines.len(), 3);
        assert_eq!(frame.lines[2].plain_text(), "three");
    }

    #[test]
    fn frame_reports_the_hardware_cursor_cell() {
        let surface = TerminalSurfaceHandle::new(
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
        let surface = TerminalSurfaceHandle::new(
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
        assert_eq!(last.style.background, Some(TerminalPalette::ansi(4)));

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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 32,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let surface =
            TerminalSurfaceHandle::new_with_writer(TerminalDimensions::default(), 1_000, tx);
        surface.advance(b"\x1b[5n");
        let reply = rx
            .recv_timeout(std::time::Duration::from_millis(50))
            .expect("terminal DSR reply");
        assert_eq!(reply, b"\x1b[0n");
    }

    #[test]
    fn active_frame_is_one_revision_and_reports_truncated_prefix() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 3,
                ..TerminalDimensions::default()
            },
            64,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let surface = TerminalSurfaceHandle::new(TerminalDimensions::default(), 1_000);
        let block = BlockId::new();
        surface.begin_block(block);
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
}
