//! Adapter from the shipping alacritty-backed surface to the engine-neutral [`nexus_vt_engine::VtEngine`]
//! contract. This is the comparison baseline for the `libghostty-vt` spike, not a second engine.

use std::convert::Infallible;

use nexus_domain::TerminalDimensions;
use nexus_vt_engine::VtEngine;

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
}
