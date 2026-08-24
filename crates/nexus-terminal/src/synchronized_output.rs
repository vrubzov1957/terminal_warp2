use std::time::{Duration, Instant};

const OPEN_MARKER: &[u8; 8] = b"\x1b[?2026h";
const CLOSE_MARKER: &[u8; 8] = b"\x1b[?2026l";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SynchronizedOutputFlushReason {
    Closed,
    Timeout,
    Capacity,
    Shutdown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SynchronizedOutputFrame {
    Immediate(Vec<u8>),
    Synchronized {
        bytes: Vec<u8>,
        reason: SynchronizedOutputFlushReason,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct SynchronizedOutputConfig {
    pub timeout: Duration,
    pub max_buffer_bytes: usize,
}

impl Default for SynchronizedOutputConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_millis(150),
            max_buffer_bytes: 2 * 1024 * 1024,
        }
    }
}

/// Bounded DEC 2026 framer that coalesces synchronized-output bytes before they reach
/// the authoritative projection engine.
///
/// Outside a synchronized frame, bytes are emitted immediately except for the minimal suffix
/// that could be the beginning of `CSI ? 2026 h`. Inside a frame, ordinary bytes are buffered;
/// repeated open markers refresh the deadline and close markers flush one synthetic complete
/// frame (`open + payload + close`). Timeout/capacity/shutdown flushes also synthesize the close
/// marker so downstream mode state can never remain stuck active.
#[derive(Debug)]
pub struct SynchronizedOutputFramer {
    config: SynchronizedOutputConfig,
    active: bool,
    payload: Vec<u8>,
    /// Partial DEC 2026 marker retained across PTY read boundaries. Which marker prefixes are
    /// accepted depends on `active`: outside a frame only OPEN is meaningful; inside, both OPEN
    /// and CLOSE are meaningful.
    pending: Vec<u8>,
    last_activated_at: Option<Instant>,
    activation_count: u64,
}

impl SynchronizedOutputFramer {
    #[must_use]
    pub fn new(config: SynchronizedOutputConfig) -> Self {
        Self {
            config,
            active: false,
            payload: Vec::new(),
            pending: Vec::with_capacity(OPEN_MARKER.len().saturating_sub(1)),
            last_activated_at: None,
            activation_count: 0,
        }
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[must_use]
    pub fn buffered_bytes(&self) -> usize {
        self.payload.len().saturating_add(self.pending.len())
    }

    /// Monotonic count of DEC 2026 synchronized frames opened by the byte stream.
    #[must_use]
    pub fn activation_count(&self) -> u64 {
        self.activation_count
    }

    #[must_use]
    pub fn remaining_timeout(&self) -> Option<Duration> {
        let activated = self.last_activated_at?;
        Some(self.config.timeout.saturating_sub(activated.elapsed()))
    }

    /// Consume one arbitrary PTY read. The state machine is intentionally iterative: a malicious
    /// or simply dense stream containing thousands of DEC 2026 marker pairs cannot turn marker
    /// count into call-stack depth.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SynchronizedOutputFrame> {
        if bytes.is_empty() {
            return Vec::new();
        }

        let mut input = Vec::with_capacity(self.pending.len().saturating_add(bytes.len()));
        input.extend_from_slice(&self.pending);
        input.extend_from_slice(bytes);
        self.pending.clear();

        let mut frames = Vec::new();
        let mut cursor = 0usize;
        while cursor < input.len() {
            if self.active {
                self.consume_active_iterative(&input, &mut cursor, &mut frames);
            } else {
                self.consume_inactive_iterative(&input, &mut cursor, &mut frames);
            }
        }
        frames
    }

    pub fn flush_timeout(&mut self) -> Option<SynchronizedOutputFrame> {
        if self.active
            && self
                .last_activated_at
                .is_some_and(|activated| activated.elapsed() >= self.config.timeout)
        {
            self.flush_active(SynchronizedOutputFlushReason::Timeout)
        } else {
            None
        }
    }

    /// Flushes any bytes still retained by the framer at worker shutdown.
    pub fn finish(&mut self) -> Vec<SynchronizedOutputFrame> {
        let mut frames = Vec::new();
        if self.active {
            if let Some(frame) = self.flush_active(SynchronizedOutputFlushReason::Shutdown) {
                frames.push(frame);
            }
        } else if !self.pending.is_empty() {
            frames.push(SynchronizedOutputFrame::Immediate(std::mem::take(
                &mut self.pending,
            )));
        }
        frames
    }

    fn consume_inactive_iterative(
        &mut self,
        input: &[u8],
        cursor: &mut usize,
        frames: &mut Vec<SynchronizedOutputFrame>,
    ) {
        let remaining = &input[*cursor..];
        if let Some(position) = find_subslice(remaining, OPEN_MARKER) {
            if position > 0 {
                frames.push(SynchronizedOutputFrame::Immediate(
                    remaining[..position].to_vec(),
                ));
            }
            *cursor = cursor
                .saturating_add(position)
                .saturating_add(OPEN_MARKER.len());
            self.active = true;
            self.activation_count = self.activation_count.saturating_add(1);
            self.last_activated_at = Some(Instant::now());
            return;
        }

        let keep = longest_suffix_matching_prefix(remaining, &[&OPEN_MARKER[..]]);
        let emit_end = remaining.len().saturating_sub(keep);
        if emit_end > 0 {
            frames.push(SynchronizedOutputFrame::Immediate(
                remaining[..emit_end].to_vec(),
            ));
        }
        if keep > 0 {
            self.pending.extend_from_slice(&remaining[emit_end..]);
        }
        *cursor = input.len();
    }

