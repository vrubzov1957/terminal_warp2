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
    TextStyle,
};
use parking_lot::Mutex;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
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
    /// Rows in front of the current extent were dropped by a reflow relocation that could not
    /// resolve the block's whole output (or by the retention budget). The extent itself starts
    /// at the earliest row still attributable to the block, so this flag is the only remaining
    /// record that something in front of it is missing; without it the "N older lines dropped"
    /// report would silently shrink to zero the moment a reflow re-points the extent.
    prefix_truncated: bool,
    /// Top row of the live **frame surface** as the running program believes it, recorded by the
    /// last resize and consumed by the first chunk that writes a frame there.
    ///
    /// A resize reflows the grid in place, which re-wraps the live region and *inflates* its
    /// physical row count; alacritty keeps the cursor on its screen row, so the region's newly
    /// created head lands above the visible screen. The program addresses its region by cursor
    /// offsets derived from the shape of its **own** last render, which that reflow invalidated,
    /// so its next erase/redraw only reaches up to the frame it still believes in — the inflated
    /// head is left orphaned above the new frame. Warp removes the same class of duplicate by
    /// refusing to reflow the live frame surface at all ("prevents the current frame from
    /// becoming block scrollback before the CLI agent receives SIGWINCH and redraws"); Nexus
    /// cannot stop alacritty's reflow, so it re-derives the frame surface from the program's own
    /// write instead: this floor is the row the program's frame starts at, and a chunk whose
    /// damage reaches it proves the program has re-rendered the whole region, which supersedes
    /// everything the reflow left above it.
    frame_floor: Option<i64>,
    /// Height, in rows, of the live frame as the running program last rendered it — the value
    /// the program itself uses to address its region (`cursor - height + 1`).
    ///
    /// Recorded with [`BlockAnchor::frame_floor`] and consumed the same way. It has to outlive a
    /// single resize: a drag emits one resize per UI frame while the program refreshes a few
    /// times a second, so several resizes land against one stale frame. The extent a previous
    /// reflow left behind is already inflated, so re-measuring `cursor - min + 1` off it reports
    /// the *reflowed* height; the floor then lands above the program's real frame top,
    /// `reached_min_output <= floor` never holds and the remnant keeps rendering for ever.
    frame_height: Option<i64>,
    geometry_epoch: u64,
}

/// The active block's primary-screen output as captured by the last geometry change, split by
/// who owns each row in the new geometry.
///
/// * `lines[..frozen_rows]` are **frozen**: the reflow left them unresolvable (they left the
///   retained window, or the capture exceeded [`RELOCATION_ROW_LIMIT`]), so this copy is the only
///   place they exist. They are the block's prefix, prepended to live frames and to the completion
///   freeze, and the live grid range is never allowed above `seam_absolute` — the seam exists
///   precisely so those frozen rows cannot also be rendered from the grid underneath them.
/// * `lines[frozen_rows..]` are the reflowed grid's **own** copy of rows the grid still holds.
///   Live frames must never render them: the block extent is re-pointed at the grid rows instead
///   (`relocate_reflow_extent`), so rendering the copy too is exactly the duplicate this
///   iteration removes. They are kept only for the alternate-screen crash freeze, which cannot
///   reach the primary grid once a TUI has swapped it out (`Term::grid()` returns the *active*
///   buffer), and would otherwise lose the block's own output.
#[derive(Clone, Debug)]
struct ReflowCarryover {
    block_id: BlockId,
    lines: Vec<StyledLine>,
    truncated_before: bool,
    /// How many leading rows of `lines` are frozen, i.e. not owned by the live grid.
    frozen_rows: usize,
    /// Absolute grid row where the frozen prefix ends. The live grid range is clamped up to it,
    /// and it is re-established on every reflow because a reflow moves the grid underneath.
    seam_absolute: i64,
}

const TERMINAL_REPLY_EVENT_LIMIT: usize = 64;
const TERMINAL_REPLY_BYTES_LIMIT: usize = 64 * 1024;

