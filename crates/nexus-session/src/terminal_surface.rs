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
    BlockId, RgbColor, StyledLine, StyledRun, TerminalDimensions, TerminalModes, TextStyle,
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
    /// Zero-based logical line offset from the block's original terminal anchor to the first
    /// retained row in `lines`. Non-zero means scrollback/max-live retention truncated a prefix.
    pub output_start_line: usize,
    /// Logical line count observed for the block through the last retained non-blank row.
    pub output_total_lines: usize,
    pub modes: TerminalModes,
    pub damage: TerminalDamageSnapshot,
    pub truncated_before: bool,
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
    geometry_epoch: u64,
}

const TERMINAL_REPLY_EVENT_LIMIT: usize = 64;
const TERMINAL_REPLY_BYTES_LIMIT: usize = 64 * 1024;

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
            .finish()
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
        let mut config = AlacrittyConfig::default();
        config.scrolling_history = scrollback_lines;
        let events = SurfaceEvents::default();
        let term = Term::new(config, &TerminalSize::from(dimensions), events.clone());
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
    pub fn advance(&self, bytes: &[u8]) -> u64 {
        let revision = {
            let mut state = self.inner.lock();
            let TerminalSurfaceState { term, parser, .. } = &mut *state;
            parser.advance(term, bytes);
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
            geometry_epoch: state.geometry_epoch,
        };
        state.active_block = Some(block_id);
        state.anchors.insert(block_id, anchor);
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
                geometry_epoch,
            },
        );
    }

    pub fn finish_block(&self, block_id: BlockId) {
        let mut state = self.inner.lock();
        if state.active_block == Some(block_id) {
            state.active_block = None;
        }
        state.anchors.remove(&block_id);
    }

    pub fn resize(&self, dimensions: TerminalDimensions) -> u64 {
        let mut state = self.inner.lock();
        let size = TerminalSize::from(dimensions);
        if state.term.columns() == size.columns()
            && state.term.screen_lines() == size.screen_lines()
        {
            return state.revision;
        }
        state.term.resize(size);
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
        let mut state = self.inner.lock();
        let active_block = state.active_block;
        let anchor = active_block.and_then(|block_id| state.anchors.get(&block_id).copied());
        let (start_line, anchor_truncated) = anchor
            .map(|anchor| resolve_anchor_line(&state, anchor))
            .unwrap_or((0, false));
        let (lines, first_grid_line) =
            snapshot_rows(&state.term, start_line, max_live_lines.max(1));
        let history = i64::try_from(state.term.grid().history_size()).unwrap_or(i64::MAX);
        let first_absolute = history.saturating_add(i64::from(first_grid_line));
        let anchor_absolute = anchor.map_or(first_absolute, |anchor| anchor.absolute_line);
        let output_start_line =
            usize::try_from(first_absolute.saturating_sub(anchor_absolute).max(0))
                .unwrap_or(usize::MAX);
        let output_total_lines = output_start_line.saturating_add(lines.len());
        let truncated_before = anchor_truncated || output_start_line > 0;
        let modes = terminal_modes(*state.term.mode());
        let damage = take_damage(&mut state.term);
        TerminalSurfaceFrame {
            revision: state.revision,
            block_id: active_block,
            lines: Arc::new(lines),
            output_start_line,
            output_total_lines,
            modes,
            damage,
            truncated_before,
        }
    }

    #[must_use]
    pub fn frame_for_viewport(&self) -> TerminalSurfaceFrame {
        let mut state = self.inner.lock();
        let lines = snapshot_viewport_rows(&state.term);
        let modes = terminal_modes(*state.term.mode());
        let damage = take_damage(&mut state.term);
        TerminalSurfaceFrame {
            revision: state.revision,
            block_id: state.active_block,
            output_start_line: 0,
            output_total_lines: lines.len(),
            lines: Arc::new(lines),
            modes,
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
    max_lines: usize,
) -> (Vec<StyledLine>, i32) {
    if max_lines == 0 {
        return (Vec::new(), start_line);
    }
    let history = i32::try_from(term.grid().history_size()).unwrap_or(i32::MAX);
    let earliest = history.saturating_neg();
    let last_visible = i32::try_from(term.screen_lines().saturating_sub(1)).unwrap_or(i32::MAX);
    let requested_start = start_line.clamp(earliest, last_visible.max(earliest));
    let bounded_start = last_visible
        .saturating_sub(i32::try_from(max_lines.saturating_sub(1)).unwrap_or(i32::MAX))
        .max(requested_start)
        .max(earliest);

    let mut lines = (bounded_start..=last_visible)
        .map(|line| styled_line_from_grid(term, line))
        .collect::<Vec<_>>();

    while lines
        .last()
        .is_some_and(|line| line.runs.iter().all(|run| run.text.trim().is_empty()))
    {
        lines.pop();
    }
    (lines, bounded_start)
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

    for column in 0..term.columns() {
        let cell = &grid[Point::new(Line(line), Column(column))];
        if cell
            .flags
            .contains(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        wrapped |= cell.flags.contains(Flags::WRAPLINE);
        let mut text = String::new();
        if !cell.flags.contains(Flags::HIDDEN) {
            text.push(cell.c);
            if let Some(zerowidth) = cell.zerowidth() {
                text.extend(zerowidth.iter().copied());
            }
        } else {
            text.push(' ');
        }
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

    while runs
        .last()
        .is_some_and(|run| run.text.chars().all(char::is_whitespace))
    {
        runs.pop();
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
        bold: cell
            .flags
            .intersects(Flags::BOLD | Flags::BOLD_ITALIC | Flags::DIM_BOLD),
        faint: cell.flags.intersects(Flags::DIM | Flags::DIM_BOLD),
        italic: cell.flags.intersects(Flags::ITALIC | Flags::BOLD_ITALIC),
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
    const ANSI: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 49, 49),
        (13, 188, 121),
        (229, 229, 16),
        (36, 114, 200),
        (188, 63, 188),
        (17, 168, 205),
        (229, 229, 229),
        (102, 102, 102),
        (241, 76, 76),
        (35, 209, 139),
        (245, 245, 67),
        (59, 142, 234),
        (214, 112, 214),
        (41, 184, 219),
        (255, 255, 255),
    ];
    match index {
        0..=15 => {
            let (r, g, b) = ANSI[usize::from(index)];
            RgbColor::new(r, g, b)
        }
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
