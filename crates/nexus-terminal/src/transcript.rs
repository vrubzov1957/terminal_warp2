use nexus_domain::{RgbColor, StyledLine, StyledRun, TerminalPalette, TextStyle};
use smallvec::SmallVec;
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TerminalWidthPolicy {
    /// Standard terminal Unicode behavior. VS16 may upgrade a text-presentation symbol to the
    /// grapheme width reported by Unicode terminal-width rules.
    #[default]
    StandardEmojiPresentation,
    /// Warp-compatible Zsh policy: a zero-width VS16 modifier never widens an already written
    /// one-cell base symbol. Intrinsically wide emoji remain two cells.
    ZshCompatible,
}

impl TerminalWidthPolicy {
    #[must_use]
    fn grapheme_width(self, grapheme: &str) -> usize {
        let unicode_width = UnicodeWidthStr::width(grapheme).clamp(1, 2);
        match self {
            Self::StandardEmojiPresentation if grapheme.contains('\u{fe0f}') => {
                unicode_width.max(2)
            }
            Self::StandardEmojiPresentation | Self::ZshCompatible => unicode_width,
        }
    }

    #[must_use]
    fn appended_width(self, previous_width: usize, grapheme: &str, appended: char) -> usize {
        if self == Self::ZshCompatible && appended == '\u{fe0f}' {
            previous_width.clamp(1, 2)
        } else {
            self.grapheme_width(grapheme)
        }
    }
}

fn terminal_width_trace_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("NEXUS_TERMINAL_WIDTH_TRACE").is_some())
}

fn trace_terminal_width(
    policy: TerminalWidthPolicy,
    grapheme: &str,
    previous_width: Option<usize>,
    final_width: usize,
    cursor_before: usize,
    cursor_after: usize,
) {
    if !terminal_width_trace_enabled() || grapheme.is_ascii() {
        return;
    }
    let codepoints = grapheme
        .chars()
        .map(|ch| format!("U+{:04X}", u32::from(ch)))
        .collect::<Vec<_>>()
        .join(" ");
    tracing::debug!(
        target: "nexus::terminal_width",
        ?policy,
        %codepoints,
        previous_width = ?previous_width,
        final_width,
        cursor_before,
        cursor_after,
        "terminal grapheme width resolved"
    );
}

#[derive(Clone, Copy, Debug)]
pub struct TranscriptLimits {
    pub max_lines: usize,
    pub max_columns: usize,
}

impl Default for TranscriptLimits {
    fn default() -> Self {
        Self {
            max_lines: 20_000,
            max_columns: 4_096,
        }
    }
}

/// A bounded, rewrite-capable transcript used by the block projection.
///
/// It is deliberately not a full VT grid. The real terminal core still owns
/// cursor modes, reflow, alternate-screen state and replies. This structure
/// preserves the output most useful in a completed command card, including
/// carriage-return progress updates and common erase/cursor operations.
#[derive(Clone, Debug)]
pub struct TranscriptBuffer {
    lines: Vec<Vec<Cell>>,
    cursor_row: usize,
    cursor_col: usize,
    /// Printable text reached the right margin; the next new grapheme wraps,
    /// but zero-width/variation characters may still extend the last cell.
    wrap_pending: bool,
    saved_cursor: Option<(usize, usize)>,
    style: TextStyle,
    hyperlink: Option<String>,
    limits: TranscriptLimits,
    truncated_before: bool,
    dropped_lines: usize,
    dirty_range: Option<std::ops::Range<usize>>,
    suppress_output: bool,
    width_policy: TerminalWidthPolicy,
}

#[derive(Clone, Debug)]
enum Cell {
    Blank,
    Grapheme {
        text: SmallVec<[u8; 8]>,
        style: TextStyle,
        hyperlink: Option<String>,
    },
    Continuation,
}

impl Cell {
    fn blank() -> Self {
        Self::Blank
    }

    fn is_default_blank(&self) -> bool {
        matches!(self, Self::Blank)
            || matches!(
                self,
                Self::Grapheme {
                    text,
                    style,
                    hyperlink: None,
                } if text.as_slice() == b" " && *style == TextStyle::default()
            )
    }

    fn materialized_parts(&self) -> Option<(&str, TextStyle, Option<&str>)> {
        match self {
            Self::Blank => Some((" ", TextStyle::default(), None)),
            Self::Grapheme {
                text,
                style,
                hyperlink,
            } => Some((grapheme_text(text), *style, hyperlink.as_deref())),
            Self::Continuation => None,
        }
    }
}