    fn consume_active_iterative(
        &mut self,
        input: &[u8],
        cursor: &mut usize,
        frames: &mut Vec<SynchronizedOutputFrame>,
    ) {
        let remaining = &input[*cursor..];
        let open = find_subslice(remaining, OPEN_MARKER);
        let close = find_subslice(remaining, CLOSE_MARKER);
        let next = match (open, close) {
            (Some(open), Some(close)) if open <= close => Some((open, true)),
            // A close marker wins whenever it precedes any open marker (or no open exists):
            // the payload between them belongs to the frame that is about to close.
            (Some(_) | None, Some(close)) => Some((close, false)),
            (Some(open), None) => Some((open, true)),
            (None, None) => None,
        };

        if let Some((position, is_open)) = next {
            if position > 0 {
                let consumed = self.append_payload_bounded(&remaining[..position], frames);
                *cursor = cursor.saturating_add(consumed);
                if consumed < position || !self.active {
                    // Capacity flush intentionally ends the synchronized frame. Re-process any
                    // remaining bytes as ordinary terminal input from the current cursor.
                    return;
                }
            }

            let marker_len = if is_open {
                OPEN_MARKER.len()
            } else {
                CLOSE_MARKER.len()
            };
            *cursor = cursor.saturating_add(marker_len);
            if is_open {
                // Repeated SET refreshes the bounded latency deadline and is not replayed into
                // the authoritative model as a nested synchronized mode.
                self.last_activated_at = Some(Instant::now());
            } else if let Some(frame) = self.flush_active(SynchronizedOutputFlushReason::Closed) {
                frames.push(frame);
            }
            return;
        }

        let keep =
            longest_suffix_matching_prefix(remaining, &[&OPEN_MARKER[..], &CLOSE_MARKER[..]]);
        let payload_end = remaining.len().saturating_sub(keep);
        if payload_end > 0 {
            let consumed = self.append_payload_bounded(&remaining[..payload_end], frames);
            *cursor = cursor.saturating_add(consumed);
            if consumed < payload_end || !self.active {
                return;
            }
        }
        if keep > 0 {
            // A partial marker is at most seven bytes, but still count it against the hard buffer
            // budget. A deliberately tiny test/runtime budget therefore remains exact.
            if self.buffered_bytes().saturating_add(keep) > self.max_buffer_bytes() {
                if let Some(frame) = self.flush_active(SynchronizedOutputFlushReason::Capacity) {
                    frames.push(frame);
                }
                return;
            }
            self.pending.extend_from_slice(&remaining[payload_end..]);
        }
        *cursor = input.len();
    }

    /// Append as much synchronized payload as fits in the configured hard bound. If the bound is
    /// reached, flush the coherent prefix with a synthetic RESET and leave the remainder for the
    /// outer iterative state machine to process as ordinary bytes.
    fn append_payload_bounded(
        &mut self,
        bytes: &[u8],
        frames: &mut Vec<SynchronizedOutputFrame>,
    ) -> usize {
        if bytes.is_empty() || !self.active {
            return 0;
        }
        let remaining_capacity = self
            .max_buffer_bytes()
            .saturating_sub(self.buffered_bytes());
        let consumed = remaining_capacity.min(bytes.len());
        if consumed > 0 {
            self.payload.extend_from_slice(&bytes[..consumed]);
        }
        if (consumed < bytes.len() || self.buffered_bytes() >= self.max_buffer_bytes())
            && let Some(frame) = self.flush_active(SynchronizedOutputFlushReason::Capacity)
        {
            frames.push(frame);
        }
        consumed
    }

    #[must_use]
    fn max_buffer_bytes(&self) -> usize {
        self.config.max_buffer_bytes.max(1)
    }

