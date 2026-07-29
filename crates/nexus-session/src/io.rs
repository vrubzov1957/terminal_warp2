use std::io::{self, Read, Write};

/// Read adapter used by the terminal renderer. PTY bytes are read on a
/// dedicated OS thread and forwarded through a bounded channel.
#[derive(Debug)]
pub struct ChannelReader {
    receiver: flume::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    cursor: usize,
}

impl ChannelReader {
    #[must_use]
    pub fn new(receiver: flume::Receiver<Vec<u8>>) -> Self {
        Self {
            receiver,
            pending: Vec::new(),
            cursor: 0,
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        if target.is_empty() {
            return Ok(0);
        }
        if self.cursor >= self.pending.len() {
            self.pending = match self.receiver.recv() {
                Ok(chunk) => chunk,
                Err(_) => return Ok(0),
            };
            self.cursor = 0;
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
}
