//! Keyboard input encoding for the terminal surface: GPUI keystrokes → PTY bytes.
//!
//! This module is a copy of `gpui-terminal 0.1.0`'s `src/input.rs` (MIT OR Apache-2.0,
//! <https://github.com/zortax/gpui-terminal>) with the surrounding widget dropped. Nexus only ever
//! used the encoder, and `gpui-terminal` is published against the retired `gpui 0.2.2`, so keeping the
//! dependency would compile a second, incompatible copy of the framework into the binary
//! (ADR-0033). The encoding rules below are unchanged from upstream — they are byte-for-byte the
//! sequences a real terminal sends.
//!
//! # Key Mappings
//!
//! ## Special Keys
//!
//! | Key | Sequence | Notes |
//! |-----|----------|-------|
//! | Enter | `\r` (0x0D) | Carriage return |
//! | Escape | `\x1b` (0x1B) | ESC |
//! | Backspace | `\x7f` (0x7F) | DEL |
//! | Tab | `\t` (0x09) | Horizontal tab |
//! | Shift+Tab | `\x1b[Z` | Backtab |
//! | Space | ` ` (0x20) | Space |
//! | Ctrl+Space | `\x00` | NUL |
//!
//! ## Arrow Keys
//!
//! Arrow key sequences depend on application cursor mode:
//!
//! | Key | Normal Mode | App Cursor Mode |
//! |-----|-------------|-----------------|
//! | Up | `\x1b[A` | `\x1bOA` |
//! | Down | `\x1b[B` | `\x1bOB` |
//! | Right | `\x1b[C` | `\x1bOC` |
//! | Left | `\x1b[D` | `\x1bOD` |

use alacritty_terminal::term::TermMode;
use gpui::Keystroke;

