//! Engine-neutral terminal emulator contract.
//!
//! The application ships with the `alacritty_terminal`-backed `nexus_session::TerminalSurfaceHandle`
//! and can select the `libghostty-vt` backend at runtime (iteration 150). Both engines implement
//! the same [`VtEngine`] trait and run the same [`conformance`] corpus. Keeping the corpus in this
//! neutral crate is what prevents "tested on Ghostty/macOS, broken on alacritty/Linux" drift: a new
//! engine has to pass the identical cases on every platform before it can be selected.
//!
//! The trait deliberately stops at parsing, state and one structured screen snapshot. Rendering,
//! selection, scrollback persistence and PTY ownership stay outside it and are designed in
//! `nexus-session`.

/// One color as the emulator exposes it.
///
/// The variants are deliberately *unresolved*: an indexed color is compared as an index, not as
/// RGB. The two engines resolve default and palette colors through the same product palette, and
/// keeping indices raw makes the differential corpus independent of theme settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VtColor {
    /// The cell uses the terminal's default color (foreground or background).
    Default,
    /// An entry in the 256-color palette.
    Palette(u8),
    /// A direct 24-bit color (`SGR 38;2` / `48;2`).
    Rgb { r: u8, g: u8, b: u8 },
}

/// Text attributes of a cell.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct VtStyle {
    pub foreground: Option<VtColor>,
    pub background: Option<VtColor>,
    pub bold: bool,
    pub faint: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub strikethrough: bool,
}

/// A run of adjacent cells that share style and hyperlink.
///
/// `text` is the concatenation of the cells' grapheme clusters (a wide glyph contributes its
/// cluster once) and `widths` is one emulator cell width per grapheme cluster. Trailing unpainted
/// blank cells are already trimmed by the adapter, exactly like the shipping surface does for its
/// styled lines.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VtRun {
    pub text: String,
    pub widths: Vec<u8>,
    pub style: VtStyle,
    pub hyperlink: Option<String>,
}

impl VtRun {
    /// Empty run marker used by adapters that build runs incrementally.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// One screen row.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VtRow {
    pub runs: Vec<VtRun>,
    /// Whether the row soft-wraps into the next one.
    pub wrapped: bool,
}

impl VtRow {
    /// Concatenated cell text without a trailing newline.
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut text = String::new();
        for run in &self.runs {
            text.push_str(&run.text);
        }
        text
    }

    /// Whether the row has no painted cells.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.runs.iter().all(|run| run.text.trim().is_empty())
    }
}

/// Cursor position in viewport cells, zero-based.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VtCursor {
    pub row: u16,
    pub column: u16,
    pub visible: bool,
}

/// Mouse reporting granularity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VtMouseTracking {
    #[default]
    Off,
    Click,
    Drag,
    Motion,
}

/// Modes the renderer and input encoder need.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct VtModes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub mouse_reporting: bool,
    pub mouse_tracking: VtMouseTracking,
    pub mouse_sgr: bool,
    pub focus_reporting: bool,
    pub synchronized_output: bool,
    pub cursor_visible: bool,
}

/// Repaint state reported by the engine.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VtDirty {
    /// Nothing changed since the previous snapshot.
    #[default]
    Clean,
    /// Only the listed viewport rows changed.
    Partial,
    /// Global state changed; repaint everything.
    Full,
}

/// One structured snapshot of the visible screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VtSnapshot {
    pub columns: u16,
    pub rows: u16,
    pub viewport: Vec<VtRow>,
    pub cursor: VtCursor,
    pub modes: VtModes,
    pub dirty: VtDirty,
    /// Rows retained above the visible screen.
    pub scrollback_rows: usize,
    /// `scrollback_rows + rows` for the active screen.
    pub total_rows: usize,
}

/// Minimal parsing/state surface shared by terminal emulator engines.
pub trait VtEngine {
    /// Engine-specific construction or transport error.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Feed raw VT bytes exactly as they came from the PTY.
    fn write(&mut self, bytes: &[u8]);

