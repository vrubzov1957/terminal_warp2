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
    geometry_epoch: u64,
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
}

#[derive(Clone)]
pub struct TerminalSurfaceHandle {
    inner: Arc<Mutex<TerminalSurfaceState>>,
    pty_writer: Option<flume::Sender<Vec<u8>>>,
    events: SurfaceEvents,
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
            parser.advance(term, bytes);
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
                anchor.max_absolute_line = anchor.max_absolute_line.max(reached_absolute);
                anchor.min_absolute_line = anchor.min_absolute_line.min(reached_min_absolute);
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
            geometry_epoch: state.geometry_epoch,
        };
        state.active_block = Some(block_id);
        state.anchors.insert(block_id, anchor);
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
                geometry_epoch,
            },
        );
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
    }

    /// The returned revision is advisory, like [`TerminalSurfaceHandle::advance`].
    #[allow(clippy::must_use_candidate)]
    pub fn resize(&self, dimensions: TerminalDimensions) -> u64 {
        let mut state = self.inner.lock();
        let size = TerminalSize::from(dimensions);
        if state.term.columns() == size.columns()
            && state.term.screen_lines() == size.screen_lines()
        {
            return state.revision;
        }
        state.term.resize(size);
        // Reflow marks the whole grid damaged; no observer saw that state, so reset it to
        // keep the next chunk's Partial rows meaningful for the active-extent tracker.
        state.term.reset_damage();
        state.geometry_epoch = state.geometry_epoch.wrapping_add(1).max(1);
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
    #[must_use]
    pub fn frame_for_completed_block(&self, max_live_lines: usize) -> TerminalSurfaceFrame {
        self.frame_for_block(max_live_lines, true)
    }

    fn frame_for_block(
        &self,
        max_live_lines: usize,
        trim_trailing_blank_rows: bool,
    ) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let active_block = state.active_block;
        let anchor = active_block.and_then(|block_id| state.anchors.get(&block_id).copied());
        let (start_line, anchor_truncated) =
            anchor.map_or((0, false), |anchor| resolve_anchor_line(&state, anchor));
        let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
        let start_line = match anchor {
            Some(anchor) if anchor.geometry_epoch == state.geometry_epoch => {
                let relative_min = anchor.min_absolute_line.saturating_sub(history);
                let candidate =
                    i32::try_from(relative_min).unwrap_or(if relative_min.is_negative() {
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
        let (lines, first_grid_line) = snapshot_rows(
            &state.term,
            start_line,
            end_line,
            max_live_lines.max(1),
            trim_trailing_blank_rows,
            true,
        );
        let first_absolute = history.saturating_add(i64::from(first_grid_line));
        let anchor_absolute = anchor.map_or(first_absolute, |anchor| anchor.absolute_line);
        let output_start_line =
            usize::try_from(first_absolute.saturating_sub(anchor_absolute).max(0))
                .unwrap_or(usize::MAX);
        let output_total_lines = output_start_line.saturating_add(lines.len());
        let truncated_before = anchor_truncated || output_start_line > 0;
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

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let lines = snapshot_viewport_rows(&state.term);
        let modes = terminal_modes(*state.term.mode());
        let cursor = terminal_cursor_position(&state.term);
        let damage = take_damage(&mut state.term);
        TerminalSurfaceFrame {
            revision: state.revision,
            block_id: state.active_block,
            output_start_line: 0,
            output_total_lines: lines.len(),
            lines: Arc::new(lines),
            columns: u16::try_from(state.term.columns()).unwrap_or(u16::MAX),
            modes,
            cursor,
            damage,
            truncated_before: false,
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
    fn resize_invalidates_physical_block_anchor_explicitly() {
        let surface = TerminalSurfaceHandle::new(TerminalDimensions::default(), 1_000);
        let block = BlockId::new();
        surface.begin_block(block);
        surface.resize(TerminalDimensions {
            cols: 80,
            rows: 24,
            ..TerminalDimensions::default()
        });
        assert!(surface.frame_for_active_block(100).truncated_before);
    }
}