/// Upper bound on memoized row materializations. Long sessions keep appending rows to
/// scrollback; past this cap the memo clears and the next frame rebuilds from scratch,
/// which is exactly today's behavior, so correctness never depends on the cap.
const TERMINAL_ROW_MEMO_ENTRY_LIMIT: usize = 128 * 1024;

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
            self.entries.clear();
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
    revision: u64,
    geometry_epoch: u64,
    active_block: Option<BlockId>,
    anchors: HashMap<BlockId, BlockAnchor>,
    reflow_carryover: Option<ReflowCarryover>,
    row_memo: RowMaterializationMemo,
    last_incremental_frame: Option<LastIncrementalFrame>,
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
            output_boundary_confirmed: true,
            alt_entry_absolute: None,
            prefix_truncated: false,
            frame_floor: None,
            frame_height: None,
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
                row_memo: RowMaterializationMemo::new(1, false),
                last_incremental_frame: None,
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
            // Set when this chunk wrote a frame that reaches the floor the last resize recorded:
            // the previous frame's reflowed remnant is then superseded and must stop rendering.
            let mut superseded_frame_remnant: Option<BlockId> = None;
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
            let (damage_full, damaged_rows_absolute) = {
                let mut absolutes = Vec::new();
                let full = match state.term.damage() {
                    TermDamage::Full => true,
                    TermDamage::Partial(rows) => {
                        for bounds in rows {
                            let absolute = history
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
                    // Before the first trusted OSC 133;C boundary the only rows above the
                    // conservative anchor are the prompt and the PTY's echo of the submitted
                    // command; they never belong to the block's output. Keep the extent from
                    // growing upward past the anchor until the boundary confirms real output.
                    let reached_min_output = if anchor.output_boundary_confirmed {
                        reached_min_absolute
                    } else {
                        anchor.absolute_line
                    };
                    match anchor.frame_floor {
                        // The last resize re-wrapped this live region, so the extent's top is the
                        // reflowed head of the previous frame rather than the top of the frame
                        // the program is about to write. This chunk's damage reaching the floor
                        // the program still believes in proves it re-rendered the whole region:
                        // the program's own frame top now supersedes the extent's sticky maximum.
                        Some(floor) if reached_min_output <= floor => {
                            anchor.min_absolute_line =
                                reached_min_output.min(anchor.max_absolute_line);
                            // `absolute_line` bounds the frame start from above, so it has to move
                            // with the extent: the block's output now starts at the program's own
                            // frame top, not at the reflowed head the resize parked there.
                            anchor.absolute_line =
                                anchor.absolute_line.max(anchor.min_absolute_line);
                            anchor.frame_floor = None;
                            anchor.frame_height = None;
                            superseded_frame_remnant = Some(block_id);
                        }
                        _ => {
                            anchor.min_absolute_line =
                                anchor.min_absolute_line.min(reached_min_output);
                        }
                    }
                }
            }
            if let Some(block_id) = superseded_frame_remnant {
                // The program re-rendered its frame, so the previous frame's remnant the last
                // resize parked in the carry-over is superseded: stop rendering it as the block's
                // prefix. Its lines are kept — they are still the only copy of rows that left the
                // retained window, and the alternate-screen crash freeze reads them — but the live
                // grid is now the single owner of the frame.
                if let Some(carry) = state.reflow_carryover.as_mut()
                    && carry.block_id == block_id
                {
                    carry.frozen_rows = 0;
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
            output_boundary_confirmed: false,
            alt_entry_absolute: None,
            prefix_truncated: false,
            frame_floor: None,
            frame_height: None,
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
        anchor_block_at_cursor_locked(&mut state, block_id);
        state.term.reset_damage();
        true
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
    /// here is to keep exactly ONE owner of the block's rows. The reflowed grid is that owner
    /// whenever it still resolves the block's output: the block extent is then re-pointed at the
    /// relocated rows, so widening/unwrapping applies to already-streamed content exactly like a
    /// real terminal, and no copy exists that a later frame could stack on top of the grid.
    /// Only when the grid genuinely cannot resolve those rows (they left the retained window, or
    /// the capture exceeds [`RELOCATION_ROW_LIMIT`]) are the frozen pre-reflow shapes kept as the
    /// block's prefix, above a seam the live grid range is never allowed to cross.
    #[allow(clippy::must_use_candidate)]
    pub fn resize(&self, dimensions: TerminalDimensions, max_live_lines: usize) -> u64 {
        let mut state = self.inner.lock();
        let size = TerminalSize::from(dimensions);
        if state.term.columns() == size.columns()
            && state.term.screen_lines() == size.screen_lines()
        {
            return state.revision;
        }
        // How tall the live region was in the geometry the program rendered it at. A reflow
        // re-wraps that region and inflates its physical row count, but the program keeps
        // addressing it by the shape of its own last render, so its next frame still starts this
        // many rows above the cursor — that is the floor the extent's top must be re-derived
        // from. Read it before the reflow moves anything.
        //
        // Measured to the CURSOR, not to the extent's sticky maximum. The program addresses its
        // frame as `cursor - own_height + 1`, and the sticky maximum is a lower bound that lags
        // the cursor: a widening step shrinks the frame upward and leaves its old bottom row
        // behind, so `max - min + 1` reports one row too many. A floor derived from that sits one
        // row ABOVE the program's real frame top, `reached_min_output <= floor` then never holds
        // and the reflowed remnant keeps rendering above the live frame — the residual duplicate
        // of a drag's widening leg.
        //
        // Reused verbatim while a floor is already armed. That means the program has not written
        // since the last resize, so its own idea of the frame height is unchanged — and the
        // extent has since been reflowed, which makes re-measuring it report the inflated height
        // instead. A drag emits a resize per UI frame, so this is the common case, not a corner.
        let pre_reflow_cursor_absolute = i64::try_from(state.term.grid().history_size())
            .unwrap_or(i64::MAX)
            .saturating_add(i64::from(state.term.grid().cursor.point.line.0));
        let pre_reflow_frame_height = state
            .active_block
            .and_then(|block_id| state.anchors.get(&block_id).copied())
            .map(|anchor| {
                anchor.frame_height.unwrap_or_else(|| {
                    pre_reflow_cursor_absolute
                        .saturating_sub(anchor.min_absolute_line)
                        .saturating_add(1)
                        .max(1)
                })
            });
        let planned_carryover = plan_reflow_carryover(&mut state, max_live_lines);
        state.term.resize(size);
        // Reflow marks the whole grid damaged; no observer saw that state, so reset it to
        // keep the next chunk's Partial rows meaningful for the active-extent tracker.
        // `Term::resize` also resets the damage tracker's cursor baseline to row 0, so
        // re-sync it here: without that the next `damage()` publishes a phantom hit on row
        // 0, which drags the block anchor above its carry-over seam and duplicates rows in
        // every post-resize frame.
        sync_damage_tracker_baseline(&mut state.term);
        // Where does the reflowed grid still hold the block's own output?
        let relocated_start = relocate_reflow_extent(&mut state, planned_carryover.as_ref());
        state.geometry_epoch = state.geometry_epoch.wrapping_add(1).max(1);
        let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
        let cursor_absolute =
            history.saturating_add(i64::from(state.term.grid().cursor.point.line.0));
        let alt_screen_active = state.term.mode().contains(TermMode::ALT_SCREEN);
        if let Some(relocated) = relocated_start {
            // The grid owns the block's output again: point the extent at the relocated rows
            // instead of copying them. Anything an earlier geometry change could not resolve
            // stays the frozen prefix above this seam.
            let seam = history.saturating_add(i64::from(relocated.first_row));
            let geometry_epoch = state.geometry_epoch;
            if let Some(block_id) = state.active_block
                && let Some(anchor) = state.anchors.get_mut(&block_id)
            {
                // The relocated rows are the block's own output in the NEW geometry, so the
                // extent is re-pointed at them rather than re-anchored at the cursor. The epoch
                // must move with it: it is what tells the frame resolver that these coordinates
                // belong to the current reflow instead of a stale one.
                anchor.absolute_line = seam;
                anchor.min_absolute_line = seam;
                anchor.max_absolute_line = cursor_absolute;
                anchor.output_boundary_confirmed = true;
                anchor.prefix_truncated |= planned_carryover
                    .as_ref()
                    .is_some_and(|planned| planned.truncated_before);
                anchor.geometry_epoch = geometry_epoch;
            }
            record_relocated_capture(&mut state, relocated.lines, seam, max_live_lines);
            state.term.reset_damage();
        } else {
            let carryover = freeze_unresolvable_capture(&state, planned_carryover);
            merge_frozen_capture(&mut state, carryover, max_live_lines, cursor_absolute);
            if let Some(block_id) = state.active_block
                && !alt_screen_active
            {
                anchor_block_at_cursor_locked(&mut state, block_id);
                state.term.reset_damage();
            }
        }
        // Record the live frame surface's floor for both paths — including the frozen one, whose
        // re-anchor above deliberately drops it. The reflow re-wrapped the region, so the grid's
        // idea of where the frame starts (the reflowed head) is not the program's; the program's
        // is its own last render height above the cursor. See `BlockAnchor::frame_floor`.
        if let Some(height) = pre_reflow_frame_height
            && !alt_screen_active
            && let Some(block_id) = state.active_block
            && let Some(anchor) = state.anchors.get_mut(&block_id)
        {
            anchor.frame_height = Some(height);
            anchor.frame_floor = Some(cursor_absolute.saturating_sub(height).saturating_add(1));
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
    pub fn frame_for_completed_block(
        &self,
        max_live_lines: usize,
        prompt_cells: Option<usize>,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let alt_screen_active = state.term.mode().contains(TermMode::ALT_SCREEN);
        let anchor = state
            .active_block
            .and_then(|block_id| state.anchors.get(&block_id).copied());
        let ran_tui = anchor.is_some_and(|anchor| anchor.alt_entry_absolute.is_some());
        if !alt_screen_active && !ran_tui {
            return frame_for_block_locked(&mut state, max_live_lines, true, prompt_cells);
        }

        let (mut lines, mut truncated_before) = match state.reflow_carryover.take() {
            Some(carry) if Some(carry.block_id) == state.active_block => {
                if alt_screen_active {
                    // Crash path: the TUI died holding the alternate screen, so the primary grid
                    // is unreachable and this capture is the only place the block's own output
                    // still exists — including the rows the grid owned before the swap.
                    (carry.lines, carry.truncated_before)
                } else {
                    // The primary grid is reachable again; it resolves everything the reflow left
                    // resolvable, so only the frozen prefix is a prefix here.
                    let frozen = carry.frozen_rows.min(carry.lines.len());
                    let mut lines = carry.lines;
                    lines.truncate(frozen);
                    (lines, carry.truncated_before)
                }
            }
            _ => (Vec::new(), false),
        };
        truncated_before |= anchor.is_some_and(|anchor| anchor.prefix_truncated);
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
        frame_for_block_locked(&mut state, max_live_lines, trim_trailing_blank_rows, None)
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
            // Capture-mode snapshots have their own single-entry revision cache upstream.
            changed_rows: None,
            parent_revision: 0,
            previous_line_count: 0,
        }
    }
}

fn frame_for_block_locked(
    state: &mut TerminalSurfaceState,
    max_live_lines: usize,
    trim_trailing_blank_rows: bool,
    prompt_cells: Option<usize>,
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
    // Only a carry-over that still owns a frozen prefix has a seam to defend. Without one the
    // seam is a stale coordinate from the reflow that produced the carry-over, and clamping to
    // it would drag the frame's start back up into rows the program has already rewritten.
    let carry_seam = carried
        .filter(|carry| carry.frozen_rows > 0)
        .map(|carry| carry.seam_absolute);
    // Only the frozen rows are the block's prefix. Rows the reflowed grid still owns are rendered
    // from the grid range below, which the extent was re-pointed at; rendering the copy as well
    // is the duplicate this iteration removes.
    let carried_lines = carried.map_or(Vec::new(), |carry| {
        carry.lines[..carry.frozen_rows.min(carry.lines.len())].to_vec()
    });
    let has_prefix = !carried_lines.is_empty();
    let anchor = active_block.and_then(|block_id| state.anchors.get(&block_id).copied());
    let (start_line, anchor_truncated) =
        anchor.map_or((0, false), |anchor| resolve_anchor_line(state, anchor));
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    // Freeze-time tail guard: when the completing batch carried a fresh trusted
    // OSC 133;A, the projection counted every printable cell since that marker.
    // If the live cursor column equals that count, the row under the cursor holds
    // nothing but text emitted after the prompt start (typically the next
    // prompt's PS1 in a coalesced D+A+PS1 chunk), so the frozen extent must stop
    // one row above the cursor. Only this frame's anchor copy is clamped — the
    // persistent extent keeps its conservative maximum — and only when the clamp
    // target stays at or above the extent floor, so renderers that park the
    // cursor mid-output and completions without a fresh A stay unaffected.
    let anchor = match (anchor, prompt_cells) {
        (Some(anchor), Some(cells)) if state.term.grid().cursor.point.column.0 == cells => {
            let cursor_absolute =
                history.saturating_add(i64::from(state.term.grid().cursor.point.line.0));
            let clamped_max = cursor_absolute.saturating_sub(1);
            let mut anchor = anchor;
            if clamped_max >= anchor.min_absolute_line {
                anchor.max_absolute_line = anchor.max_absolute_line.min(clamped_max);
            }
            Some(anchor)
        }
        (anchor, _) => anchor,
    };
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
    // The frozen prefix owns every row above its seam. A cursor-addressed redraw can drag the
    // active extent back up into rows an earlier reflow could not resolve, and without this the
    // frame would render those rows twice: once from the frozen prefix and once from the grid.
    // Clamping (rather than dropping carried rows) is what keeps the frozen content intact —
    // it exists nowhere else in the new geometry.
    let start_line = match carry_seam {
        Some(seam) => {
            let seam_relative = seam.saturating_sub(history);
            start_line.max(i32::try_from(seam_relative).unwrap_or(i32::MAX))
        }
        None => start_line,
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
    let (grid_lines, first_grid_line, grid_changed) = snapshot_rows_incremental(
        state,
        start_line,
        end_line,
        grid_budget,
        trim_trailing_blank_rows,
    );
    let first_absolute = history.saturating_add(i64::from(first_grid_line));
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
    let truncated_before = anchor_truncated
        || carry_truncated
        || anchor.is_some_and(|anchor| anchor.prefix_truncated)
        || (!has_prefix && front_loss > 0);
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
/// The capture runs in three phases inside [`TerminalSurfaceHandle::resize`]: plan (read the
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
    let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
    let cursor_row = i64::from(state.term.grid().cursor.point.line.0);
    let start_relative = anchor.min_absolute_line.saturating_sub(history);
    let end_relative = anchor
        .max_absolute_line
        .saturating_sub(history)
        .min(history.saturating_add(cursor_row).saturating_sub(1));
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

/// Canonical comparison form of a logical line for relocation.
///
/// A re-wrap splits padded lines at cell boundaries and row materialization drops each row's
/// trailing unpainted cells, so the only content a wrap can lose between two materializations
/// is runs of blanks — the wrap point can land inside a padding run (right-aligned box borders,
/// status bars, progress panels: the padding every full-width TUI emits). Collapsing blank runs
/// makes the sequence comparison exact across any re-wrap while keeping the relocation guard:
/// foreign content still has to reproduce the whole block sequence to hijack the match.
fn relocation_unit_key(unit: &str) -> String {
    unit.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Does the scanned window's logical sequence resolve the planned capture?
///
/// Three legitimate shapes, in narrowing order of subtlety:
///
/// 1. **Exact** — the reflowed units equal the planned units.
/// 2. **Continuation into the cursor row** — the plan excludes the cursor row, so the bottom
///    edge of one side is cut mid-line: either the reflow wrapped the last captured logical
///    line (the window's bottom unit is a prefix of the planned one), or an earlier relocation
///    already left the plan's last unit cut mid-line and this reflow merged it back together
///    (the window's bottom unit extends the planned one). Either way one bottom unit is a
///    proper prefix of the other and nothing else may differ.
/// 3. **Extra head below the capture** — the excluded cursor row opens a logical line whose
///    head the reflow pulled up to just below the captured range (the shrink in the recorded
///    `rich` repro wraps the region's bottom border this way), so the window holds the whole
///    planned sequence followed by one cut-off unit.
///
/// Shapes 2 and 3 are only valid when the window's bottom row is itself wrap-continued — that
/// is the physical proof the excluded cursor row participates in the bottom unit. Anything else
/// must not match: a loose prefix tolerance would let foreign content hijack the relocation.
fn relocation_units_match(units: &[String], expected: &[String], bottom_row_wrapped: bool) -> bool {
    if units == expected {
        return true;
    }
    if !bottom_row_wrapped {
        return false;
    }
    if units.len() == expected.len() {
        let (w_last, w_prefix) = units.split_last().expect("non-empty checked by equality");
        let (e_last, e_prefix) = expected.split_last().expect("non-empty expected units");
        return w_prefix == e_prefix
            && w_last.len() != e_last.len()
            && (e_last.starts_with(w_last.as_str()) || w_last.starts_with(e_last.as_str()));
    }
    if units.len() == expected.len() + 1 {
        let (_extra, prefix) = units.split_last().expect("len is expected.len() + 1 >= 1");
        return prefix == expected;
    }
    false
}

/// A captured extent re-materialized from the reflowed grid: where it starts and what it holds.
struct RelocatedExtent {
    first_row: i32,
    lines: Vec<StyledLine>,
}

/// Locate the planned rows in the reflowed grid when their exact logical sequence sits flush
/// above the cursor there, returning them re-materialized at the new width.
///
/// Reflow moves content with the cursor, so the block tail stays adjacent to it; matching the
/// full logical sequence makes a false positive require foreign content duplicating the whole
/// captured block. Reporting the *location* rather than only a copy is what keeps the grid the
/// single owner of the block's rows: the caller re-points the block extent at these rows instead
/// of stacking a frozen duplicate above them.
///
/// The plan deliberately excludes the cursor row, but a narrowing reflow can make that row the
/// wrap continuation of a logical line whose head lies inside the captured range (or open a new
/// logical line whose head the reflow pulled up under the capture). The scanned window then
/// holds the expected sequence plus one cut-off unit at its bottom edge, so two continuation
/// shapes are accepted beyond exact equality — see [`relocation_units_match`]. Rejecting them
/// would freeze every shrinking resize of a wrapped live region and stack a stale-width
/// duplicate above the live grid on each subsequent drag.
///
/// `None` means the grid genuinely cannot resolve the capture, so the caller must keep the
/// frozen pre-reflow shapes instead.
fn relocate_reflow_extent(
    state: &mut TerminalSurfaceState,
    planned: Option<&PlannedCarryover>,
) -> Option<RelocatedExtent> {
    let planned = planned?;
    if state.term.mode().contains(TermMode::ALT_SCREEN) {
        // Alt-grid rows are never transcript content; keep the primary shapes as captured.
        return None;
    }
    let term = &mut state.term;
    if planned.lines.is_empty() || planned.lines.len() > RELOCATION_ROW_LIMIT {
        return None;
    }
    // Reflow changes how many physical rows the same logical lines occupy (widening merges
    // soft-wrapped rows, narrowing splits them), so sequences are compared as LOGICAL units:
    // consecutive physical rows chained by the wrap flag concatenate into one unit.
    let expected_units: Vec<String> = logical_unit_texts(&planned.lines)
        .iter()
        .map(|unit| relocation_unit_key(unit))
        .collect();
    // A shrink can wrap the excluded cursor row's logical line so the window legitimately
    // carries one extra cut-off unit (or a shortened bottom unit); the length guard must not
    // fire before that shape is reachable.
    let expected_len = expected_units.iter().map(String::len).sum::<usize>();
    let max_unit_len = expected_units.iter().map(String::len).max().unwrap_or(0);
    let cursor_row = i64::from(term.grid().cursor.point.line.0);
    // Never scan into scrollback rows alacritty has not allocated; indexing those panics.
    let lowest_line = i64::from(term.grid().topmost_line().0);
    let scan_rows = planned.lines.len().saturating_mul(2) + RELOCATION_ROW_SLACK;
    let Ok(scan_limit) = i64::try_from(scan_rows) else {
        return None;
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
        let units: Vec<String> = logical_unit_texts(&window)
            .iter()
            .map(|unit| relocation_unit_key(unit))
            .collect();
        if relocation_units_match(
            &units,
            &expected_units,
            window.last().is_some_and(|l| l.wrapped),
        ) {
            matched_extent = Some(offset);
            break;
        }
        let joined_len = units.iter().map(String::len).sum::<usize>();
        if joined_len > expected_len.saturating_add(max_unit_len) {
            break;
        }
    }
    let extent = matched_extent?;
    let first_row = i32::try_from(cursor_row.saturating_sub(extent)).ok()?;
    let lines = (first_row..i32::try_from(cursor_row).unwrap_or(i32::MAX))
        .map(|grid_line| styled_line_from_grid(term, grid_line))
        .collect::<Vec<_>>();
    Some(RelocatedExtent { first_row, lines })
}

/// Turn a capture the reflowed grid could not resolve into the frozen prefix to keep, verbatim.
fn freeze_unresolvable_capture(
    state: &TerminalSurfaceState,
    planned: Option<PlannedCarryover>,
) -> Option<PlannedCarryover> {
    // Alt-grid rows are never transcript content; an earlier primary carry-over stays valid.
    if state.term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    planned
}

/// Swap in the reflowed grid's own copy of the block's output.
///
/// The copy is not a prefix — the block extent points at the grid rows themselves — so it only
/// replaces the previous geometry's grid-owned rows and stays invisible to live frames. Any
/// frozen prefix an earlier reflow left behind is preserved in front of it.
fn record_relocated_capture(
    state: &mut TerminalSurfaceState,
    lines: Vec<StyledLine>,
    seam_absolute: i64,
    max_live_lines: usize,
) {
    let Some(block_id) = state
        .reflow_carryover
        .as_ref()
        .map(|carry| carry.block_id)
        .or(state.active_block)
    else {
        return;
    };
    let (mut frozen, truncated_before, frozen_rows) = match state.reflow_carryover.take() {
        Some(mut carry) if carry.block_id == block_id => {
            let frozen_rows = carry.frozen_rows.min(carry.lines.len());
            carry.lines.truncate(frozen_rows);
            (carry.lines, carry.truncated_before, frozen_rows)
        }
        _ => (Vec::new(), false, 0),
    };
    if lines.is_empty() && frozen.is_empty() && !truncated_before {
        return;
    }
    frozen.extend(lines);
    let (lines, truncated_before, frozen_rows) =
        bound_carryover_lines(frozen, truncated_before, frozen_rows, max_live_lines);
    state.reflow_carryover = Some(ReflowCarryover {
        block_id,
        lines,
        truncated_before,
        frozen_rows,
        seam_absolute,
    });
}

/// Append a capture the reflowed grid could not resolve. Those rows become part of the frozen
/// prefix — they exist nowhere else in the new geometry — and the seam moves to the cursor row
/// the block was just re-anchored at.
fn merge_frozen_capture(
    state: &mut TerminalSurfaceState,
    carryover: Option<PlannedCarryover>,
    max_live_lines: usize,
    seam_absolute: i64,
) {
    let Some(carryover) = carryover else {
        // Nothing new was captured, but the reflow still moved the grid underneath an existing
        // frozen prefix, so its seam has to be re-established.
        if let Some(carry) = state.reflow_carryover.as_mut() {
            carry.seam_absolute = seam_absolute;
        }
        return;
    };
    let (mut lines, truncated_before, previous_frozen_rows) = match state.reflow_carryover.take() {
        Some(mut carry) if carry.block_id == carryover.block_id => {
            let frozen_rows = carry.frozen_rows.min(carry.lines.len());
            // The grid-owned tail is about to be re-captured as frozen shapes: it was reflowed
            // again and this time could not be resolved, so keeping both would duplicate it.
            carry.lines.truncate(frozen_rows);
            (carry.lines, carry.truncated_before, frozen_rows)
        }
        _ => (Vec::new(), false, 0),
    };
    let newly_frozen = carryover.lines.len();
    lines.extend(carryover.lines);
    let truncated_before = truncated_before | carryover.truncated_before;
    if lines.is_empty() && !truncated_before {
        return;
    }
    let frozen_rows = previous_frozen_rows.saturating_add(newly_frozen);
    let (lines, truncated_before, frozen_rows) =
        bound_carryover_lines(lines, truncated_before, frozen_rows, max_live_lines);
    state.reflow_carryover = Some(ReflowCarryover {
        block_id: carryover.block_id,
        lines,
        truncated_before,
        frozen_rows,
        seam_absolute,
    });
}

/// Enforce the retention budget, reporting the loss as a front gap. Draining the front removes
/// frozen rows (they are the oldest), so the frozen boundary moves down with them.
fn bound_carryover_lines(
    mut lines: Vec<StyledLine>,
    truncated_before: bool,
    frozen_rows: usize,
    max_live_lines: usize,
) -> (Vec<StyledLine>, bool, usize) {
    let mut truncated_before = truncated_before;
    let mut frozen_rows = frozen_rows.min(lines.len());
    if lines.len() > max_live_lines.max(1) {
        let excess = lines.len() - max_live_lines.max(1);
        lines.drain(..excess);
        frozen_rows = frozen_rows.saturating_sub(excess);
        truncated_before = true;
    }
    (lines, truncated_before, frozen_rows)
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
    let absolute_history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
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
            state.row_memo.entries.clear();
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
    use nexus_domain::{CommandSource, PaneId, PreparedCommand, SessionId};
    use nexus_terminal::ProjectionEngine;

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
        let surface = TerminalSurfaceHandle::new(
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
        surface.begin_block(block);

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
        let frame = surface.frame_for_completed_block(100, Some(ps1.chars().count()));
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

    #[test]
    fn completion_without_fresh_prompt_marker_keeps_unterminated_output_row() {
        // A command whose output lacks a trailing newline freezes while the cursor
        // still sits ON the output row. The worker still passes the engine's cell
        // count, but without a fresh trusted A in the completing batch that count
        // is stale (startup PS1 + echo + output cells) and cannot equal the live
        // cursor column, so the freeze-time clamp must stay inert and the whole
        // unterminated output row must survive.
        let surface = TerminalSurfaceHandle::new(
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
        surface.begin_block(block);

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
        let frame = surface.frame_for_completed_block(100, Some(prompt_cells));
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
    fn live_frames_publish_changed_row_lineage_for_undamaged_tails() {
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 24,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let frame = surface.frame_for_completed_block(100, None);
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

        let frame = surface.frame_for_completed_block(100, None);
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
        let frame = carried_surface.frame_for_completed_block(100, None);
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

        let frame = surface.frame_for_completed_block(100, None);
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
    fn block_snapshot_keeps_model_cells_for_every_glyph_class_like_the_viewport() {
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
        surface.advance("A⚡B\r\n".as_bytes());

        let widths = surface.frame_for_completed_block(100, None).lines[0]
            .runs
            .iter()
            .flat_map(|run| run.cell_widths.iter().copied())
            .collect::<Vec<_>>();
        assert!(widths.starts_with(&[1, 2, 1]));
    }

    #[test]
    fn wide_emoji_mid_line_keeps_following_columns_on_the_grid() {
        use unicode_width::UnicodeWidthChar;

        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 12,
                rows: 3,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let completed = surface.frame_for_completed_block(100, None);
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

    fn frame_plain_lines(surface: &TerminalSurfaceHandle, max_live_lines: usize) -> Vec<String> {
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 40,
                rows: 6,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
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

    // A running `rich` Live region redraws itself with `cursor_up` + rewrite, so the active
    // extent grows back upward after a resize. Freezing that region into a carry-over while the
    // reflowed grid kept the very same rows made every resize stack another copy of the report
    // above the live one — three resizes, three copies in `dups.png`.
    #[test]
    fn resize_never_stacks_a_rich_live_region() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 40,
                rows: 12,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);

        // rich Live: `cursor_up(rows)` then rewrite the region, leaving the cursor below it.
        let render = |tag: &str, rows: usize| {
            let mut bytes = Vec::new();
            if tag != "gen0" {
                bytes.extend_from_slice(format!("\x1b[{rows}A").as_bytes());
            }
            for index in 0..rows {
                bytes.extend_from_slice(format!("{tag}-row-{index}\r\n").as_bytes());
            }
            bytes
        };
        let occurrences = |lines: &[String], needle: &str| {
            lines.iter().filter(|line| line.contains(needle)).count()
        };

        surface.advance(&render("gen0", 5));
        for (index, columns) in [(1usize, 44u16), (2, 48), (3, 36)] {
            surface.resize(
                TerminalDimensions {
                    cols: columns,
                    rows: 12,
                    ..TerminalDimensions::default()
                },
                200,
            );
            let tag = format!("gen{index}");
            surface.advance(&render(&tag, 5));
            let plain = frame_plain_lines(&surface, 200);
            for row in 0..5 {
                assert_eq!(
                    occurrences(&plain, &format!("{tag}-row-{row}")),
                    1,
                    "resize {index} must not stack the live region: {plain:?}"
                );
            }
            // The region is the whole block here, so a superseded render must be gone rather
            // than kept as a second copy above the live one.
            for stale in 0..index {
                assert_eq!(
                    occurrences(&plain, &format!("gen{stale}-row-")),
                    0,
                    "resize {index} resurrected an overwritten render: {plain:?}"
                );
            }
        }
    }

    // Replays the recorded byte stream of a real `rich` Live panel across a widen (80x24 ->
    // 90x28) and a shrink (90x28 -> 70x22). The shrink wraps every panel line, scrolls part of
    // the region into history, and — before the wrap-aware relocation — used to fail the
    // relocation search and freeze a stale-width copy of the panel on top of the live grid.
    // Every later resize then stacked another frozen "snapshot", which is the user-reported
    // duplication. The grid must stay the single owner: no frozen rows, one panel.
    #[test]
    fn replaying_real_rich_capture_keeps_the_grid_the_single_owner() {
        let fixture = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/rich-live-resize-capture.txt"
        ));
        let chunks: Vec<(u16, u16, Vec<u8>)> = fixture
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let mut parts = line.splitn(3, ' ');
                let cols: u16 = parts.next().unwrap().parse().unwrap();
                let rows: u16 = parts.next().unwrap().parse().unwrap();
                let hex = parts.next().unwrap();
                let bytes = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
                    .collect();
                (cols, rows, bytes)
            })
            .collect();

        let (cols, rows, bytes) = &chunks[0];
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: *cols,
                rows: *rows,
                ..TerminalDimensions::default()
            },
            100_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(bytes);

        let frozen_rows = |surface: &TerminalSurfaceHandle| {
            surface
                .inner
                .lock()
                .reflow_carryover
                .as_ref()
                .map_or(0, |carry| carry.frozen_rows.min(carry.lines.len()))
        };
        let title_occurrences = |lines: &[String]| {
            lines
                .iter()
                .filter(|line| line.contains("yt_subs_api"))
                .count()
        };

        for (index, (cols, rows, bytes)) in chunks.iter().enumerate().skip(1) {
            surface.resize(
                TerminalDimensions {
                    cols: *cols,
                    rows: *rows,
                    ..TerminalDimensions::default()
                },
                100_000,
            );
            // The relocation must resolve the re-wrapped region instead of freezing it: the
            // reflowed grid still holds every captured row, so a frozen copy would render it
            // twice (the reported "snapshot" stacking).
            assert_eq!(
                frozen_rows(&surface),
                0,
                "resize {index} froze resolvable rows instead of relocating them"
            );
            let plain = frame_plain_lines(&surface, 100_000);
            assert_eq!(
                title_occurrences(&plain),
                1,
                "resize {index} must render the live panel exactly once: {plain:?}"
            );
            surface.advance(bytes);
        }
    }

    // Program-agnostic wrap case: any full-width TUI pads its lines to the right border, and a
    // narrowing reflow splits those lines inside the padding run. The relocation search must
    // still resolve the region on EVERY consecutive shrink — the grid stays the single owner
    // (no frozen rows), and the re-wrapped region renders exactly once — or every drag would
    // stack another frozen-width "snapshot" above the live grid, the user-reported defect.
    #[test]
    fn consecutive_shrinks_of_a_padded_live_region_never_freeze_or_duplicate() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 80,
                rows: 14,
                ..TerminalDimensions::default()
            },
            10_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);

        // Six logical lines, each exactly 80 columns: a top border, four padded data rows, a
        // bottom border. Padding runs are where a wrap split loses materialized blanks.
        let mut text = String::from("╭─ header ");
        text.push_str(&"-".repeat(69));
        text.push_str("╮\r\n");
        for row in 0..4 {
            let body = format!("│ row {row} data");
            text.push_str(&body);
            text.push_str(&" ".repeat(78 - body.chars().count()));
            text.push_str("│\r\n");
        }
        text.push('╰');
        text.push_str(&"-".repeat(78));
        text.push('╯');
        let render = text.into_bytes();

        surface.advance(&render);
        let frozen_rows = |surface: &TerminalSurfaceHandle| {
            surface
                .inner
                .lock()
                .reflow_carryover
                .as_ref()
                .map_or(0, |carry| carry.frozen_rows.min(carry.lines.len()))
        };
        for (index, columns) in [(1usize, 66u16), (2, 52), (3, 44)] {
            surface.resize(
                TerminalDimensions {
                    cols: columns,
                    rows: 14,
                    ..TerminalDimensions::default()
                },
                10_000,
            );
            assert_eq!(
                frozen_rows(&surface),
                0,
                "shrink {index} to {columns} froze resolvable rows instead of relocating them"
            );
            let plain = frame_plain_lines(&surface, 10_000);
            assert_eq!(
                plain
                    .iter()
                    .filter(|line| line.contains("╭─ header "))
                    .count(),
                1,
                "shrink {index} must render the live region exactly once: {plain:?}"
            );
            for row in 0..4 {
                assert_eq!(
                    plain
                        .iter()
                        .filter(|line| line.contains(&format!("│ row {row} data")))
                        .count(),
                    1,
                    "shrink {index} lost or duplicated padded data row {row}: {plain:?}"
                );
            }
            assert_eq!(
                plain.iter().filter(|line| line.contains("╰")).count(),
                1,
                "shrink {index} lost or duplicated the bottom border: {plain:?}"
            );
        }
    }

    // A capture larger than RELOCATION_ROW_LIMIT cannot be located in the reflowed grid, so its
    // rows stay frozen in the carry-over. The grid holds the same rows, so the frozen prefix and
    // the live grid range must still never render them both.
    #[test]
    fn resize_never_stacks_a_capture_beyond_the_relocation_limit() {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 40,
                rows: 20,
                ..TerminalDimensions::default()
            },
            100_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        for index in 0..600 {
            surface.advance(format!("log-{index}\r\n").as_bytes());
        }

        surface.resize(
            TerminalDimensions {
                cols: 44,
                rows: 20,
                ..TerminalDimensions::default()
            },
            100_000,
        );
        surface.advance(b"tail-after-resize\r\n");
        // A cursor-addressed redraw reaching above the cursor drags the extent back up, which is
        // what made the frozen prefix and the grid range overlap.
        surface.advance(b"\x1b[30Aredraw-above-cursor\r\n");
        let plain = frame_plain_lines(&surface, 100_000);

        let occurrences = |needle: &str| plain.iter().filter(|line| line.contains(needle)).count();
        assert_eq!(
            occurrences("log-599"),
            1,
            "the frozen prefix must not be rendered twice ({} lines)",
            plain.len()
        );
        assert_eq!(
            occurrences("tail-after-resize"),
            1,
            "post-resize output must appear exactly once ({} lines)",
            plain.len()
        );
        // Frozen rows exist nowhere else in the new geometry: nothing may duplicate them, and
        // nothing may drop them either.
        assert_eq!(
            plain.iter().filter(|line| line.starts_with("log-")).count(),
            600,
            "every frozen row must survive the resize ({} lines)",
            plain.len()
        );
    }

    // The user-reported defect, replayed from the real capture of the running `rich` panel.
    //
    // A resize re-wraps the live region in place, which inflates its physical row count, while
    // `rich` keeps erasing from the height of its *own* last render (`LiveRender.position_cursor`
    // moves up by the previous shape). The inflated head is left orphaned in the grid above the
    // frame the program is about to rewrite, and the active extent used to grow up over that
    // orphan: every resize then rendered the previous frame above the live one (`dups.png` —
    // three resizes, three stacked copies). The extent's top must instead be re-derived from the
    // program's own write, so the block renders the live panel exactly once after the redraw.
    //
    // The capture exercises both post-resize owners: chunk 2 (90x28 -> 70x22) and chunk 4
    // (110x30 -> 60x20) resolve through the relocation path, while chunk 3 (70x22 -> 110x30)
    // leaves four rows in the frozen carry-over prefix.
    #[test]
    fn post_resize_rich_redraw_replaces_the_reflowed_frame_instead_of_stacking_it() {
        let fixture = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/rich-live-resize-capture-real.txt"
        ));
        let chunks: Vec<(u16, u16, Vec<u8>)> = fixture
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let mut parts = line.splitn(3, ' ');
                let cols: u16 = parts.next().unwrap().parse().unwrap();
                let rows: u16 = parts.next().unwrap().parse().unwrap();
                let hex = parts.next().unwrap();
                let bytes = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
                    .collect();
                (cols, rows, bytes)
            })
            .collect();

        let (cols, rows, bytes) = &chunks[0];
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: *cols,
                rows: *rows,
                ..TerminalDimensions::default()
            },
            100_000,
        );
        let block = BlockId::new();
        surface.begin_block(block);
        surface.reanchor_block_at_cursor(block);
        surface.advance(bytes);

        let occurrences = |lines: &[String], needle: &str| {
            lines.iter().filter(|line| line.contains(needle)).count()
        };
        for (index, (cols, rows, bytes)) in chunks.iter().enumerate().skip(1) {
            surface.resize(
                TerminalDimensions {
                    cols: *cols,
                    rows: *rows,
                    ..TerminalDimensions::default()
                },
                100_000,
            );
            surface.advance(bytes);
            let plain = frame_plain_lines(&surface, 100_000);
            // One panel: one title, one top border, one bottom border, one progress body row.
            // A stacked copy of the previous frame loses at least one of these counts.
            for needle in ["yt_subs_api", "\u{256d}", "\u{2570}", "OK: file-"] {
                let count = occurrences(&plain, needle);
                assert_eq!(
                    count, 1,
                    "resize {index} to {cols}x{rows} rendered {needle:?} {count} times: {plain:?}"
                );
            }
            assert!(
                plain.first().is_some_and(|line| line.contains('\u{256d}')),
                "resize {index} to {cols}x{rows} does not start at the live panel's top border, so a reflowed head is still rendered above it: {plain:?}"
            );
        }
    }

    /// Parse a `cols rows hex` capture line into `(cols, rows, bytes)`.
    fn parse_capture_fixture(fixture: &str) -> Vec<(u16, u16, Vec<u8>)> {
        fixture
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let mut parts = line.splitn(3, ' ');
                let cols: u16 = parts.next().unwrap().parse().unwrap();
                let rows: u16 = parts.next().unwrap().parse().unwrap();
                let hex = parts.next().unwrap();
                let bytes = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
                    .collect();
                (cols, rows, bytes)
            })
            .collect()
    }

    /// The byte offset just past a refresh's leading `position_cursor` run: `CR`, `ERASE_IN_LINE`
    /// and `CURSOR_UP` repeats, up to the first byte that starts the frame body.
    fn position_cursor_run_len(refresh: &[u8]) -> usize {
        let mut i = 0;
        while i < refresh.len() {
            if refresh[i] == b'\r' {
                i += 1;
            } else if refresh[i..].starts_with(b"\x1b[2K") || refresh[i..].starts_with(b"\x1b[1A") {
                i += 4;
            } else {
                break;
            }
        }
        i
    }

    /// A drag moves the window edge while the program keeps refreshing, so a resize lands
    /// between two refreshes - and can land between a refresh's erase run and its rewrite. Warp
    /// never lets the current frame become block scrollback (`specs/tui-output-redraw/TECH.md`),
    /// so its live panel stays a single panel for the whole drag. Nexus cannot stop alacritty's
    /// in-place reflow, so it re-establishes the same guarantee from the program's own write:
    /// `rich` addresses its region by the height of its LAST render
    /// (`LiveRender.position_cursor`), which the reflow invalidated, and its next frame therefore
    /// lands a row off the reflowed head. Both legs of the sweep have to stay single-copy - the
    /// widening leg is the one where the extent's sticky maximum lags the cursor and an
    /// under-measured frame height leaves the remnant rendering for ever.
    ///
    /// The fixture is generated from the installed rich 15.0.0 by
    /// `tests/fixtures/rich-live-drag-capture-137.py`, which models `Console.size` re-reading the
    /// terminal size on every access, so the width change really does land mid-drag.
    ///
    /// Three properties of a real drag are exercised, because each one broke an earlier attempt:
    /// * the resize lands between two refreshes (every case here);
    /// * it also lands between a refresh's erase run and its rewrite (`split`);
    /// * the UI resizes once per frame while rich refreshes a few times a second, so several
    ///   resizes land between two refreshes (`drag_step`).
    #[test]
    fn dragging_the_window_never_stacks_the_live_frame() {
        let refreshes = parse_capture_fixture(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/rich-live-drag-capture-real.txt"
        )));
        for (split, drag_step) in [
            (false, 0u16),
            (true, 0),
            (false, 1),
            (true, 1),
            (false, 2),
            (true, 2),
            (false, 7),
            (true, 7),
        ] {
            let (cols, rows, bytes) = &refreshes[0];
            let surface = TerminalSurfaceHandle::new(
                TerminalDimensions {
                    cols: *cols,
                    rows: *rows,
                    ..TerminalDimensions::default()
                },
                100_000,
            );
            let block = BlockId::new();
            surface.begin_block(block);
            surface.reanchor_block_at_cursor(block);
            surface.advance(bytes);
            let mut settled_width = *cols;
            for (index, (cols, rows, bytes)) in refreshes.iter().enumerate().skip(1) {
                let apply = |cols: u16| {
                    surface.resize(
                        TerminalDimensions {
                            cols,
                            rows: *rows,
                            ..TerminalDimensions::default()
                        },
                        100_000,
                    );
                };
                let cut = if split {
                    let cut = position_cursor_run_len(bytes);
                    surface.advance(&bytes[..cut]);
                    cut
                } else {
                    0
                };
                if drag_step == 0 {
                    apply(*cols);
                } else {
                    // The edge sweeps through every intermediate width before the program's next
                    // frame, so the terminal is resized repeatedly against one stale frame.
                    let mut width = settled_width;
                    while width != *cols {
                        width = if width < *cols {
                            (width + drag_step).min(*cols)
                        } else {
                            width.saturating_sub(drag_step).max(*cols)
                        };
                        apply(width);
                    }
                }
                settled_width = *cols;
                if split {
                    surface.advance(&bytes[cut..]);
                } else {
                    surface.advance(bytes);
                }
                let plain = frame_plain_lines(&surface, 100_000);
                // One panel: one title, one top border, one bottom border, one body row. A
                // stacked copy of an earlier frame loses at least one of these counts.
                for needle in ["yt_subs_api", "\u{256d}", "\u{2570}", "OK: file-0007"] {
                    let count = plain.iter().filter(|line| line.contains(needle)).count();
                    assert_eq!(
                        count, 1,
                        "drag step {index} at {cols}x{rows} (split={split}, drag_step={drag_step}) rendered {needle:?} {count} times: {plain:?}"
                    );
                }
                assert!(
                    plain.first().is_some_and(|line| line.contains('\u{256d}')),
                    "drag step {index} at {cols}x{rows} (split={split}) does not start at the live panel's top border, so an earlier frame is still rendered above it: {plain:?}"
                );
            }
        }
    }
}
