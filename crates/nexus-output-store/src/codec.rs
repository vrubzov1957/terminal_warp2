//! Compact, self-describing binary codec for stored terminal rows.
//!
//! The archive used to keep complete `StyledLine` JSON objects. JSON is convenient but it
//! re-states every style field and every run separator for every row, which made the session
//! file tens of megabytes for a few hundred thousand lines. This codec writes one length-prefixed
//! run record per styled run and compresses the result with deflate. It is deliberately small and
//! explicit: no schema registry, no unbounded containers, and every read validates its bounds.
//!
//! Format `nexus-binary-deflate/1`:
//! - uncompressed body: `u32 line_count` followed by each line,
//! - line: `u32 run_count`, each run, `u8 wrapped`,
//! - run: `u32 text_len`, UTF-8 bytes, style, `u32 link_len` (`u32::MAX` for none), bytes,
//!   `u32 widths_len`, bytes.

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use nexus_domain::{RgbColor, StyledLine, StyledRun, TextStyle};
use std::io::{Read, Write};

/// Rows per compressed chunk. A chunk is the unit of paging and of cache eviction.
pub const CHUNK_LINES: usize = 256;
/// Refuse payloads that decompress past this bound. A corrupt or hostile length prefix must not
/// make the reader allocate gigabytes.
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
/// Encoding identifier stored next to the payload.
pub const ENCODING: &str = "nexus-binary-deflate/1";

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("payload is too short: {0} bytes")]
    Short(usize),
    #[error("payload exceeds the decoded-size ceiling")]
    TooLarge,
    #[error("invalid UTF-8 text")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("length prefix does not fit the payload")]
    Length,
    #[error("unknown style flags: {0:#04x}")]
    StyleFlags(u8),
    #[error("deflate error: {0}")]
    Deflate(#[from] std::io::Error),
    #[error("chunk declares {declared} lines but reads {actual}")]
    LineCount { declared: usize, actual: usize },
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], CodecError> {
        let end = self.position.checked_add(count).ok_or(CodecError::Length)?;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or(CodecError::Length)?;
        self.position = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn string(&mut self) -> Result<String, CodecError> {
        let length = usize::try_from(self.u32()?).map_err(|_| CodecError::Length)?;
        Ok(String::from_utf8(self.take(length)?.to_vec())?)
    }

    fn optional_string(&mut self) -> Result<Option<String>, CodecError> {
        let length = self.u32()?;
        if length == u32::MAX {
            return Ok(None);
        }
        let length = usize::try_from(length).map_err(|_| CodecError::Length)?;
        Ok(Some(String::from_utf8(self.take(length)?.to_vec())?))
    }
}

fn push_u32(buffer: &mut Vec<u8>, value: usize) -> Result<(), CodecError> {
    let value = u32::try_from(value).map_err(|_| CodecError::TooLarge)?;
    buffer.extend_from_slice(&value.to_le_bytes());
    Ok(())
}

fn push_string(buffer: &mut Vec<u8>, value: &str) -> Result<(), CodecError> {
    push_u32(buffer, value.len())?;
    buffer.extend_from_slice(value.as_bytes());
    Ok(())
}

fn encode_style(buffer: &mut Vec<u8>, style: &TextStyle) {
    let mut flags = 0u8;
    flags |= u8::from(style.bold);
    flags |= u8::from(style.faint) << 1;
    flags |= u8::from(style.italic) << 2;
    flags |= u8::from(style.underline) << 3;
    flags |= u8::from(style.inverse) << 4;
    flags |= u8::from(style.strikethrough) << 5;
    buffer.push(flags);
    for color in [style.foreground, style.background] {
        if let Some(color) = color {
            buffer.push(1);
            buffer.extend_from_slice(&[color.r, color.g, color.b]);
        } else {
            buffer.push(0);
        }
    }
}

fn decode_style(reader: &mut Reader<'_>) -> Result<TextStyle, CodecError> {
    let flags = reader.u8()?;
    if flags & 0b1100_0000 != 0 {
        return Err(CodecError::StyleFlags(flags));
    }
    let mut style = TextStyle {
        bold: flags & 1 != 0,
        faint: flags & (1 << 1) != 0,
        italic: flags & (1 << 2) != 0,
        underline: flags & (1 << 3) != 0,
        inverse: flags & (1 << 4) != 0,
        strikethrough: flags & (1 << 5) != 0,
        ..TextStyle::default()
    };
    let foreground = if reader.u8()? == 1 {
        let rgb = reader.take(3)?;
        Some(RgbColor::new(rgb[0], rgb[1], rgb[2]))
    } else {
        None
    };
    let background = if reader.u8()? == 1 {
        let rgb = reader.take(3)?;
        Some(RgbColor::new(rgb[0], rgb[1], rgb[2]))
    } else {
        None
    };
    style.foreground = foreground;
    style.background = background;
    Ok(style)
}

fn encode_body(lines: &[StyledLine]) -> Result<Vec<u8>, CodecError> {
    let mut buffer = Vec::new();
    push_u32(&mut buffer, lines.len())?;
    for line in lines {
        push_u32(&mut buffer, line.runs.len())?;
        for run in &line.runs {
            push_string(&mut buffer, &run.text)?;
            encode_style(&mut buffer, &run.style);
            match run.hyperlink.as_deref() {
                Some(link) => push_string(&mut buffer, link)?,
                None => buffer.extend_from_slice(&u32::MAX.to_le_bytes()),
            }
            push_u32(&mut buffer, run.cell_widths.len())?;
            buffer.extend_from_slice(&run.cell_widths);
        }
        buffer.push(u8::from(line.wrapped));
    }
    Ok(buffer)
}

