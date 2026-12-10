//! `libghostty-vt` 1.0.2 adapter (ADR 0039, ADR 0043).
//!
//! This crate links the 1.0.2 C library (prebuilt where published, source-built on Linux) behind
//! the `libghostty-vt` feature. It exposes the parsing/state surface plus one structured screen
//! snapshot: cells with grapheme clusters, styles, colors, hyperlinks, wide-cell widths, cursor,
//! modes and dirty rows. The application can select it at runtime through `nexus-session`; the
//! differential corpus in `nexus-vt-engine` stays the gate on every platform.
//!
//! Release 1.0.2 publishes a universal macOS xcframework, `windows-gnu` zips for `x86_64` and
//! aarch64, and signed source/dependency tarballs. Linux has no prebuilt, so
//! `scripts/prepare-libghostty-vt.sh` builds it with Zig 0.17.x. Iteration 146 validated the
//! macOS prebuilt, the Linux source build (`x86_64` + `aarch64`), runtime on macOS and Linux, and the
//! Windows static link with a cross-compiled C program (ADR 0039).
//!
//! ```bash
//! export PATH="$(dirname "$(rustup which cargo)"):$PATH"
//! NEXUS_LIBGHOSTTY_VT=1 scripts/cargo-nexus.sh test -p nexus-vt-ghostty --features libghostty-vt
//! ```

#![cfg(feature = "libghostty-vt")]
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fmt;

use nexus_vt_engine::{
    VtColor, VtCursor, VtDirty, VtModes, VtMouseTracking, VtRow, VtRun, VtSnapshot, VtStyle,
};

pub type GhosttyTerminal = *mut c_void;
type GhosttyFormatter = *mut c_void;
type GhosttyRenderState = *mut c_void;
type GhosttyRenderStateRowIterator = *mut c_void;
type GhosttyRenderStateRowCells = *mut c_void;
type GhosttyResult = i32;
type GhosttyTrackedGridRef = *mut c_void;

const GHOSTTY_SUCCESS: GhosttyResult = 0;
const GHOSTTY_OUT_OF_SPACE: GhosttyResult = -3;
const GHOSTTY_FORMATTER_OPT_EMIT: i32 = 1;
const GHOSTTY_FORMATTER_OPT_TRIM: i32 = 3;
const GHOSTTY_FORMATTER_FORMAT_PLAIN: i32 = 0;
const GHOSTTY_RENDER_STATE_DATA_DIRTY: i32 = 3;
const GHOSTTY_RENDER_STATE_OPT_OVERSCAN: i32 = 2;
const GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR: i32 = 4;
const GHOSTTY_RENDER_STATE_DATA_CURSOR: i32 = 18;
const GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY: i32 = 1;
const GHOSTTY_RENDER_STATE_ROW_DATA_RAW: i32 = 2;
const GHOSTTY_RENDER_STATE_ROW_DATA_CELLS: i32 = 3;
const GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y: i32 = 6;
const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW: i32 = 1;
const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE: i32 = 2;
const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8: i32 = 9;
const GHOSTTY_CELL_DATA_WIDE: i32 = 3;
const GHOSTTY_CELL_DATA_HAS_HYPERLINK: i32 = 7;
const GHOSTTY_CELL_WIDE_WIDE: i32 = 1;
const GHOSTTY_CELL_WIDE_SPACER_TAIL: i32 = 2;
const GHOSTTY_CELL_WIDE_SPACER_HEAD: i32 = 3;
const GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE: i32 = 7;
const GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN: i32 = 6;
const GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS: i32 = 15;
const GHOSTTY_TERMINAL_DATA_TOTAL_ROWS: i32 = 14;
const GHOSTTY_TERMINAL_DATA_MODE: i32 = 37;
const GHOSTTY_TERMINAL_OPT_USERDATA: i32 = 1;
const GHOSTTY_TERMINAL_OPT_WRITE_PTY: i32 = 2;
const GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND: i32 = 12;
const GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND: i32 = 13;
const GHOSTTY_TERMINAL_OPT_COLOR_PALETTE: i32 = 15;
const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES: i32 = 28;
const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES: i32 = 29;
const GHOSTTY_STYLE_COLOR_PALETTE: u8 = 1;
const GHOSTTY_STYLE_COLOR_RGB: u8 = 2;
const GHOSTTY_STYLE_FLAG_BOLD: u16 = 1 << 0;
const GHOSTTY_STYLE_FLAG_ITALIC: u16 = 1 << 1;
const GHOSTTY_STYLE_FLAG_FAINT: u16 = 1 << 2;
const GHOSTTY_STYLE_FLAG_INVERSE: u16 = 1 << 4;
const GHOSTTY_STYLE_FLAG_STRIKETHROUGH: u16 = 1 << 6;
const GHOSTTY_STYLE_UNDERLINE_MASK: u16 = 0x7 << 8;

const GHOSTTY_TERMINAL_SCREEN_ALTERNATE: i32 = 1;

