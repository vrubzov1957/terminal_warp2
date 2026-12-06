//! Engine-neutral terminal emulator contract.
//!
//! The application ships with the `alacritty_terminal`-backed `nexus_session::TerminalSurfaceHandle`
//! today. The `libghostty-vt` spike is a candidate replacement, so both engines implement the same
//! narrow [`VtEngine`] trait and run the same [`conformance`] corpus. Keeping the corpus in this
//! neutral crate is what prevents "tested on Ghostty/macOS, broken on alacritty/Linux" drift: a new
//! engine has to pass the identical cases on every platform before it can be selected.
//!
//! The trait deliberately stops at parsing/state. Rendering, selection, scrollback persistence and
//! PTY ownership stay outside it and must be designed separately during a migration.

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
}

/// The single differential corpus every [`VtEngine`] implementation is checked against.
///
/// The cases only use VT sequences that affect parsing/state: text, soft wrap, wide cells, `CR`
/// progress, scroll/scroll-region, cursor movement, erase and a growing resize. Terminal renderer
/// behavior, scrollback storage and selection are intentionally absent.
pub mod conformance {
    use super::VtEngine;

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
                name: "grow_resize_reflow",
                cols: 10,
                rows: 4,
                writes: vec![bytes("abcdefghijklmnopqrstuvwxyz")],
                resize: Some((20, 4)),
            },
        ]
    }

    /// Feed a case to one engine and return its normalized viewport.
    ///
    /// Trailing blank rows are removed because the two engines represent the empty area below the
    /// cursor differently; the visible non-blank content and all interior blanks stay exact.
    pub fn record<E: VtEngine>(case: &Case, mut engine: E) -> Vec<String> {
        for write in &case.writes {
            engine.write(write);
        }
        if let Some((cols, rows)) = case.resize {
            engine.resize(cols, rows).expect("conformance resize");
        }
        normalize(engine.viewport_lines().expect("conformance viewport"))
    }

    /// Drop the empty rows below the last non-blank row.
    #[must_use]
    pub fn normalize(mut lines: Vec<String>) -> Vec<String> {
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }
}