fn decode_body(bytes: &[u8]) -> Result<Vec<StyledLine>, CodecError> {
    let mut reader = Reader::new(bytes);
    let declared = usize::try_from(reader.u32()?).map_err(|_| CodecError::Length)?;
    if declared > 16_777_216 {
        return Err(CodecError::TooLarge);
    }
    let mut lines = Vec::with_capacity(declared.min(4096));
    while lines.len() < declared && reader.position < bytes.len() {
        let run_count = usize::try_from(reader.u32()?).map_err(|_| CodecError::Length)?;
        if run_count > 1_000_000 {
            return Err(CodecError::TooLarge);
        }
        let mut runs = Vec::with_capacity(run_count.min(8));
        for _ in 0..run_count {
            let text = reader.string()?;
            let style = decode_style(&mut reader)?;
            let hyperlink = reader.optional_string()?;
            let width_length = usize::try_from(reader.u32()?).map_err(|_| CodecError::Length)?;
            if width_length > 1_000_000 {
                return Err(CodecError::TooLarge);
            }
            let cell_widths = reader.take(width_length)?.to_vec();
            runs.push(StyledRun {
                text,
                style,
                hyperlink,
                cell_widths,
            });
        }
        let wrapped = reader.u8()? != 0;
        lines.push(StyledLine { runs, wrapped });
    }
    if lines.len() != declared {
        return Err(CodecError::LineCount {
            declared,
            actual: lines.len(),
        });
    }
    Ok(lines)
}

/// Encode and compress one chunk. Returns `(payload, crc32)`.
pub fn encode(lines: &[StyledLine]) -> Result<(Vec<u8>, u32), CodecError> {
    let body = encode_body(lines)?;
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&body)?;
    let payload = encoder.finish()?;
    let crc = crc32fast::hash(&payload);
    Ok((payload, crc))
}

/// Decompress and validate one chunk. `expected_crc` is the value stored next to the payload.
pub fn decode(payload: &[u8], expected_crc: u32) -> Result<Vec<StyledLine>, CodecError> {
    if payload.len() > MAX_DECODED_BYTES {
        return Err(CodecError::TooLarge);
    }
    if crc32fast::hash(payload) != expected_crc {
        return Err(CodecError::Length);
    }
    let mut decoder = DeflateDecoder::new(payload);
    let mut body = Vec::new();
    // Bound the decompressed body as well: deflate can expand a small payload enormously.
    let mut limited = decoder.by_ref().take((MAX_DECODED_BYTES + 1) as u64);
    limited.read_to_end(&mut body)?;
    if body.len() > MAX_DECODED_BYTES {
        return Err(CodecError::TooLarge);
    }
    decode_body(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, wrapped: bool) -> StyledLine {
        StyledLine {
            runs: vec![StyledRun {
                text: text.to_owned(),
                style: TextStyle {
                    foreground: Some(RgbColor::new(1, 2, 3)),
                    bold: true,
                    ..TextStyle::default()
                },
                hyperlink: Some("https://example.invalid/x".to_owned()),
                cell_widths: vec![1; text.chars().count()],
            }],
            wrapped,
        }
    }

    #[test]
    fn round_trip_preserves_text_style_links_and_widths() {
        let lines = vec![
            line("hello", false),
            StyledLine {
                runs: vec![
                    StyledRun {
                        text: "plain ".to_owned(),
                        style: TextStyle::default(),
                        hyperlink: None,
                        cell_widths: Vec::new(),
                    },
                    StyledRun {
                        text: "wide界".to_owned(),
                        style: TextStyle {
                            background: Some(RgbColor::new(9, 8, 7)),
                            underline: true,
                            ..TextStyle::default()
                        },
                        hyperlink: None,
                        cell_widths: vec![1, 1, 1, 2],
                    },
                ],
                wrapped: true,
            },
        ];
        let (payload, crc) = encode(&lines).expect("encode");
        let decoded = decode(&payload, crc).expect("decode");
        assert_eq!(decoded, lines);
    }

    #[test]
    fn corrupt_payload_is_rejected_instead_of_returning_garbage() {
        let (mut payload, crc) = encode(&[line("data", false)]).expect("encode");
        let middle = payload.len() / 2;
        payload[middle] ^= 0xff;
        assert!(decode(&payload, crc).is_err());
        // A correct payload with the wrong checksum is rejected too.
        let (payload, _) = encode(&[line("data", false)]).expect("encode");
        assert!(decode(&payload, 0).is_err());
    }

    #[test]
    fn empty_chunk_round_trips() {
        let (payload, crc) = encode(&[]).expect("encode");
        assert!(decode(&payload, crc).expect("decode").is_empty());
    }

    #[test]
    fn truncated_input_is_an_error_not_a_panic() {
        let (payload, crc) =
            encode(&[line("some text", false), line("more", true)]).expect("encode");
        for end in 0..payload.len() {
            let _ = decode(&payload[..end], crc);
        }
    }
}