#[repr(C)]
struct GhosttyBuffer {
    ptr: *mut u8,
    cap: usize,
    len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GhosttyRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl GhosttyRgb {
    const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
union GhosttyStyleValue {
    palette: u8,
    rgb: GhosttyRgb,
}

impl Default for GhosttyStyleValue {
    fn default() -> Self {
        Self { palette: 0 }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GhosttyStyleColor {
    tag: u8,
    value: GhosttyStyleValue,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GhosttyStyle {
    fg_color: GhosttyStyleColor,
    bg_color: GhosttyStyleColor,
    underline_color: GhosttyStyleColor,
    flags: u16,
    reserved: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GhosttyRenderStateCursor {
    size: usize,
    viewport_has_value: bool,
    viewport_x: u16,
    viewport_y: u16,
    wide_tail: bool,
    visible: bool,
    blinking: bool,
    password_input: bool,
    visual_style: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GhosttyRenderStateOverscan {
    above: u16,
    below: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GhosttyTerminalModeConfig {
    mode: u16,
    value: bool,
}

#[repr(C)]
struct GhosttyGridRef {
    node: *mut c_void,
    x: u16,
    y: u16,
}

#[repr(C)]
struct GhosttyPointCoordinate {
    x: u16,
    y: u32,
}

#[repr(C)]
struct GhosttyPointValue {
    coordinate: GhosttyPointCoordinate,
    _padding: [u64; 2],
}

#[repr(C)]
struct GhosttyPoint {
    tag: i32,
    value: GhosttyPointValue,
}

const GHOSTTY_POINT_TAG_SCREEN: i32 = 2;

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
    fn ghostty_terminal_get(
        terminal: GhosttyTerminal,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    fn ghostty_terminal_set(
        terminal: GhosttyTerminal,
        option: i32,
        value: *const c_void,
    ) -> GhosttyResult;

    fn ghostty_terminal_grid_ref(
        terminal: GhosttyTerminal,
        point: GhosttyPoint,
        out_ref: *mut GhosttyGridRef,
    ) -> GhosttyResult;
    fn ghostty_terminal_grid_ref_track(
        terminal: GhosttyTerminal,
        point: GhosttyPoint,
        out_ref: *mut GhosttyTrackedGridRef,
    ) -> GhosttyResult;
    fn ghostty_tracked_grid_ref_point(
        ref_: GhosttyTrackedGridRef,
        tag: i32,
        out_point: *mut GhosttyPointCoordinate,
    ) -> GhosttyResult;
    fn ghostty_tracked_grid_ref_has_value(ref_: GhosttyTrackedGridRef) -> bool;
    fn ghostty_tracked_grid_ref_free(ref_: GhosttyTrackedGridRef);
    fn ghostty_grid_ref_cell(ref_: *const GhosttyGridRef, out_cell: *mut u64) -> GhosttyResult;
    fn ghostty_grid_ref_style(
        ref_: *const GhosttyGridRef,
        out_style: *mut GhosttyStyle,
    ) -> GhosttyResult;
    fn ghostty_grid_ref_row(ref_: *const GhosttyGridRef, out_row: *mut u64) -> GhosttyResult;
    fn ghostty_grid_ref_graphemes(
        ref_: *const GhosttyGridRef,
        buf: *mut u32,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
    fn ghostty_grid_ref_hyperlink_uri(
        ref_: *const GhosttyGridRef,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
    fn ghostty_row_get(row: u64, data: i32, out: *mut c_void) -> GhosttyResult;
    fn ghostty_cell_get(cell: u64, data: i32, out: *mut c_void) -> GhosttyResult;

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
    fn ghostty_render_state_clean(state: GhosttyRenderState) -> GhosttyResult;
    fn ghostty_render_state_set(
        state: GhosttyRenderState,
        option: i32,
        value: *const c_void,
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

/// Product palette applied to the Ghostty terminal.
///
/// The first sixteen entries are the product ANSI colors; the remaining entries use the standard
/// xterm cube ramp, exactly like the shipping surface's `xterm_color`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GhosttyPalette {
    pub ansi: [GhosttyRgb; 16],
    pub foreground: GhosttyRgb,
    pub background: GhosttyRgb,
}

impl Default for GhosttyPalette {
    fn default() -> Self {
        Self {
            ansi: [
                GhosttyRgb::new(0, 0, 0),
                GhosttyRgb::new(205, 49, 49),
                GhosttyRgb::new(13, 188, 121),
                GhosttyRgb::new(229, 229, 16),
                GhosttyRgb::new(36, 114, 200),
                GhosttyRgb::new(188, 63, 188),
                GhosttyRgb::new(17, 168, 205),
                GhosttyRgb::new(229, 229, 229),
                GhosttyRgb::new(102, 102, 102),
                GhosttyRgb::new(241, 76, 76),
                GhosttyRgb::new(35, 209, 139),
                GhosttyRgb::new(245, 245, 67),
                GhosttyRgb::new(59, 142, 234),
                GhosttyRgb::new(214, 112, 214),
                GhosttyRgb::new(41, 184, 219),
                GhosttyRgb::new(255, 255, 255),
            ],
            foreground: GhosttyRgb::new(229, 229, 229),
            background: GhosttyRgb::new(0, 0, 0),
        }
    }
}

/// A tracked reference to one cell that follows the content across scrolls and pruning.
///
/// The session uses it to separate "rows appended" from "rows trimmed" when the scrollback ring is
/// at its cap, which is what keeps block anchors stable.
pub struct GhosttyTrackedRef {
    raw: GhosttyTrackedGridRef,
}

impl GhosttyTrackedRef {
    /// Current position in full-screen coordinates, or `None` when the content was pruned.
    #[must_use]
    pub fn screen_point(&self) -> Option<(u16, u32)> {
        let mut point = GhosttyPointCoordinate { x: 0, y: 0 };
        // SAFETY: `raw` is owned by this reference and the out-pointer is valid.
        let status = unsafe {
            ghostty_tracked_grid_ref_point(
                self.raw,
                GHOSTTY_POINT_TAG_SCREEN,
                std::ptr::addr_of_mut!(point),
            )
        };
        (status == GHOSTTY_SUCCESS).then_some((point.x, point.y))
    }

    /// Whether the tracked content still exists.
    #[must_use]
    pub fn has_value(&self) -> bool {
        // SAFETY: `raw` is owned by this reference.
        unsafe { ghostty_tracked_grid_ref_has_value(self.raw) }
    }
}

impl Drop for GhosttyTrackedRef {
    fn drop(&mut self) {
        // SAFETY: `raw` is owned by this reference and freed exactly once.
        unsafe { ghostty_tracked_grid_ref_free(self.raw) };
    }
}

impl std::fmt::Debug for GhosttyTrackedRef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GhosttyTrackedRef")
            .field("point", &self.screen_point())
            .finish()
    }
}

/// One styled run of a screen row.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GhosttyRun {
    pub text: String,
    pub widths: Vec<u8>,
    pub style: VtStyle,
    pub hyperlink: Option<String>,
}

/// One screen row.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GhosttyRowSnapshot {
    pub runs: Vec<GhosttyRun>,
    pub wrapped: bool,
}

/// Cursor and modes reported by the render state.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GhosttyCursorSnapshot {
    pub row: u16,
    pub column: u16,
    pub visible: bool,
}

/// Sink for terminal-generated PTY replies (DSR/DA, mode queries).
pub type ReplySink = Box<dyn Fn(&[u8]) + Send + Sync>;

/// Callback payload for terminal-generated PTY replies.
struct ReplySinkHolder {
    sink: ReplySink,
}

unsafe extern "C" fn reply_trampoline(
    _terminal: GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    if userdata.is_null() || data.is_null() {
        return;
    }
    // SAFETY: `userdata` is the live `ReplySinkHolder` installed by `set_reply_sink` and the
    // library guarantees `data`/`len` for the duration of this call.
    let holder = unsafe { &*userdata.cast::<ReplySinkHolder>() };
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    (holder.sink)(bytes);
}

/// Minimal safe owner of a Ghostty terminal.
#[derive(Debug)]
pub struct GhosttyVt {
    raw: GhosttyTerminal,
    render_state: GhosttyRenderState,
    cols: u16,
    rows: u16,
    palette: [GhosttyRgb; 256],
    reply_sink: Option<*mut ReplySinkHolder>,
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
        let mut render_state: GhosttyRenderState = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the null allocator selects the default.
        let status = unsafe {
            ghostty_render_state_new(std::ptr::null(), std::ptr::from_mut(&mut render_state))
        };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: `raw` was created above and is owned here.
            unsafe { ghostty_terminal_free(raw) };
            return Err(GhosttyError::Status(status));
        }
        let mut terminal = Self {
            raw,
            render_state,
            cols,
            rows,
            palette: [GhosttyRgb::default(); 256],
            reply_sink: None,
        };
        terminal.set_palette(GhosttyPalette::default());
        Ok(terminal)
    }

    /// Apply a product palette for default and indexed colors.
    pub fn set_palette(&mut self, palette: GhosttyPalette) {
        let mut table = [GhosttyRgb::default(); 256];
        table[..16].copy_from_slice(&palette.ansi);
        for index in 16..=231u8 {
            let value = index - 16;
            let component = |part: u8| if part == 0 { 0 } else { 55 + part * 40 };
            table[usize::from(index)] = GhosttyRgb::new(
                component(value / 36),
                component((value % 36) / 6),
                component(value % 6),
            );
        }
        for index in 232..=255u8 {
            let level = 8u8.saturating_add(index.saturating_sub(232).saturating_mul(10));
            table[usize::from(index)] = GhosttyRgb::new(level, level, level);
        }
        self.palette = table;

        let fg = GhosttyRgb {
            r: palette.foreground.r,
            g: palette.foreground.g,
            b: palette.foreground.b,
        };
        let bg = GhosttyRgb {
            r: palette.background.r,
            g: palette.background.g,
            b: palette.background.b,
        };
        // SAFETY: `self.raw` is live; the option pointers match the documented input types.
        unsafe {
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND,
                std::ptr::addr_of!(fg).cast(),
            );
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND,
                std::ptr::addr_of!(bg).cast(),
            );
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_COLOR_PALETTE,
                self.palette.as_ptr().cast(),
            );
        }
    }

    /// Apply the retained-history limits used by the session.
    pub fn set_scrollback_limits(&mut self, lines: usize, bytes: usize) {
        let lines = lines.max(1);
        let bytes = bytes.max(1);
        // SAFETY: `self.raw` is live and both options take a `size_t*`.
        unsafe {
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
                std::ptr::addr_of!(lines).cast(),
            );
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                std::ptr::addr_of!(bytes).cast(),
            );
        }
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

