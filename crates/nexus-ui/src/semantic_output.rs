use std::{net::Ipv4Addr, ops::Range};

#[cfg(test)]
use std::io::{self, Read};

/// Bright-magenta semantic target from the Nexus terminal palette.
///
/// This is injected only into the GPUI terminal reader. The session projection
/// and persisted block model continue to consume the original PTY byte stream.
#[cfg(test)]
const IP_FOREGROUND: &[u8] = b"\x1b[38;2;203;166;247m";
#[cfg(test)]
const DEFAULT_FOREGROUND: &[u8] = b"\x1b[39m";
#[cfg(test)]
const READ_CHUNK: usize = 32 * 1024;
#[cfg(test)]
const MAX_CANDIDATE_BYTES: usize = 64;

/// Read adapter used exclusively by the GPUI terminal surface.
///
/// The adapter incrementally recognizes valid IPv4 addresses in printable text,
/// including text that already owns ANSI colors. It temporarily applies the
/// semantic IP foreground and then restores the application's current
/// foreground. OSC/DCS/APC/PM payloads and CSI bytes are passed through without
/// semantic scanning. At most one short address candidate is retained across
/// PTY read boundaries; scrollback is never rescanned.
#[cfg(test)]
pub(crate) struct IpSemanticColorReader {
    inner: Box<dyn Read + Send>,
    queued: Vec<u8>,
    queued_offset: usize,
    raw: Vec<u8>,
    colorizer: AnsiIpv4Colorizer,
    eof: bool,
}

#[cfg(test)]
impl IpSemanticColorReader {
    pub(crate) fn new(inner: Box<dyn Read + Send>) -> Self {
        Self {
            inner,
            queued: Vec::with_capacity(READ_CHUNK + 256),
            queued_offset: 0,
            raw: vec![0_u8; READ_CHUNK],
            colorizer: AnsiIpv4Colorizer::default(),
            eof: false,
        }
    }

    fn available(&self) -> usize {
        self.queued.len().saturating_sub(self.queued_offset)
    }

    fn compact_queue(&mut self) {
        if self.queued_offset == 0 {
            return;
        }
        if self.queued_offset >= self.queued.len() {
            self.queued.clear();
            self.queued_offset = 0;
        } else if self.queued_offset >= READ_CHUNK {
            self.queued.drain(..self.queued_offset);
            self.queued_offset = 0;
        }
    }

    fn refill(&mut self) -> io::Result<()> {
        if self.eof {
            return Ok(());
        }
        self.compact_queue();
        let read = self.inner.read(&mut self.raw)?;
        if read == 0 {
            self.eof = true;
            self.colorizer.finish(&mut self.queued);
            return Ok(());
        }
        self.colorizer.feed(&self.raw[..read], &mut self.queued);
        Ok(())
    }
}

#[cfg(test)]
impl Read for IpSemanticColorReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        while self.available() == 0 && !self.eof {
            self.refill()?;
        }
        let count = buffer.len().min(self.available());
        if count == 0 {
            return Ok(0);
        }
        let end = self.queued_offset + count;
        buffer[..count].copy_from_slice(&self.queued[self.queued_offset..end]);
        self.queued_offset = end;
        self.compact_queue();
        Ok(count)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg(test)]
enum EscapeState {
    #[default]
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
    String,
    StringEscape,
}

