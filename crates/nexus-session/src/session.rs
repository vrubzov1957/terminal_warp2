use crate::{ChannelReader, ChannelWriter, SessionCommand, ShellProfile};
use nexus_domain::{
    AppConfig, BlockId, CommandRejection, CommandSource, PaneId, PreparedCommand,
    ProjectionSnapshot, SessionId, TerminalDimensions,
};
use nexus_terminal::{
    ProjectionEngine, SynchronizedOutputConfig, SynchronizedOutputFlushReason,
    SynchronizedOutputFrame, SynchronizedOutputFramer,
};
use parking_lot::Mutex;
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};
use std::{
    io::{self, Read, Write},
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use thiserror::Error;

const PTY_CHUNK_SIZE: usize = 32 * 1024;
const BYTE_QUEUE_CAPACITY: usize = 128;
const WRITE_QUEUE_CAPACITY: usize = 256;
const CORE_QUEUE_CAPACITY: usize = 64;
const EVENT_QUEUE_CAPACITY: usize = 32;
// Projection mutation is never throttled, but presentation publications share one stable
// frame boundary. 16_667µs mirrors Warp's 60 Hz wakeup ceiling without tying animation cadence
// to transcript length. Multiple PTY reads before the deadline collapse into the newest snapshot.
const SNAPSHOT_FRAME_PERIOD: Duration = Duration::from_micros(16_667);
const SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(150);
const SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug)]
struct ProjectionPerformanceMetrics {
    interval_started: Instant,
    pty_read_chunks: u64,
    pty_read_bytes: u64,
    projection_advance_calls: u64,
    projection_advance_bytes: u64,
    advance_total: Duration,
    advance_max: Duration,
    snapshot_samples: u64,
    snapshot_total: Duration,
    snapshot_max: Duration,
    sync_frames_started: u64,
    sync_frames_flushed: u64,
    sync_buffered_bytes: u64,
    sync_timeout_flushes: u64,
    sync_capacity_flushes: u64,
    snapshot_publications: u64,
    frame_gate_requests: u64,
    frame_gate_emitted: u64,
    frame_gate_coalesced: u64,
}

impl Default for ProjectionPerformanceMetrics {
    fn default() -> Self {
        Self {
            interval_started: Instant::now(),
            pty_read_chunks: 0,
            pty_read_bytes: 0,
            projection_advance_calls: 0,
            projection_advance_bytes: 0,
            advance_total: Duration::ZERO,
            advance_max: Duration::ZERO,
            snapshot_samples: 0,
            snapshot_total: Duration::ZERO,
            snapshot_max: Duration::ZERO,
            sync_frames_started: 0,
            sync_frames_flushed: 0,
            sync_buffered_bytes: 0,
            sync_timeout_flushes: 0,
            sync_capacity_flushes: 0,
            snapshot_publications: 0,
            frame_gate_requests: 0,
            frame_gate_emitted: 0,
            frame_gate_coalesced: 0,
        }
    }
}

impl ProjectionPerformanceMetrics {
    fn record_pty_read(&mut self, bytes: usize) {
        self.pty_read_chunks = self.pty_read_chunks.saturating_add(1);
        self.pty_read_bytes = self
            .pty_read_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
    }

    fn record_advance(&mut self, bytes: usize, elapsed: Duration) {
        self.projection_advance_calls = self.projection_advance_calls.saturating_add(1);
        self.projection_advance_bytes = self
            .projection_advance_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        self.advance_total = self.advance_total.saturating_add(elapsed);
        self.advance_max = self.advance_max.max(elapsed);
    }

    fn record_frame_request(&mut self, already_dirty: bool) {
        self.frame_gate_requests = self.frame_gate_requests.saturating_add(1);
        if already_dirty {
            self.frame_gate_coalesced = self.frame_gate_coalesced.saturating_add(1);
        }
    }

    fn record_frame_emit(&mut self) {
        self.frame_gate_emitted = self.frame_gate_emitted.saturating_add(1);
    }

    fn record_sync_flush(&mut self, bytes: usize, reason: SynchronizedOutputFlushReason) {
        self.sync_frames_flushed = self.sync_frames_flushed.saturating_add(1);
        self.sync_buffered_bytes = self
            .sync_buffered_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        match reason {
            SynchronizedOutputFlushReason::Timeout => {
                self.sync_timeout_flushes = self.sync_timeout_flushes.saturating_add(1);
            }
            SynchronizedOutputFlushReason::Capacity => {
                self.sync_capacity_flushes = self.sync_capacity_flushes.saturating_add(1);
            }
            SynchronizedOutputFlushReason::Closed | SynchronizedOutputFlushReason::Shutdown => {}
        }
    }

    fn record_snapshot(&mut self, elapsed: Duration) {
        self.snapshot_samples = self.snapshot_samples.saturating_add(1);
        self.snapshot_publications = self.snapshot_publications.saturating_add(1);
        self.snapshot_total = self.snapshot_total.saturating_add(elapsed);
        self.snapshot_max = self.snapshot_max.max(elapsed);
    }

