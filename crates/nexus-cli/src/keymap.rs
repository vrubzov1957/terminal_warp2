//! Small, explicit key-name table. Unknown names fail the command line instead of silently
//! typing something else.

use crate::error::{CliError, Result};

pub fn encode_keys(keys: &[String]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for key in keys {
        bytes.extend_from_slice(&encode_key(key)?);
    }
    Ok(bytes)
}

pub fn encode_key(key: &str) -> Result<Vec<u8>> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(CliError::Usage("empty key name".to_owned()));
    }
    // Accept both Rex-style `C-c`/`M-x` and the spelled `ctrl+c` form.
    let normalized = if trimmed.contains('+') {
        trimmed.to_owned()
    } else if let Some((head, tail)) = trimmed.split_once('-')
        && is_modifier(&head.to_ascii_lowercase())
    {
        format!("{head}+{tail}")
    } else {
        trimmed.to_owned()
    };
    let mut parts: Vec<String> = normalized
        .split('+')
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let Some(base) = parts.pop() else {
        return Err(CliError::Usage(format!("invalid key name {key:?}")));
    };
    let ctrl = parts
        .iter()
        .any(|part| part == "ctrl" || part == "control" || part == "c");
    let alt = parts
        .iter()
        .any(|part| part == "alt" || part == "option" || part == "opt" || part == "m");
    let shift = parts.iter().any(|part| part == "shift" || part == "s");
    if parts.iter().any(|part| !is_modifier(part)) {
        return Err(CliError::Usage(format!(
            "unknown modifier in key {key:?}; use ctrl/alt/shift"
        )));
    }

    if ctrl && !alt && !shift && base.chars().count() == 1 {
        let character = base.chars().next().unwrap_or_default();
        if let Some(control) = control_byte(character) {
            return Ok(vec![control]);
        }
    }

    let mut bytes = if let Some(sequence) = named_key(&base, ctrl, alt, shift) {
        sequence
    } else if base.chars().count() == 1 {
        base.into_bytes()
    } else {
        return Err(CliError::Usage(format!(
            "unknown key {base:?}; examples: Enter, Tab, Escape, Up, C-c, M-x"
        )));
    };
    if alt {
        bytes.insert(0, 0x1b);
    }
    Ok(bytes)
}

fn is_modifier(part: &str) -> bool {
    matches!(
        part,
        "ctrl" | "control" | "c" | "alt" | "option" | "opt" | "m" | "shift" | "s"
    )
}

fn control_byte(character: char) -> Option<u8> {
    match character {
        'a'..='z' => Some((character as u8) & 0x1f),
        'A'..='Z' => Some((character.to_ascii_lowercase() as u8) & 0x1f),
        ' ' | '@' | '2' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

fn modifier_number(ctrl: bool, alt: bool, shift: bool) -> Option<&'static str> {
    match (ctrl, alt, shift) {
        (false, false, true) => Some("2"),
        (false, true, false) => Some("3"),
        (false, true, true) => Some("4"),
        (true, false, false) => Some("5"),
        (true, false, true) => Some("6"),
        (true, true, false) => Some("7"),
        (true, true, true) => Some("8"),
        _ => None,
    }
}

fn named_key(base: &str, ctrl: bool, alt: bool, shift: bool) -> Option<Vec<u8>> {
    if base == "tab" && shift {
        return Some(b"\x1b[Z".to_vec());
    }
    let arrow = match base {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        _ => None,
    };
    if let Some(letter) = arrow
        && let Some(modifier) = modifier_number(ctrl, alt, shift)
    {
        return Some(format!("\x1b[1;{modifier}{letter}").into_bytes());
    }
    let plain: &[u8] = match base {
        "enter" | "return" => b"\r",
        "tab" => b"\t",
        "escape" | "esc" => b"\x1b",
        "space" => b" ",
        "backspace" | "bs" => b"\x7f",
        "delete" | "del" => b"\x1b[3~",
        "insert" => b"\x1b[2~",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "pageup" | "pgup" => b"\x1b[5~",
        "pagedown" | "pgdn" => b"\x1b[6~",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "f1" => b"\x1bOP",
        "f2" => b"\x1bOQ",
        "f3" => b"\x1bOR",
        "f4" => b"\x1bOS",
        "f5" => b"\x1b[15~",
        "f6" => b"\x1b[17~",
        "f7" => b"\x1b[18~",
        "f8" => b"\x1b[19~",
        "f9" => b"\x1b[20~",
        "f10" => b"\x1b[21~",
        "f11" => b"\x1b[23~",
        "f12" => b"\x1b[24~",
        _ => return None,
    };
    Some(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_and_named_keys_are_exact() {
        assert_eq!(encode_key("C-c").expect("ctrl-c"), vec![0x03]);
        assert_eq!(encode_key("Enter").expect("enter"), b"\r");
        assert_eq!(encode_key("S-Tab").expect("shift-tab"), b"\x1b[Z");
        assert_eq!(encode_key("Up").expect("up"), b"\x1b[A");
        assert_eq!(encode_key("M-x").expect("alt-x"), b"\x1bx");
    }

    #[test]
    fn multiple_keys_concatenate_in_order() {
        let bytes =
            encode_keys(&["h".to_owned(), "i".to_owned(), "Enter".to_owned()]).expect("keys");
        assert_eq!(bytes, b"hi\r");
    }

    #[test]
    fn unknown_key_is_a_usage_error() {
        assert!(matches!(encode_key("Hyper"), Err(CliError::Usage(_))));
    }
}