    /// Resize the grid, in character cells.
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), Self::Error>;

    /// Current grid width in cells.
    fn columns(&self) -> u16;

    /// Current grid height in cells.
    fn rows(&self) -> u16;

    /// Visible viewport rows, top to bottom, with trailing blanks preserved.
    fn viewport_lines(&self) -> Result<Vec<String>, Self::Error>;

    /// Structured viewport snapshot: styled runs, cursor, modes and dirty state.
    fn snapshot(&self) -> Result<VtSnapshot, Self::Error>;
}

/// The single differential corpus every [`VtEngine`] implementation is checked against.
///
/// The cases only use VT sequences that affect parsing/state: text, soft wrap, wide cells, `CR`
/// progress, scroll/scroll-region, cursor movement, erase, colors, attributes, grapheme clusters,
/// the alternate screen, mouse modes and a growing/shrinking resize. Scrollback persistence and
/// selection are intentionally absent.
pub mod conformance {
    use super::{VtDirty, VtEngine, VtRow, VtSnapshot, VtStyle};

    /// One scripted differential case.
    #[derive(Clone, Debug)]
    pub struct Case {
        /// Stable name used in failure messages and CI logs.
        pub name: &'static str,
        /// Initial grid width.
        pub cols: u16,
        /// Initial grid height.
        pub rows: u16,
        /// VT chunks fed in order, exactly as PTY reads would arrive.
        pub writes: Vec<Vec<u8>>,
        /// Optional final resize.
        pub resize: Option<(u16, u16)>,
    }

    /// The shared differential corpus.
    #[must_use]
    pub fn cases() -> Vec<Case> {
        fn bytes(text: &str) -> Vec<u8> {
            text.as_bytes().to_vec()
        }

        vec![
            Case {
                name: "plain_text",
                cols: 20,
                rows: 5,
                writes: vec![bytes("hello\r\nworld")],
                resize: None,
            },
            Case {
                name: "soft_wrap",
                cols: 20,
                rows: 5,
                writes: vec![bytes(&"a".repeat(95))],
                resize: None,
            },
            Case {
                name: "wide_cells",
                cols: 20,
                rows: 5,
                writes: vec![bytes("日本語\r\nwide")],
                resize: None,
            },
            Case {
                name: "carriage_return_progress",
                cols: 20,
                rows: 5,
                writes: vec![
                    bytes("10%\r"),
                    bytes("50%\r"),
                    bytes("100%\r"),
                    bytes("done"),
                ],
                resize: None,
            },
            Case {
                name: "scroll",
                cols: 20,
                rows: 5,
                writes: vec![bytes("one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix")],
                resize: None,
            },
            Case {
                name: "scroll_region",
                cols: 20,
                rows: 5,
                writes: vec![bytes("a\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng\r\n\x1b[2S")],
                resize: None,
            },
            Case {
                name: "cursor_and_erase",
                cols: 20,
                rows: 5,
                writes: vec![
                    bytes("abc\r\ndef\r\nghi"),
                    bytes("\x1b[2;2H\x1b[KX"),
                    bytes("\x1b[3;3H!"),
                ],
                resize: None,
            },
            Case {
                name: "colors_and_attributes",
                cols: 30,
                rows: 4,
                writes: vec![bytes(
                    "\x1b[1;31mred bold\x1b[0m \x1b[2;32mfaint green\x1b[0m \x1b[3;34mitalic blue\x1b[0m\r\n\
                     \x1b[4;35munder magenta\x1b[0m \x1b[7;36minverse\x1b[0m \x1b[9;33mstrike\x1b[0m",
                )],
                resize: None,
            },
            Case {
                name: "palette_and_truecolor",
                cols: 30,
                rows: 3,
                writes: vec![bytes(
                    "\x1b[38;5;196menhanced red\x1b[0m \x1b[38;2;10;200;30mrgb green\x1b[0m\r\n\
                     \x1b[48;5;17;38;5;231mblue background\x1b[0m",
                )],
                resize: None,
            },
            Case {
                name: "grapheme_clusters",
                cols: 20,
                rows: 3,
                writes: vec![bytes("e\u{301} ⚡ 日本語")],
                resize: None,
            },
            Case {
                name: "hyperlinks",
                cols: 30,
                rows: 2,
                writes: vec![bytes(
                    "\x1b]8;;https://example.com/a\x1b\\linked\x1b]8;;\x1b\\ plain",
                )],
                resize: None,
            },
            Case {
                name: "alternate_screen",
                cols: 20,
                rows: 4,
                writes: vec![
                    bytes("primary\r\n"),
                    bytes("\x1b[?1049h"),
                    bytes("alternate"),
                    bytes("\x1b[?1049l"),
                ],
                resize: None,
            },
            Case {
                name: "modes",
                cols: 20,
                rows: 4,
                writes: vec![bytes(
                    "\x1b[?1h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h",
                )],
                resize: None,
            },
            Case {
                name: "grow_resize_reflow",
                cols: 10,
                rows: 4,
                writes: vec![bytes("abcdefghijklmnopqrstuvwxyz")],
                resize: Some((20, 4)),
            },
        ]
    }