    fn report_if_due(&mut self, engine: &ProjectionEngine) {
        let interval = self.interval_started.elapsed();
        if interval < Duration::from_secs(5) {
            return;
        }
        let advance_average_ms =
            duration_average_ms(self.advance_total, self.projection_advance_calls);
        let snapshot_average_ms = duration_average_ms(self.snapshot_total, self.snapshot_samples);
        let advance_max_ms = self.advance_max.as_secs_f64() * 1_000.0;
        let snapshot_max_ms = self.snapshot_max.as_secs_f64() * 1_000.0;
        let live_lines = engine.live_output_lines();
        let retained_lines = engine.retained_output_lines();
        let slow = advance_max_ms >= 8.0 || snapshot_max_ms >= 8.0;
        if slow || live_lines >= 1_000 {
            tracing::info!(
                session_id = %engine.session_id(),
                interval_ms = interval.as_millis(),
                pty_read_chunks = self.pty_read_chunks,
                pty_read_bytes = self.pty_read_bytes,
                projection_advance_calls = self.projection_advance_calls,
                projection_advance_bytes = self.projection_advance_bytes,
                advance_average_ms,
                advance_max_ms,
                snapshot_samples = self.snapshot_samples,
                snapshot_average_ms,
                snapshot_max_ms,
                sync_frames_started = self.sync_frames_started,
                sync_frames_flushed = self.sync_frames_flushed,
                sync_buffered_bytes = self.sync_buffered_bytes,
                sync_timeout_flushes = self.sync_timeout_flushes,
                sync_capacity_flushes = self.sync_capacity_flushes,
                snapshot_publications = self.snapshot_publications,
                frame_gate_requests = self.frame_gate_requests,
                frame_gate_emitted = self.frame_gate_emitted,
                frame_gate_coalesced = self.frame_gate_coalesced,
                live_lines,
                retained_lines,
                "projection performance sample"
            );
        } else {
            tracing::debug!(
                session_id = %engine.session_id(),
                interval_ms = interval.as_millis(),
                pty_read_chunks = self.pty_read_chunks,
                pty_read_bytes = self.pty_read_bytes,
                projection_advance_calls = self.projection_advance_calls,
                projection_advance_bytes = self.projection_advance_bytes,
                advance_average_ms,
                advance_max_ms,
                snapshot_samples = self.snapshot_samples,
                snapshot_average_ms,
                snapshot_max_ms,
                sync_frames_started = self.sync_frames_started,
                sync_frames_flushed = self.sync_frames_flushed,
                sync_buffered_bytes = self.sync_buffered_bytes,
                sync_timeout_flushes = self.sync_timeout_flushes,
                sync_capacity_flushes = self.sync_capacity_flushes,
                snapshot_publications = self.snapshot_publications,
                frame_gate_requests = self.frame_gate_requests,
                frame_gate_emitted = self.frame_gate_emitted,
                frame_gate_coalesced = self.frame_gate_coalesced,
                live_lines,
                retained_lines,
                "projection performance sample"
            );
        }
        *self = Self::default();
    }
}

fn duration_average_ms(total: Duration, samples: u64) -> f64 {
    if samples == 0 {
        0.0
    } else {
        let bounded_samples = u32::try_from(samples).unwrap_or(u32::MAX);
        total.as_secs_f64() * 1_000.0 / f64::from(bounded_samples)
    }
}

#[derive(Clone, Debug)]
pub enum SessionEvent {
    ChildExited(Option<i32>),
    ReaderClosed,
    Warning(String),
    Fatal(String),
    PaneCrashed(String),
}