#[derive(Clone, Debug, Default)]
#[cfg(test)]
enum Foreground {
    #[default]
    Default,
    Basic(u8),
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[cfg(test)]
impl Foreground {
    fn write_restore(&self, output: &mut Vec<u8>) {
        match *self {
            Self::Default => output.extend_from_slice(DEFAULT_FOREGROUND),
            Self::Basic(code) => {
                output.extend_from_slice(b"\x1b[");
                output.extend_from_slice(code.to_string().as_bytes());
                output.push(b'm');
            }
            Self::Indexed(index) => {
                output.extend_from_slice(b"\x1b[38;5;");
                output.extend_from_slice(index.to_string().as_bytes());
                output.push(b'm');
            }
            Self::Rgb(red, green, blue) => {
                output.extend_from_slice(b"\x1b[38;2;");
                output.extend_from_slice(red.to_string().as_bytes());
                output.push(b';');
                output.extend_from_slice(green.to_string().as_bytes());
                output.push(b';');
                output.extend_from_slice(blue.to_string().as_bytes());
                output.push(b'm');
            }
        }
    }
}

#[derive(Default)]
#[cfg(test)]
struct AnsiIpv4Colorizer {
    state: EscapeState,
    csi: Vec<u8>,
    candidate: Vec<u8>,
    previous_visible: Option<u8>,
    foreground: Foreground,
}

#[cfg(test)]
impl AnsiIpv4Colorizer {
    fn feed(&mut self, input: &[u8], output: &mut Vec<u8>) {
        for &byte in input {
            match self.state {
                EscapeState::Ground => self.feed_ground(byte, output),
                EscapeState::Escape => self.feed_escape(byte, output),
                EscapeState::Csi => self.feed_csi(byte, output),
                EscapeState::Osc => {
                    output.push(byte);
                    self.state = match byte {
                        0x07 => EscapeState::Ground,
                        0x1b => EscapeState::OscEscape,
                        _ => EscapeState::Osc,
                    };
                }
                EscapeState::OscEscape => {
                    output.push(byte);
                    self.state = if byte == b'\\' {
                        EscapeState::Ground
                    } else if byte == 0x1b {
                        EscapeState::OscEscape
                    } else {
                        EscapeState::Osc
                    };
                }
                EscapeState::String => {
                    output.push(byte);
                    if byte == 0x1b {
                        self.state = EscapeState::StringEscape;
                    }
                }
                EscapeState::StringEscape => {
                    output.push(byte);
                    self.state = if byte == b'\\' {
                        EscapeState::Ground
                    } else if byte == 0x1b {
                        EscapeState::StringEscape
                    } else {
                        EscapeState::String
                    };
                }
            }
        }
    }

    fn finish(&mut self, output: &mut Vec<u8>) {
        self.flush_candidate(true, output);
    }

    fn feed_ground(&mut self, byte: u8, output: &mut Vec<u8>) {
        if byte == 0x1b {
            self.flush_candidate(true, output);
            output.push(byte);
            self.state = EscapeState::Escape;
            return;
        }
        if byte == 0x9b {
            self.flush_candidate(true, output);
            output.push(byte);
            self.csi.clear();
            self.state = EscapeState::Csi;
            return;
        }
        if !self.candidate.is_empty() {
            if byte.is_ascii_digit() || byte == b'.' {
                self.candidate.push(byte);
                if self.candidate.len() > MAX_CANDIDATE_BYTES {
                    output.extend_from_slice(&self.candidate);
                    self.previous_visible = self.candidate.last().copied();
                    self.candidate.clear();
                }
                return;
            }
            self.flush_candidate(!is_address_word_byte(byte), output);
            self.write_visible(byte, output);
            return;
        }
        if byte.is_ascii_digit()
            && self
                .previous_visible
                .is_none_or(|previous| !is_address_word_byte(previous))
        {
            self.candidate.push(byte);
            return;
        }
        self.write_visible(byte, output);
    }

    fn feed_escape(&mut self, byte: u8, output: &mut Vec<u8>) {
        output.push(byte);
        self.state = match byte {
            b'[' => {
                self.csi.clear();
                EscapeState::Csi
            }
            b']' => EscapeState::Osc,
            b'P' | b'X' | b'^' | b'_' => EscapeState::String,
            0x1b => EscapeState::Escape,
            _ => EscapeState::Ground,
        };
    }

    fn feed_csi(&mut self, byte: u8, output: &mut Vec<u8>) {
        output.push(byte);
        if (0x40..=0x7e).contains(&byte) {
            if byte == b'm' {
                self.update_foreground_from_sgr();
            }
            self.csi.clear();
            self.state = EscapeState::Ground;
        } else if self.csi.len() < 256 {
            self.csi.push(byte);
        }
    }

    fn write_visible(&mut self, byte: u8, output: &mut Vec<u8>) {
        output.push(byte);
        if byte == b'\r' || byte == b'\n' {
            self.previous_visible = None;
        } else if !byte.is_ascii_control() {
            self.previous_visible = Some(byte);
        }
    }

