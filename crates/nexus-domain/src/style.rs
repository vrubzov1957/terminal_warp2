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
    #[must_use]
    pub fn background() -> RgbColor {
        crate::theme::active_theme().terminal_background
    }

    #[must_use]
    pub fn foreground() -> RgbColor {
        crate::theme::active_theme().terminal_foreground
    }

    #[must_use]
    pub fn cursor() -> RgbColor {
        crate::theme::active_theme().terminal_cursor
    }

    #[must_use]
    pub fn ansi(index: u8) -> RgbColor {
        crate::theme::active_theme().ansi[usize::from(index.min(15))]
    }
}

/// One terminal cell color as it crosses the daemon/client boundary and the archive.
///
/// The daemon must not resolve ANSI indices for the client: a remote daemon has its own theme,
/// and two clients can show different themes for the same pane. The index travels unresolved and
/// [`TerminalColor::resolve`] runs in the GUI with the client's active theme. Truecolor is already
/// absolute, so it is stored as RGB.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TerminalColor {
    /// SGR 30–37/90–97, 40–47/100–107 and 38;5/48;5. 0–15 use the theme ANSI palette; 16–255
    /// use the standard xterm ramp until an extended theme palette is introduced.
    Indexed { index: u8 },
    /// SGR 38;2 / 48;2.
    Rgb { r: u8, g: u8, b: u8 },
}

impl TerminalColor {
    #[must_use]
    pub const fn indexed(index: u8) -> Self {
        Self::Indexed { index }
    }

    #[must_use]
    pub const fn rgb(color: RgbColor) -> Self {
        Self::Rgb {
            r: color.r,
            g: color.g,
            b: color.b,
        }
    }

    /// Resolve against the *current process* theme. The GUI calls this at paint time; the daemon
    /// only resolves for its own engine state, never for a serialized client style.
    #[must_use]
    pub fn resolve(self) -> RgbColor {
        match self {
            Self::Indexed { index } => indexed_color(index),
            Self::Rgb { r, g, b } => RgbColor::new(r, g, b),
        }
    }
}

/// The standard xterm 256-color ramp, with the first 16 slots taken from the active theme.
#[must_use]
pub fn indexed_color(index: u8) -> RgbColor {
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

/// `skip_serializing_if` helper: a `false` flag is the default and is not written out.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// A text style. Default-valued fields are omitted from the serialized form.
///
/// This is a size fix, not a cosmetic one. Measured on a real 28 MiB `open-sessions.json`,
/// every run wrote a complete style object — `foreground`, `background`, seven `false`
/// flags — at roughly 160 bytes even when the run was completely unstyled. That made the
/// style object 31-60% of the whole archive, more than the output text it decorated.
/// Omitting the defaults changes nothing on read: `#[serde(default)]` restores them, and
/// files written before this change still deserialize because a present field always wins.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<TerminalColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<TerminalColor>,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub faint: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub inverse: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strikethrough: bool,
}

impl TextStyle {
    /// Resolve this style's colors through the current theme. The GUI calls this at paint time;
    /// the daemon must not use it to prepare a client style.
    #[must_use]
    pub fn foreground_rgb(&self) -> Option<RgbColor> {
        self.foreground.map(TerminalColor::resolve)
    }