#[derive(Debug, Error)]
pub enum SessionSpawnError {
    #[error("failed to resolve session profile: {0}")]
    ResolveProfile(#[source] anyhow::Error),
    #[error("failed to create PTY: {0}")]
    OpenPty(#[source] anyhow::Error),
    #[error("failed to spawn shell: {0}")]
    SpawnShell(#[source] anyhow::Error),
    #[error("failed to clone PTY reader: {0}")]
    CloneReader(#[source] anyhow::Error),
    #[error("failed to take PTY writer: {0}")]
    TakeWriter(#[source] anyhow::Error),
}

pub struct SessionIo {
    pub session_id: SessionId,
    pub pane_id: PaneId,
    pub bootstrap_elapsed: Duration,
    pub reader: Box<dyn Read + Send>,
    pub terminal_render_active: Arc<AtomicBool>,
    pub writer: Box<dyn Write + Send>,
    pub snapshots: flume::Receiver<ProjectionSnapshot>,
    pub events: flume::Receiver<SessionEvent>,
    pub handle: SessionHandle,
    pub resize: ResizeHandle,
}

impl std::fmt::Debug for SessionIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionIo")
            .field("session_id", &self.session_id)
            .field("pane_id", &self.pane_id)
            .field("bootstrap_elapsed", &self.bootstrap_elapsed)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct SessionHandle {
    inner: Arc<SessionControl>,
}

impl std::fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionHandle")
            .field("session_id", &self.inner.session_id)
            .finish_non_exhaustive()
    }
}

struct SessionControl {
    session_id: SessionId,
    core_tx: flume::Sender<CoreCommand>,
    writer_tx: flume::Sender<Vec<u8>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    _bootstrap_guard: Option<Arc<TempDir>>,
}

impl Drop for SessionControl {
    fn drop(&mut self) {
        let _ = self.core_tx.try_send(CoreCommand::Shutdown);
        let _ = self.killer.get_mut().kill();
    }
}

impl SessionHandle {
    pub fn submit(&self, command: &str) -> io::Result<BlockId> {
        let command = prepare_command(command, CommandSource::Typed)?;
        let (ack_tx, ack_rx) = flume::bounded(1);
        self.inner
            .core_tx
            .send(CoreCommand::Submit {
                command: command.clone(),
                ack: ack_tx,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed"))?;
        let acknowledgement = ack_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "projection submit timed out"))?;
        let bytes = encode_command(command.text(), acknowledgement.bracketed_paste, false);
        self.inner
            .writer_tx
            .send(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "PTY writer closed"))?;
        Ok(acknowledgement.block_id)
    }

    /// Queues a command without blocking the UI thread. The projection worker
    /// creates the semantic block and serializes the matching PTY write.
    pub fn queue_submit(&self, command: &str) -> io::Result<()> {
        self.queue_submit_with_source(command, CommandSource::Typed)
    }

    pub fn queue_submit_with_source(&self, command: &str, source: CommandSource) -> io::Result<()> {
        self.queue_submit_with_source_and_privacy(command, source, false)
    }

    /// Queues a command while keeping its semantic block text unchanged but
    /// prefixing the PTY payload with one space. Nexus shell integration enables
    /// the corresponding zsh/bash history policy, so the real shell omits the
    /// command from its persistent history as well.
    pub fn queue_submit_private_with_source(
        &self,
        command: &str,
        source: CommandSource,
    ) -> io::Result<()> {
        self.queue_submit_with_source_and_privacy(command, source, true)
    }

    fn queue_submit_with_source_and_privacy(
        &self,
        command: &str,
        source: CommandSource,
        suppress_shell_history: bool,
    ) -> io::Result<()> {
        let command = prepare_command(command, source)?;
        self.inner
            .core_tx
            .try_send(CoreCommand::QueueSubmit {
                command,
                suppress_shell_history,
            })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "command queue is busy; retry after pending terminal work is processed",
                ),
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed")
                }
            })
    }

    pub fn queue_empty_prompt(&self, source: CommandSource) -> io::Result<()> {
        self.inner
            .core_tx
            .try_send(CoreCommand::EmptyPrompt { source })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "command queue is busy")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed")
                }
            })
    }

    pub fn write_raw(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.inner
            .writer_tx
            .try_send(bytes)
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "PTY writer queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "PTY writer closed")
                }
            })
    }

    pub fn request_snapshot(&self) {
        let _ = self.inner.core_tx.try_send(CoreCommand::PublishSnapshot);
    }

    pub fn interrupt(&self) -> io::Result<()> {
        let _ = self.inner.core_tx.try_send(CoreCommand::InterruptRequested);
        self.write_raw(vec![0x03])
    }

    pub fn clear_visual_history(&self) -> io::Result<()> {
        self.inner
            .core_tx
            .try_send(CoreCommand::ClearVisualHistory)
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "projection queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed")
                }
            })
    }

    pub fn remove_block(&self, block_id: BlockId) -> io::Result<()> {
        self.inner
            .core_tx
            .try_send(CoreCommand::RemoveBlock(block_id))
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "projection queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed")
                }
            })
    }

    pub fn acknowledge_clipboard_request(&self, request_id: u64) {
        let _ = self
            .inner
            .core_tx
            .try_send(CoreCommand::AcknowledgeClipboard(request_id));
    }

    pub fn terminate(&self) -> io::Result<()> {
        self.inner.killer.lock().kill()
    }
}

#[derive(Clone)]
pub struct ResizeHandle {
    sender: flume::Sender<PtySize>,
    drain: flume::Receiver<PtySize>,
}

impl std::fmt::Debug for ResizeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResizeHandle").finish_non_exhaustive()
    }
}