    /// Feed a case to one engine and return its normalized structured snapshot.
    pub fn record<E: VtEngine>(case: &Case, mut engine: E) -> VtSnapshot {
        for write in &case.writes {
            engine.write(write);
        }
        if let Some((cols, rows)) = case.resize {
            engine.resize(cols, rows).expect("conformance resize");
        }
        normalize(engine.snapshot().expect("conformance snapshot"))
    }

    /// Drop dirty state, trim trailing blank cells and blank rows.
    ///
    /// Dirty tracking is a renderer concern with engine-specific granularity, so the corpus
    /// compares content, cursor and modes only.
    #[must_use]
    pub fn normalize(mut snapshot: VtSnapshot) -> VtSnapshot {
        snapshot.dirty = VtDirty::Clean;
        for row in &mut snapshot.viewport {
            trim_row(row);
        }
        while snapshot.viewport.last().is_some_and(VtRow::is_blank) {
            snapshot.viewport.pop();
        }
        snapshot
    }

    fn trim_row(row: &mut VtRow) {
        while let Some(last) = row.runs.last_mut() {
            if last.style != VtStyle::default() || last.hyperlink.is_some() {
                break;
            }
            while last.text.ends_with(' ') {
                last.text.pop();
                last.widths.pop();
            }
            if last.text.is_empty() {
                row.runs.pop();
            } else {
                break;
            }
        }
    }

    /// Human-readable difference between two normalized snapshots.
    ///
    /// Returns `None` when they match. Colors are compared raw (palette indices stay indices).
    #[must_use]
    pub fn difference(left: &VtSnapshot, right: &VtSnapshot) -> Option<String> {
        if left.columns != right.columns || left.rows != right.rows {
            return Some(format!(
                "grid {}x{} != {}x{}",
                left.columns, left.rows, right.columns, right.rows
            ));
        }
        if left.cursor != right.cursor {
            return Some(format!("cursor {:?} != {:?}", left.cursor, right.cursor));
        }
        if left.modes != right.modes {
            return Some(format!("modes {:?} != {:?}", left.modes, right.modes));
        }
        let rows = left.viewport.len().max(right.viewport.len());
        for index in 0..rows {
            let left_row = left.viewport.get(index);
            let right_row = right.viewport.get(index);
            if left_row != right_row {
                return Some(format!(
                    "row {index}: {} != {}",
                    describe_row(left_row),
                    describe_row(right_row)
                ));
            }
        }
        None
    }

    fn describe_row(row: Option<&VtRow>) -> String {
        row.map_or_else(
            || "<missing>".to_owned(),
            |row| {
                let text = row.plain_text();
                format!("{text:?} wrapped={} runs={}", row.wrapped, row.runs.len())
            },
        )
    }
}
