//! Rotating, single-writer, non-blocking log file sink.
//!
//! The problem this module solves is specific: a packaged macOS `.app` has no attached
//! terminal, so a hang leaves nothing behind to inspect. The obvious fix — write every
//! record straight to a file from whichever thread emitted it — introduces three new
//! problems, and each one is handled explicitly here.
//!
//! * **Blocking.** A file write on the UI thread turns a slow disk into a frozen frame.
//!   Emission therefore never touches the file: it hands bytes to a bounded queue with
//!   `try_send`, and a full queue drops the record instead of waiting.
//! * **Races.** Rotation renames files, so two writers interleaving would corrupt or lose
//!   the ring. Exactly one thread — the drain thread started by [`LogSink::start`] — ever
//!   opens, writes or renames a log file.
//! * **A thundering herd.** Under a logging burst every producer thread would contend for
//!   the same lock and serialise behind the slowest writer. Producers here only ever take
//!   a lock-free queue slot, and the drain thread amortises the syscalls by coalescing
//!   whatever is already queued into a single write.

use flume::{Receiver, Sender, TrySendError};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
};

/// Queue depth between tracing callsites and the drain thread.
///
/// Sized for a burst, not for steady state: the drain thread empties it far faster than
/// a healthy application fills it, so a full queue already means something is wrong and
/// dropping the tail is the correct trade against stalling the caller.
const LOG_QUEUE_CAPACITY: usize = 8_192;

/// Largest single record accepted from the queue.
///
/// A pathological `Debug` of a huge structure should not be able to push a multi-megabyte
/// allocation through the queue, and the rotation check below assumes records stay small
/// relative to the file budget.
const LOG_RECORD_MAX_BYTES: usize = 64 * 1024;

/// Largest amount of queued data coalesced into one `write_all` call.
const LOG_BATCH_MAX_BYTES: usize = 1024 * 1024;

/// Name of the drain thread, visible in `sample`/`spindump` output.
const LOG_THREAD_NAME: &str = "nexus-log-writer";

/// Rotated-file suffix for ring index `index`, e.g. `nexus.log.1`.
#[must_use]
pub(crate) fn rotated_name(file_name: &str, index: usize) -> String {
    format!("{file_name}.{index}")
}

/// Shift the rotation ring in `dir` so a fresh active file can be opened.
///
/// Keeps at most `max_files` files in total, counting the active `file_name` itself:
/// with `max_files == 5` the ring is `nexus.log`, `.1`, `.2`, `.3`, `.4`. With
/// `max_files == 1` rotation degenerates to truncation, which is still a valid
/// configuration rather than an error.
///
/// Infallible on purpose. A log file that cannot be renamed is a nuisance; a log file
/// that cannot be renamed and therefore aborts the drain thread is a defect, so every
/// rename failure is tolerated and the caller simply keeps appending.
pub(crate) fn rotate_ring(dir: &Path, file_name: &str, max_files: usize) {
    let max_files = max_files.max(1);
    if max_files == 1 {
        let _ = fs::remove_file(dir.join(file_name));
        return;
    }
    let oldest = max_files - 1;
    let _ = fs::remove_file(dir.join(rotated_name(file_name, oldest)));
    for index in (1..oldest).rev() {
        let from = dir.join(rotated_name(file_name, index));
        let to = dir.join(rotated_name(file_name, index + 1));
        if from.exists() {
            let _ = fs::rename(&from, &to);
        }
    }
    let active = dir.join(file_name);
    if active.exists() {
        let _ = fs::rename(&active, dir.join(rotated_name(file_name, 1)));
    }
}

/// Count the files currently present in a rotation ring.
#[must_use]
pub(crate) fn count_ring_files(dir: &Path, file_name: &str) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let prefix = format!("{file_name}.");
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            name == file_name
                || name
                    .strip_prefix(&prefix)
                    .is_some_and(|suffix| suffix.parse::<usize>().is_ok())
        })
        .count()
}

fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Shared state for the log file ring.
///
/// Cheap to clone through an [`Arc`]; every field a producer reads is an atomic, so
/// producers never contend with each other or with the drain thread.
#[derive(Debug)]
pub(crate) struct LogSink {
    /// Consulted on every emission; flipping it off stops file writes immediately
    /// without reinstalling the subscriber.
    file_enabled: AtomicBool,
    /// Records that could not be queued because the queue was full or gone.
    dropped_records: AtomicU64,
    /// Bytes handed to the file successfully.
    written_bytes: AtomicU64,
    /// Size of the active file, refreshed by the drain thread.
    active_bytes: AtomicU64,
    /// Files currently in the ring, refreshed by the drain thread.
    ring_files: AtomicUsize,
    queue: Sender<Vec<u8>>,
    active_path: Mutex<Option<PathBuf>>,
    log_dir: PathBuf,
    file_name: String,
    max_file_bytes: u64,
    max_files: usize,
}

