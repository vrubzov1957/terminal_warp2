//! Mouse geometry and reporting for the terminal surface: pointer → cell, SGR 1006 reports.
//!
//! This module is a copy of `gpui-terminal 0.1.0`'s `src/mouse.rs` (MIT OR Apache-2.0,
//! <https://github.com/zortax/gpui-terminal>), trimmed to the functions Nexus calls. Nexus only ever
//! used these helpers, and `gpui-terminal` is published against the retired `gpui 0.2.2`, so keeping
//! the dependency would compile a second, incompatible copy of the framework into the binary
//! (ADR-0033). The encoders below are unchanged from upstream.
//!
//! # Mouse Reporting (SGR 1006)
//!
//! ```text
//! ESC [ < button ; column ; row M   (button press)
//! ESC [ < button ; column ; row m   (button release)
//! ```
//!
//! ## Button Encoding
//!
//! | Button | Code | With Modifiers |
//! |--------|------|----------------|
//! | Left | 0 | + modifier bits |
//! | Middle | 1 | + modifier bits |
//! | Right | 2 | + modifier bits |
//! | Wheel Up | 64 | + modifier bits |
//! | Wheel Down | 65 | + modifier bits |
//!
//! ## Modifier Bits
//!
//! | Modifier | Bit | Value |
//! |----------|-----|-------|
//! | Shift | 2 | 4 |
//! | Alt/Meta | 3 | 8 |
//! | Control | 4 | 16 |

use alacritty_terminal::index::{Column, Line, Point as AlacPoint};
use alacritty_terminal::term::TermMode;
use gpui::{MouseButton, Pixels, Point, ScrollDelta};
use std::time::{Duration, Instant};

/// Convert a pixel position into a terminal grid cell.
///
/// Coordinates before the origin clamp to the first cell; the caller owns the origin and the cell
/// size, so this stays a pure projection with no rendering state. The conversions are exact for
/// every value that can reach them: both results are floored at 0, so the sign is already gone, and
/// a terminal grid cannot approach the range where an integer loses precision.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn pixel_to_cell(
    position: Point<Pixels>,
    origin: Point<Pixels>,
    cell_width: Pixels,
    cell_height: Pixels,
) -> AlacPoint {
    // Calculate the column (x-coordinate)
    let col = ((position.x - origin.x) / cell_width).floor();
    let col = col.max(0.0) as usize;

    // Calculate the row (y-coordinate)
    let row = ((position.y - origin.y) / cell_height).floor();
    let row = row.max(0.0) as i32;

    AlacPoint::new(Line(row), Column(col))
}

/// Generate the SGR 1006 report for a button press or release.
///
/// Returns `None` when the program has not asked for any button reporting, or for buttons the SGR
/// format does not encode (the wheel has its own encoder).
pub fn mouse_button_report(
    button: MouseButton,
    pressed: bool,
    point: AlacPoint,
    modifiers: u8,
    mode: TermMode,
) -> Option<Vec<u8>> {
    // Check if mouse reporting is enabled
    if !mode
        .intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG)
    {
        return None;
    }

    // Encode button number
    let button_code = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        // The wheel and the back/forward buttons have no SGR button code here; the wheel has its
        // own encoder below.
        MouseButton::Navigate(_) => return None,
    };

    // Add modifier bits
    // Bit 2: Shift, Bit 3: Alt, Bit 4: Control
    let button_value = button_code | modifiers;

    // SGR format uses 1-based indexing
    let col = point.column.0 + 1;
    let row = point.line.0 + 1;

    // SGR format: ESC [ < button ; col ; row M/m
    // M for press, m for release
    let action = if pressed { b'M' } else { b'm' };

    let sequence = format!("\x1b[<{};{};{}{}", button_value, col, row, action as char);
    Some(sequence.into_bytes())
}

/// Generate the report for a scroll wheel event.
///
/// In mouse mode the wheel is reported as buttons 64/65; on the alternate screen without mouse
/// reporting it becomes arrow keys; on the normal screen the caller keeps the scrollback and gets
/// `None`. One whole line is one wheel event: a caller that accumulated three rows sends three
/// SGR reports, because a TUI treats a single report as exactly one notch.
pub fn scroll_report(
    delta: i32,
    point: AlacPoint,
    modifiers: u8,
    mode: TermMode,
) -> Option<Vec<u8>> {
    // If mouse reporting is enabled, send mouse wheel events
    if mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG)
    {
        // Button codes for scroll: 64 = wheel up, 65 = wheel down
        let button_code = if delta >= 0 { 64 } else { 65 };
        let button_value = button_code | modifiers;

        // SGR format uses 1-based indexing
        let col = point.column.0 + 1;
        let row = point.line.0 + 1;

        // Mouse wheel events are always "pressed" (M), never released. Bound the payload so a
        // single momentum frame cannot flood the PTY.
        let count = delta.unsigned_abs().min(10);
        let sequence = format!("\x1b[<{button_value};{col};{row}M");
        let mut result = Vec::with_capacity(sequence.len() * count as usize);
        for _ in 0..count {
            result.extend_from_slice(sequence.as_bytes());
        }
        return Some(result);
    }

    // If in alternate screen mode but no mouse reporting, send arrow keys
    if mode.contains(TermMode::ALT_SCREEN) {
        return Some(scroll_to_arrow_keys(delta, mode));
    }

    // In normal screen mode without mouse reporting, let the terminal handle scrollback
    None
}