impl TranscriptBuffer {
    #[must_use]
    pub fn new(limits: TranscriptLimits) -> Self {
        Self {
            lines: vec![Vec::new()],
            cursor_row: 0,
            cursor_col: 0,
            wrap_pending: false,
            saved_cursor: None,
            style: TextStyle::default(),
            hyperlink: None,
            limits,
            truncated_before: false,
            dropped_lines: 0,
            dirty_range: None,
            suppress_output: false,
            width_policy: TerminalWidthPolicy::default(),
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push(Vec::new());
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.wrap_pending = false;
        self.saved_cursor = None;
        self.truncated_before = false;
        self.dropped_lines = 0;
        self.dirty_range = None;
    }

    pub fn set_suppressed(&mut self, suppressed: bool) {
        if self.suppress_output != suppressed {
            self.wrap_pending = false;
        }
        self.suppress_output = suppressed;
    }

    /// Applies to subsequently printed graphemes only. Existing retained cells are never
    /// reflowed when verified shell metadata arrives late in session bootstrap.
    pub fn set_width_policy(&mut self, policy: TerminalWidthPolicy) {
        self.width_policy = policy;
    }

    #[must_use]
    pub fn width_policy(&self) -> TerminalWidthPolicy {
        self.width_policy
    }

    #[must_use]
    pub fn truncated_before(&self) -> bool {
        self.truncated_before
    }

    pub fn print(&mut self, ch: char) {
        if self.suppress_output {
            return;
        }
        self.ensure_cursor_line();
        if self.append_to_previous_grapheme(ch) {
            return;
        }

        if self.wrap_pending {
            self.line_feed();
            self.carriage_return();
            self.ensure_cursor_line();
        }
        let text = grapheme_bytes(ch);
        let grapheme = grapheme_text(&text);
        let width = self.width_policy.grapheme_width(grapheme);
        let cursor_before = self.cursor_col;
        let start = self.cursor_col.min(self.limits.max_columns);
        let end = start.saturating_add(width).min(self.limits.max_columns);
        if start >= end {
            return;
        }

        let style = self.style;
        let hyperlink = self.hyperlink.clone();
        let line = &mut self.lines[self.cursor_row];
        ensure_line_columns(line, end);
        for column in start..end {
            clear_grapheme_at(line, column);
        }
        // Trace before moving `text` into the cell: `grapheme` borrows that buffer. The
        // authoritative cursor position after this write is `end`.
        trace_terminal_width(self.width_policy, grapheme, None, width, cursor_before, end);
        line[start] = Cell::Grapheme {
            text,
            style,
            hyperlink,
        };
        for cell in line.iter_mut().take(end).skip(start.saturating_add(1)) {
            *cell = Cell::Continuation;
        }
        self.mark_dirty_relative_row(self.cursor_row);
        self.cursor_col = end;
        self.wrap_pending = self.cursor_col >= self.limits.max_columns;
    }

    fn append_to_previous_grapheme(&mut self, ch: char) -> bool {
        if self.cursor_col == 0 {
            return false;
        }
        let row = self.cursor_row;
        let (start, previous, style, hyperlink, old_width) = {
            let line = &self.lines[row];
            let Some(start) = grapheme_start_before(line, self.cursor_col) else {
                return false;
            };
            let (previous, style, hyperlink) = match &line[start] {
                Cell::Grapheme {
                    text,
                    style,
                    hyperlink,
                } => (text.clone(), *style, hyperlink.clone()),
                Cell::Blank | Cell::Continuation => return false,
            };
            (
                start,
                previous,
                style,
                hyperlink,
                grapheme_cell_width(line, start),
            )
        };
        let mut candidate = previous;
        let mut encoded = [0_u8; 4];
        candidate.extend_from_slice(ch.encode_utf8(&mut encoded).as_bytes());
        let candidate_text = grapheme_text(&candidate);
        if candidate_text.graphemes(true).count() != 1 {
            return false;
        }

        let new_width = self
            .width_policy
            .appended_width(old_width, candidate_text, ch);
        let cursor_before = self.cursor_col;
        trace_terminal_width(
            self.width_policy,
            candidate_text,
            Some(old_width),
            new_width,
            cursor_before,
            start.saturating_add(new_width).min(self.limits.max_columns),
        );
        if start.saturating_add(new_width) > self.limits.max_columns {
            // A late presentation selector can turn a one-cell symbol in the final column
            // into a two-cell emoji. Treat the resulting grapheme atomically: clear the
            // provisional text-presentation cell and place the final grapheme on the next
            // row rather than truncating its authoritative width or emitting FE0F alone.
            {
                let line = &mut self.lines[row];
                clear_grapheme_at(line, start);
            }
            self.mark_dirty_relative_row(row);
            self.line_feed();
            self.carriage_return();
            self.ensure_cursor_line();
            let end = new_width.min(self.limits.max_columns);
            if end == 0 {
                return true;
            }
            let line = &mut self.lines[self.cursor_row];
            ensure_line_columns(line, end);
            for column in 0..end {
                clear_grapheme_at(line, column);
            }
            line[0] = Cell::Grapheme {
                text: candidate,
                style,
                hyperlink,
            };
            for cell in line.iter_mut().take(end).skip(1) {
                *cell = Cell::Continuation;
            }
            self.cursor_col = end;
            self.wrap_pending = self.cursor_col >= self.limits.max_columns;
            self.mark_dirty_relative_row(self.cursor_row);
            return true;
        }

        let end = start.saturating_add(new_width).min(self.limits.max_columns);
        if end <= start {
            return false;
        }
        let line = &mut self.lines[row];
        clear_grapheme_at(line, start);
        ensure_line_columns(line, end);
        for column in start..end {
            clear_grapheme_at(line, column);
        }
        line[start] = Cell::Grapheme {
            text: candidate,
            style,
            hyperlink,
        };
        for cell in line.iter_mut().take(end).skip(start.saturating_add(1)) {
            *cell = Cell::Continuation;
        }
        let previous_end = start.saturating_add(old_width);
        if previous_end > end {
            for cell in line.iter_mut().take(previous_end).skip(end) {
                *cell = Cell::blank();
            }
        }
        self.cursor_col = end;
        self.wrap_pending = self.cursor_col >= self.limits.max_columns;
        self.mark_dirty_relative_row(row);
        true
    }

    pub fn line_feed(&mut self) {
        if self.suppress_output {
            return;
        }
        self.wrap_pending = false;
        self.cursor_row = self.cursor_row.saturating_add(1);
        self.ensure_cursor_line();
        self.enforce_line_limit();
    }

    pub fn carriage_return(&mut self) {
        if !self.suppress_output {
            self.wrap_pending = false;
            self.cursor_col = 0;
        }
    }

    pub fn backspace(&mut self) {
        if self.suppress_output || self.cursor_col == 0 {
            return;
        }
        self.wrap_pending = false;
        self.ensure_cursor_line();
        let line = &self.lines[self.cursor_row];
        self.cursor_col = grapheme_start_before(line, self.cursor_col)
            .unwrap_or_else(|| self.cursor_col.saturating_sub(1));
    }

    pub fn tab(&mut self) {
        if self.suppress_output {
            return;
        }
        let next = ((self.cursor_col / 8) + 1) * 8;
        while self.cursor_col < next {
            self.print(' ');
        }
    }

    pub fn cursor_up(&mut self, amount: usize) {
        self.wrap_pending = false;
        self.cursor_row = self.cursor_row.saturating_sub(amount);
    }

    pub fn cursor_down(&mut self, amount: usize) {
        self.wrap_pending = false;
        self.cursor_row = self.cursor_row.saturating_add(amount);
        self.ensure_cursor_line();
    }

    pub fn cursor_forward(&mut self, amount: usize) {
        self.wrap_pending = false;
        self.cursor_col = (self.cursor_col + amount).min(self.limits.max_columns);
    }

    pub fn cursor_back(&mut self, amount: usize) {
        self.wrap_pending = false;
        self.cursor_col = self.cursor_col.saturating_sub(amount);
        self.normalize_cursor_to_grapheme_start();
    }

    pub fn cursor_position(&mut self, row_one_based: usize, col_one_based: usize) {
        self.wrap_pending = false;
        self.cursor_row = row_one_based.saturating_sub(1);
        self.cursor_col = col_one_based.saturating_sub(1).min(self.limits.max_columns);
        self.ensure_cursor_line();
        self.normalize_cursor_to_grapheme_start();
    }

    pub fn erase_in_line(&mut self, mode: u16) {
        self.wrap_pending = false;
        if self.suppress_output {
            return;
        }
        self.ensure_cursor_line();
        self.mark_dirty_relative_row(self.cursor_row);
        let line = &mut self.lines[self.cursor_row];
        match mode {
            0 => {
                let truncate_at = grapheme_start_at(line, self.cursor_col)
                    .unwrap_or(self.cursor_col)
                    .min(line.len());
                line.truncate(truncate_at);
            }
            1 => {
                if !line.is_empty() {
                    let end = self.cursor_col.min(line.len().saturating_sub(1));
                    for column in 0..=end {
                        clear_grapheme_at(line, column);
                        if column < line.len() {
                            line[column] = Cell::blank();
                        }
                    }
                }
            }
            2 => line.clear(),
            _ => {}
        }
    }

    pub fn erase_in_display(&mut self, mode: u16) {
        self.wrap_pending = false;
        if self.suppress_output {
            return;
        }
        let previous_total = self.total_line_count();
        match mode {
            0 => {
                self.mark_dirty_absolute_range(
                    self.dropped_lines.saturating_add(self.cursor_row)..previous_total,
                );
                self.erase_in_line(0);
                self.lines.truncate(self.cursor_row.saturating_add(1));
            }
            1 => {
                self.mark_dirty_absolute_range(
                    self.dropped_lines
                        ..self
                            .dropped_lines
                            .saturating_add(self.cursor_row)
                            .saturating_add(1),
                );
                for line in self.lines.iter_mut().take(self.cursor_row) {
                    line.clear();
                }
                self.erase_in_line(1);
            }
            2 | 3 => {
                self.clear();
                if previous_total > 0 {
                    self.dirty_range = Some(0..previous_total);
                }
            }
            _ => {}
        }
    }

    pub fn save_cursor(&mut self) {
        self.saved_cursor = Some((self.cursor_row, self.cursor_col));
    }

    pub fn restore_cursor(&mut self) {
        self.wrap_pending = false;
        if let Some((row, col)) = self.saved_cursor {
            self.cursor_row = row;
            self.cursor_col = col;
            self.ensure_cursor_line();
            self.normalize_cursor_to_grapheme_start();
        }
    }

    fn normalize_cursor_to_grapheme_start(&mut self) {
        let Some(line) = self.lines.get(self.cursor_row) else {
            return;
        };
        if let Some(start) = grapheme_start_at(line, self.cursor_col) {
            self.cursor_col = start;
        }
    }

    pub fn reset_style(&mut self) {
        self.style = TextStyle::default();
    }

    pub fn set_hyperlink(&mut self, hyperlink: Option<String>) {
        self.hyperlink = hyperlink;
    }

    pub fn apply_sgr(&mut self, params: &[u16]) {
        let params = if params.is_empty() { &[0][..] } else { params };
        let mut i = 0;
        while i < params.len() {
            match params[i] {
                0 => self.reset_style(),
                1 => self.style.bold = true,
                2 => self.style.faint = true,
                3 => self.style.italic = true,
                4 => self.style.underline = true,
                7 => self.style.inverse = true,
                9 => self.style.strikethrough = true,
                22 => {
                    self.style.bold = false;
                    self.style.faint = false;
                }
                23 => self.style.italic = false,
                24 => self.style.underline = false,
                27 => self.style.inverse = false,
                29 => self.style.strikethrough = false,
                30..=37 => self.style.foreground = Some(ansi_color(params[i] - 30, false)),
                39 => self.style.foreground = None,
                40..=47 => self.style.background = Some(ansi_color(params[i] - 40, false)),
                49 => self.style.background = None,
                90..=97 => self.style.foreground = Some(ansi_color(params[i] - 90, true)),
                100..=107 => self.style.background = Some(ansi_color(params[i] - 100, true)),
                38 | 48 => {
                    let foreground = params[i] == 38;
                    if params.get(i + 1) == Some(&5) {
                        if let Some(index) = params.get(i + 2).copied() {
                            if let Ok(index) = u8::try_from(index) {
                                let color = xterm_color(index);
                                if foreground {
                                    self.style.foreground = Some(color);
                                } else {
                                    self.style.background = Some(color);
                                }
                            }
                            i += 2;
                        }
                    } else if params.get(i + 1) == Some(&2) && i + 4 < params.len() {
                        let color = RgbColor::new(
                            u8::try_from(params[i + 2].min(255)).unwrap_or(u8::MAX),
                            u8::try_from(params[i + 3].min(255)).unwrap_or(u8::MAX),
                            u8::try_from(params[i + 4].min(255)).unwrap_or(u8::MAX),
                        );
                        if foreground {
                            self.style.foreground = Some(color);
                        } else {
                            self.style.background = Some(color);
                        }
                        i += 4;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    #[must_use]
    pub fn styled_lines(&self) -> Vec<StyledLine> {
        self.styled_lines_from(0)
    }

    /// Materializes only the newest logical lines. The transcript retains its
    /// full bounded history, but live UI snapshots must not rebuild every old
    /// styled cell whenever another PTY chunk arrives.
    #[must_use]
    pub fn styled_tail_lines(&self, max_lines: usize) -> Vec<StyledLine> {
        let start = self.styled_extent().saturating_sub(max_lines);
        self.styled_lines_from(start)
    }

    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    #[must_use]
    pub fn first_retained_line(&self) -> usize {
        self.dropped_lines
    }

    #[must_use]
    pub fn total_line_count(&self) -> usize {
        self.dropped_lines.saturating_add(self.styled_extent())
    }

    /// Materializes retained lines starting at an absolute transcript line index.
    /// The returned vector is bounded by output produced since the caller's cursor,
    /// rather than by the entire retained history.
    #[must_use]
    pub fn styled_lines_from_absolute(&self, absolute_start: usize) -> Vec<StyledLine> {
        self.styled_lines_absolute_range(absolute_start, self.total_line_count())
    }

    #[must_use]
    pub fn styled_lines_absolute_range(
        &self,
        absolute_start: usize,
        absolute_end: usize,
    ) -> Vec<StyledLine> {
        let retained_start = self.first_retained_line();
        let total = self.total_line_count();
        let absolute_start = absolute_start.max(retained_start).min(total);
        let absolute_end = absolute_end.max(absolute_start).min(total);
        self.styled_lines_range_exact(
            absolute_start.saturating_sub(retained_start),
            absolute_end.saturating_sub(retained_start),
        )
    }

    /// Absolute logical range changed since the preceding published snapshot.
    /// The range may be empty after a screen erase. Consumers own presentation policy:
    /// a completed transcript may compact to the reported total immediately, while a live
    /// block may retain its already-materialized high-water extent across an erase/redraw pair
    /// so chunk boundaries cannot make animated output visibly collapse between PTY reads.
    #[must_use]
    pub fn dirty_absolute_range(&self) -> Option<std::ops::Range<usize>> {
        let retained_start = self.first_retained_line();
        let total = self.total_line_count();
        self.dirty_range.as_ref().map(|range| {
            range.start.max(retained_start).min(total)..range.end.max(retained_start).min(total)
        })
    }

    pub fn mark_snapshot_clean(&mut self) {
        self.dirty_range = None;
    }

    fn styled_extent(&self) -> usize {
        self.lines
            .iter()
            .rposition(|line| !line.is_empty())
            .map_or(0, |index| index.saturating_add(1))
    }

    fn styled_lines_from(&self, start: usize) -> Vec<StyledLine> {
        self.styled_lines_range(start, self.lines.len())
    }

    fn styled_lines_range(&self, start: usize, end: usize) -> Vec<StyledLine> {
        let mut result = self.styled_lines_range_exact(start, end);
        while result.last().is_some_and(|line| line.runs.is_empty()) {
            result.pop();
        }
        result
    }

    fn styled_lines_range_exact(&self, start: usize, end: usize) -> Vec<StyledLine> {
        let start = start.min(self.lines.len());
        let end = end.max(start).min(self.lines.len());
        let mut result = Vec::with_capacity(end.saturating_sub(start));
        for cells in &self.lines[start..end] {
            let mut runs: Vec<StyledRun> = Vec::new();
            let extent = cells
                .iter()
                .rposition(|cell| !cell.is_default_blank())
                .map_or(0, |index| index.saturating_add(1));
            for (column, cell) in cells[..extent].iter().enumerate() {
                let Some((text, style, hyperlink)) = cell.materialized_parts() else {
                    continue;
                };
                let width =
                    u8::try_from(grapheme_cell_width(cells, column).clamp(1, 2)).unwrap_or(1);
                if let Some(last) = runs.last_mut()
                    && last.style == style
                    && last.hyperlink.as_deref() == hyperlink
                {
                    last.text.push_str(text);
                    last.cell_widths.push(width);
                    continue;
                }
                runs.push(StyledRun {
                    text: text.to_owned(),
                    style,
                    hyperlink: hyperlink.map(ToOwned::to_owned),
                    cell_widths: vec![width],
                });
            }
            while runs
                .last()
                .is_some_and(|run| run.text.trim_end().is_empty())
            {
                runs.pop();
            }
            for run in &mut runs {
                run.compact_cell_widths();
            }
            result.push(StyledLine {
                runs,
                wrapped: false,
            });
        }
        result
    }

    fn mark_dirty_relative_row(&mut self, row: usize) {
        let start = self.dropped_lines.saturating_add(row);
        self.mark_dirty_absolute_range(start..start.saturating_add(1));
    }

    fn mark_dirty_absolute_range(&mut self, range: std::ops::Range<usize>) {
        let range = range.start.min(range.end)..range.start.max(range.end);
        self.dirty_range = Some(match self.dirty_range.take() {
            Some(existing) => existing.start.min(range.start)..existing.end.max(range.end),
            None => range,
        });
    }

    fn ensure_cursor_line(&mut self) {
        while self.lines.len() <= self.cursor_row {
            self.lines.push(Vec::new());
        }
    }

    fn enforce_line_limit(&mut self) {
        if self.lines.len() <= self.limits.max_lines {
            return;
        }
        let overflow = self.lines.len() - self.limits.max_lines;
        self.lines.drain(0..overflow);
        self.dropped_lines = self.dropped_lines.saturating_add(overflow);
        self.cursor_row = self.cursor_row.saturating_sub(overflow);
        self.truncated_before = true;
    }
}

fn grapheme_bytes(ch: char) -> SmallVec<[u8; 8]> {
    let mut encoded = [0_u8; 4];
    SmallVec::from_slice(ch.encode_utf8(&mut encoded).as_bytes())
}

fn grapheme_text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("grapheme cells contain valid UTF-8")
}

fn ensure_line_columns(line: &mut Vec<Cell>, columns: usize) {
    while line.len() < columns {
        line.push(Cell::blank());
    }
}

fn grapheme_start_before(line: &[Cell], cursor_col: usize) -> Option<usize> {
    if line.is_empty() || cursor_col == 0 {
        return None;
    }
    grapheme_start_at(
        line,
        cursor_col
            .saturating_sub(1)
            .min(line.len().saturating_sub(1)),
    )
}

fn grapheme_start_at(line: &[Cell], column: usize) -> Option<usize> {
    if column >= line.len() {
        return None;
    }
    let mut current = column;
    loop {
        match line.get(current)? {
            Cell::Blank | Cell::Grapheme { .. } => return Some(current),
            Cell::Continuation if current > 0 => current -= 1,
            Cell::Continuation => return None,
        }
    }
}

fn grapheme_cell_width(line: &[Cell], start: usize) -> usize {
    if !matches!(line.get(start), Some(Cell::Blank | Cell::Grapheme { .. })) {
        return 0;
    }
    1 + line
        .iter()
        .skip(start.saturating_add(1))
        .take_while(|cell| matches!(cell, Cell::Continuation))
        .count()
}

fn clear_grapheme_at(line: &mut [Cell], column: usize) {
    let Some(start) = grapheme_start_at(line, column) else {
        return;
    };
    let width = grapheme_cell_width(line, start);
    for cell in line.iter_mut().skip(start).take(width.max(1)) {
        *cell = Cell::blank();
    }
}

fn ansi_color(index: u16, bright: bool) -> RgbColor {
    let base = u8::try_from(index.min(7)).unwrap_or(7);
    TerminalPalette::ansi(if bright { base.saturating_add(8) } else { base })
}

fn xterm_color(index: u8) -> RgbColor {
    if index < 8 {
        return ansi_color(u16::from(index), false);
    }
    if index < 16 {
        return ansi_color(u16::from(index - 8), true);
    }
    if index < 232 {
        let value = index - 16;
        let r = value / 36;
        let g = (value % 36) / 6;
        let b = value % 6;
        let component = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
        return RgbColor::new(component(r), component(g), component(b));
    }
    let gray = 8 + (index - 232) * 10;
    RgbColor::new(gray, gray, gray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_ansi_colors_match_the_warp_like_terminal_palette() {
        let normal = [
            0x001d_2b3a,
            0x00d9_7d8b,
            0x005e_e561,
            0x00c8_c858,
            0x0017_e1dc,
            0x00b6_9ad8,
            0x007b_ad9b,
            0x009f_a3a7,
        ];
        let bright = [
            0x0070_8393,
            0x00ff_899d,
            0x005e_e561,
            0x00e7_d36f,
            0x008f_b8c9,
            0x00cb_a6f7,
            0x0017_e1dc,
            0x00d7_dde4,
        ];
        for (index, expected) in normal.into_iter().enumerate() {
            assert_eq!(
                ansi_color(
                    u16::try_from(index).expect("ANSI palette index fits u16"),
                    false
                ),
                RgbColor::from_hex(expected)
            );
        }
        for (index, expected) in bright.into_iter().enumerate() {
            assert_eq!(
                ansi_color(
                    u16::try_from(index).expect("ANSI palette index fits u16"),
                    true,
                ),
                RgbColor::from_hex(expected)
            );
        }
    }

    #[test]
    fn carriage_return_rewrites_progress_line() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for c in "10%".chars() {
            transcript.print(c);
        }
        transcript.carriage_return();
        transcript.erase_in_line(2);
        for c in "100%".chars() {
            transcript.print(c);
        }
        assert_eq!(transcript.styled_lines()[0].plain_text(), "100%");
    }

    #[test]
    fn styled_tail_materializes_only_requested_lines() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits {
            max_lines: 10_000,
            max_columns: 80,
        });
        for index in 0..1_000 {
            for character in format!("line {index}").chars() {
                transcript.print(character);
            }
            transcript.line_feed();
            transcript.carriage_return();
        }

        let tail = transcript.styled_tail_lines(32);
        assert_eq!(tail.len(), 32);
        assert_eq!(
            tail.last().map(StyledLine::plain_text).as_deref(),
            Some("line 999")
        );
        assert!(transcript.line_count() >= 1_000);
    }

    #[test]
    fn dirty_range_tracks_multiline_rewrites_and_screen_erases() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for value in ["one", "two", "three"] {
            for character in value.chars() {
                transcript.print(character);
            }
            transcript.line_feed();
            transcript.carriage_return();
        }
        transcript.mark_snapshot_clean();

        transcript.cursor_position(2, 1);
        transcript.erase_in_line(2);
        for character in "rewritten".chars() {
            transcript.print(character);
        }
        assert_eq!(transcript.dirty_absolute_range(), Some(1..2));
        assert_eq!(
            transcript.styled_lines_absolute_range(1, 2)[0].plain_text(),
            "rewritten"
        );

        transcript.mark_snapshot_clean();
        transcript.cursor_position(2, 1);
        transcript.erase_in_line(2);
        let erased = transcript.styled_lines_absolute_range(1, 2);
        assert_eq!(transcript.dirty_absolute_range(), Some(1..2));
        assert_eq!(erased.len(), 1);
        assert!(erased[0].runs.is_empty());

        transcript.mark_snapshot_clean();
        transcript.erase_in_display(2);
        assert_eq!(transcript.total_line_count(), 0);
        assert_eq!(transcript.dirty_absolute_range(), Some(0..0));
    }

    #[test]
    fn wide_emoji_occupies_two_terminal_cells_without_padding_text() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "A💩B".chars() {
            transcript.print(character);
        }

        assert_eq!(transcript.cursor_col, 4);
        assert_eq!(transcript.styled_lines()[0].plain_text(), "A💩B");
    }

    #[test]
    fn standard_policy_emoji_presentation_selector_upgrades_symbol_to_two_authoritative_cells() {
        let mut text = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "A☁B".chars() {
            text.print(character);
        }
        let text_line = text.styled_lines().remove(0);
        assert_eq!(text_line.plain_text(), "A☁B");
        // All-one widths are compacted away; the cursor column is the observable width proof.
        assert!(text_line.runs[0].cell_widths.is_empty());

        let mut emoji = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "A☁️B".chars() {
            emoji.print(character);
        }
        let emoji_line = emoji.styled_lines().remove(0);
        assert_eq!(emoji_line.plain_text(), "A☁️B");
        assert_eq!(emoji.cursor_col, 4);
        assert_eq!(emoji_line.runs[0].cell_widths, vec![1, 2, 1]);
    }

    #[test]
    fn zsh_policy_keeps_one_cell_base_one_cell_when_vs16_arrives() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        transcript.set_width_policy(TerminalWidthPolicy::ZshCompatible);
        for character in "A☁️B".chars() {
            transcript.print(character);
        }
        let line = transcript.styled_lines().remove(0);
        assert_eq!(line.plain_text(), "A☁️B");
        assert!(line.runs[0].cell_widths.is_empty());
        assert_eq!(transcript.cursor_col, 3);
    }