    fn flush_active(
        &mut self,
        reason: SynchronizedOutputFlushReason,
    ) -> Option<SynchronizedOutputFrame> {
        if !self.active {
            return None;
        }
        let mut bytes = Vec::with_capacity(
            OPEN_MARKER
                .len()
                .saturating_add(self.payload.len())
                .saturating_add(self.pending.len())
                .saturating_add(CLOSE_MARKER.len()),
        );
        bytes.extend_from_slice(OPEN_MARKER);
        bytes.extend_from_slice(&self.payload);
        bytes.extend_from_slice(&self.pending);
        bytes.extend_from_slice(CLOSE_MARKER);
        self.payload.clear();
        self.pending.clear();
        self.active = false;
        self.last_activated_at = None;
        Some(SynchronizedOutputFrame::Synchronized { bytes, reason })
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn longest_suffix_matching_prefix(bytes: &[u8], markers: &[&[u8]]) -> usize {
    let max = markers
        .iter()
        .map(|marker| marker.len().saturating_sub(1))
        .max()
        .unwrap_or(0)
        .min(bytes.len());
    (1..=max)
        .rev()
        .find(|length| {
            let suffix = &bytes[bytes.len().saturating_sub(*length)..];
            markers
                .iter()
                .any(|marker| marker.get(..*length) == Some(suffix))
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn immediate_bytes(frames: &[SynchronizedOutputFrame]) -> Vec<u8> {
        frames
            .iter()
            .filter_map(|frame| match frame {
                SynchronizedOutputFrame::Immediate(bytes) => Some(bytes.as_slice()),
                SynchronizedOutputFrame::Synchronized { .. } => None,
            })
            .flatten()
            .copied()
            .collect()
    }

    #[test]
    fn split_markers_produce_one_coherent_frame() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig::default());
        let first = framer.push(b"before\x1b[?20");
        assert_eq!(immediate_bytes(&first), b"before");
        let second = framer.push(b"26hprogress 10%\rprogress 90%\x1b[?202");
        assert!(second.is_empty());
        assert!(framer.is_active());
        let third = framer.push(b"6lafter");
        assert_eq!(third.len(), 2);
        assert!(matches!(
            &third[0],
            SynchronizedOutputFrame::Synchronized { bytes, reason: SynchronizedOutputFlushReason::Closed }
                if bytes == b"\x1b[?2026hprogress 10%\rprogress 90%\x1b[?2026l"
        ));
        assert!(
            matches!(&third[1], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"after")
        );
        assert!(!framer.is_active());
    }

    #[test]
    fn repeated_open_refreshes_frame_without_replaying_nested_mode() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig::default());
        assert!(framer.push(b"\x1b[?2026hone").is_empty());
        assert!(framer.push(b"\x1b[?2026htwo").is_empty());
        let flushed = framer.push(b"\x1b[?2026l");
        assert!(matches!(
            &flushed[0],
            SynchronizedOutputFrame::Synchronized { bytes, .. }
                if bytes == b"\x1b[?2026honetwo\x1b[?2026l"
        ));
    }

    #[test]
    fn multiple_frames_in_one_pty_read_are_iterative_and_ordered() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig::default());
        let flushed = framer.push(b"a\x1b[?2026hone\x1b[?2026lb\x1b[?2026htwo\x1b[?2026lc");
        assert_eq!(flushed.len(), 5);
        assert!(matches!(&flushed[0], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"a"));
        assert!(
            matches!(&flushed[1], SynchronizedOutputFrame::Synchronized { bytes, reason: SynchronizedOutputFlushReason::Closed } if bytes == b"\x1b[?2026hone\x1b[?2026l")
        );
        assert!(matches!(&flushed[2], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"b"));
        assert!(
            matches!(&flushed[3], SynchronizedOutputFrame::Synchronized { bytes, reason: SynchronizedOutputFlushReason::Closed } if bytes == b"\x1b[?2026htwo\x1b[?2026l")
        );
        assert!(matches!(&flushed[4], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"c"));
    }

    #[test]
    fn capacity_flush_is_exactly_bounded_and_unsets_mode() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig {
            timeout: Duration::from_secs(5),
            max_buffer_bytes: 4,
        });
        let flushed = framer.push(b"\x1b[?2026habcde");
        assert_eq!(flushed.len(), 2);
        assert!(matches!(
            &flushed[0],
            SynchronizedOutputFrame::Synchronized { bytes, reason: SynchronizedOutputFlushReason::Capacity }
                if bytes == b"\x1b[?2026habcd\x1b[?2026l"
        ));
        assert!(matches!(&flushed[1], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"e"));
        assert!(!framer.is_active());
        assert_eq!(framer.buffered_bytes(), 0);
    }

    #[test]
    fn timeout_flush_preserves_terminal_query_bytes_and_closes_mode() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig {
            timeout: Duration::ZERO,
            max_buffer_bytes: 1024,
        });
        assert!(framer.push(b"\x1b[?2026hquery:\x1b[6n").is_empty());
        let frame = framer.flush_timeout().expect("zero timeout must flush");
        assert!(matches!(
            frame,
            SynchronizedOutputFrame::Synchronized { bytes, reason: SynchronizedOutputFlushReason::Timeout }
                if bytes == b"\x1b[?2026hquery:\x1b[6n\x1b[?2026l"
        ));
        assert!(!framer.is_active());
    }

    #[test]
    fn shutdown_preserves_partial_non_marker_bytes() {
        let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig::default());
        assert!(framer.push(b"hello\x1b[?").iter().any(|frame| {
            matches!(frame, SynchronizedOutputFrame::Immediate(bytes) if bytes == b"hello")
        }));
        let tail = framer.finish();
        assert!(
            matches!(&tail[0], SynchronizedOutputFrame::Immediate(bytes) if bytes == b"\x1b[?")
        );
    }
}