    /// Number of retained rows above the visible viewport.
    #[must_use]
    pub fn scrollback_rows(&self) -> usize {
        let mut value = 0usize;
        // SAFETY: `raw` is live and `value` matches the documented `size_t*` output.
        let status = unsafe {
            ghostty_terminal_get(
                self.raw,
                GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS,
                std::ptr::addr_of_mut!(value).cast(),
            )
        };
        if status == GHOSTTY_SUCCESS { value } else { 0 }
    }

    /// Total rows of the active screen including scrollback.
    #[must_use]
    pub fn total_rows(&self) -> usize {
        let mut value = 0usize;
        // SAFETY: as above.
        let status = unsafe {
            ghostty_terminal_get(
                self.raw,
                GHOSTTY_TERMINAL_DATA_TOTAL_ROWS,
                std::ptr::addr_of_mut!(value).cast(),
            )
        };
        if status == GHOSTTY_SUCCESS { value } else { 0 }
    }

    /// Whether the alternate screen is active.
    #[must_use]
    pub fn alternate_screen(&self) -> bool {
        let mut screen = 0i32;
        // SAFETY: `raw` is live and `screen` matches the documented enum output.
        let status = unsafe {
            ghostty_terminal_get(
                self.raw,
                GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN,
                std::ptr::addr_of_mut!(screen).cast(),
            )
        };
        status == GHOSTTY_SUCCESS && screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE
    }

    /// Install the sink for terminal-generated PTY replies (DSR/DA, mode queries).
    ///
    /// The sink is owned by the terminal and dropped with it; it must not call back into the
    /// terminal.
    pub fn set_reply_sink(&mut self, sink: ReplySink) {
        if let Some(previous) = self.reply_sink.take() {
            // SAFETY: `previous` came from `Box::into_raw` below.
            unsafe { drop(Box::from_raw(previous)) };
        }
        let holder = Box::into_raw(Box::new(ReplySinkHolder { sink }));
        self.reply_sink = Some(holder);
        // SAFETY: `self.raw` is live; the option values match the C callback contract.
        unsafe {
            ghostty_terminal_set(self.raw, GHOSTTY_TERMINAL_OPT_USERDATA, holder.cast());
            ghostty_terminal_set(
                self.raw,
                GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                reply_trampoline as *const c_void,
            );
        }
    }

    /// Whether a reply sink is installed.
    #[must_use]
    pub fn has_reply_sink(&self) -> bool {
        self.reply_sink.is_some()
    }