/// Convert scroll delta to arrow key sequences.
///
/// This is used when an application is in alternate screen mode (like vim or less)
/// but doesn't have mouse reporting enabled. The scroll wheel is translated to
/// arrow key presses to allow navigation.
fn scroll_to_arrow_keys(delta: i32, mode: TermMode) -> Vec<u8> {
    let count = usize::try_from(delta.unsigned_abs().min(5)).unwrap_or(5); // Limit to 5 lines

    // Determine arrow key sequence based on mode
    let arrow_seq = if delta > 0 {
        // Scroll up = arrow up
        if mode.contains(TermMode::APP_CURSOR) {
            b"\x1bOA"
        } else {
            b"\x1b[A"
        }
    } else {
        // Scroll down = arrow down
        if mode.contains(TermMode::APP_CURSOR) {
            b"\x1bOB"
        } else {
            b"\x1b[B"
        }
    };

    // Repeat the arrow key sequence
    let mut result = Vec::with_capacity(arrow_seq.len() * count);
    for _ in 0..count {
        result.extend_from_slice(arrow_seq);
    }
    result
}

/// Encode modifier keys as the SGR modifier bitmask.
pub fn encode_modifiers(shift: bool, alt: bool, control: bool) -> u8 {
    let mut modifiers = 0;
    if shift {
        modifiers |= 4;
    }
    if alt {
        modifiers |= 8;
    }
    if control {
        modifiers |= 16;
    }
    modifiers
}

/// Pixel wheel accumulator for a program that owns the wheel (alternate screen / mouse tracking).
///
/// A Mac trackpad reports 1–4 px deltas at ~120 Hz. Rounding each event on its own throws every
/// one of those away, which is the "the TUI ignores a slow swipe and then jumps twelve rows"
/// report. Keeping the fractional remainder between events makes a slow swipe advance one row at
/// a time, and the remainder is dropped on a pause, a direction change or a classic notched wheel
/// so a new gesture never inherits stale momentum.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelStepAccumulator {
    pixels: f32,
    last_event: Option<Instant>,
}

impl WheelStepAccumulator {
    /// Pause after which a new gesture starts with an empty remainder.
    const STALE_AFTER: Duration = Duration::from_millis(400);
    /// Never emit more than this many rows from one event; a momentum frame can be huge.
    const MAX_STEPS: i32 = 10;

