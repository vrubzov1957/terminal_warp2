use std::{
    io::{self, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const PASSIVE_COALESCE_WINDOW: Duration = Duration::from_millis(250);
const PASSIVE_ACTIVITY_POLL: Duration = Duration::from_millis(16);
const PASSIVE_COALESCE_LIMIT: usize = 2 * 1024 * 1024;

/// Read adapter used by the terminal renderer. PTY bytes are read on a
/// dedicated OS thread and forwarded through a bounded channel.
#[derive(Debug)]
pub struct ChannelReader {
    receiver: flume::Receiver<Vec<u8>>,
    render_active: Arc<AtomicBool>,
    pending: Vec<u8>,
    cursor: usize,
    disconnected: bool,
}

impl ChannelReader {
    #[must_use]
    pub fn new(receiver: flume::Receiver<Vec<u8>>) -> Self {
        Self::new_with_activity(receiver, Arc::new(AtomicBool::new(true)))
    }

    #[must_use]
    pub fn new_with_activity(
        receiver: flume::Receiver<Vec<u8>>,
        render_active: Arc<AtomicBool>,
    ) -> Self {
        Self {
            receiver,
            render_active,
            pending: Vec::new(),
            cursor: 0,
            disconnected: false,
        }
    }

    fn refill(&mut self) -> bool {
        if self.disconnected {
            return false;
        }
        let first = match self.receiver.recv() {
            Ok(chunk) => chunk,
            Err(_) => {
                self.disconnected = true;
                return false;
            }
        };
        self.pending = first;
        self.cursor = 0;

        // The semantic block renderer is authoritative during ordinary commands, but the
        // hidden TerminalView still mirrors the byte stream so alternate-screen takeover is
        // lossless. Coalesce that inactive mirror into bounded batches: this preserves every
        // byte and terminal state while avoiding one GPUI terminal notification per PTY chunk.
        if self.render_active.load(Ordering::Acquire) {
            return true;
        }
        let deadline = Instant::now() + PASSIVE_COALESCE_WINDOW;
        while self.pending.len() < PASSIVE_COALESCE_LIMIT
            && !self.render_active.load(Ordering::Acquire)
        {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline.saturating_duration_since(now);
            match self
                .receiver
                .recv_timeout(remaining.min(PASSIVE_ACTIVITY_POLL))
            {
                Ok(chunk) => self.pending.extend_from_slice(&chunk),
                // Poll the activity flag independently of PTY traffic so switching into a real
                // capture surface does not wait for the whole passive batch window.
                Err(flume::RecvTimeoutError::Timeout) => continue,
                Err(flume::RecvTimeoutError::Disconnected) => {
                    self.disconnected = true;
                    break;
                }
            }
        }
        true
    }
}

impl Read for ChannelReader {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        if target.is_empty() {
            return Ok(0);
        }
        if self.cursor >= self.pending.len() && !self.refill() {
            return Ok(0);
        }
        let remaining = &self.pending[self.cursor..];
        let amount = remaining.len().min(target.len());
        target[..amount].copy_from_slice(&remaining[..amount]);
        self.cursor += amount;
        if self.cursor >= self.pending.len() {
            self.pending.clear();
            self.cursor = 0;
        }
        Ok(amount)
    }
}

/// Write adapter used by the terminal renderer in passthrough modes.
/// Writes are serialized by the session I/O worker and therefore never touch
/// the PTY from the GPUI thread.
#[derive(Clone, Debug)]
pub struct ChannelWriter {
    sender: flume::Sender<Vec<u8>>,
}

impl ChannelWriter {
    #[must_use]
    pub fn new(sender: flume::Sender<Vec<u8>>) -> Self {
        Self { sender }
    }
}

impl Write for ChannelWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.sender
            .try_send(bytes.to_vec())
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "PTY writer queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "PTY writer is closed")
                }
            })?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_reader_preserves_partial_reads() {
        let (tx, rx) = flume::bounded(2);
        tx.send(vec![1, 2, 3, 4]).unwrap();
        drop(tx);
        let mut reader = ChannelReader::new(rx);
        let mut first = [0; 2];
        let mut second = [0; 4];
        assert_eq!(reader.read(&mut first).unwrap(), 2);
        assert_eq!(&first, &[1, 2]);
        assert_eq!(reader.read(&mut second).unwrap(), 2);
        assert_eq!(&second[..2], &[3, 4]);
    }

    #[test]
    fn passive_reader_coalesces_queued_chunks_without_dropping_bytes() {
        let (tx, rx) = flume::bounded(4);
        tx.send(vec![1, 2, 3]).unwrap();
        tx.send(vec![4, 5, 6]).unwrap();
        drop(tx);
        let active = Arc::new(AtomicBool::new(false));
        let mut reader = ChannelReader::new_with_activity(rx, active);
        let mut output = [0; 8];
        assert_eq!(reader.read(&mut output).unwrap(), 6);
        assert_eq!(&output[..6], &[1, 2, 3, 4, 5, 6]);
        assert_eq!(reader.read(&mut output).unwrap(), 0);
    }

    #[test]
    fn active_reader_delivers_first_chunk_without_coalescing() {
        let (tx, rx) = flume::bounded(4);
        tx.send(vec![1, 2, 3]).unwrap();
        tx.send(vec![4, 5, 6]).unwrap();
        let active = Arc::new(AtomicBool::new(true));
        let mut reader = ChannelReader::new_with_activity(rx, active);
        let mut output = [0; 8];
        assert_eq!(reader.read(&mut output).unwrap(), 3);
        assert_eq!(&output[..3], &[1, 2, 3]);
    }
}