/// Convert a GPUI keystroke into the bytes a terminal program expects on its input.
///
/// Returns `None` when the keystroke produces no PTY output. Pure: the terminal mode is the only
/// input besides the keystroke, so the mapping is testable without a window.
pub fn keystroke_to_bytes(keystroke: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    // Handle special keys first
    match keystroke.key.as_str() {
        // Basic control characters
        "space" => {
            if keystroke.modifiers.control {
                return Some(b"\x00".to_vec()); // Ctrl+Space = NUL
            }
            return Some(b" ".to_vec());
        }
        "enter" => return Some(b"\r".to_vec()),
        "escape" => return Some(b"\x1b".to_vec()),
        "backspace" => return Some(b"\x7f".to_vec()),
        "tab" => {
            // Shift+Tab sends a different sequence
            if keystroke.modifiers.shift {
                return Some(b"\x1b[Z".to_vec());
            }
            return Some(b"\t".to_vec());
        }

        // Arrow keys - check APP_CURSOR mode
        "up" => {
            if mode.contains(TermMode::APP_CURSOR) {
                return Some(b"\x1bOA".to_vec());
            }
            return Some(b"\x1b[A".to_vec());
        }
        "down" => {
            if mode.contains(TermMode::APP_CURSOR) {
                return Some(b"\x1bOB".to_vec());
            }
            return Some(b"\x1b[B".to_vec());
        }
        "right" => {
            if mode.contains(TermMode::APP_CURSOR) {
                return Some(b"\x1bOC".to_vec());
            }
            return Some(b"\x1b[C".to_vec());
        }
        "left" => {
            if mode.contains(TermMode::APP_CURSOR) {
                return Some(b"\x1bOD".to_vec());
            }
            return Some(b"\x1b[D".to_vec());
        }

        // Navigation keys
        "home" => return Some(b"\x1b[H".to_vec()),
        "end" => return Some(b"\x1b[F".to_vec()),
        "pageup" => return Some(b"\x1b[5~".to_vec()),
        "pagedown" => return Some(b"\x1b[6~".to_vec()),
        "insert" => return Some(b"\x1b[2~".to_vec()),
        "delete" => return Some(b"\x1b[3~".to_vec()),

        // Function keys
        "f1" => return Some(b"\x1bOP".to_vec()),
        "f2" => return Some(b"\x1bOQ".to_vec()),
        "f3" => return Some(b"\x1bOR".to_vec()),
        "f4" => return Some(b"\x1bOS".to_vec()),
        "f5" => return Some(b"\x1b[15~".to_vec()),
        "f6" => return Some(b"\x1b[17~".to_vec()),
        "f7" => return Some(b"\x1b[18~".to_vec()),
        "f8" => return Some(b"\x1b[19~".to_vec()),
        "f9" => return Some(b"\x1b[20~".to_vec()),
        "f10" => return Some(b"\x1b[21~".to_vec()),
        "f11" => return Some(b"\x1b[23~".to_vec()),
        "f12" => return Some(b"\x1b[24~".to_vec()),

        _ => {}
    }

    // Handle Ctrl+key combinations
    if keystroke.modifiers.control {
        let key = keystroke.key.as_str();

        // Ctrl+A through Ctrl+Z map to 0x01 through 0x1a
        if key.len() == 1 {
            let ch = key.chars().next().unwrap();
            if ch.is_ascii_alphabetic() {
                // Convert to uppercase and then to control character
                let upper = ch.to_ascii_uppercase();
                let ctrl_char = (upper as u8) - b'@';
                return Some(vec![ctrl_char]);
            }

            // Special Ctrl combinations
            match ch {
                '[' => return Some(b"\x1b".to_vec()),  // Ctrl+[
                '\\' => return Some(b"\x1c".to_vec()), // Ctrl+\
                ']' => return Some(b"\x1d".to_vec()),  // Ctrl+]
                '^' => return Some(b"\x1e".to_vec()),  // Ctrl+^
                '_' => return Some(b"\x1f".to_vec()),  // Ctrl+_
                '?' => return Some(b"\x7f".to_vec()),  // Ctrl+?
                _ => {}
            }
        }
    }

    // Handle Alt+key combinations
    if keystroke.modifiers.alt {
        let key = keystroke.key.as_str();
        if key.len() == 1 {
            // Alt+key sends ESC followed by the key
            let ch = key.chars().next().unwrap();
            if ch.is_ascii() {
                let mut bytes = vec![b'\x1b'];
                bytes.push(ch as u8);
                return Some(bytes);
            }
        }
    }

    // Handle regular printable characters
    // Use key_char if available (contains the actual typed character with modifiers like Shift)
    if let Some(key_char) = &keystroke.key_char
        && !keystroke.modifiers.control
        && !keystroke.modifiers.alt
    {
        return Some(key_char.as_bytes().to_vec());
    }

    // Fallback to key for single characters
    let key = keystroke.key.as_str();
    if key.len() == 1 {
        let ch = key.chars().next().unwrap();
        if ch.is_ascii() && !keystroke.modifiers.control {
            // Handle shift modifier for uppercase
            let ch = if keystroke.modifiers.shift {
                ch.to_ascii_uppercase()
            } else {
                ch
            };
            return Some(vec![ch as u8]);
        }
        // For non-ASCII characters, encode as UTF-8
        if !keystroke.modifiers.control && !keystroke.modifiers.alt {
            return Some(key.as_bytes().to_vec());
        }
    }

    // If we get here, the keystroke doesn't produce any output
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(keys: &str, mode: TermMode) -> Option<Vec<u8>> {
        keystroke_to_bytes(
            &Keystroke::parse_with_os(keys, crate::host_os()).unwrap(),
            mode,
        )
    }

    #[test]
    fn special_keys_match_a_real_terminal() {
        let mode = TermMode::empty();
        assert_eq!(bytes("enter", mode), Some(b"\r".to_vec()));
        assert_eq!(bytes("escape", mode), Some(b"\x1b".to_vec()));
        assert_eq!(bytes("backspace", mode), Some(b"\x7f".to_vec()));
        assert_eq!(bytes("tab", mode), Some(b"\t".to_vec()));
        assert_eq!(bytes("shift-tab", mode), Some(b"\x1b[Z".to_vec()));
        assert_eq!(bytes("space", mode), Some(b" ".to_vec()));
        assert_eq!(bytes("ctrl-space", mode), Some(vec![0x00]));
    }

    #[test]
    fn arrows_follow_application_cursor_mode() {
        let normal = TermMode::empty();
        assert_eq!(bytes("up", normal), Some(b"\x1b[A".to_vec()));
        assert_eq!(bytes("down", normal), Some(b"\x1b[B".to_vec()));
        assert_eq!(bytes("right", normal), Some(b"\x1b[C".to_vec()));
        assert_eq!(bytes("left", normal), Some(b"\x1b[D".to_vec()));

        let app = TermMode::APP_CURSOR;
        assert_eq!(bytes("up", app), Some(b"\x1bOA".to_vec()));
        assert_eq!(bytes("down", app), Some(b"\x1bOB".to_vec()));
        assert_eq!(bytes("right", app), Some(b"\x1bOC".to_vec()));
        assert_eq!(bytes("left", app), Some(b"\x1bOD".to_vec()));
    }

    #[test]
    fn control_and_alt_prefixes_are_preserved() {
        let mode = TermMode::empty();
        assert_eq!(bytes("ctrl-a", mode), Some(vec![0x01]));
        assert_eq!(bytes("ctrl-c", mode), Some(vec![0x03]));
        assert_eq!(bytes("ctrl-z", mode), Some(vec![0x1a]));
        assert_eq!(bytes("alt-a", mode), Some(b"\x1ba".to_vec()));
        assert_eq!(bytes("alt-x", mode), Some(b"\x1bx".to_vec()));
        assert_eq!(bytes("a", mode), Some(b"a".to_vec()));
        assert_eq!(bytes("0", mode), Some(b"0".to_vec()));
    }

    #[test]
    fn navigation_and_function_keys_are_stable() {
        let mode = TermMode::empty();
        assert_eq!(bytes("home", mode), Some(b"\x1b[H".to_vec()));
        assert_eq!(bytes("end", mode), Some(b"\x1b[F".to_vec()));
        assert_eq!(bytes("pageup", mode), Some(b"\x1b[5~".to_vec()));
        assert_eq!(bytes("pagedown", mode), Some(b"\x1b[6~".to_vec()));
        assert_eq!(bytes("insert", mode), Some(b"\x1b[2~".to_vec()));
        assert_eq!(bytes("delete", mode), Some(b"\x1b[3~".to_vec()));
        assert_eq!(bytes("f1", mode), Some(b"\x1bOP".to_vec()));
        assert_eq!(bytes("f2", mode), Some(b"\x1bOQ".to_vec()));
        assert_eq!(bytes("f5", mode), Some(b"\x1b[15~".to_vec()));
        assert_eq!(bytes("f12", mode), Some(b"\x1b[24~".to_vec()));
    }
}
