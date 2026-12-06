//! Spike adapter for `libghostty-vt` 1.0.2 (ADR 0039).
//!
//! This crate is deliberately not wired into the application. It links the 1.0.2 C library
//! (prebuilt where published, source-built on Linux) behind the `libghostty-vt` feature and exposes
//! only the surface the migration needs to prove first: create a terminal, feed VT bytes, resize,
//! and read exact viewport rows. The differential test compares it with `TerminalSurfaceHandle`
//! on the same corpus.
//!
//! Release 1.0.2 publishes a universal macOS xcframework, `windows-gnu` zips for `x86_64` and
//! aarch64, and signed source/dependency tarballs. Linux has no prebuilt, so
//! `scripts/prepare-libghostty-vt.sh` builds it with Zig 0.17.x. Iteration 146 validated the
//! macOS prebuilt, the Linux source build (`x86_64` + `aarch64`), runtime on macOS and Linux, and the
//! Windows static link with a cross-compiled C program (ADR 0039).
//!
//! The differential corpus lives in `nexus-vt-engine` and is shared with the shipping surface:
//! `cargo test -p nexus-vt-ghostty --features libghostty-vt` runs the same cases on every OS.

#![cfg(feature = "libghostty-vt")]
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fmt;

type GhosttyTerminal = *mut c_void;
type GhosttyFormatter = *mut c_void;
type GhosttyRenderState = *mut c_void;
type GhosttyRenderStateRowIterator = *mut c_void;
type GhosttyRenderStateRowCells = *mut c_void;
type GhosttyResult = i32;

const GHOSTTY_SUCCESS: GhosttyResult = 0;
const GHOSTTY_FORMATTER_OPT_EMIT: i32 = 1;
const GHOSTTY_FORMATTER_OPT_TRIM: i32 = 3;
const GHOSTTY_FORMATTER_FORMAT_PLAIN: i32 = 0;
const GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR: i32 = 4;
const GHOSTTY_RENDER_STATE_ROW_DATA_CELLS: i32 = 3;
const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW: i32 = 1;
const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8: i32 = 9;
const GHOSTTY_CELL_DATA_WIDE: i32 = 3;
const GHOSTTY_CELL_WIDE_SPACER_TAIL: i32 = 2;
const GHOSTTY_CELL_WIDE_SPACER_HEAD: i32 = 3;