impl ResizeHandle {
    pub fn resize(&self, dimensions: TerminalDimensions) {
        let size = PtySize {
            rows: dimensions.rows.max(1),
            cols: dimensions.cols.max(1),
            pixel_width: dimensions.pixel_width,
            pixel_height: dimensions.pixel_height,
        };
        match self.sender.try_send(size) {
            Ok(()) | Err(flume::TrySendError::Disconnected(_)) => {}
            Err(flume::TrySendError::Full(latest)) => {
                // Latest-wins coalescing without blocking the GPUI event loop.
                let _ = self.drain.try_recv();
                let _ = self.sender.try_send(latest);
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionManager;

impl SessionManager {
    pub fn spawn(config: &AppConfig) -> Result<SessionIo, SessionSpawnError> {
        let started_at = Instant::now();
        let session_id = SessionId::new();
        let mut profile = ShellProfile::resolve(&config.shell)
            .map_err(SessionSpawnError::ResolveProfile)?
            .into_command();
        profile.bind_runtime(session_id, &config.terminal.term);
        tracing::info!(
            %session_id,
            elapsed_ms = started_at.elapsed().as_millis(),
            "resolved local shell profile"
        );
        Self::spawn_resolved(config, session_id, &profile, started_at)
    }

    pub fn spawn_command(
        config: &AppConfig,
        mut command: SessionCommand,
    ) -> Result<SessionIo, SessionSpawnError> {
        let started_at = Instant::now();
        let session_id = SessionId::new();
        command.bind_runtime(session_id, &config.terminal.term);
        tracing::info!(
            %session_id,
            elapsed_ms = started_at.elapsed().as_millis(),
            pane_kind = ?command.pane_kind,
            "prepared managed terminal profile"
        );
        Self::spawn_resolved(config, session_id, &command, started_at)
    }

    fn spawn_resolved(
        config: &AppConfig,
        session_id: SessionId,
        profile: &SessionCommand,
        started_at: Instant,
    ) -> Result<SessionIo, SessionSpawnError> {
        let pane_id = PaneId::new();
        let dimensions = TerminalDimensions::default();
        let system = native_pty_system();
        let open_pty_started_at = Instant::now();
        let pair = system
            .openpty(PtySize {
                rows: dimensions.rows,
                cols: dimensions.cols,
                pixel_width: dimensions.pixel_width,
                pixel_height: dimensions.pixel_height,
            })
            .map_err(SessionSpawnError::OpenPty)?;
        tracing::info!(
            %session_id,
            elapsed_ms = open_pty_started_at.elapsed().as_millis(),
            total_ms = started_at.elapsed().as_millis(),
            "opened PTY"
        );
        let spawn_started_at = Instant::now();
        let child = pair
            .slave
            .spawn_command(profile.command())
            .map_err(SessionSpawnError::SpawnShell)?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let process_id = child.process_id();
        tracing::info!(
            ?process_id,
            %session_id,
            pane_kind = ?profile.pane_kind,
            spawn_ms = spawn_started_at.elapsed().as_millis(),
            total_ms = started_at.elapsed().as_millis(),
            "spawned terminal session"
        );

        let mut pty_reader = pair
            .master
            .try_clone_reader()
            .map_err(SessionSpawnError::CloneReader)?;
        let mut pty_writer = pair
            .master
            .take_writer()
            .map_err(SessionSpawnError::TakeWriter)?;
        let master: Arc<Mutex<Box<dyn MasterPty + Send>>> = Arc::new(Mutex::new(pair.master));

        let terminal_render_active = Arc::new(AtomicBool::new(false));
        let (terminal_tx, terminal_rx) = flume::bounded(BYTE_QUEUE_CAPACITY);
        let (projection_tx, projection_rx) = flume::bounded(BYTE_QUEUE_CAPACITY);
        let (writer_tx, writer_rx) = flume::bounded::<Vec<u8>>(WRITE_QUEUE_CAPACITY);
        let (core_tx, core_rx) = flume::bounded(CORE_QUEUE_CAPACITY);
        // Projection snapshots carry ordered output deltas while a command is running.
        // They must not use latest-wins coalescing: dropping an intermediate delta would
        // create a permanent hole in the virtual timeline. Publication cadence remains
        // bounded by the projection worker, and transcript payloads are incremental/Arc-backed.
        let (snapshot_tx, snapshot_rx) = flume::unbounded();
        let (event_tx, event_rx) = flume::bounded(EVENT_QUEUE_CAPACITY);
        let (resize_tx, resize_rx) = flume::bounded::<PtySize>(2);
        let resize_drain = resize_rx.clone();

        spawn_reader_worker(
            &session_id,
            &mut pty_reader,
            terminal_tx,
            projection_tx,
            event_tx.clone(),
        );
        spawn_writer_worker(&session_id, &mut pty_writer, writer_rx, event_tx.clone());
        spawn_projection_worker(
            session_id,
            pane_id,
            profile.pane_kind.clone(),
            profile.startup_output.clone(),
            profile.integration_timeout,
            Duration::from_millis(config.blocks.submit_confirmation_timeout_ms),
            config.blocks.max_live_lines,
            config.security.max_osc_payload_bytes,
            config.security.allow_file_links,
            projection_rx,
            core_rx,
            snapshot_tx,
            writer_tx.clone(),
            event_tx.clone(),
        );
        spawn_resize_worker(&session_id, master, resize_rx, event_tx.clone());
        spawn_wait_worker(child, core_tx.clone(), event_tx);

        let control = Arc::new(SessionControl {
            session_id,
            core_tx,
            writer_tx: writer_tx.clone(),
            killer: Mutex::new(killer),
            _bootstrap_guard: profile.bootstrap_guard(),
        });
        let bootstrap_elapsed = started_at.elapsed();
        tracing::info!(
            %session_id,
            elapsed_ms = bootstrap_elapsed.as_millis(),
            "session runtime workers ready"
        );
        Ok(SessionIo {
            session_id,
            pane_id,
            bootstrap_elapsed,
            reader: Box::new(ChannelReader::new_with_activity(
                terminal_rx,
                Arc::clone(&terminal_render_active),
            )),
            terminal_render_active,
            writer: Box::new(ChannelWriter::new(writer_tx)),
            snapshots: snapshot_rx,
            events: event_rx,
            handle: SessionHandle { inner: control },
            resize: ResizeHandle {
                sender: resize_tx,
                drain: resize_drain,
            },
        })
    }
}

#[derive(Debug)]
struct SubmitAcknowledgement {
    block_id: BlockId,
    bracketed_paste: bool,
}

#[derive(Debug)]
enum CoreCommand {
    QueueSubmit {
        command: PreparedCommand,
        suppress_shell_history: bool,
    },
    Submit {
        command: PreparedCommand,
        ack: flume::Sender<SubmitAcknowledgement>,
    },
    EmptyPrompt {
        source: CommandSource,
    },
    InterruptRequested,
    ClearVisualHistory,
    RemoveBlock(BlockId),
    AcknowledgeClipboard(u64),
    ChildExited(Option<i32>),
    PublishSnapshot,
    Shutdown,
}

enum WorkerMessage {
    Bytes(Result<Vec<u8>, flume::RecvError>),
    Command(Result<CoreCommand, flume::RecvError>),
}

fn spawn_reader_worker(
    session_id: &SessionId,
    reader: &mut Box<dyn Read + Send>,
    terminal_tx: flume::Sender<Vec<u8>>,
    projection_tx: flume::Sender<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
) {
    let session_id = *session_id;
    let mut reader = std::mem::replace(reader, Box::new(io::empty()));
    thread::Builder::new()
        .name(format!("nexus-pty-read-{session_id}"))
        .spawn(move || {
            let mut buffer = vec![0_u8; PTY_CHUNK_SIZE];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => {
                        let _ = event_tx.send(SessionEvent::ReaderClosed);
                        break;
                    }
                    Ok(amount) => {
                        let chunk = buffer[..amount].to_vec();
                        if projection_tx.send(chunk.clone()).is_err()
                            || terminal_tx.send(chunk).is_err()
                        {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => {
                        let _ =
                            event_tx.send(SessionEvent::Fatal(format!("PTY read failed: {error}")));
                        break;
                    }
                }
            }
        })
        .expect("spawn PTY reader thread");
}

fn spawn_writer_worker(
    session_id: &SessionId,
    writer: &mut Box<dyn Write + Send>,
    writer_rx: flume::Receiver<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
) {
    let session_id = *session_id;
    let mut writer = std::mem::replace(writer, Box::new(io::sink()));
    thread::Builder::new()
        .name(format!("nexus-pty-write-{session_id}"))
        .spawn(move || {
            while let Ok(bytes) = writer_rx.recv() {
                if let Err(error) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                    let _ =
                        event_tx.send(SessionEvent::Fatal(format!("PTY write failed: {error}")));
                    break;
                }
            }
        })
        .expect("spawn PTY writer thread");
}

fn snapshot_publish_interval() -> Duration {
    SNAPSHOT_FRAME_PERIOD
}

fn next_projection_wake_after<const N: usize>(
    deadlines: [Option<Duration>; N],
) -> Option<Duration> {
    deadlines.into_iter().flatten().min()
}

fn apply_projection_frame(
    frame: SynchronizedOutputFrame,
    engine: &mut ProjectionEngine,
    performance_metrics: &mut ProjectionPerformanceMetrics,
    writer_tx: &flume::Sender<Vec<u8>>,
) -> Option<SynchronizedOutputFlushReason> {
    let (bytes, flush_reason) = match frame {
        SynchronizedOutputFrame::Immediate(bytes) => (bytes, None),
        SynchronizedOutputFrame::Synchronized { bytes, reason } => {
            performance_metrics.record_sync_flush(bytes.len().saturating_sub(16), reason);
            (bytes, Some(reason))
        }
    };
    if bytes.is_empty() {
        return flush_reason;
    }
    let advance_started = Instant::now();
    engine.advance(&bytes);
    performance_metrics.record_advance(bytes.len(), advance_started.elapsed());
    for reply in engine.take_replies() {
        let _ = writer_tx.try_send(reply);
    }
    flush_reason
}

#[allow(clippy::too_many_arguments)]
fn spawn_projection_worker(
    session_id: SessionId,
    pane_id: PaneId,
    pane_kind: nexus_domain::PaneKind,
    startup_output: Vec<u8>,
    integration_timeout: Duration,
    submit_confirmation_timeout: Duration,
    max_live_lines: usize,
    max_osc_payload_bytes: usize,
    allow_file_links: bool,
    bytes_rx: flume::Receiver<Vec<u8>>,
    core_rx: flume::Receiver<CoreCommand>,
    snapshot_tx: flume::Sender<ProjectionSnapshot>,
    writer_tx: flume::Sender<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
) {
    thread::Builder::new()
        .name(format!("nexus-projection-{pane_id}"))
        .spawn(move || {
            let panic_event_tx = event_tx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut engine = ProjectionEngine::new(
                    session_id,
                    pane_id,
                    max_live_lines,
                    max_osc_payload_bytes,
                    allow_file_links,
                );
                engine.set_pane_kind(pane_kind);
                if !startup_output.is_empty() {
                    tracing::info!(
                        %session_id,
                        startup_output_bytes = startup_output.len(),
                        "projecting captured terminal startup output"
                    );
                    engine.advance(&startup_output);
                }
                let mut performance_metrics = ProjectionPerformanceMetrics::default();
                let mut synchronized_output = SynchronizedOutputFramer::new(
                    SynchronizedOutputConfig {
                        timeout: SYNCHRONIZED_OUTPUT_WATCHDOG,
                        max_buffer_bytes: SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES,
                    },
                );
                let started_at = Instant::now();
                let mut integration_timed_out = false;
                let mut snapshot_dirty = false;
                let mut pending_unconfirmed: Option<(BlockId, Instant)> = None;
                publish_engine_snapshot(
                    &snapshot_tx,
                    &mut engine,
                    &mut performance_metrics,
                );
                let mut last_snapshot_publish = Instant::now();

                loop {
                    let integration_deadline = (!integration_timed_out).then(|| {
                        integration_timeout.saturating_sub(started_at.elapsed())
                    });
                    let confirmation_deadline = pending_unconfirmed.map(|(_, submitted_at)| {
                        submit_confirmation_timeout.saturating_sub(submitted_at.elapsed())
                    });
                    let synchronized_deadline = synchronized_output.remaining_timeout();
                    let snapshot_deadline = (snapshot_dirty
                        && !synchronized_output.is_active())
                        .then(|| {
                            snapshot_publish_interval()
                                .saturating_sub(last_snapshot_publish.elapsed())
                        });
                    let wait = next_projection_wake_after([
                        integration_deadline,
                        confirmation_deadline,
                        snapshot_deadline,
                        synchronized_deadline,
                    ]);
                    let selector = flume::Selector::new()
                        .recv(&bytes_rx, WorkerMessage::Bytes)
                        .recv(&core_rx, WorkerMessage::Command);
                    let message = match wait {
                        Some(wait) => selector.wait_timeout(wait).ok(),
                        None => Some(selector.wait()),
                    };

                    match message {
                        Some(WorkerMessage::Bytes(Ok(bytes))) => {
                            performance_metrics.record_pty_read(bytes.len());
                            let was_synchronized = synchronized_output.is_active();
                            let frames = synchronized_output.push(&bytes);
                            let completed_frames = frames
                                .iter()
                                .filter(|frame| {
                                    matches!(frame, SynchronizedOutputFrame::Synchronized { .. })
                                })
                                .count();
                            let mut new_frame_starts = completed_frames;
                            if was_synchronized && new_frame_starts > 0 {
                                // The first completed frame began in an earlier PTY read and was
                                // counted when the framer entered Active.
                                new_frame_starts = new_frame_starts.saturating_sub(1);
                            }
                            if synchronized_output.is_active()
                                && (!was_synchronized || completed_frames > 0)
                            {
                                new_frame_starts = new_frame_starts.saturating_add(1);
                                tracing::trace!(
                                    %session_id,
                                    buffered_bytes = synchronized_output.buffered_bytes(),
                                    "DEC 2026 synchronized output batch started before projection"
                                );
                            }
                            performance_metrics.sync_frames_started = performance_metrics
                                .sync_frames_started
                                .saturating_add(
                                    u64::try_from(new_frame_starts).unwrap_or(u64::MAX),
                                );

                            let mut synchronized_frame_completed = false;
                            for frame in frames {
                                synchronized_frame_completed |= apply_projection_frame(
                                    frame,
                                    &mut engine,
                                    &mut performance_metrics,
                                    &writer_tx,
                                )
                                .is_some();
                                performance_metrics.record_frame_request(snapshot_dirty);
                                snapshot_dirty = true;
                            }
                            performance_metrics.report_if_due(&engine);

                            let critical_dirty = engine.take_critical_dirty();
                            if synchronized_frame_completed && !synchronized_output.is_active() {
                                publish_engine_snapshot(
                                    &snapshot_tx,
                                    &mut engine,
                                    &mut performance_metrics,
                                );
                                last_snapshot_publish = Instant::now();
                                snapshot_dirty = false;
                                tracing::trace!(
                                    %session_id,
                                    "DEC 2026 synchronized output frame projected and published"
                                );
                            } else if critical_dirty && !synchronized_output.is_active() {
                                publish_engine_snapshot(
                                    &snapshot_tx,
                                    &mut engine,
                                    &mut performance_metrics,
                                );
                                last_snapshot_publish = Instant::now();
                                snapshot_dirty = false;
                            }
                        }
                        Some(
                            WorkerMessage::Bytes(Err(_))
                            | WorkerMessage::Command(Ok(CoreCommand::Shutdown) | Err(_)),
                        ) => break,
                        Some(WorkerMessage::Command(Ok(CoreCommand::QueueSubmit {
                            command,
                            suppress_shell_history,
                        }))) => {
                            let block_id = engine.submit_command_with_history_policy(
                                &command,
                                suppress_shell_history,
                            );
                            pending_unconfirmed = Some((block_id, Instant::now()));
                            let bracketed_paste = engine.bracketed_paste_enabled();
                            match writer_tx
                                .try_send(encode_command(
                                    command.text(),
                                    bracketed_paste,
                                    suppress_shell_history,
                                ))
                            {
                                Ok(()) => {}
                                Err(flume::TrySendError::Full(bytes)) => {
                                    // The worker is not the UI thread, so bounded waiting is
                                    // acceptable. A full queue must still fail visibly.
                                    if writer_tx
                                        .send_timeout(bytes, Duration::from_millis(250))
                                        .is_err()
                                    {
                                        engine.fail_submission(
                                            block_id,
                                            "PTY write queue remained full while submitting command",
                                        );
                                        let _ = event_tx.try_send(SessionEvent::Warning(
                                            "Command was not submitted because the PTY write queue remained full"
                                                .to_owned(),
                                        ));
                                    }
                                }
                                Err(flume::TrySendError::Disconnected(_)) => {
                                    engine.fail_submission(
                                        block_id,
                                        "PTY writer closed while submitting command",
                                    );
                                    let _ = event_tx.send(SessionEvent::Fatal(
                                        "PTY writer closed while submitting command".to_owned(),
                                    ));
                                }
                            }
                            tracing::debug!(%block_id, "queued command for PTY");
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::EmptyPrompt { source }))) => {
                            engine.record_empty_prompt(source);
                            pending_unconfirmed = None;
                            if writer_tx.try_send(vec![b'\r']).is_err() {
                                let _ = event_tx.try_send(SessionEvent::Warning(
                                    "Empty prompt could not be written because the PTY queue is busy"
                                        .to_owned(),
                                ));
                            }
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::Submit { command, ack }))) => {
                            let block_id = engine.submit_command(&command);
                            pending_unconfirmed = Some((block_id, Instant::now()));
                            let bracketed_paste = engine.bracketed_paste_enabled();
                            let _ = ack.send(SubmitAcknowledgement {
                                block_id,
                                bracketed_paste,
                            });
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::InterruptRequested))) => {
                            pending_unconfirmed = None;
                            engine.note_interrupt_requested();
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ClearVisualHistory))) => {
                            engine.clear_visual_history();
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::RemoveBlock(block_id)))) => {
                            engine.remove_block(block_id);
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::AcknowledgeClipboard(
                            request_id,
                        )))) => {
                            engine.acknowledge_clipboard_request(request_id);
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ChildExited(code)))) => {
                            pending_unconfirmed = None;
                            for frame in synchronized_output.finish() {
                                apply_projection_frame(
                                    frame,
                                    &mut engine,
                                    &mut performance_metrics,
                                    &writer_tx,
                                );
                            }
                            engine.child_exited(code);
                            publish_engine_snapshot(
                                &snapshot_tx,
                                &mut engine,
                                &mut performance_metrics,
                            );
                            snapshot_dirty = false;
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::PublishSnapshot))) => {
                            if synchronized_output.is_active() {
                                // DEC 2026 owns presentation atomicity. A routine snapshot
                                // request must not expose a half-frame while the producer is
                                // still inside its synchronized batch; the bounded watchdog
                                // remains the bounded escape hatch.
                                snapshot_dirty = true;
                            } else {
                                publish_engine_snapshot(
                                    &snapshot_tx,
                                    &mut engine,
                                    &mut performance_metrics,
                                );
                                last_snapshot_publish = Instant::now();
                                snapshot_dirty = false;
                            }
                        }
                        None => {}
                    }

                    if !integration_timed_out && started_at.elapsed() >= integration_timeout {
                        integration_timed_out = true;
                        let fell_back = engine.integration_timeout();
                        if fell_back {
                            tracing::info!(
                                %session_id,
                                timeout_ms = integration_timeout.as_millis(),
                                elapsed_ms = started_at.elapsed().as_millis(),
                                "shell integration handshake timed out; switched to classic fallback"
                            );
                        } else {
                            tracing::debug!(
                                %session_id,
                                elapsed_ms = started_at.elapsed().as_millis(),
                                "shell integration warm-up deadline elapsed after the session was already ready"
                            );
                        }
                        snapshot_dirty |= fell_back;
                    }
                    if let Some((block_id, submitted_at)) = pending_unconfirmed
                        && submitted_at.elapsed() >= submit_confirmation_timeout
                    {
                        let changed = engine.mark_running_unconfirmed(block_id);
                        pending_unconfirmed = None;
                        snapshot_dirty |= changed;
                    }
                    if let Some(frame) = synchronized_output.flush_timeout() {
                        let reason = apply_projection_frame(
                            frame,
                            &mut engine,
                            &mut performance_metrics,
                            &writer_tx,
                        );
                        publish_engine_snapshot(
                            &snapshot_tx,
                            &mut engine,
                            &mut performance_metrics,
                        );
                        last_snapshot_publish = Instant::now();
                        snapshot_dirty = false;
                        tracing::warn!(
                            %session_id,
                            reason = ?reason,
                            watchdog_ms = SYNCHRONIZED_OUTPUT_WATCHDOG.as_millis(),
                            "DEC 2026 synchronized output watchdog flushed buffered model work"
                        );
                    }
                    if snapshot_dirty
                        && !synchronized_output.is_active()
                        && last_snapshot_publish.elapsed()
                            >= snapshot_publish_interval()
                    {
                        performance_metrics.record_frame_emit();
                        publish_engine_snapshot(
                            &snapshot_tx,
                            &mut engine,
                            &mut performance_metrics,
                        );
                        last_snapshot_publish = Instant::now();
                        snapshot_dirty = false;
                    }
                }

                for frame in synchronized_output.finish() {
                    apply_projection_frame(
                        frame,
                        &mut engine,
                        &mut performance_metrics,
                        &writer_tx,
                    );
                    snapshot_dirty = true;
                }
                if snapshot_dirty {
                    publish_engine_snapshot(
                        &snapshot_tx,
                        &mut engine,
                        &mut performance_metrics,
                    );
                }

                let _ = event_tx.try_send(SessionEvent::Warning(
                    "semantic projection worker stopped".to_owned(),
                ));
            }));

            if result.is_err() {
                let _ = panic_event_tx.send(SessionEvent::PaneCrashed(
                    "semantic projection worker panicked; the pane was isolated".to_owned(),
                ));
            }
        })
        .expect("spawn projection thread");
}