    /// Returns whole wheel steps for this event. Positive means "up", matching the SGR wheel
    /// encoding. A diagonal filter only drops a clearly horizontal gesture; a trackpad swipe is
    /// rarely orthogonal, so a strict `dx > dy` test would swallow legitimate scrolling.
    #[allow(clippy::cast_possible_truncation)]
    pub fn push(&mut self, delta: &ScrollDelta, step_px: Pixels, now: Instant) -> i32 {
        match delta {
            ScrollDelta::Lines(lines) => {
                // A classic notched wheel is deliberate and discrete: drop any pixel remainder.
                self.pixels = 0.0;
                self.last_event = Some(now);
                let steps = lines.y.round() as i32;
                steps.clamp(-Self::MAX_STEPS, Self::MAX_STEPS)
            }
            ScrollDelta::Pixels(pixels) => {
                let dy = f32::from(pixels.y);
                if dy == 0.0 {
                    return 0;
                }
                let dx = f32::from(pixels.x);
                if dx.abs() > dy.abs() * 2.5 {
                    return 0;
                }
                if self
                    .last_event
                    .is_none_or(|last| now.duration_since(last) > Self::STALE_AFTER)
                    || (self.pixels != 0.0 && dy.signum() != self.pixels.signum())
                {
                    self.pixels = 0.0;
                }
                self.last_event = Some(now);
                let step = f32::from(step_px).max(8.0);
                self.pixels += dy;
                let steps = (self.pixels / step).trunc() as i32;
                if steps != 0 {
                    let whole = f32::from(i16::try_from(steps).unwrap_or(0));
                    self.pixels -= whole * step;
                }
                steps.clamp(-Self::MAX_STEPS, Self::MAX_STEPS)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn pixel_positions_project_onto_cells() {
        let origin = point(px(10.0), px(10.0));
        assert_eq!(
            pixel_to_cell(point(px(100.0), px(50.0)), origin, px(10.0), px(20.0)),
            AlacPoint::new(Line(2), Column(9))
        );
        assert_eq!(
            pixel_to_cell(origin, origin, px(10.0), px(20.0)),
            AlacPoint::new(Line(0), Column(0))
        );
        // Coordinates before the origin clamp to the first cell.
        assert_eq!(
            pixel_to_cell(point(px(5.0), px(5.0)), origin, px(10.0), px(20.0)),
            AlacPoint::new(Line(0), Column(0))
        );
    }

    #[test]
    fn sgr_button_reports_use_one_based_cells() {
        let point = AlacPoint::new(Line(5), Column(10));
        let mode = TermMode::MOUSE_REPORT_CLICK;
        let press = mouse_button_report(MouseButton::Left, true, point, 0, mode).unwrap();
        assert_eq!(String::from_utf8(press).unwrap(), "\x1b[<0;11;6M");
        let release = mouse_button_report(MouseButton::Right, false, point, 0, mode).unwrap();
        assert_eq!(String::from_utf8(release).unwrap(), "\x1b[<2;11;6m");
        let modified = encode_modifiers(true, true, true);
        let report = mouse_button_report(MouseButton::Left, true, point, modified, mode).unwrap();
        assert_eq!(String::from_utf8(report).unwrap(), "\x1b[<28;11;6M");
    }

    #[test]
    fn button_reports_are_off_until_the_program_asks() {
        let point = AlacPoint::new(Line(0), Column(0));
        assert_eq!(
            mouse_button_report(MouseButton::Left, true, point, 0, TermMode::empty()),
            None
        );
    }

    #[test]
    fn wheel_follows_the_program_mode() {
        let point = AlacPoint::new(Line(5), Column(10));
        let mode = TermMode::MOUSE_REPORT_CLICK;
        // One whole row is one wheel event: a three-row gesture sends three reports.
        assert_eq!(
            String::from_utf8(scroll_report(3, point, 0, mode).unwrap()).unwrap(),
            "\x1b[<64;11;6M\x1b[<64;11;6M\x1b[<64;11;6M"
        );
        assert_eq!(
            String::from_utf8(scroll_report(-2, point, 0, mode).unwrap()).unwrap(),
            "\x1b[<65;11;6M\x1b[<65;11;6M"
        );

        let alt = TermMode::ALT_SCREEN;
        assert_eq!(
            scroll_report(3, point, 0, alt).unwrap(),
            b"\x1b[A\x1b[A\x1b[A"
        );
        assert_eq!(
            scroll_report(-2, point, 0, alt | TermMode::APP_CURSOR).unwrap(),
            b"\x1bOB\x1bOB"
        );
        assert_eq!(scroll_report(3, point, 0, TermMode::empty()), None);
    }

    #[test]
    fn modifier_bits_and_scroll_quantisation_are_stable() {
        assert_eq!(encode_modifiers(false, false, false), 0);
        assert_eq!(encode_modifiers(true, false, false), 4);
        assert_eq!(encode_modifiers(false, true, false), 8);
        assert_eq!(encode_modifiers(false, false, true), 16);
        assert_eq!(encode_modifiers(true, true, true), 28);

        let cell_height = px(20.0);
        // The accumulator keeps the fractional remainder between events instead of dropping it.
        let mut wheel = WheelStepAccumulator::default();
        let start = Instant::now();
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(6.0))),
                cell_height,
                start
            ),
            0
        );
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(6.0))),
                cell_height,
                start + Duration::from_millis(8)
            ),
            0
        );
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(8.0))),
                cell_height,
                start + Duration::from_millis(16)
            ),
            1
        );
        // A direction change drops the stale remainder so a reversal is immediate.
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(-6.0))),
                cell_height,
                start + Duration::from_millis(24)
            ),
            0
        );
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(-14.0))),
                cell_height,
                start + Duration::from_millis(32)
            ),
            -1
        );
        // A pause starts a new gesture from zero.
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(0.0), px(4.0))),
                cell_height,
                start + Duration::from_millis(500)
            ),
            0
        );
        // A classic notched wheel is discrete and clears the pixel remainder.
        assert_eq!(
            wheel.push(
                &ScrollDelta::Lines(point(0.0, 2.0)),
                cell_height,
                start + Duration::from_millis(520)
            ),
            2
        );
        // A clearly horizontal swipe is ignored.
        assert_eq!(
            wheel.push(
                &ScrollDelta::Pixels(point(px(40.0), px(2.0))),
                cell_height,
                start + Duration::from_millis(530)
            ),
            0
        );
    }

    #[test]
    fn alternate_screen_scroll_is_capped_at_five_lines() {
        assert_eq!(
            scroll_to_arrow_keys(100, TermMode::empty()),
            b"\x1b[A\x1b[A\x1b[A\x1b[A\x1b[A"
        );
        assert_eq!(
            scroll_to_arrow_keys(-100, TermMode::empty()),
            b"\x1b[B\x1b[B\x1b[B\x1b[B\x1b[B"
        );
    }
}