    #[test]
    fn zsh_policy_does_not_narrow_intrinsically_wide_emoji() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        transcript.set_width_policy(TerminalWidthPolicy::ZshCompatible);
        for character in "A💩B".chars() {
            transcript.print(character);
        }
        let line = transcript.styled_lines().remove(0);
        assert_eq!(line.runs[0].cell_widths, vec![1, 2, 1]);
        assert_eq!(transcript.cursor_col, 4);
    }

    #[test]
    fn vs16_at_last_column_moves_final_grapheme_atomically_before_following_text() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits {
            max_lines: 8,
            max_columns: 6,
        });
        for character in "abcde☁️Z".chars() {
            transcript.print(character);
        }
        let lines = transcript.styled_lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].plain_text().trim_end(), "abcde");
        assert_eq!(lines[1].plain_text(), "☁️Z");
        assert_eq!(lines[1].runs[0].cell_widths, vec![2, 1]);
    }

    #[test]
    fn two_emoji_sequences_near_terminal_boundary_do_not_gain_scalar_width() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits {
            max_lines: 8,
            max_columns: 6,
        });
        for character in "ab☁️☁️Z".chars() {
            transcript.print(character);
        }
        let widths = transcript
            .styled_lines()
            .into_iter()
            .flat_map(|line| line.runs.into_iter())
            .flat_map(|run| {
                if run.cell_widths.is_empty() {
                    // All-one widths are compacted away; expand them back for this assertion.
                    vec![1; run.text.chars().count()]
                } else {
                    run.cell_widths
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(widths, vec![1, 1, 2, 2, 1]);
        assert_eq!(
            transcript
                .styled_lines()
                .last()
                .map(StyledLine::plain_text)
                .as_deref(),
            Some("Z")
        );
    }

    #[test]
    fn zsh_two_vs16_emoji_do_not_wrap_as_two_cell_symbols() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits {
            max_lines: 8,
            max_columns: 6,
        });
        transcript.set_width_policy(TerminalWidthPolicy::ZshCompatible);
        for character in "ab☁️☁️Z".chars() {
            transcript.print(character);
        }
        let lines = transcript.styled_lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].plain_text(), "ab☁️☁️Z");
        assert!(lines[0].runs[0].cell_widths.is_empty());
        assert_eq!(transcript.cursor_col, 5);
    }

    #[test]
    fn complex_emoji_sequences_never_expand_beyond_two_cells_per_grapheme() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        let text = "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️";
        for character in text.chars() {
            transcript.print(character);
        }

        assert_eq!(transcript.cursor_col, 6);
        assert_eq!(transcript.styled_lines()[0].plain_text(), text);
    }

    #[test]
    fn zwj_emoji_stays_one_grapheme_during_overwrite() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "👨‍👩‍👧‍👦!".chars() {
            transcript.print(character);
        }
        assert_eq!(transcript.cursor_col, 3);
        assert_eq!(transcript.styled_lines()[0].plain_text(), "👨‍👩‍👧‍👦!");

        transcript.carriage_return();
        for character in "ok".chars() {
            transcript.print(character);
        }
        assert_eq!(transcript.styled_lines()[0].plain_text(), "ok!");
    }

    #[test]
    fn backspace_crosses_a_wide_grapheme_as_one_cell_unit() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "A👍🏽".chars() {
            transcript.print(character);
        }
        transcript.backspace();
        transcript.print('B');

        assert_eq!(transcript.styled_lines()[0].plain_text(), "AB");
    }

    #[test]
    fn combining_mark_and_flag_keep_terminal_column_width() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits::default());
        for character in "e\u{301}🇷🇺".chars() {
            transcript.print(character);
        }

        assert_eq!(transcript.cursor_col, 3);
        assert_eq!(transcript.styled_lines()[0].plain_text(), "e\u{301}🇷🇺");
    }

    #[test]
    fn line_limit_is_bounded() {
        let mut transcript = TranscriptBuffer::new(TranscriptLimits {
            max_lines: 2,
            max_columns: 80,
        });
        for value in ["one", "two", "three"] {
            for c in value.chars() {
                transcript.print(c);
            }
            transcript.line_feed();
            transcript.carriage_return();
        }
        assert!(transcript.truncated_before());
        assert!(transcript.styled_lines().len() <= 2);
        assert!(transcript.first_retained_line() > 0);
        assert_eq!(
            transcript.total_line_count(),
            transcript.first_retained_line() + transcript.styled_lines().len()
        );
    }
}