    #[must_use]
    pub fn background_rgb(&self) -> Option<RgbColor> {
        self.background.map(TerminalColor::resolve)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StyledRun {
    pub text: String,
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hyperlink: Option<String>,
    /// Authoritative terminal-cell width for each grapheme in `text`. Transcript-backed
    /// output fills this vector once in the terminal model; synthetic/read-only UI lines may
    /// leave it empty and use the renderer fallback.
    ///
    /// Never serialized: the archive already carries the text, and a restore can derive widths
    /// with `unicode-width`. All-one vectors are additionally dropped in memory by
    /// [`StyledRun::compact_cell_widths`].
    #[serde(default, skip_serializing)]
    pub cell_widths: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StyledLine {
    pub runs: Vec<StyledRun>,
    #[serde(skip_serializing_if = "is_false")]
    pub wrapped: bool,
}

impl StyledRun {
    /// Drop a width vector that carries no information.
    ///
    /// `cell_widths` used to keep one byte per grapheme for every run, i.e. a second copy of the
    /// text on top of `String`, and the persistence format wrote it out too. For a monospace
    /// terminal the overwhelmingly common case is "every grapheme is one column"; readers already
    /// fall back to `unicode-width` when the vector is empty, so that case can be erased. Wide and
    /// zero-width runs keep their authoritative widths.
    pub fn compact_cell_widths(&mut self) {
        if !self.cell_widths.is_empty() && self.cell_widths.iter().all(|width| *width == 1) {
            self.cell_widths = Vec::new();
        }
    }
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
        crate::theme::set_active_theme(crate::theme::ThemeId::Legacy);
        assert_eq!(TerminalPalette::background().to_hex(), 0x002a_3b4d);
        assert_eq!(TerminalPalette::foreground().to_hex(), 0x009f_a3a7);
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

    #[test]
    fn all_one_cell_widths_are_compacted_away() {
        let mut narrow = StyledRun {
            text: "plain".to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: vec![1, 1, 1, 1, 1],
        };
        narrow.compact_cell_widths();
        assert!(narrow.cell_widths.is_empty());

        let mut wide = StyledRun {
            text: "寬x".to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: vec![2, 1],
        };
        wide.compact_cell_widths();
        assert_eq!(wide.cell_widths, vec![2, 1]);
    }

    #[test]
    fn a_default_style_serializes_to_an_empty_object() {
        // The whole point of omitting defaults: an unstyled run must not carry a 160-byte
        // style object into the session archive.
        let json = serde_json::to_string(&TextStyle::default()).expect("serialize default style");
        assert_eq!(json, "{}");
        let run = StyledRun {
            text: "plain".to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: Vec::new(),
        };
        let json = serde_json::to_string(&run).expect("serialize unstyled run");
        assert_eq!(json, r#"{"text":"plain","style":{}}"#);
    }

    #[test]
    fn omitting_default_style_fields_survives_a_round_trip() {
        // A styled run must keep every non-default field, and a run that had defaults must
        // come back with those defaults restored rather than missing.
        let styled = StyledRun {
            text: "warn".to_owned(),
            style: TextStyle {
                foreground: Some(TerminalColor::rgb(RgbColor::new(1, 2, 3))),
                bold: true,
                underline: true,
                ..TextStyle::default()
            },
            hyperlink: Some("https://example.invalid".to_owned()),
            cell_widths: vec![1, 2, 1],
        };
        let json = serde_json::to_string(&styled).expect("serialize styled run");
        assert!(
            !json.contains("cell_widths"),
            "widths are derived, not archived"
        );
        let restored: StyledRun = serde_json::from_str(&json).expect("deserialize styled run");
        assert!(restored.cell_widths.is_empty());
        assert_eq!(restored.text, styled.text);
        assert_eq!(restored.style, styled.style);
        assert_eq!(restored.hyperlink, styled.hyperlink);

        let unstyled = StyledRun {
            text: "plain".to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: Vec::new(),
        };
        let json = serde_json::to_string(&unstyled).expect("serialize unstyled run");
        let restored: StyledRun = serde_json::from_str(&json).expect("deserialize unstyled run");
        assert_eq!(restored, unstyled);
    }

    #[test]
    fn a_style_written_before_defaults_were_omitted_still_deserializes() {
        // A migrated archive spells out every field, including the defaults. A present field
        // must always win over the default.
        let legacy = r#"{
            "text": "old",
            "style": {
                "foreground": {"kind": "rgb", "r": 9, "g": 8, "b": 7},
                "background": null,
                "bold": true,
                "faint": false,
                "italic": false,
                "underline": false,
                "inverse": false,
                "strikethrough": false
            },
            "hyperlink": null,
            "cell_widths": []
        }"#;
        let restored: StyledRun = serde_json::from_str(legacy).expect("deserialize migrated run");
        assert_eq!(restored.text, "old");
        assert_eq!(
            restored.style.foreground,
            Some(TerminalColor::rgb(RgbColor::new(9, 8, 7)))
        );
        assert!(restored.style.bold);
        assert!(!restored.style.faint);
        assert_eq!(restored.hyperlink, None);
        assert!(restored.cell_widths.is_empty());
    }

    #[test]
    fn terminal_color_serializes_as_a_tagged_object() {
        let indexed = serde_json::to_string(&TerminalColor::indexed(4)).expect("serialize indexed");
        assert_eq!(indexed, r#"{"kind":"indexed","index":4}"#);
        let rgb = serde_json::to_string(&TerminalColor::rgb(RgbColor::new(9, 8, 7)))
            .expect("serialize rgb");
        assert_eq!(rgb, r#"{"kind":"rgb","r":9,"g":8,"b":7}"#);
    }

    #[test]
    fn the_untagged_rgb_shape_is_rejected() {
        // Old archives must be migrated, not silently read. Make the failure explicit.
        let error = serde_json::from_str::<TerminalColor>(r#"{"r":9,"g":8,"b":7}"#)
            .expect_err("untagged RGB is not the new model");
        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn indexed_colors_resolve_through_the_active_theme_for_the_first_sixteen() {
        crate::theme::set_active_theme(crate::theme::ThemeId::Legacy);
        for index in 0..=15u8 {
            assert_eq!(
                TerminalColor::indexed(index).resolve(),
                TerminalPalette::ansi(index)
            );
        }
    }

    #[test]
    fn indexed_colors_resolve_to_the_standard_xterm_ramp_above_fifteen() {
        // 16 is black in the 6x6x6 cube, 196 is pure red, 231 is white, 232-255 are grays.
        assert_eq!(TerminalColor::indexed(16).resolve(), RgbColor::new(0, 0, 0));
        assert_eq!(
            TerminalColor::indexed(196).resolve(),
            RgbColor::new(255, 0, 0)
        );
        assert_eq!(
            TerminalColor::indexed(231).resolve(),
            RgbColor::new(255, 255, 255)
        );
        assert_eq!(
            TerminalColor::indexed(232).resolve(),
            RgbColor::new(8, 8, 8)
        );
        assert_eq!(
            TerminalColor::indexed(255).resolve(),
            RgbColor::new(238, 238, 238)
        );
    }

    #[test]
    fn rgb_colors_resolve_absolutely() {
        let color = TerminalColor::rgb(RgbColor::new(0x12, 0x34, 0x56));
        assert_eq!(color.resolve(), RgbColor::new(0x12, 0x34, 0x56));
    }
}