fn spawn_resize_worker(
    session_id: &SessionId,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    resize_rx: flume::Receiver<PtySize>,
    event_tx: flume::Sender<SessionEvent>,
) {
    let session_id = *session_id;
    thread::Builder::new()
        .name(format!("nexus-pty-resize-{session_id}"))
        .spawn(move || {
            while let Ok(mut size) = resize_rx.recv() {
                while let Ok(newer) = resize_rx.try_recv() {
                    size = newer;
                }
                if let Err(error) = master.lock().resize(size) {
                    let _ = event_tx
                        .try_send(SessionEvent::Warning(format!("PTY resize failed: {error}")));
                }
            }
        })
        .expect("spawn PTY resize thread");
}

fn spawn_wait_worker(
    mut child: Box<dyn portable_pty::Child + Send>,
    core_tx: flume::Sender<CoreCommand>,
    event_tx: flume::Sender<SessionEvent>,
) {
    thread::Builder::new()
        .name("nexus-child-wait".to_owned())
        .spawn(move || match child.wait() {
            Ok(status) => {
                let code = Some(status.exit_code().cast_signed());
                let _ = core_tx.send(CoreCommand::ChildExited(code));
                let _ = event_tx.send(SessionEvent::ChildExited(code));
            }
            Err(error) => {
                let _ = event_tx.send(SessionEvent::Fatal(format!(
                    "waiting for shell failed: {error}"
                )));
            }
        })
        .expect("spawn child wait thread");
}