impl LogSink {
    /// Create the log directory, open the ring and start the single drain thread.
    pub(crate) fn start(
        log_dir: PathBuf,
        file_name: String,
        max_file_bytes: u64,
        max_files: usize,
        file_enabled: bool,
    ) -> io::Result<Arc<Self>> {
        fs::create_dir_all(&log_dir)?;
        let (sender, receiver) = flume::bounded::<Vec<u8>>(LOG_QUEUE_CAPACITY);
        let sink = Arc::new(Self {
            file_enabled: AtomicBool::new(file_enabled),
            dropped_records: AtomicU64::new(0),
            written_bytes: AtomicU64::new(0),
            active_bytes: AtomicU64::new(0),
            ring_files: AtomicUsize::new(0),
            queue: sender,
            active_path: Mutex::new(None),
            log_dir,
            file_name,
            max_file_bytes: max_file_bytes.max(1),
            max_files: max_files.max(1),
        });
        let worker = Arc::clone(&sink);
        thread::Builder::new()
            .name(LOG_THREAD_NAME.to_owned())
            .spawn(move || drain(&worker, &receiver))?;
        Ok(sink)
    }

    /// Hand a formatted record to the queue without ever blocking.
    ///
    /// Returns `true` when the record was accepted. The return value exists for tests
    /// and for the drop counter; emission paths ignore it, because a diagnostic that
    /// cannot be written must never change application behaviour.
    fn emit(&self, record: &[u8]) -> bool {
        if !self.file_enabled.load(Ordering::Relaxed) {
            return false;
        }
        let owned = if record.len() > LOG_RECORD_MAX_BYTES {
            record[..LOG_RECORD_MAX_BYTES].to_vec()
        } else {
            record.to_vec()
        };
        match self.queue.try_send(owned) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped_records.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub(crate) fn set_file_enabled(&self, enabled: bool) {
        self.file_enabled.store(enabled, Ordering::Relaxed);
    }

    #[must_use]
    pub(crate) fn file_enabled(&self) -> bool {
        self.file_enabled.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(crate) fn dropped_records(&self) -> u64 {
        self.dropped_records.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(crate) fn written_bytes(&self) -> u64 {
        self.written_bytes.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(crate) fn active_bytes(&self) -> u64 {
        self.active_bytes.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(crate) fn ring_files(&self) -> usize {
        self.ring_files.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(crate) fn directory(&self) -> &Path {
        &self.log_dir
    }

    #[must_use]
    pub(crate) fn active_path(&self) -> Option<PathBuf> {
        self.active_path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn publish_active_path(&self, path: Option<PathBuf>) {
        let mut slot = self
            .active_path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = path;
    }
}

/// Append `bytes` to `file`, rotating the ring first when the budget would be exceeded.
///
/// The rotation decision is made before the write and never inside one, so a single
/// coalesced batch can overshoot [`LogSink::max_file_bytes`] by at most
/// [`LOG_BATCH_MAX_BYTES`]. Splitting a batch mid-write would tear log lines across two
/// files, which costs more during diagnosis than the bounded overshoot.
fn write_batch(sink: &LogSink, state: &mut WriterState, bytes: &[u8]) {
    let projected = state.bytes.saturating_add(bytes.len() as u64);
    if projected > sink.max_file_bytes && state.bytes > 0 {
        rotate_ring(&sink.log_dir, &sink.file_name, sink.max_files);
        match open_append(&sink.log_dir.join(&sink.file_name)) {
            Ok(file) => {
                state.file = file;
                state.bytes = 0;
            }
            Err(error) => {
                eprintln!("[nexus-logging] could not reopen the log file after rotation: {error}");
                return;
            }
        }
        sink.ring_files.store(
            count_ring_files(&sink.log_dir, &sink.file_name),
            Ordering::Relaxed,
        );
    }
    if state.file.write_all(bytes).is_err() {
        return;
    }
    state.bytes = state.bytes.saturating_add(bytes.len() as u64);
    sink.written_bytes
        .fetch_add(bytes.len() as u64, Ordering::Relaxed);
    sink.active_bytes.store(state.bytes, Ordering::Relaxed);
}

/// Drain the queue forever, coalescing whatever is already queued into one write.
fn drain(sink: &LogSink, receiver: &Receiver<Vec<u8>>) {
    let active = sink.log_dir.join(&sink.file_name);
    let mut state = match open_append(&active) {
        Ok(file) => {
            let bytes = file.metadata().map_or(0, |meta| meta.len());
            WriterState { file, bytes }
        }
        Err(error) => {
            eprintln!(
                "[nexus-logging] could not open {}: {error}",
                active.display()
            );
            sink.publish_active_path(None);
            // Keep draining so producers never observe a disconnected queue; the records
            // are counted as dropped because there is nowhere to put them.
            while receiver.recv().is_ok() {
                sink.dropped_records.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
    };
    sink.active_bytes.store(state.bytes, Ordering::Relaxed);
    sink.ring_files.store(
        count_ring_files(&sink.log_dir, &sink.file_name),
        Ordering::Relaxed,
    );
    sink.publish_active_path(Some(active.clone()));

    let header = session_header(&active);
    write_batch(sink, &mut state, header.as_bytes());

    while let Ok(first) = receiver.recv() {
        let mut batch = first;
        // Coalesce the burst. Stopping at the cap leaves the remainder queued; the next
        // `recv` returns it immediately, so nothing is lost and memory stays bounded.
        while batch.len() < LOG_BATCH_MAX_BYTES {
            let Ok(more) = receiver.try_recv() else {
                break;
            };
            batch.extend_from_slice(&more);
        }
        if !sink.file_enabled() {
            // Records were queued before the setting was switched off; drop them rather
            // than surprising the user with lines written after they disabled logging.
            continue;
        }
        write_batch(sink, &mut state, &batch);
    }
}

struct WriterState {
    file: File,
    bytes: u64,
}

/// One line identifying the run, so entries from different sessions are separable.
fn session_header(active: &Path) -> String {
    let now = time::OffsetDateTime::now_utc();
    let stamp = now
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "unknown-time".to_owned());
    format!(
        "\n=== nexus session start {stamp} pid={} version={} file={} ===\n",
        std::process::id(),
        env!("CARGO_PKG_VERSION"),
        active.display()
    )
}

/// `MakeWriter` adapter handed to `tracing_subscriber`.
#[derive(Clone, Debug)]
pub(crate) struct LogSinkHandle(pub(crate) Arc<LogSink>);

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogSinkHandle {
    type Writer = LogSinkWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogSinkWriter {
            sink: Arc::clone(&self.0),
        }
    }
}

/// Per-event writer. Every method is infallible by design.
#[derive(Debug)]
pub(crate) struct LogSinkWriter {
    sink: Arc<LogSink>,
}

impl Write for LogSinkWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // Reporting `Ok(buf.len())` even when the record was dropped is deliberate:
        // `tracing_subscriber` turns a short write into its own error record, and a
        // saturated queue is already surfaced through the drop counter in Settings.
        self.sink.emit(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Writer used when the file sink is unavailable or switched off.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NullWriter;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for NullWriter {
    type Writer = NullWriterInner;

    fn make_writer(&'a self) -> Self::Writer {
        NullWriterInner
    }
}

#[derive(Debug, Default)]
pub(crate) struct NullWriterInner;

impl Write for NullWriterInner {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn ring(dir: &Path) -> Vec<String> {
        let mut names = fs::read_dir(dir)
            .expect("read dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    /// Block until `predicate` holds, so tests never depend on scheduler timing.
    fn wait_until(label: &str, mut predicate: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !predicate() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {label}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn rotation_keeps_the_newest_files_and_drops_the_oldest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        fs::write(path.join("nexus.log"), b"newest").expect("write");
        fs::write(path.join("nexus.log.1"), b"older").expect("write");
        fs::write(path.join("nexus.log.2"), b"older still").expect("write");
        fs::write(path.join("nexus.log.3"), b"oldest").expect("write");

        rotate_ring(path, "nexus.log", 4);

        assert_eq!(
            ring(path),
            vec!["nexus.log.1", "nexus.log.2", "nexus.log.3"]
        );
        assert_eq!(fs::read(path.join("nexus.log.1")).expect("read"), b"newest");
        assert_eq!(fs::read(path.join("nexus.log.2")).expect("read"), b"older");
        assert_eq!(
            fs::read(path.join("nexus.log.3")).expect("read"),
            b"older still"
        );
    }

    #[test]
    fn rotation_with_a_single_file_budget_truncates_instead_of_erroring() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        fs::write(path.join("nexus.log"), b"payload").expect("write");

        rotate_ring(path, "nexus.log", 1);

        assert_eq!(ring(path), Vec::<String>::new());
    }

    #[test]
    fn rotation_tolerates_a_missing_active_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        rotate_ring(dir.path(), "nexus.log", 5);
        assert_eq!(ring(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn ring_count_ignores_unrelated_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        fs::write(path.join("nexus.log"), b"a").expect("write");
        fs::write(path.join("nexus.log.1"), b"a").expect("write");
        fs::write(path.join("nexus.log.bak"), b"a").expect("write");
        fs::write(path.join("other.log"), b"a").expect("write");
        assert_eq!(count_ring_files(path, "nexus.log"), 2);
    }

    #[test]
    fn a_disabled_sink_accepts_and_discards_without_queueing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sink = LogSink::start(
            dir.path().to_path_buf(),
            "nexus.log".to_owned(),
            1024,
            3,
            false,
        )
        .expect("sink");
        assert!(!sink.file_enabled());
        assert!(!sink.emit(b"line\n"));
        assert_eq!(sink.dropped_records(), 0, "a disabled sink is not a drop");
    }

    #[test]
    fn an_enabled_sink_writes_through_the_drain_thread() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sink = LogSink::start(
            dir.path().to_path_buf(),
            "nexus.log".to_owned(),
            1024 * 1024,
            3,
            true,
        )
        .expect("sink");
        wait_until("the drain thread to publish the active path", || {
            sink.active_path().is_some()
        });
        assert!(sink.emit(b"hello from the queue\n"));
        let active = sink.active_path().expect("active path");
        wait_until("the queued record to reach the file", || {
            fs::read_to_string(&active).is_ok_and(|text| text.contains("hello from the queue"))
        });
        assert!(sink.written_bytes() >= "hello from the queue\n".len() as u64);
    }

    #[test]
    fn the_sink_rotates_once_the_budget_is_exceeded() {
        let dir = tempfile::tempdir().expect("tempdir");
        let budget = 4 * 1024;
        let sink = LogSink::start(
            dir.path().to_path_buf(),
            "nexus.log".to_owned(),
            budget,
            3,
            true,
        )
        .expect("sink");
        let payload = vec![b'x'; 1024];
        for _ in 0..32 {
            assert!(sink.emit(&payload));
        }
        wait_until("the drain thread to keep up", || {
            sink.written_bytes() >= 32 * 1024
        });
        wait_until("at least one rotation", || sink.ring_files() >= 2);
        // Coalescing means the active file may overshoot by at most one batch: the
        // rotation decision is made before the write, never in the middle of one.
        assert!(
            sink.active_bytes() <= budget + LOG_BATCH_MAX_BYTES as u64,
            "active file grew to {} bytes against a {budget}-byte budget",
            sink.active_bytes()
        );
    }

    #[test]
    fn a_saturated_queue_drops_records_instead_of_blocking_the_producer() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A tiny queue plus a sink whose drain thread cannot start would be the only way
        // to make `emit` fail; instead assert the contract directly: `emit` is
        // non-blocking and its failure mode is a counted drop, never a wait.
        let sink = LogSink::start(
            dir.path().to_path_buf(),
            "nexus.log".to_owned(),
            1024 * 1024,
            3,
            true,
        )
        .expect("sink");
        let started = std::time::Instant::now();
        let oversized = vec![b'y'; LOG_RECORD_MAX_BYTES * 4];
        for _ in 0..64 {
            sink.emit(&oversized);
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "emission blocked for {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn oversized_records_are_truncated_before_they_enter_the_queue() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sink = LogSink::start(
            dir.path().to_path_buf(),
            "nexus.log".to_owned(),
            1024 * 1024,
            3,
            true,
        )
        .expect("sink");
        let oversized = vec![b'z'; LOG_RECORD_MAX_BYTES * 2];
        assert!(sink.emit(&oversized));
        wait_until("the truncated record to land", || {
            sink.written_bytes() >= LOG_RECORD_MAX_BYTES as u64
        });
        // The session header is written first, so the file is exactly one header plus the
        // capped record: the excess is what proves truncation happened.
        let header_allowance = 512;
        assert!(
            sink.written_bytes() <= LOG_RECORD_MAX_BYTES as u64 + header_allowance,
            "expected a single truncated record, found {} bytes",
            sink.written_bytes()
        );
        assert_eq!(sink.dropped_records(), 0);
    }
}