unsafe extern "C" {
    fn ghostty_terminal_new(
        allocator: *const c_void,
        terminal: *mut GhosttyTerminal,
        cols: u16,
        rows: u16,
    ) -> GhosttyResult;
    fn ghostty_terminal_free(terminal: GhosttyTerminal);
    fn ghostty_terminal_vt_write(terminal: GhosttyTerminal, data: *const u8, len: usize);
    fn ghostty_terminal_resize(
        terminal: GhosttyTerminal,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> GhosttyResult;

    fn ghostty_formatter_terminal_new(
        allocator: *const c_void,
        formatter: *mut GhosttyFormatter,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    fn ghostty_formatter_set(
        formatter: GhosttyFormatter,
        option: i32,
        value: *const c_void,
    ) -> GhosttyResult;
    fn ghostty_formatter_format_alloc(
        formatter: GhosttyFormatter,
        allocator: *const c_void,
        out: *mut *mut u8,
        out_len: *mut usize,
    ) -> GhosttyResult;
    fn ghostty_formatter_free(formatter: GhosttyFormatter);
    fn ghostty_free(allocator: *const c_void, pointer: *mut u8, len: usize);

    fn ghostty_render_state_new(
        allocator: *const c_void,
        state: *mut GhosttyRenderState,
    ) -> GhosttyResult;
    fn ghostty_render_state_free(state: GhosttyRenderState);
    fn ghostty_render_state_update(
        state: GhosttyRenderState,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    fn ghostty_render_state_get(
        state: GhosttyRenderState,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    fn ghostty_render_state_row_iterator_new(
        allocator: *const c_void,
        iterator: *mut GhosttyRenderStateRowIterator,
    ) -> GhosttyResult;
    fn ghostty_render_state_row_iterator_free(iterator: GhosttyRenderStateRowIterator);
    fn ghostty_render_state_row_iterator_next(iterator: GhosttyRenderStateRowIterator) -> bool;
    fn ghostty_render_state_row_cells_new(
        allocator: *const c_void,
        cells: *mut GhosttyRenderStateRowCells,
    ) -> GhosttyResult;
    fn ghostty_render_state_row_cells_free(cells: GhosttyRenderStateRowCells);
    fn ghostty_render_state_row_get(
        iterator: GhosttyRenderStateRowIterator,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    fn ghostty_render_state_row_cells_next(cells: GhosttyRenderStateRowCells) -> bool;
    fn ghostty_render_state_row_cells_get(
        cells: GhosttyRenderStateRowCells,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    fn ghostty_cell_get(cell: u64, data: i32, out: *mut c_void) -> GhosttyResult;
}

#[repr(C)]
struct GhosttyBuffer {
    ptr: *mut u8,
    cap: usize,
    len: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GhosttyError {
    Status(GhosttyResult),
}

impl fmt::Display for GhosttyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(code) => write!(formatter, "libghostty-vt returned status {code}"),
        }
    }
}

impl std::error::Error for GhosttyError {}

/// Minimal safe owner of a Ghostty terminal.
#[derive(Debug)]
pub struct GhosttyVt {
    raw: GhosttyTerminal,
    cols: u16,
    rows: u16,
}

impl GhosttyVt {
    /// Create a terminal with the default allocator and default scrollback limits.
    pub fn new(cols: u16, rows: u16) -> Result<Self, GhosttyError> {
        let mut raw: GhosttyTerminal = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out-pointer; the null allocator selects the default.
        let status = unsafe {
            ghostty_terminal_new(std::ptr::null(), std::ptr::from_mut(&mut raw), cols, rows)
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        Ok(Self { raw, cols, rows })
    }

    /// Feed raw VT bytes exactly as they came from a PTY.
    pub fn write(&mut self, bytes: &[u8]) {
        // SAFETY: `raw` is a live terminal owned by `self`, and the slice is valid for the call.
        unsafe { ghostty_terminal_vt_write(self.raw, bytes.as_ptr(), bytes.len()) };
    }

    /// Resize the grid. The primary screen reflows wrapped lines inside the engine.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), GhosttyError> {
        // SAFETY: `raw` is live; the pixel cell size is irrelevant for text parity.
        let status = unsafe { ghostty_terminal_resize(self.raw, cols, rows, 8, 16) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        self.cols = cols;
        self.rows = rows;
        Ok(())
    }

    #[must_use]
    pub fn columns(&self) -> u16 {
        self.cols
    }

    #[must_use]
    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// Format the whole terminal (scrollback plus viewport) as plain text.
    pub fn plain_text(&self) -> Result<String, GhosttyError> {
        let mut formatter: GhosttyFormatter = std::ptr::null_mut();
        // SAFETY: `raw` is live and `formatter` is a valid out-pointer.
        let status = unsafe {
            ghostty_formatter_terminal_new(
                std::ptr::null(),
                std::ptr::from_mut(&mut formatter),
                self.raw,
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let text = Self::format_with(formatter);
        // SAFETY: the formatter was created above and is not used afterwards.
        unsafe { ghostty_formatter_free(formatter) };
        text
    }

    /// Read the visible viewport row by row, including trailing blank rows.
    ///
    /// The plain formatter includes scrollback and trims trailing blank lines, which makes it
    /// unsuitable for an exact screen comparison. The render state is the same viewport the
    /// future renderer will paint.
    pub fn viewport_lines(&self) -> Result<Vec<String>, GhosttyError> {
        let mut state: GhosttyRenderState = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the null allocator selects the default.
        let status =
            unsafe { ghostty_render_state_new(std::ptr::null(), std::ptr::from_mut(&mut state)) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let result = self.read_viewport(state);
        // SAFETY: `state` was created above and is not used afterwards.
        unsafe { ghostty_render_state_free(state) };
        result
    }

    fn read_viewport(&self, state: GhosttyRenderState) -> Result<Vec<String>, GhosttyError> {
        // SAFETY: the render state and terminal are live.
        let status = unsafe { ghostty_render_state_update(state, self.raw) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let mut rows: GhosttyRenderStateRowIterator = std::ptr::null_mut();
        // SAFETY: out-pointer is valid.
        let status = unsafe {
            ghostty_render_state_row_iterator_new(std::ptr::null(), std::ptr::from_mut(&mut rows))
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        // SAFETY: `rows` is live; the render state owns the iterator value.
        let status = unsafe {
            ghostty_render_state_get(
                state,
                GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                std::ptr::addr_of_mut!(rows).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: the iterator exists and is not used after this point.
            unsafe { ghostty_render_state_row_iterator_free(rows) };
            return Err(GhosttyError::Status(status));
        }

        let result = self.read_rows(rows);
        // SAFETY: both handles are live and owned here.
        unsafe { ghostty_render_state_row_iterator_free(rows) };
        result
    }

    fn read_rows(&self, rows: GhosttyRenderStateRowIterator) -> Result<Vec<String>, GhosttyError> {
        let mut cells: GhosttyRenderStateRowCells = std::ptr::null_mut();
        // SAFETY: out-pointer is valid.
        let status = unsafe {
            ghostty_render_state_row_cells_new(std::ptr::null(), std::ptr::from_mut(&mut cells))
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let mut output = Vec::with_capacity(usize::from(self.rows));
        // SAFETY: the iterator is positioned by the library before each read.
        while unsafe { ghostty_render_state_row_iterator_next(rows) } {
            // SAFETY: `rows` is live; `cells` is a valid out-pointer.
            let status = unsafe {
                ghostty_render_state_row_get(
                    rows,
                    GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                    std::ptr::addr_of_mut!(cells).cast(),
                )
            };
            if status != GHOSTTY_SUCCESS {
                // SAFETY: `cells` was created above.
                unsafe { ghostty_render_state_row_cells_free(cells) };
                return Err(GhosttyError::Status(status));
            }
            let mut line = String::new();
            // SAFETY: the cells iterator is positioned by the library.
            while unsafe { ghostty_render_state_row_cells_next(cells) } {
                let mut raw: u64 = 0;
                // SAFETY: `cells` is live and `raw` is a valid out-pointer.
                let raw_status = unsafe {
                    ghostty_render_state_row_cells_get(
                        cells,
                        GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
                        std::ptr::addr_of_mut!(raw).cast(),
                    )
                };
                if raw_status == GHOSTTY_SUCCESS {
                    let mut wide: i32 = 0;
                    // SAFETY: `raw` is a valid cell value from the library.
                    let wide_status = unsafe {
                        ghostty_cell_get(
                            raw,
                            GHOSTTY_CELL_DATA_WIDE,
                            std::ptr::addr_of_mut!(wide).cast(),
                        )
                    };
                    if wide_status == GHOSTTY_SUCCESS
                        && (wide == GHOSTTY_CELL_WIDE_SPACER_TAIL
                            || wide == GHOSTTY_CELL_WIDE_SPACER_HEAD)
                    {
                        continue;
                    }
                }
                let mut buffer = [0u8; 64];
                let mut value = GhosttyBuffer {
                    ptr: buffer.as_mut_ptr(),
                    cap: buffer.len(),
                    len: 0,
                };
                // SAFETY: `cells` is live and `value` describes a valid byte buffer.
                let status = unsafe {
                    ghostty_render_state_row_cells_get(
                        cells,
                        GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
                        std::ptr::addr_of_mut!(value).cast(),
                    )
                };
                if status == GHOSTTY_SUCCESS && value.len > 0 {
                    let len = value.len.min(buffer.len());
                    line.push_str(&String::from_utf8_lossy(&buffer[..len]));
                } else {
                    line.push(' ');
                }
            }
            output.push(line.trim_end().to_owned());
        }
        // SAFETY: `cells` was created above and is no longer used.
        unsafe { ghostty_render_state_row_cells_free(cells) };
        Ok(output)
    }

    fn format_with(formatter: GhosttyFormatter) -> Result<String, GhosttyError> {
        let emit = GHOSTTY_FORMATTER_FORMAT_PLAIN;
        // SAFETY: `formatter` is live and the option values match the C enum types.
        let status = unsafe {
            ghostty_formatter_set(
                formatter,
                GHOSTTY_FORMATTER_OPT_EMIT,
                std::ptr::addr_of!(emit).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let trim = true;
        // SAFETY: as above; `trim` is a C-compatible `bool`.
        let status = unsafe {
            ghostty_formatter_set(
                formatter,
                GHOSTTY_FORMATTER_OPT_TRIM,
                std::ptr::addr_of!(trim).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }

        let mut buffer: *mut u8 = std::ptr::null_mut();
        let mut length = 0usize;
        // SAFETY: `buffer` and `length` are valid out-pointers; the returned allocation is owned
        // by the caller and freed below with the same default allocator.
        let status = unsafe {
            ghostty_formatter_format_alloc(
                formatter,
                std::ptr::null(),
                std::ptr::from_mut(&mut buffer),
                std::ptr::from_mut(&mut length),
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let text = if buffer.is_null() || length == 0 {
            String::new()
        } else {
            // SAFETY: the library returned a buffer of `length` initialized bytes.
            let bytes = unsafe { std::slice::from_raw_parts(buffer, length) };
            String::from_utf8_lossy(bytes).into_owned()
        };
        // SAFETY: `buffer` came from the library's default allocator and has not been freed.
        unsafe { ghostty_free(std::ptr::null(), buffer, length) };
        Ok(text)
    }
}

impl Drop for GhosttyVt {
    fn drop(&mut self) {
        // SAFETY: `raw` is owned by `self` and freed exactly once.
        unsafe { ghostty_terminal_free(self.raw) };
    }
}

impl nexus_vt_engine::VtEngine for GhosttyVt {
    type Error = GhosttyError;

    fn write(&mut self, bytes: &[u8]) {
        GhosttyVt::write(self, bytes);
    }

    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), Self::Error> {
        GhosttyVt::resize(self, cols, rows)
    }

    fn columns(&self) -> u16 {
        GhosttyVt::columns(self)
    }

    fn rows(&self) -> u16 {
        GhosttyVt::rows(self)
    }

    fn viewport_lines(&self) -> Result<Vec<String>, Self::Error> {
        GhosttyVt::viewport_lines(self)
    }
}

#[cfg(all(test, feature = "libghostty-vt"))]
mod tests {
    use super::*;
    use nexus_domain::TerminalDimensions;
    use nexus_session::TerminalSurfaceHandle;

    fn dimensions(cols: u16, rows: u16) -> TerminalDimensions {
        TerminalDimensions {
            cols,
            rows,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    fn surface_viewport(
        cols: u16,
        rows: u16,
        writes: &[Vec<u8>],
        resize: Option<(u16, u16)>,
    ) -> Vec<String> {
        let surface = TerminalSurfaceHandle::new(dimensions(cols, rows), 1_000);
        for write in writes {
            surface.advance(write);
        }
        if let Some((cols, rows)) = resize {
            surface.resize(dimensions(cols, rows), 1_000_000);
        }
        let frame = surface.frame_for_viewport();
        let lines: Vec<String> = frame
            .lines
            .iter()
            .map(|line| line.plain_text().trim_end().to_owned())
            .collect();
        lines
    }

    fn ghostty_viewport(
        cols: u16,
        rows: u16,
        writes: &[Vec<u8>],
        resize: Option<(u16, u16)>,
    ) -> Vec<String> {
        let mut terminal = GhosttyVt::new(cols, rows).expect("ghostty terminal");
        for write in writes {
            terminal.write(write);
        }
        if let Some((cols, rows)) = resize {
            terminal.resize(cols, rows).expect("ghostty resize");
        }
        terminal.viewport_lines().expect("ghostty viewport")
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    /// Known divergence: when the grid shrinks below an already-wrapped logical line, Ghostty
    /// scrolls the viewport so the final row stays visible, while `alacritty_terminal` keeps the
    /// cursor row in place and moves the overflow out of the viewport. Nexus currently hides this
    /// difference by reflowing stored rows at read time; a migration must decide which viewport
    /// anchor to preserve (ADR 0039).
    #[test]
    fn shrinking_resize_viewport_anchor_differs() {
        let writes = [bytes(&"a".repeat(80))];
        let surface = surface_viewport(30, 5, &writes, Some((12, 5)));
        let ghostty = ghostty_viewport(30, 5, &writes, Some((12, 5)));
        assert_ne!(surface, ghostty);
        let non_empty = |lines: &[String]| lines.iter().filter(|line| !line.is_empty()).count();
        assert!(non_empty(&surface) < non_empty(&ghostty));
    }
}