    /// Track one cell in full-screen coordinates.
    pub fn track_screen_point(&self, x: u16, y: usize) -> Result<GhosttyTrackedRef, GhosttyError> {
        let point = GhosttyPoint {
            tag: GHOSTTY_POINT_TAG_SCREEN,
            value: GhosttyPointValue {
                coordinate: GhosttyPointCoordinate {
                    x,
                    y: u32::try_from(y).unwrap_or(u32::MAX),
                },
                _padding: [0; 2],
            },
        };
        let mut raw: GhosttyTrackedGridRef = std::ptr::null_mut();
        // SAFETY: `self.raw` is live and `raw` is a valid out-pointer.
        let status = unsafe {
            ghostty_terminal_grid_ref_track(self.raw, point, std::ptr::from_mut(&mut raw))
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        Ok(GhosttyTrackedRef { raw })
    }

    fn mode(&self, value: u16, ansi: bool) -> bool {
        let mut config = GhosttyTerminalModeConfig {
            mode: (value & 0x7fff) | (u16::from(ansi) << 15),
            value: false,
        };
        // SAFETY: `raw` is live and the config is the documented mutable query struct.
        let status = unsafe {
            ghostty_terminal_get(
                self.raw,
                GHOSTTY_TERMINAL_DATA_MODE,
                std::ptr::addr_of_mut!(config).cast(),
            )
        };
        status == GHOSTTY_SUCCESS && config.value
    }

    /// Modes the input encoder and renderer consume.
    #[must_use]
    pub fn modes(&self) -> VtModes {
        let mut cursor_visible = true;
        // SAFETY: `raw` is live; the output is a `bool`.
        let status = unsafe {
            ghostty_terminal_get(
                self.raw,
                GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE,
                std::ptr::addr_of_mut!(cursor_visible).cast(),
            )
        };
        let cursor_visible = status == GHOSTTY_SUCCESS && cursor_visible;
        VtModes {
            alternate_screen: self.alternate_screen(),
            bracketed_paste: self.mode(2004, false),
            application_cursor: self.mode(1, false),
            application_keypad: self.mode(66, false),
            mouse_reporting: self.mode(1000, false)
                || self.mode(1002, false)
                || self.mode(1003, false),
            mouse_tracking: if self.mode(1003, false) {
                VtMouseTracking::Motion
            } else if self.mode(1002, false) {
                VtMouseTracking::Drag
            } else if self.mode(1000, false) {
                VtMouseTracking::Click
            } else {
                VtMouseTracking::Off
            },
            mouse_sgr: self.mode(1006, false),
            focus_reporting: self.mode(1004, false),
            synchronized_output: self.mode(2026, false),
            cursor_visible,
        }
    }

    /// Visible viewport row by row, including trailing blank rows.
    pub fn viewport_lines(&self) -> Result<Vec<String>, GhosttyError> {
        self.viewport_rows().map(|rows| {
            rows.into_iter()
                .map(|row| {
                    let mut text = String::new();
                    for run in row.runs {
                        text.push_str(&run.text);
                    }
                    text.trim_end().to_owned()
                })
                .collect()
        })
    }

    /// Structured snapshot of the visible viewport.
    ///
    /// This reads the render state in one pass (row iterator + cell iterator) instead of building
    /// one grid reference per cell. The per-cell path in [`Self::screen_row`] is still used for
    /// scrollback history, but the every-frame viewport path must not pay one FFI round-trip per
    /// column: the 153 benchmark showed ~19 ms per 200-column viewport before this change.
    pub fn viewport_rows(&self) -> Result<Vec<GhosttyRowSnapshot>, GhosttyError> {
        let mut state: GhosttyRenderState = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the null allocator selects the default.
        let status =
            unsafe { ghostty_render_state_new(std::ptr::null(), std::ptr::from_mut(&mut state)) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        // SAFETY: the render state and terminal are live.
        let status = unsafe { ghostty_render_state_update(state, self.raw) };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: `state` was created above.
            unsafe { ghostty_render_state_free(state) };
            return Err(GhosttyError::Status(status));
        }
        let result = self
            .read_structured_rows(state)
            .map(|rows| rows.into_iter().map(|(_, row)| row).collect());
        // SAFETY: `state` was created above and is not used afterwards.
        unsafe { ghostty_render_state_free(state) };
        result
    }

    /// Structured rows for a screen-coordinate range, using render-state overscan.
    ///
    /// The render state only paints the viewport by default. Requesting overscan above the
    /// viewport makes it capture up to 65 535 rows of scrollback in one update, which is the
    /// difference between a 9-second archive freeze and a bounded snapshot for a large block.
    pub fn rows_in_screen_range(
        &self,
        start: usize,
        end: usize,
    ) -> Result<Vec<(usize, GhosttyRowSnapshot)>, GhosttyError> {
        if end < start {
            return Ok(Vec::new());
        }
        let scrollback = self.scrollback_rows();
        let above = scrollback.saturating_sub(start).min(usize::from(u16::MAX));
        let mut state: GhosttyRenderState = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the null allocator selects the default.
        let status =
            unsafe { ghostty_render_state_new(std::ptr::null(), std::ptr::from_mut(&mut state)) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let overscan = GhosttyRenderStateOverscan {
            above: u16::try_from(above).unwrap_or(u16::MAX),
            below: 0,
        };
        // SAFETY: `state` is live and `overscan` matches the documented option type.
        let status = unsafe {
            ghostty_render_state_set(
                state,
                GHOSTTY_RENDER_STATE_OPT_OVERSCAN,
                std::ptr::from_ref(&overscan).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: `state` was created above.
            unsafe { ghostty_render_state_free(state) };
            return Err(GhosttyError::Status(status));
        }
        // SAFETY: the render state and terminal are live.
        let status = unsafe { ghostty_render_state_update(state, self.raw) };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: `state` was created above.
            unsafe { ghostty_render_state_free(state) };
            return Err(GhosttyError::Status(status));
        }
        let result = self.read_structured_rows(state).map(|rows| {
            rows.into_iter()
                .filter_map(|(screen_y, row)| {
                    let screen_y = usize::try_from(screen_y).ok()?;
                    (screen_y >= start && screen_y <= end).then_some((screen_y, row))
                })
                .collect()
        });
        // SAFETY: `state` was created above and is not used afterwards.
        unsafe { ghostty_render_state_free(state) };
        result
    }

    fn read_structured_rows(
        &self,
        state: GhosttyRenderState,
    ) -> Result<Vec<(i64, GhosttyRowSnapshot)>, GhosttyError> {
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
        let result = self.read_structured_rows_inner(rows);
        // SAFETY: `rows` was created above and is no longer used.
        unsafe { ghostty_render_state_row_iterator_free(rows) };
        result
    }

    fn read_structured_rows_inner(
        &self,
        rows: GhosttyRenderStateRowIterator,
    ) -> Result<Vec<(i64, GhosttyRowSnapshot)>, GhosttyError> {
        let mut cells: GhosttyRenderStateRowCells = std::ptr::null_mut();
        // SAFETY: out-pointer is valid.
        let status = unsafe {
            ghostty_render_state_row_cells_new(std::ptr::null(), std::ptr::from_mut(&mut cells))
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let scrollback = self.scrollback_rows();
        let mut output = Vec::with_capacity(usize::from(self.rows));
        // SAFETY: the iterator is positioned by the library before each read.
        while unsafe { ghostty_render_state_row_iterator_next(rows) } {
            let mut viewport_y = 0i32;
            // SAFETY: a valid row is current; query its viewport position.
            let status = unsafe {
                ghostty_render_state_row_get(
                    rows,
                    GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y,
                    std::ptr::addr_of_mut!(viewport_y).cast(),
                )
            };
            if status != GHOSTTY_SUCCESS {
                // SAFETY: `cells` was created above.
                unsafe { ghostty_render_state_row_cells_free(cells) };
                return Err(GhosttyError::Status(status));
            }
            let mut raw_row = 0u64;
            // SAFETY: a valid row is current; `raw_row` receives the row handle.
            let mut wrapped = false;
            if unsafe {
                ghostty_render_state_row_get(
                    rows,
                    GHOSTTY_RENDER_STATE_ROW_DATA_RAW,
                    std::ptr::addr_of_mut!(raw_row).cast(),
                )
            } == GHOSTTY_SUCCESS
            {
                // SAFETY: `raw_row` is a valid row handle and `wrapped` is a bool.
                if unsafe { ghostty_row_get(raw_row, 1, std::ptr::addr_of_mut!(wrapped).cast()) }
                    != GHOSTTY_SUCCESS
                {
                    wrapped = false;
                }
            }
            // SAFETY: `rows` is live; `cells` is a valid out-pointer for the current row.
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

            let mut runs: Vec<GhosttyRun> = Vec::new();
            let mut visible_end = 0usize;
            let mut cells_out = Vec::with_capacity(usize::from(self.cols));
            let mut column = 0u16;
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
                let mut wide = 0i32;
                if raw_status == GHOSTTY_SUCCESS {
                    // SAFETY: `raw` is a valid packed cell.
                    let status = unsafe {
                        ghostty_cell_get(
                            raw,
                            GHOSTTY_CELL_DATA_WIDE,
                            std::ptr::addr_of_mut!(wide).cast(),
                        )
                    };
                    if status != GHOSTTY_SUCCESS {
                        wide = 0;
                    }
                }
                let x = column;
                column = column.saturating_add(1);
                if wide == GHOSTTY_CELL_WIDE_SPACER_TAIL || wide == GHOSTTY_CELL_WIDE_SPACER_HEAD {
                    continue;
                }
                let mut style = GhosttyStyle::default();
                // SAFETY: `cells` is live and `style` is a valid out-pointer for the cell style.
                let status = unsafe {
                    ghostty_render_state_row_cells_get(
                        cells,
                        GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
                        std::ptr::addr_of_mut!(style).cast(),
                    )
                };
                let cell_style = if status == GHOSTTY_SUCCESS {
                    Self::style_from_ghostty(style)
                } else {
                    VtStyle::default()
                };
                let mut text = String::new();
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
                    text.push_str(&String::from_utf8_lossy(&buffer[..len]));
                } else {
                    text.push(' ');
                }
                let mut has_hyperlink = false;
                if raw_status == GHOSTTY_SUCCESS {
                    // SAFETY: `raw` is a valid packed cell.
                    let status = unsafe {
                        ghostty_cell_get(
                            raw,
                            GHOSTTY_CELL_DATA_HAS_HYPERLINK,
                            std::ptr::addr_of_mut!(has_hyperlink).cast(),
                        )
                    };
                    if status != GHOSTTY_SUCCESS {
                        has_hyperlink = false;
                    }
                }
                let hyperlink = if has_hyperlink && viewport_y >= 0 {
                    self.hyperlink_at(
                        x,
                        scrollback.saturating_add(usize::try_from(viewport_y).unwrap_or(0)),
                    )?
                } else {
                    None
                };
                let carries_paint =
                    text.trim() != "" || cell_style != VtStyle::default() || hyperlink.is_some();
                if carries_paint {
                    visible_end = cells_out.len() + 1;
                }
                cells_out.push((
                    text,
                    if wide == GHOSTTY_CELL_WIDE_WIDE { 2 } else { 1 },
                    cell_style,
                    hyperlink,
                ));
            }

            for (text, width, style, hyperlink) in cells_out.into_iter().take(visible_end) {
                if let Some(last) = runs.last_mut()
                    && last.style == style
                    && last.hyperlink == hyperlink
                {
                    last.text.push_str(&text);
                    last.widths.push(width);
                } else {
                    runs.push(GhosttyRun {
                        text,
                        widths: vec![width],
                        style,
                        hyperlink,
                    });
                }
            }
            output.push((
                i64::try_from(scrollback)
                    .unwrap_or(i64::MAX)
                    .saturating_add(i64::from(viewport_y)),
                GhosttyRowSnapshot { runs, wrapped },
            ));
        }
        // SAFETY: `cells` was created above and is no longer used.
        unsafe { ghostty_render_state_row_cells_free(cells) };
        Ok(output)
    }

    fn hyperlink_at(&self, x: u16, y: usize) -> Result<Option<String>, GhosttyError> {
        let point = GhosttyPoint {
            tag: GHOSTTY_POINT_TAG_SCREEN,
            value: GhosttyPointValue {
                coordinate: GhosttyPointCoordinate {
                    x,
                    y: u32::try_from(y).unwrap_or(u32::MAX),
                },
                _padding: [0; 2],
            },
        };
        let mut ref_ = GhosttyGridRef {
            node: std::ptr::null_mut(),
            x: 0,
            y: 0,
        };
        // SAFETY: `raw` is live and `ref_` is a valid out-pointer.
        let status =
            unsafe { ghostty_terminal_grid_ref(self.raw, point, std::ptr::from_mut(&mut ref_)) };
        if status != GHOSTTY_SUCCESS {
            return Ok(None);
        }
        Self::hyperlink(&ref_)
    }

    /// One row in full-screen coordinates (`0` is the oldest retained scrollback row).
    pub fn screen_row(&self, y: usize) -> Result<GhosttyRowSnapshot, GhosttyError> {
        let mut runs: Vec<GhosttyRun> = Vec::new();
        let mut wrapped = false;
        let mut visible_end = 0usize;
        let mut cells = Vec::with_capacity(usize::from(self.cols));
        for x in 0..self.cols {
            let point = GhosttyPoint {
                tag: GHOSTTY_POINT_TAG_SCREEN,
                value: GhosttyPointValue {
                    coordinate: GhosttyPointCoordinate {
                        x,
                        y: u32::try_from(y).unwrap_or(u32::MAX),
                    },
                    _padding: [0; 2],
                },
            };
            let mut ref_ = GhosttyGridRef {
                node: std::ptr::null_mut(),
                x: 0,
                y: 0,
            };
            // SAFETY: `raw` is live and `ref_` is a valid out-pointer.
            let status = unsafe {
                ghostty_terminal_grid_ref(self.raw, point, std::ptr::from_mut(&mut ref_))
            };
            if status != GHOSTTY_SUCCESS {
                return Err(GhosttyError::Status(status));
            }
            let mut cell: u64 = 0;
            // SAFETY: `ref_` is a live grid reference; `cell` is a valid out-pointer.
            let status = unsafe {
                ghostty_grid_ref_cell(std::ptr::from_ref(&ref_), std::ptr::from_mut(&mut cell))
            };
            if status != GHOSTTY_SUCCESS {
                return Err(GhosttyError::Status(status));
            }
            let mut wide = 0i32;
            // SAFETY: `cell` is a valid packed cell.
            let status = unsafe {
                ghostty_cell_get(
                    cell,
                    GHOSTTY_CELL_DATA_WIDE,
                    std::ptr::addr_of_mut!(wide).cast(),
                )
            };
            let wide = if status == GHOSTTY_SUCCESS { wide } else { 0 };
            if wide == GHOSTTY_CELL_WIDE_SPACER_TAIL || wide == GHOSTTY_CELL_WIDE_SPACER_HEAD {
                continue;
            }
            let mut style = GhosttyStyle::default();
            // SAFETY: `ref_` is live and `style` is a valid out-pointer.
            let status = unsafe {
                ghostty_grid_ref_style(std::ptr::from_ref(&ref_), std::ptr::from_mut(&mut style))
            };
            if status != GHOSTTY_SUCCESS {
                return Err(GhosttyError::Status(status));
            }
            let mut graphemes = [0u32; 8];
            let mut count = 0usize;
            // SAFETY: `ref_` is live; the buffer is valid for eight codepoints.
            let status = unsafe {
                ghostty_grid_ref_graphemes(
                    std::ptr::from_ref(&ref_),
                    graphemes.as_mut_ptr(),
                    graphemes.len(),
                    std::ptr::addr_of_mut!(count),
                )
            };
            let mut text = String::new();
            if status == GHOSTTY_SUCCESS {
                for codepoint in graphemes.iter().take(count) {
                    if let Some(character) = char::from_u32(*codepoint) {
                        text.push(character);
                    }
                }
            } else if status == GHOSTTY_OUT_OF_SPACE && count > graphemes.len() {
                let mut longer = vec![0u32; count];
                // SAFETY: the buffer is sized to the reported codepoint count.
                let status = unsafe {
                    ghostty_grid_ref_graphemes(
                        std::ptr::from_ref(&ref_),
                        longer.as_mut_ptr(),
                        longer.len(),
                        std::ptr::addr_of_mut!(count),
                    )
                };
                if status == GHOSTTY_SUCCESS {
                    for codepoint in longer.iter().take(count) {
                        if let Some(character) = char::from_u32(*codepoint) {
                            text.push(character);
                        }
                    }
                }
            }
            let hyperlink = Self::hyperlink(&ref_)?;
            if text.is_empty() {
                text.push(' ');
            }
            let mut row = 0u64;
            // SAFETY: `ref_` is live; `row` is a valid out-pointer.
            if unsafe {
                ghostty_grid_ref_row(std::ptr::from_ref(&ref_), std::ptr::addr_of_mut!(row))
            } == GHOSTTY_SUCCESS
            {
                let mut wrap = false;
                // SAFETY: `row` is a valid row handle and `wrap` is a bool.
                if unsafe { ghostty_row_get(row, 1, std::ptr::addr_of_mut!(wrap).cast()) }
                    == GHOSTTY_SUCCESS
                {
                    wrapped = wrap;
                }
            }
            let cell_style = Self::style_from_ghostty(style);
            let carries_paint =
                text.trim() != "" || cell_style != VtStyle::default() || hyperlink.is_some();
            if carries_paint {
                visible_end = cells.len() + 1;
            }
            cells.push((
                text,
                if wide == GHOSTTY_CELL_WIDE_WIDE { 2 } else { 1 },
                cell_style,
                hyperlink,
            ));
        }

        for (text, width, style, hyperlink) in cells.into_iter().take(visible_end) {
            if let Some(last) = runs.last_mut()
                && last.style == style
                && last.hyperlink == hyperlink
            {
                last.text.push_str(&text);
                last.widths.push(width);
            } else {
                runs.push(GhosttyRun {
                    text,
                    widths: vec![width],
                    style,
                    hyperlink,
                });
            }
        }
        Ok(GhosttyRowSnapshot { runs, wrapped })
    }

    fn hyperlink(ref_: &GhosttyGridRef) -> Result<Option<String>, GhosttyError> {
        let mut length = 0usize;
        // SAFETY: `ref_` is live; a null buffer asks for the needed byte count.
        let status = unsafe {
            ghostty_grid_ref_hyperlink_uri(
                ref_,
                std::ptr::null_mut(),
                0,
                std::ptr::addr_of_mut!(length),
            )
        };
        if status == GHOSTTY_SUCCESS && length == 0 {
            return Ok(None);
        }
        if status != GHOSTTY_OUT_OF_SPACE {
            if status == GHOSTTY_SUCCESS {
                return Ok(None);
            }
            return Err(GhosttyError::Status(status));
        }
        let mut buffer = vec![0u8; length];
        // SAFETY: the buffer is sized to the reported URI length.
        let status = unsafe {
            ghostty_grid_ref_hyperlink_uri(
                ref_,
                buffer.as_mut_ptr(),
                buffer.len(),
                std::ptr::addr_of_mut!(length),
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        buffer.truncate(length);
        Ok(Some(String::from_utf8_lossy(&buffer).into_owned()))
    }

    fn style_from_ghostty(style: GhosttyStyle) -> VtStyle {
        VtStyle {
            foreground: Self::color_from_ghostty(style.fg_color),
            background: Self::color_from_ghostty(style.bg_color),
            bold: style.flags & GHOSTTY_STYLE_FLAG_BOLD != 0,
            faint: style.flags & GHOSTTY_STYLE_FLAG_FAINT != 0,
            italic: style.flags & GHOSTTY_STYLE_FLAG_ITALIC != 0,
            underline: style.flags & GHOSTTY_STYLE_UNDERLINE_MASK != 0,
            inverse: style.flags & GHOSTTY_STYLE_FLAG_INVERSE != 0,
            strikethrough: style.flags & GHOSTTY_STYLE_FLAG_STRIKETHROUGH != 0,
        }
    }

    fn color_from_ghostty(color: GhosttyStyleColor) -> Option<VtColor> {
        match color.tag {
            0 => None,
            GHOSTTY_STYLE_COLOR_PALETTE => {
                // Keep the index unresolved: the client's theme, not the daemon's, decides
                // what palette entry 1 looks like.
                let palette = unsafe { color.value.palette };
                Some(VtColor::Palette(palette))
            }
            GHOSTTY_STYLE_COLOR_RGB => {
                let rgb = unsafe { color.value.rgb };
                Some(VtColor::Rgb {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                })
            }
            _ => None,
        }
    }

    /// Cursor and modes from one render-state update.
    pub fn cursor(&self) -> Result<GhosttyCursorSnapshot, GhosttyError> {
        let mut state: GhosttyRenderState = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the null allocator selects the default.
        let status =
            unsafe { ghostty_render_state_new(std::ptr::null(), std::ptr::from_mut(&mut state)) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        // SAFETY: the render state and terminal are live.
        let status = unsafe { ghostty_render_state_update(state, self.raw) };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: `state` was created above.
            unsafe { ghostty_render_state_free(state) };
            return Err(GhosttyError::Status(status));
        }
        let mut cursor = GhosttyRenderStateCursor {
            size: std::mem::size_of::<GhosttyRenderStateCursor>(),
            ..GhosttyRenderStateCursor::default()
        };
        // SAFETY: `state` is live and `cursor` is a sized out-struct.
        let status = unsafe {
            ghostty_render_state_get(
                state,
                GHOSTTY_RENDER_STATE_DATA_CURSOR,
                std::ptr::addr_of_mut!(cursor).cast(),
            )
        };
        // SAFETY: `state` was created above and is not used afterwards.
        unsafe { ghostty_render_state_free(state) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        Ok(GhosttyCursorSnapshot {
            row: cursor.viewport_y.min(self.rows.saturating_sub(1)),
            column: cursor.viewport_x.min(self.cols.saturating_sub(1)),
            visible: cursor.visible,
        })
    }

    /// Dirty state and the visible rows that changed since the previous update.
    ///
    /// The render state is persistent, so this reports a true delta. `snapshot()` (the
    /// engine-neutral trait) is `&self` and therefore reports `Full`; `nexus-session` calls this
    /// method right after each write while it still has mutable access.
    pub fn dirty(&mut self) -> Result<(VtDirty, Vec<u16>), GhosttyError> {
        // SAFETY: the render state and terminal are live.
        let status = unsafe { ghostty_render_state_update(self.render_state, self.raw) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let mut dirty = 0i32;
        // SAFETY: the state is live and `dirty` is the documented enum output.
        let status = unsafe {
            ghostty_render_state_get(
                self.render_state,
                GHOSTTY_RENDER_STATE_DATA_DIRTY,
                std::ptr::addr_of_mut!(dirty).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        let dirty = match dirty {
            2 => VtDirty::Full,
            1 => VtDirty::Partial,
            _ => VtDirty::Clean,
        };
        if dirty == VtDirty::Clean {
            return Ok((dirty, Vec::new()));
        }
        let rows = self.dirty_rows()?;
        // The render state owns the dirty flags: `update` only refreshes them and the global
        // state stays FULL until the consumer acknowledges the frame. Without this call every
        // later `dirty()` repeats the last FULL report with no rows, and a live block extent
        // that trusts damage rows (a multi-row `\r` progress block) collapses to the cursor row.
        // The rows above are already copied, and this render state has no other reader.
        let status = unsafe { ghostty_render_state_clean(self.render_state) };
        if status != GHOSTTY_SUCCESS {
            return Err(GhosttyError::Status(status));
        }
        Ok((dirty, rows))
    }

    fn dirty_rows(&self) -> Result<Vec<u16>, GhosttyError> {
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
                self.render_state,
                GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                std::ptr::addr_of_mut!(rows).cast(),
            )
        };
        if status != GHOSTTY_SUCCESS {
            // SAFETY: the iterator exists and is not used after this point.
            unsafe { ghostty_render_state_row_iterator_free(rows) };
            return Err(GhosttyError::Status(status));
        }
        let mut dirty_rows = Vec::new();
        // SAFETY: the iterator is positioned by the library.
        while unsafe { ghostty_render_state_row_iterator_next(rows) } {
            let mut is_dirty = false;
            // SAFETY: a valid row is current; query its dirty flag.
            let status = unsafe {
                ghostty_render_state_row_get(
                    rows,
                    GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY,
                    std::ptr::addr_of_mut!(is_dirty).cast(),
                )
            };
            if status != GHOSTTY_SUCCESS || !is_dirty {
                continue;
            }
            let mut viewport_y = 0i32;
            // SAFETY: a valid row is current; query its viewport position.
            let status = unsafe {
                ghostty_render_state_row_get(
                    rows,
                    GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y,
                    std::ptr::addr_of_mut!(viewport_y).cast(),
                )
            };
            if status == GHOSTTY_SUCCESS && viewport_y >= 0 && viewport_y < i32::from(self.rows) {
                dirty_rows.push(u16::try_from(viewport_y).unwrap_or(u16::MAX));
            }
        }
        // SAFETY: the iterator was created above and is no longer used.
        unsafe { ghostty_render_state_row_iterator_free(rows) };
        Ok(dirty_rows)
    }

    /// Full structured snapshot (viewport, cursor, modes, dirty state).
    pub fn snapshot(&self) -> Result<VtSnapshot, GhosttyError> {
        let rows = self.viewport_rows()?;
        let cursor = self.cursor()?;
        Ok(VtSnapshot {
            columns: self.cols,
            rows: u16::try_from(rows.len()).unwrap_or(self.rows),
            viewport: rows
                .into_iter()
                .map(|row| VtRow {
                    runs: row
                        .runs
                        .into_iter()
                        .map(|run| VtRun {
                            text: run.text,
                            widths: run.widths,
                            style: run.style,
                            hyperlink: run.hyperlink,
                        })
                        .collect(),
                    wrapped: row.wrapped,
                })
                .collect(),
            cursor: VtCursor {
                row: cursor.row,
                column: cursor.column,
                visible: cursor.visible,
            },
            modes: self.modes(),
            dirty: VtDirty::Full,
            scrollback_rows: self.scrollback_rows(),
            total_rows: self.total_rows(),
        })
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
    /// unsuitable for an exact screen comparison. The structured snapshot is the same viewport
    /// the renderer paints.
    pub fn viewport_lines_via_render_state(&self) -> Result<Vec<String>, GhosttyError> {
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

// SAFETY: a `GhosttyVt` owns the terminal handle and is only ever used behind the session's
// mutex. libghostty-vt permits moving a terminal to another thread; it is not shared without
// synchronization.
unsafe impl Send for GhosttyVt {}

impl Drop for GhosttyVt {
    fn drop(&mut self) {
        // SAFETY: both handles are owned by `self` and freed exactly once.
        unsafe {
            if let Some(sink) = self.reply_sink.take() {
                drop(Box::from_raw(sink));
            }
            ghostty_render_state_free(self.render_state);
            ghostty_terminal_free(self.raw);
        }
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

    fn snapshot(&self) -> Result<VtSnapshot, Self::Error> {
        GhosttyVt::snapshot(self)
    }
}

#[cfg(all(test, feature = "libghostty-vt"))]
mod tests {
    use super::*;
    use nexus_domain::{TerminalDimensions, TerminalPalette};
    use nexus_session::TerminalSurfaceHandle;

    fn dimensions(cols: u16, rows: u16) -> TerminalDimensions {
        TerminalDimensions {
            cols,
            rows,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    fn product_palette() -> GhosttyPalette {
        let mut ansi = [GhosttyRgb::default(); 16];
        for (index, slot) in ansi.iter_mut().enumerate() {
            let color = TerminalPalette::ansi(u8::try_from(index).unwrap_or(0));
            *slot = GhosttyRgb {
                r: color.r,
                g: color.g,
                b: color.b,
            };
        }
        let foreground = TerminalPalette::foreground();
        let background = TerminalPalette::background();
        GhosttyPalette {
            ansi,
            foreground: GhosttyRgb {
                r: foreground.r,
                g: foreground.g,
                b: foreground.b,
            },
            background: GhosttyRgb {
                r: background.r,
                g: background.g,
                b: background.b,
            },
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
        terminal.set_palette(product_palette());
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

    #[test]
    fn snapshot_reports_text_cursor_and_styles() {
        let mut terminal = GhosttyVt::new(20, 3).expect("ghostty terminal");
        terminal.set_palette(product_palette());
        terminal.write(b"\x1b[1;31mhi\x1b[0m \xf0\x9f\x91\xa9\xe2\x80\x8d\xf0\x9f\x91\xa9");
        let snapshot = terminal.snapshot().expect("snapshot");
        let text = snapshot
            .viewport
            .iter()
            .map(VtRow::plain_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("hi 👩‍👩"), "text was {text:?}");
        let bold = snapshot
            .viewport
            .iter()
            .flat_map(|row| &row.runs)
            .find(|run| run.style.bold)
            .expect("bold run");
        assert_eq!(bold.text, "hi");
        assert!(bold.widths.iter().all(|width| *width == 1));
        assert_eq!(snapshot.cursor.row, 0);
        assert_eq!(snapshot.cursor.column, 7);
    }

    #[test]
    fn snapshot_returns_to_primary_after_alt_screen() {
        let mut terminal = GhosttyVt::new(20, 4).expect("ghostty terminal");
        terminal.write(b"primary\r\n");
        terminal.write(b"\x1b[?1049h");
        terminal.write(b"alternate");
        terminal.write(b"\x1b[?1049l");
        let snapshot = terminal.snapshot().expect("snapshot");
        let text = snapshot
            .viewport
            .iter()
            .map(VtRow::plain_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("primary"), "text was {text:?}");
        assert!(!text.contains("alternate"), "text was {text:?}");
        assert!(!snapshot.modes.alternate_screen);
    }

    #[test]
    fn palette_indices_are_preserved_instead_of_resolved() {
        let mut terminal = GhosttyVt::new(20, 2).expect("ghostty terminal");
        terminal.set_palette(product_palette());
        terminal.write(b"\x1b[38;5;196mred\x1b[0m \x1b[38;5;244mgray\x1b[0m");
        let snapshot = terminal.snapshot().expect("snapshot");
        let colors = snapshot
            .viewport
            .iter()
            .flat_map(|row| &row.runs)
            .filter_map(|run| run.style.foreground)
            .collect::<Vec<_>>();
        assert_eq!(colors, vec![VtColor::Palette(196), VtColor::Palette(244)]);
    }

    #[test]
    fn history_and_total_rows_track_scrollback() {
        let mut terminal = GhosttyVt::new(20, 4).expect("ghostty terminal");
        for index in 0..10 {
            terminal.write(format!("line {index}\r\n").as_bytes());
        }
        assert!(terminal.scrollback_rows() >= 7);
        assert!(terminal.total_rows() >= terminal.scrollback_rows() + usize::from(terminal.rows()));
        let row = terminal.screen_row(0).expect("first retained row");
        assert!(row.runs.iter().any(|run| run.text.contains("line")));
    }
}