fn publish_engine_snapshot(
    sender: &flume::Sender<ProjectionSnapshot>,
    engine: &mut ProjectionEngine,
    performance_metrics: &mut ProjectionPerformanceMetrics,
) {
    let snapshot_started = Instant::now();
    let snapshot = engine.snapshot();
    performance_metrics.record_snapshot(snapshot_started.elapsed());
    publish_snapshot(sender, snapshot);
    performance_metrics.report_if_due(engine);
}

fn publish_snapshot(sender: &flume::Sender<ProjectionSnapshot>, snapshot: ProjectionSnapshot) {
    // The channel is unbounded and publication is cadence-limited. Preserve ordering so
    // incremental running-output slices can be merged losslessly by the GPUI timeline.
    let _ = sender.send(snapshot);
}

fn prepare_command(command: &str, source: CommandSource) -> io::Result<PreparedCommand> {
    PreparedCommand::prepare(command, source).map_err(command_rejection_to_io)
}

fn command_rejection_to_io(error: CommandRejection) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

fn encode_command(command: &str, bracketed_paste: bool, suppress_shell_history: bool) -> Vec<u8> {
    let private_prefix = suppress_shell_history && !command.starts_with(' ');
    let mut bytes = Vec::with_capacity(command.len() + 17);
    if command.contains('\n') && bracketed_paste {
        bytes.extend_from_slice(b"\x1b[200~");
        if private_prefix {
            bytes.push(b' ');
        }
        bytes.extend_from_slice(command.as_bytes());
        bytes.extend_from_slice(b"\x1b[201~");
    } else {
        if private_prefix {
            bytes.push(b' ');
        }
        bytes.extend_from_slice(command.as_bytes());
    }
    bytes.push(b'\r');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_worker_blocks_without_deadline() {
        assert_eq!(next_projection_wake_after([None, None, None]), None);
    }

    #[test]
    fn projection_worker_uses_earliest_deadline() {
        assert_eq!(
            next_projection_wake_after([
                Some(Duration::from_secs(5)),
                Some(Duration::from_millis(250)),
                Some(Duration::from_millis(32)),
            ]),
            Some(Duration::from_millis(32))
        );
    }

    #[test]
    fn snapshot_publication_preserves_interactive_latency_budget() {
        assert_eq!(SNAPSHOT_FRAME_PERIOD, Duration::from_micros(16_667));
        assert!(SNAPSHOT_FRAME_PERIOD <= Duration::from_millis(17));
        assert_eq!(SYNCHRONIZED_OUTPUT_WATCHDOG, Duration::from_millis(150));
        assert_eq!(SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES, 2 * 1024 * 1024);
    }

    #[test]
    fn snapshot_publish_interval_is_stable_across_transcript_sizes() {
        assert_eq!(snapshot_publish_interval(), SNAPSHOT_FRAME_PERIOD);
    }

    #[test]
    fn enter_is_carriage_return() {
        assert_eq!(encode_command("pwd", false, false), b"pwd\r");
    }

    #[test]
    fn private_submission_prefixes_transport_without_mutating_command_text() {
        assert_eq!(
            encode_command("echo secret", false, true),
            b" echo secret\r"
        );
        assert_eq!(
            encode_command(" echo secret", false, true),
            b" echo secret\r"
        );
        assert_eq!(
            encode_command("printf 'one\ntwo'", true, true),
            b"\x1b[200~ printf 'one\ntwo'\x1b[201~\r"
        );
    }

    #[test]
    fn submission_transport_preserves_utf8_bytes() {
        let command = "uv run summaries /Users/user/Desktop/Валом/subtitles/ --label=тест-😀";
        let mut expected = command.as_bytes().to_vec();
        expected.push(b'\r');
        assert_eq!(encode_command(command, false, false), expected);

        let mut bracketed = b"\x1b[200~".to_vec();
        bracketed.extend_from_slice(format!("{command}\necho готово").as_bytes());
        bracketed.extend_from_slice(b"\x1b[201~\r");
        assert_eq!(
            encode_command(&format!("{command}\necho готово"), true, false),
            bracketed
        );
    }

    #[test]
    fn normalizes_crlf_before_submission() {
        assert_eq!(
            prepare_command("echo one\r\necho two\r", CommandSource::Paste,)
                .unwrap()
                .text(),
            "echo one\necho two"
        );
    }

    #[test]
    fn multiline_uses_bracketed_paste_when_enabled() {
        assert_eq!(
            encode_command("echo one\necho two", true, false),
            b"\x1b[200~echo one\necho two\x1b[201~\r"
        );
    }
}
