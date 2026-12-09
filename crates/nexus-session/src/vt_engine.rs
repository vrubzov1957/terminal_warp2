//! Adapter from the shipping alacritty-backed surface to the engine-neutral [`nexus_vt_engine::VtEngine`]
//! contract. This is the comparison baseline for the `libghostty-vt` backend, not a second engine.

use std::convert::Infallible;

use nexus_domain::{MouseTracking, StyledLine, TerminalColor, TerminalDimensions, TerminalModes};
use nexus_vt_engine::{
    VtColor, VtCursor, VtDirty, VtEngine, VtModes, VtMouseTracking, VtRow, VtRun, VtSnapshot,
    VtStyle,
};

use crate::TerminalSurfaceHandle;

/// [`TerminalSurfaceHandle`] with the small state needed to satisfy [`VtEngine`].
#[derive(Debug)]
pub struct SurfaceVtEngine {
    surface: TerminalSurfaceHandle,
    cols: u16,
    rows: u16,
    max_live_lines: usize,
}

impl SurfaceVtEngine {
    /// Build an alacritty-backed engine for the differential corpus.
    #[must_use]
    pub fn new(cols: u16, rows: u16, scrollback_lines: usize) -> Self {
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols,
                rows,
                pixel_width: 0,
                pixel_height: 0,
            },
            scrollback_lines,
        );
        Self {
            surface,
            cols,
            rows,
            max_live_lines: 1_000_000,
        }
    }
}

impl VtEngine for SurfaceVtEngine {
    type Error = Infallible;

    fn write(&mut self, bytes: &[u8]) {
        self.surface.advance(bytes);
    }

    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), Self::Error> {
        self.surface.resize(
            TerminalDimensions {
                cols,
                rows,
                pixel_width: 0,
                pixel_height: 0,
            },
            self.max_live_lines,
        );
        self.cols = cols;
        self.rows = rows;
        Ok(())
    }

    fn columns(&self) -> u16 {
        self.cols
    }

    fn rows(&self) -> u16 {
        self.rows
    }

    fn viewport_lines(&self) -> Result<Vec<String>, Self::Error> {
        Ok(self
            .surface
            .frame_for_viewport()
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect())
    }

    fn snapshot(&self) -> Result<VtSnapshot, Self::Error> {
        let frame = self.surface.frame_for_viewport();
        let stats = self.surface.grid_stats();
        let viewport = frame.lines.iter().map(row_from_styled_line).collect();
        Ok(VtSnapshot {
            columns: frame.columns,
            rows: u16::try_from(frame.lines.len()).unwrap_or(u16::MAX),
            viewport,
            cursor: VtCursor {
                row: frame.cursor.row,
                column: frame.cursor.column,
                visible: frame.modes.cursor_visible,
            },
            modes: modes_from_surface(&frame.modes),
            dirty: dirty_from_damage(frame.damage.full, frame.damage.rows.is_empty()),
            scrollback_rows: stats.history_rows,
            total_rows: stats.history_rows.saturating_add(frame.lines.len()),
        })
    }
}

fn row_from_styled_line(line: &StyledLine) -> VtRow {
    VtRow {
        runs: line.runs.iter().map(run_from_styled_run).collect(),
        wrapped: line.wrapped,
    }
}

fn run_from_styled_run(run: &nexus_domain::StyledRun) -> VtRun {
    VtRun {
        text: run.text.clone(),
        widths: if run.cell_widths.is_empty() {
            vec![1; run.text.chars().count()]
        } else {
            run.cell_widths.clone()
        },
        style: style_from_domain(&run.style),
        hyperlink: run.hyperlink.clone(),
    }
}

fn style_from_domain(style: &nexus_domain::TextStyle) -> VtStyle {
    VtStyle {
        foreground: style.foreground.map(color_from_domain),
        background: style.background.map(color_from_domain),
        bold: style.bold,
        faint: style.faint,
        italic: style.italic,
        underline: style.underline,
        inverse: style.inverse,
        strikethrough: style.strikethrough,
    }
}

fn color_from_domain(color: TerminalColor) -> VtColor {
    match color {
        TerminalColor::Indexed { index } => VtColor::Palette(index),
        TerminalColor::Rgb { r, g, b } => VtColor::Rgb { r, g, b },
    }
}

fn modes_from_surface(modes: &TerminalModes) -> VtModes {
    VtModes {
        alternate_screen: modes.alternate_screen,
        bracketed_paste: modes.bracketed_paste,
        application_cursor: modes.application_cursor,
        application_keypad: modes.application_keypad,
        mouse_reporting: modes.mouse_reporting,
        mouse_tracking: match modes.mouse_tracking {
            MouseTracking::Off => VtMouseTracking::Off,
            MouseTracking::Click => VtMouseTracking::Click,
            MouseTracking::Drag => VtMouseTracking::Drag,
            MouseTracking::Motion => VtMouseTracking::Motion,
        },
        mouse_sgr: modes.mouse_sgr,
        focus_reporting: modes.focus_reporting,
        synchronized_output: modes.synchronized_output,
        cursor_visible: modes.cursor_visible,
    }
}

fn dirty_from_damage(full: bool, rows_empty: bool) -> VtDirty {
    if full {
        VtDirty::Full
    } else if rows_empty {
        VtDirty::Clean
    } else {
        VtDirty::Partial
    }
}