    fn flush_candidate(&mut self, valid_end_boundary: bool, output: &mut Vec<u8>) {
        if self.candidate.is_empty() {
            return;
        }
        if valid_end_boundary && is_ipv4_bytes(&self.candidate) {
            output.extend_from_slice(IP_FOREGROUND);
            output.extend_from_slice(&self.candidate);
            self.foreground.write_restore(output);
        } else {
            output.extend_from_slice(&self.candidate);
        }
        self.previous_visible = self.candidate.last().copied();
        self.candidate.clear();
    }

    fn update_foreground_from_sgr(&mut self) {
        if self.csi.is_empty() {
            self.foreground = Foreground::Default;
            return;
        }
        let parameters = String::from_utf8_lossy(&self.csi).into_owned();
        if parameters.contains(':') {
            self.update_foreground_from_colon_sgr(&parameters);
            return;
        }
        let values = parameters
            .split(';')
            .map(|value| {
                if value.is_empty() {
                    Some(0)
                } else {
                    value.parse::<u16>().ok()
                }
            })
            .collect::<Vec<_>>();
        let mut index = 0usize;
        while index < values.len() {
            let Some(value) = values[index] else {
                index += 1;
                continue;
            };
            match value {
                0 | 39 => self.foreground = Foreground::Default,
                30..=37 | 90..=97 => {
                    // Match arms above bound `value` to 30..=97, so the cast cannot truncate.
                    #[allow(clippy::cast_possible_truncation)]
                    {
                        self.foreground = Foreground::Basic(value as u8);
                    }
                }
                38 => match values.get(index + 1).copied().flatten() {
                    Some(5) => {
                        if let Some(color) = values.get(index + 2).copied().flatten()
                            && let Ok(color) = u8::try_from(color)
                        {
                            self.foreground = Foreground::Indexed(color);
                        }
                        index = index.saturating_add(2);
                    }
                    Some(2) => {
                        let red = values.get(index + 2).copied().flatten();
                        let green = values.get(index + 3).copied().flatten();
                        let blue = values.get(index + 4).copied().flatten();
                        if let (Some(red), Some(green), Some(blue)) = (red, green, blue)
                            && let (Ok(red), Ok(green), Ok(blue)) =
                                (u8::try_from(red), u8::try_from(green), u8::try_from(blue))
                        {
                            self.foreground = Foreground::Rgb(red, green, blue);
                        }
                        index = index.saturating_add(4);
                    }
                    _ => {}
                },
                _ => {}
            }
            index += 1;
        }
    }

