use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    #[must_use]
    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
        }
    }

    #[must_use]
    pub const fn to_hex(self) -> u32 {
        u32::from_le_bytes([self.b, self.g, self.r, 0])
    }
}

/// Product terminal palette shared by the authoritative terminal model and GPUI renderer.
///
/// ANSI indices are terminal semantics, not a UI implementation detail. Keeping the first 16
/// colors here prevents the one-model terminal surface from silently falling back to stock xterm
/// colors while completed/history output still uses the Nexus palette.
#[derive(Clone, Copy, Debug)]
pub struct TerminalPalette;

impl TerminalPalette {
    pub const BACKGROUND: RgbColor = RgbColor::from_hex(0x002a_3b4d);
    pub const FOREGROUND: RgbColor = RgbColor::from_hex(0x009f_a3a7);
    pub const CURSOR: RgbColor = RgbColor::from_hex(0x0017_e1dc);

    pub const ANSI: [RgbColor; 16] = [
        RgbColor::from_hex(0x001d_2b3a),
        RgbColor::from_hex(0x00d9_7d8b),
        RgbColor::from_hex(0x005e_e561),
        RgbColor::from_hex(0x00c8_c858),
        RgbColor::from_hex(0x0017_e1dc),
        RgbColor::from_hex(0x00b6_9ad8),
        RgbColor::from_hex(0x007b_ad9b),
        RgbColor::from_hex(0x009f_a3a7),
        RgbColor::from_hex(0x0070_8393),
        RgbColor::from_hex(0x00ff_899d),
        RgbColor::from_hex(0x005e_e561),
        RgbColor::from_hex(0x00e7_d36f),
        RgbColor::from_hex(0x008f_b8c9),
        RgbColor::from_hex(0x00cb_a6f7),
        RgbColor::from_hex(0x0017_e1dc),
        RgbColor::from_hex(0x00d7_dde4),
    ];

    #[must_use]
    pub fn ansi(index: u8) -> RgbColor {
        Self::ANSI[usize::from(index.min(15))]
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextStyle {
    pub foreground: Option<RgbColor>,
    pub background: Option<RgbColor>,
    pub bold: bool,
    pub faint: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub strikethrough: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StyledRun {
    pub text: String,
    pub style: TextStyle,
    pub hyperlink: Option<String>,
    /// Authoritative terminal-cell width for each grapheme in `text`. Transcript-backed
    /// output fills this vector once in the terminal model; synthetic/read-only UI lines may
    /// leave it empty and use the renderer fallback.
    #[serde(default)]
    pub cell_widths: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct StyledLine {
    pub runs: Vec<StyledRun>,
    pub wrapped: bool,
}

impl StyledLine {
    #[must_use]
    pub fn plain_text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// Byte length of [`Self::plain_text`] without building the concatenated string.
    ///
    /// Persistence budgets need the plain-text size of every block on every topology poll. Callers
    /// that only need the size must not materialize the text: for a large block that allocates one
    /// string per line plus the joined result, on the UI thread, over and over.
    #[must_use]
    pub fn plain_text_len(&self) -> usize {
        self.runs.iter().map(|run| run.text.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_palette_has_stable_product_defaults() {
        assert_eq!(TerminalPalette::BACKGROUND.to_hex(), 0x002a_3b4d);
        assert_eq!(TerminalPalette::FOREGROUND.to_hex(), 0x009f_a3a7);
        assert_eq!(TerminalPalette::ansi(4).to_hex(), 0x0017_e1dc);
        assert_eq!(TerminalPalette::ansi(14).to_hex(), 0x0017_e1dc);
    }

    #[test]
    fn plain_text_len_matches_the_materialized_plain_text() {
        let line = StyledLine {
            runs: vec![
                StyledRun {
                    text: "hello ".to_owned(),
                    style: TextStyle::default(),
                    hyperlink: None,
                    cell_widths: Vec::new(),
                },
                StyledRun {
                    text: "world".to_owned(),
                    style: TextStyle::default(),
                    hyperlink: Some("https://example.invalid".to_owned()),
                    cell_widths: vec![1, 1, 1, 1, 1],
                },
            ],
            wrapped: false,
        };
        assert_eq!(line.plain_text_len(), line.plain_text().len());
        assert_eq!(line.plain_text_len(), "hello world".len());
        // Styling and hyperlinks never contribute to the plain-text byte length.
        assert_eq!(StyledLine::default().plain_text_len(), 0);
    }
}