    fn update_foreground_from_colon_sgr(&mut self, parameters: &str) {
        for parameter in parameters.split(';') {
            if parameter == "0" || parameter == "39" || parameter.is_empty() {
                self.foreground = Foreground::Default;
                continue;
            }
            if let Ok(value) = parameter.parse::<u8>()
                && matches!(value, 30..=37 | 90..=97)
            {
                self.foreground = Foreground::Basic(value);
                continue;
            }
            let fields = parameter.split(':').collect::<Vec<_>>();
            if fields.first() != Some(&"38") {
                continue;
            }
            match fields.get(1).copied() {
                Some("5") => {
                    if let Some(index) = fields.get(2).and_then(|value| value.parse::<u8>().ok()) {
                        self.foreground = Foreground::Indexed(index);
                    }
                }
                Some("2") => {
                    let components = fields
                        .iter()
                        .skip(2)
                        .filter(|value| !value.is_empty())
                        .filter_map(|value| value.parse::<u8>().ok())
                        .collect::<Vec<_>>();
                    if components.len() >= 3 {
                        self.foreground = Foreground::Rgb(
                            components[components.len() - 3],
                            components[components.len() - 2],
                            components[components.len() - 1],
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

fn is_address_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.')
}

#[cfg(test)]
fn is_ipv4_bytes(candidate: &[u8]) -> bool {
    std::str::from_utf8(candidate)
        .ok()
        .and_then(|value| value.parse::<Ipv4Addr>().ok())
        .is_some()
}

pub(crate) fn ipv4_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit()
            || index
                .checked_sub(1)
                .and_then(|previous| bytes.get(previous))
                .is_some_and(|byte| is_address_word_byte(*byte))
        {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'.') {
            index += 1;
        }
        let candidate = &text[start..index];
        let valid_boundary = bytes
            .get(index)
            .is_none_or(|byte| !is_address_word_byte(*byte));
        if valid_boundary && candidate.parse::<Ipv4Addr>().is_ok() {
            ranges.push(start..index);
        }
    }
    ranges
}

#[cfg(test)]
pub(crate) fn ipv4_segments(text: &str) -> Vec<(String, bool)> {
    let ranges = ipv4_ranges(text);
    if ranges.is_empty() {
        return vec![(text.to_owned(), false)];
    }
    let mut segments = Vec::with_capacity(ranges.len().saturating_mul(2).saturating_add(1));
    let mut cursor = 0usize;
    for range in ranges {
        if range.start > cursor {
            segments.push((text[cursor..range.start].to_owned(), false));
        }
        segments.push((text[range.clone()].to_owned(), true));
        cursor = range.end;
    }
    if cursor < text.len() {
        segments.push((text[cursor..].to_owned(), false));
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn colorize(input: &[u8]) -> Vec<u8> {
        let mut colorizer = AnsiIpv4Colorizer::default();
        let mut output = Vec::new();
        colorizer.feed(input, &mut output);
        colorizer.finish(&mut output);
        output
    }

    #[test]
    fn plain_ipv4_is_colored_without_touching_other_text() {
        assert_eq!(
            colorize(b"from 92.118.205.211:22"),
            b"from \x1b[38;2;203;166;247m92.118.205.211\x1b[39m:22"
        );
    }

    #[test]
    fn invalid_or_embedded_addresses_are_not_colored() {
        assert_eq!(
            colorize(b"999.1.1.1 x10.0.0.1 1.2.3.4.5"),
            b"999.1.1.1 x10.0.0.1 1.2.3.4.5"
        );
    }

    #[test]
    fn candidate_survives_read_boundary() {
        let mut colorizer = AnsiIpv4Colorizer::default();
        let mut output = Vec::new();
        colorizer.feed(b"from 192.168.", &mut output);
        assert_eq!(output, b"from ");
        colorizer.feed(b"1.2:22", &mut output);
        colorizer.finish(&mut output);
        assert_eq!(output, b"from \x1b[38;2;203;166;247m192.168.1.2\x1b[39m:22");
    }

    #[test]
    fn ansi_foreground_is_restored_after_address() {
        assert_eq!(
            colorize(b"\x1b[32mhost 10.0.0.1 ok\x1b[0m"),
            b"\x1b[32mhost \x1b[38;2;203;166;247m10.0.0.1\x1b[32m ok\x1b[0m"
        );
        assert_eq!(
            colorize(b"\x1b[38;2;1;2;3m10.0.0.2 done"),
            b"\x1b[38;2;1;2;3m\x1b[38;2;203;166;247m10.0.0.2\x1b[38;2;1;2;3m done"
        );
    }

    #[test]
    fn control_payloads_are_not_scanned() {
        assert_eq!(
            colorize(b"\x1b]0;10.0.0.1\x07 visible 10.0.0.2"),
            b"\x1b]0;10.0.0.1\x07 visible \x1b[38;2;203;166;247m10.0.0.2\x1b[39m"
        );
    }

    #[test]
    fn split_csi_is_tracked_before_coloring() {
        let mut colorizer = AnsiIpv4Colorizer::default();
        let mut output = Vec::new();
        colorizer.feed(b"\x1b[3", &mut output);
        colorizer.feed(b"2m10.0.0.3", &mut output);
        colorizer.finish(&mut output);
        assert_eq!(output, b"\x1b[32m\x1b[38;2;203;166;247m10.0.0.3\x1b[32m");
    }

    #[test]
    fn read_adapter_preserves_stream_and_adds_bounded_sgr() {
        let input = Cursor::new(b"login from 127.0.0.1\n".to_vec());
        let mut reader = IpSemanticColorReader::new(Box::new(input));
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        assert_eq!(
            output,
            b"login from \x1b[38;2;203;166;247m127.0.0.1\x1b[39m\n"
        );
    }

    #[test]
    fn segmenter_validates_addresses_and_boundaries() {
        let segments = ipv4_segments("from 95.182.114.99:22 to 10.0.0.1");
        assert_eq!(segments.iter().filter(|(_, ip)| *ip).count(), 2);
        assert!(!ipv4_segments("version 1.2.3.4.5")[0].1);
        assert_eq!(ipv4_ranges("α 10.0.0.1")[0], 3..11);
    }
}
