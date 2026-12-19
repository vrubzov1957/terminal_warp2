use crate::{
    GridBudget, SessionCommand, ShellProfile, TerminalSurfaceHandle, TerminalWakeup,
    TerminalWakeupReason,
};
use nexus_domain::{
    AgentStatus, AppConfig, BlockId, CommandRejection, CommandSource, PaneId, PreparedCommand,
    ProjectionSnapshot, SessionId, ShellFamily, ShellRuntime, TerminalDimensions,
};
use nexus_terminal::{
    ProjectionEngine, SynchronizedOutputConfig, SynchronizedOutputFlushReason,
    SynchronizedOutputFrame, SynchronizedOutputFramer,
};
use parking_lot::Mutex;
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Write},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use thiserror::Error;

// Match Warp's 256 KiB PTY read buffer so one immediately available Rich redraw is less likely
// to be split by the reader->model thread boundary. This is transport batching only; presentation
// correctness still comes from the authoritative model + coalesced wakeup, never from a quiet timer.
const PTY_CHUNK_SIZE: usize = 256 * 1024;
const TERMINAL_BURST_MAX_BYTES: usize = 256 * 1024;
const TERMINAL_BURST_MAX_CHUNKS: usize = 32;
const BYTE_QUEUE_CAPACITY: usize = 128;
const WRITE_QUEUE_CAPACITY: usize = 256;
const CORE_QUEUE_CAPACITY: usize = 64;
const EVENT_QUEUE_CAPACITY: usize = 32;
// Lifecycle requests are rare, must never be lost and must never wait behind user input, so they get
// their own small lane instead of sharing the core queue (handbook §8.4).
const LIFECYCLE_QUEUE_CAPACITY: usize = 4;
/// One producer wakeup slot is intentional. A wakeup means “paint the newest model revision”,
/// never “replay this historical frame”. This mirrors the architecture used by mature terminals.
const TERMINAL_WAKEUP_QUEUE_CAPACITY: usize = 1;
const TERMINAL_FRAME_PERIOD: Duration = Duration::from_micros(16_667);
const SYNCHRONIZED_OUTPUT_WATCHDOG: Duration = Duration::from_millis(150);
const SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES: usize = 2 * 1024 * 1024;
/// Private input sequence bound by Nexus zsh/bash integration to clear the real line editor.
const NATIVE_LINE_CLEAR_SEQUENCE: &[u8] = b"\x1b[99;78~";
/// How often the per-session watchdog samples the pipeline queues. One second is frequent enough
/// to catch a stall before a user gives up on a tab and cheap enough to leave running always.
const CHANNEL_WATCHDOG_PERIOD: Duration = Duration::from_secs(1);
/// A queue is considered saturated at this share of its capacity.
const CHANNEL_WATCHDOG_SATURATION_PERCENT: u32 = 90;
/// Consecutive saturated samples (i.e. seconds) before the stall is reported once.
const CHANNEL_WATCHDOG_SATURATED_SAMPLES: u32 = 5;

/// Live depth of one bounded queue in a session's terminal pipeline.
///
/// Every hop between the PTY reader and the UI uses a *bounded* channel with a blocking `send()`,
/// so a consumer that stops draining backpressures the whole chain until the PTY reader blocks and
/// the child process freezes with it. These gauges are how a frozen tab is attributed to a specific
/// hop without attaching a debugger to the machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionChannelGauge {
    pub name: &'static str,
    pub len: usize,
    pub capacity: usize,
}

impl SessionChannelGauge {
    /// Share of the queue currently occupied, in whole percent. `0` for an unbounded queue.
    #[must_use]
    pub fn saturation_percent(self) -> u32 {
        if self.capacity == 0 {
            return 0;
        }
        let percent = self.len.saturating_mul(100) / self.capacity;
        u32::try_from(percent.min(100)).unwrap_or(100)
    }
}

/// Weak handles to every bounded queue in one session's pipeline.
///
/// The handles are deliberately *weak*: a strong `Sender` held here would keep the matching
/// receiver alive after the owning worker should have exited on disconnect, leaking one worker
/// thread per closed tab. Sampling upgrades each handle only for the duration of the read.
#[derive(Clone, Debug)]
struct SessionChannelGauges {
    pty_to_model: flume::WeakSender<Vec<u8>>,
    model_to_projection: flume::WeakSender<Vec<u8>>,
    projection_to_ui: flume::WeakSender<ProjectionSnapshot>,
    ui_to_pty: flume::WeakSender<Vec<u8>>,
    ui_to_projection: flume::WeakSender<CoreCommand>,
    session_events: flume::WeakSender<SessionEvent>,
    frame_requests: flume::WeakSender<TerminalWakeup>,
    terminal_wakeups: flume::WeakSender<TerminalWakeup>,
}

impl SessionChannelGauges {
    #[must_use]
    fn sample(&self) -> Vec<SessionChannelGauge> {
        [
            gauge("pty-reader->terminal-model", &self.pty_to_model),
            gauge("terminal-model->projection", &self.model_to_projection),
            gauge("projection->ui-snapshots", &self.projection_to_ui),
            gauge("ui->pty-writer", &self.ui_to_pty),
            gauge("ui->projection-commands", &self.ui_to_projection),
            gauge("session-events", &self.session_events),
            gauge("terminal-frame-requests", &self.frame_requests),
            gauge("terminal-wakeups", &self.terminal_wakeups),
        ]
        .into_iter()
        .collect()
    }
}

fn gauge<T>(name: &'static str, sender: &flume::WeakSender<T>) -> SessionChannelGauge {
    sender.upgrade().map_or(
        SessionChannelGauge {
            name,
            len: 0,
            capacity: 0,
        },
        |sender| SessionChannelGauge {
            name,
            len: sender.len(),
            capacity: sender.capacity().unwrap_or(0),
        },
    )
}

/// Reports the first hop of the pipeline that stays saturated long enough to mean "this consumer
/// is not draining" rather than "this consumer is momentarily busy".
///
/// A saturated queue is the observable precursor of the frozen-tab reports: once `send()` blocks,
/// the PTY reader stops draining the kernel pipe and the child process blocks on its own stdout.
/// The watchdog only observes and logs; it never drops terminal bytes, because losing them would
/// corrupt the authoritative grid.
fn spawn_channel_watchdog(
    session_id: SessionId,
    gauges: SessionChannelGauges,
    shutdown: flume::Receiver<()>,
) {
    let spawn = thread::Builder::new()
        .name(format!("nexus-channel-watchdog-{session_id}"))
        .spawn(move || {
            let mut streak = HashMap::<&'static str, u32>::new();
            let mut reported = HashSet::<&'static str>::new();
            loop {
                match shutdown.recv_timeout(CHANNEL_WATCHDOG_PERIOD) {
                    Ok(()) | Err(flume::RecvTimeoutError::Disconnected) => break,
                    Err(flume::RecvTimeoutError::Timeout) => {}
                }
                for gauge in gauges.sample() {
                    if gauge.capacity == 0
                        || gauge.saturation_percent() < CHANNEL_WATCHDOG_SATURATION_PERCENT
                    {
                        streak.remove(gauge.name);
                        reported.remove(gauge.name);
                        continue;
                    }
                    let seconds = streak.entry(gauge.name).or_insert(0);
                    *seconds = seconds.saturating_add(1);
                    if *seconds >= CHANNEL_WATCHDOG_SATURATED_SAMPLES && reported.insert(gauge.name) {
                        tracing::warn!(
                            target: "nexus::session::backpressure",
                            %session_id,
                            channel = gauge.name,
                            depth = gauge.len,
                            capacity = gauge.capacity,
                            saturated_seconds = *seconds,
                            "session channel stayed saturated; its consumer is not draining, so the PTY reader and the child process will block"
                        );
                    }
                }
            }
        });
    if let Err(error) = spawn {
        tracing::warn!(
            target: "nexus::session::backpressure",
            %session_id,
            %error,
            "session channel watchdog is unavailable; backpressure will not be attributed to a hop"
        );
    }
}

#[derive(Debug)]
struct TerminalPerformanceMetrics {
    interval_started: Instant,
    pty_reads: u64,
    pty_bytes: u64,
    terminal_batches: u64,
    terminal_coalesced_reads: u64,
    terminal_parse_calls: u64,
    terminal_parse_bytes: u64,
    semantic_forward_calls: u64,
    semantic_forward_bytes: u64,
    sync_frames_started: u64,
    sync_frames_released: u64,
    sync_timeout_flushes: u64,
    sync_capacity_flushes: u64,
    wakeup_requests: u64,
    wakeup_coalesced: u64,
}

impl Default for TerminalPerformanceMetrics {
    fn default() -> Self {
        Self {
            interval_started: Instant::now(),
            pty_reads: 0,
            pty_bytes: 0,
            terminal_batches: 0,
            terminal_coalesced_reads: 0,
            terminal_parse_calls: 0,
            terminal_parse_bytes: 0,
            semantic_forward_calls: 0,
            semantic_forward_bytes: 0,
            sync_frames_started: 0,
            sync_frames_released: 0,
            sync_timeout_flushes: 0,
            sync_capacity_flushes: 0,
            wakeup_requests: 0,
            wakeup_coalesced: 0,
        }
    }
}

impl TerminalPerformanceMetrics {
    fn record_read(&mut self, bytes: usize) {
        self.pty_reads = self.pty_reads.saturating_add(1);
        self.pty_bytes = self
            .pty_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
    }

    fn record_batch(&mut self, reads: usize) {
        self.terminal_batches = self.terminal_batches.saturating_add(1);
        self.terminal_coalesced_reads = self
            .terminal_coalesced_reads
            .saturating_add(u64::try_from(reads.saturating_sub(1)).unwrap_or(u64::MAX));
    }

    fn record_frame(&mut self, bytes: usize, reason: Option<SynchronizedOutputFlushReason>) {
        self.terminal_parse_calls = self.terminal_parse_calls.saturating_add(1);
        self.terminal_parse_bytes = self
            .terminal_parse_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        self.semantic_forward_calls = self.semantic_forward_calls.saturating_add(1);
        self.semantic_forward_bytes = self
            .semantic_forward_bytes
            .saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        if let Some(reason) = reason {
            self.sync_frames_released = self.sync_frames_released.saturating_add(1);
            match reason {
                SynchronizedOutputFlushReason::Timeout => {
                    self.sync_timeout_flushes = self.sync_timeout_flushes.saturating_add(1);
                }
                SynchronizedOutputFlushReason::Capacity => {
                    self.sync_capacity_flushes = self.sync_capacity_flushes.saturating_add(1);
                }
                SynchronizedOutputFlushReason::Closed | SynchronizedOutputFlushReason::Shutdown => {
                }
            }
        }
    }

    fn report_if_due(&mut self, session_id: SessionId, revision: u64) {
        let interval = self.interval_started.elapsed();
        if interval < Duration::from_secs(5) {
            return;
        }
        tracing::debug!(
            %session_id,
            interval_ms = interval.as_millis(),
            terminal_revision = revision,
            pty_reads = self.pty_reads,
            pty_bytes = self.pty_bytes,
            terminal_batches = self.terminal_batches,
            terminal_coalesced_reads = self.terminal_coalesced_reads,
            terminal_parse_calls = self.terminal_parse_calls,
            terminal_parse_bytes = self.terminal_parse_bytes,
            semantic_forward_calls = self.semantic_forward_calls,
            semantic_forward_bytes = self.semantic_forward_bytes,
            sync_frames_started = self.sync_frames_started,
            sync_frames_released = self.sync_frames_released,
            sync_timeout_flushes = self.sync_timeout_flushes,
            sync_capacity_flushes = self.sync_capacity_flushes,
            wakeup_requests = self.wakeup_requests,
            wakeup_coalesced = self.wakeup_coalesced,
            active_live_transcript_materializations = 0u64,
            running_output_projection_deltas = 0u64,
            hidden_terminal_mirror_bytes = 0u64,
            "authoritative terminal performance sample"
        );
        *self = Self::default();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// The process containment Job Object could not be created or applied. Nexus never launches a
    /// managed Windows shell without containment, so this is a hard failure.
    #[error("process containment is unavailable: {0}")]
    ProcessContainmentUnavailable(#[source] io::Error),
    /// A session worker thread could not be started after the shell was spawned.
    #[error("failed to start session worker '{worker}': {source}")]
    StartWorker {
        worker: &'static str,
        #[source]
        source: io::Error,
    },
}

impl SessionSpawnError {
    /// Stable launch stage (handbook §12.1). Wording may change; this name does not.
    #[must_use]
    pub const fn stage(&self) -> &'static str {
        match self {
            Self::ResolveProfile(_) => "ResolveShell",
            Self::OpenPty(_) => "OpenPty",
            Self::SpawnShell(_) => "SpawnShell",
            Self::CloneReader(_) => "CloneReader",
            Self::TakeWriter(_) => "TakeWriter",
            Self::ProcessContainmentUnavailable(_) => "ProcessContainmentUnavailable",
            Self::StartWorker { .. } => "StartWorker",
        }
    }

    /// Stable, wording-independent error code (handbook §12.1).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ResolveProfile(_) => "NEXUS-WIN-RESOLVE-SHELL",
            Self::OpenPty(_) => "NEXUS-WIN-OPEN-PTY",
            Self::SpawnShell(_) => "NEXUS-WIN-SPAWN-SHELL",
            Self::CloneReader(_) => "NEXUS-WIN-CLONE-READER",
            Self::TakeWriter(_) => "NEXUS-WIN-TAKE-WRITER",
            Self::ProcessContainmentUnavailable(_) => "NEXUS-WIN-JOB-ASSIGNMENT",
            Self::StartWorker { .. } => "NEXUS-WIN-WORKER-START",
        }
    }
}

pub struct SessionIo {
    pub session_id: SessionId,
    pub pane_id: PaneId,
    pub bootstrap_elapsed: Duration,
    /// Shell identity resolved once at launch; the UI reads this instead of guessing a family.
    pub shell_family: ShellFamily,
    /// Coarse runtime behind [`SessionIo::shell_family`].
    pub shell_runtime: ShellRuntime,
    /// Where this pane runs: an in-process surface or a cached daemon frame.
    pub terminal: crate::PaneSurface,
    /// Which backend owns the process and the authoritative VT model.
    pub backend: crate::SessionBackendKind,
    /// Latest-wins, bounded presentation wakeups. The UI reads the newest terminal revision.
    pub terminal_wakeups: flume::Receiver<TerminalWakeup>,
    /// Ordered semantic/lifecycle snapshots. Ordinary running cells never travel through here.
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

impl std::fmt::Debug for SessionControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionControl")
            .field("session_id", &self.session_id)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub enum SessionHandle {
    Local(Arc<SessionControl>),
    Remote(Arc<dyn crate::RemoteSessionOps>),
}

impl std::fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(inner) => f
                .debug_struct("SessionHandle")
                .field("session_id", &inner.session_id)
                .finish_non_exhaustive(),
            Self::Remote(_) => f
                .debug_struct("SessionHandle")
                .field("remote", &true)
                .finish_non_exhaustive(),
        }
    }
}

pub struct SessionControl {
    session_id: SessionId,
    core_tx: flume::Sender<CoreCommand>,
    writer_tx: flume::Sender<Vec<u8>>,
    /// Shared with the lifecycle supervisor so a force-stop can be performed off the caller's thread.
    ///
    /// Only the Unix drop path reads it from here: on Windows the Job Object owns tree termination and
    /// the lifecycle supervisor holds its own reference, so the field would never be read.
    #[cfg(not(windows))]
    killer: Arc<Mutex<Box<dyn ChildKiller + Send + Sync>>>,
    /// Requests on the dedicated lifecycle lane; see [`spawn_lifecycle_supervisor`].
    lifecycle_tx: flume::Sender<LifecycleRequest>,
    /// OS pid of the spawned shell when the PTY backend reports it. The child was started
    /// with setsid, so its pid doubles as its process-group id; signalling the group reaps
    /// grandchildren (dev servers and the like) that the single-pid killer would orphan. On
    /// Windows the Job Object owns tree termination, so the pid is recorded only for logs.
    #[cfg_attr(windows, allow(dead_code))]
    child_pid: Option<u32>,
    /// Owning handle of the Job Object that contains this session's process tree. Keeping the
    /// `Arc` alive keeps the raw handle valid for the child killer and makes `KILL_ON_JOB_CLOSE`
    /// reap the whole tree when the last handle (this one) is dropped.
    #[cfg(windows)]
    _managed_job: Option<Arc<nexus_process::ManagedJob>>,
    /// Weak handles used to report live pipeline backpressure without keeping any queue alive.
    gauges: SessionChannelGauges,
    /// Dropping this sender disconnects the saturation watchdog's receiver, which is how the
    /// watchdog learns that the session is gone and its thread should end.
    _watchdog_guard: flume::Sender<()>,
    _bootstrap_guard: Option<Arc<TempDir>>,
}

impl Drop for SessionControl {
    fn drop(&mut self) {
        // Cancellation only. Closing the pipeline (dropping `SessionIo`) disconnects the workers,
        // which closes the PTY master. On Windows the managed Job Object's `KILL_ON_JOB_CLOSE`
        // reaps the shell and every descendant when this control's last handle is dropped. Drop
        // must never block on a native teardown or an OS process enumeration.
        let _ = self.core_tx.try_send(CoreCommand::Shutdown);
        #[cfg(not(windows))]
        {
            if let Some(pid) = self.child_pid {
                // Best effort by design: `false` just means the group already exited. The shell
                // was started with setsid (pid == pgid), so this reaches grandchildren that the
                // single-pid killer below would orphan.
                let _ = nexus_process::hangup_process_group(pid);
            }
            let _ = self.killer.lock().kill();
            // A child that ignores SIGHUP (or a wedged PTY) would otherwise keep its nine
            // worker threads and the whole grid alive forever: "the tab is closed but the process
            // is still there". Give the graceful path five seconds, then kill the process group.
            // The watchdog is detached because `Drop` must return immediately.
            if let Some(pid) = self.child_pid {
                let _ = thread::Builder::new()
                    .name(format!("nexus-session-reap-{pid}"))
                    .spawn(move || {
                        let deadline = Instant::now() + Duration::from_secs(5);
                        while Instant::now() < deadline {
                            if !nexus_process::signal_process_group(pid, 0) {
                                return;
                            }
                            thread::sleep(Duration::from_millis(250));
                        }
                        if nexus_process::signal_process_group(pid, 9) {
                            tracing::warn!(
                                %pid,
                                "session process group ignored shutdown for 5s; sent SIGKILL"
                            );
                        }
                    });
            }
        }
    }
}

impl SessionHandle {
    #[must_use]
    pub fn remote(ops: Arc<dyn crate::RemoteSessionOps>) -> Self {
        Self::Remote(ops)
    }

    fn local(&self) -> &Arc<SessionControl> {
        match self {
            Self::Local(inner) => inner,
            Self::Remote(_) => unreachable!("local session control requested from a remote handle"),
        }
    }

    #[must_use]
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }

    /// Leave the session running and drop this client's interest in it.
    ///
    /// Local sessions have no owner to detach from, so "detach" means "close": the PTY and its
    /// process group must not outlive a session that only exists inside this process. Remote
    /// sessions send `DetachPane` to the daemon, which keeps the PTY alive.
    pub fn detach(&self) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.detach();
        }
        self.terminate()
    }

    pub fn submit(&self, command: &str) -> io::Result<BlockId> {
        if let Self::Remote(remote) = self {
            return remote.submit(command, CommandSource::Typed, false);
        }
        let command = prepare_command(command, CommandSource::Typed)?;
        let (ack_tx, ack_rx) = flume::bounded(1);
        self.local()
            .core_tx
            .send(CoreCommand::Submit {
                command: command.clone(),
                ack: ack_tx,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed"))?;
        let acknowledgement = ack_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "projection submit timed out"))?;
        let bytes = encode_command(
            command.text(),
            acknowledgement.bracketed_paste,
            false,
            acknowledgement.clear_native_line,
        );
        self.local()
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
        if let Self::Remote(remote) = self {
            return remote.queue_submit(command, source, suppress_shell_history);
        }
        let command = prepare_command(command, source)?;
        self.local()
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
        if let Self::Remote(remote) = self {
            return remote.queue_empty_prompt(source);
        }
        self.local()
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
        if let Self::Remote(remote) = self {
            return remote.write_raw(bytes);
        }
        self.local()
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
        if let Self::Remote(remote) = self {
            remote.request_snapshot();
            return;
        }
        let _ = self.local().core_tx.try_send(CoreCommand::PublishSnapshot);
    }

    /// Apply an out-of-band agent status report (`None` clears the record).
    pub fn report_agent_status(&self, status: Option<AgentStatus>) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.report_agent_status(status);
        }
        self.local()
            .core_tx
            .try_send(CoreCommand::ReportAgent(status))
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

    pub fn interrupt(&self) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.interrupt();
        }
        let _ = self
            .local()
            .core_tx
            .try_send(CoreCommand::InterruptRequested);
        self.write_raw(vec![0x03])
    }

    /// Interrupt a native console program rather than a VT-input reader.
    ///
    /// Fullscreen TUIs read raw VT input, so one ETX byte is the correct and complete signal and
    /// [`Self::interrupt`] keeps that behaviour. Native Windows console programs (`ping -t`) read
    /// `INPUT_RECORD`s: a `0x03` byte on the `ConPTY` input pipe is not turned into a console control
    /// event, so Ctrl+C never reaches them. Attach to the child console and raise a real
    /// `CTRL_C_EVENT`; if Windows refuses, fall back to the byte so nothing regresses.
    pub fn interrupt_native(&self) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.interrupt();
        }
        let _ = self
            .local()
            .core_tx
            .try_send(CoreCommand::InterruptRequested);
        #[cfg(windows)]
        if let Some(pid) = self.local().child_pid {
            if nexus_process::send_ctrl_c_to_console(pid) {
                tracing::debug!(
                    target: "nexus_session::session",
                    pid,
                    "raised a native console Ctrl+C for the child"
                );
                return Ok(());
            }
            tracing::debug!(
                target: "nexus_session::session",
                pid,
                "native console Ctrl+C was refused; falling back to the ETX byte"
            );
        }
        self.write_raw(vec![0x03])
    }

    pub fn clear_visual_history(&self) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.clear_visual_history();
        }
        self.local()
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
        if let Self::Remote(remote) = self {
            return remote.remove_block(block_id);
        }
        self.local()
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
        if let Self::Remote(remote) = self {
            remote.acknowledge_clipboard_request(request_id);
            return;
        }
        let _ = self
            .local()
            .core_tx
            .try_send(CoreCommand::AcknowledgeClipboard(request_id));
    }

    /// Request a force-stop of the session's process tree.
    ///
    /// The request is queued on the session's dedicated lifecycle lane; the native termination runs
    /// on the lifecycle supervisor, never on the calling thread (a GPUI caller must not block here).
    /// Success means the request was accepted, not that the processes have exited — the child-wait
    /// worker confirms the exit and the session publishes its final lifecycle state.
    pub fn terminate(&self) -> io::Result<()> {
        if let Self::Remote(remote) = self {
            return remote.terminate();
        }
        self.local()
            .lifecycle_tx
            .try_send(LifecycleRequest::ForceStop)
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "session lifecycle lane is busy")
                }
                flume::TrySendError::Disconnected(_) => io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "session lifecycle lane is closed",
                ),
            })
    }

    /// Current depth of every bounded queue in this session's pipeline.
    ///
    /// A queue that is full while the tab looks frozen identifies the hop whose consumer stopped
    /// draining, which is the difference between "the shell is busy" and "the pipeline is wedged".
    #[must_use]
    pub fn channel_gauges(&self) -> Vec<SessionChannelGauge> {
        if let Self::Remote(remote) = self {
            return remote.channel_gauges();
        }
        self.local().gauges.sample()
    }
}

#[derive(Clone)]
pub enum ResizeHandle {
    Local(LocalResizeHandle),
    Remote(Arc<dyn crate::RemoteResizeOps>),
}

#[derive(Clone)]
pub struct LocalResizeHandle {
    sender: flume::Sender<PtySize>,
    drain: flume::Receiver<PtySize>,
}

impl std::fmt::Debug for ResizeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(_) => f
                .debug_struct("ResizeHandle::Local")
                .finish_non_exhaustive(),
            Self::Remote(_) => f
                .debug_struct("ResizeHandle::Remote")
                .finish_non_exhaustive(),
        }
    }
}

impl std::fmt::Debug for LocalResizeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalResizeHandle").finish_non_exhaustive()
    }
}

impl ResizeHandle {
    #[must_use]
    pub fn local(handle: LocalResizeHandle) -> Self {
        Self::Local(handle)
    }

    #[must_use]
    pub fn remote(ops: Arc<dyn crate::RemoteResizeOps>) -> Self {
        Self::Remote(ops)
    }

    pub fn resize(&self, dimensions: TerminalDimensions) {
        match self {
            Self::Local(local) => local.resize(dimensions),
            Self::Remote(remote) => remote.resize(dimensions),
        }
    }
}

impl LocalResizeHandle {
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
        Self::spawn_with_environment(config, std::iter::empty())
    }

    /// Spawn a local shell with daemon-provided environment entries such as `NEXUS_PANE_KEY`.
    pub fn spawn_with_environment(
        config: &AppConfig,
        environment: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    ) -> Result<SessionIo, SessionSpawnError> {
        let started_at = Instant::now();
        let session_id = SessionId::new();
        let mut profile = ShellProfile::resolve(&config.shell)
            .map_err(SessionSpawnError::ResolveProfile)?
            .into_command();
        profile.environment.extend(environment);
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
        command: SessionCommand,
    ) -> Result<SessionIo, SessionSpawnError> {
        Self::spawn_command_with_environment(config, command, std::iter::empty())
    }

    pub fn spawn_command_with_environment(
        config: &AppConfig,
        mut command: SessionCommand,
        environment: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    ) -> Result<SessionIo, SessionSpawnError> {
        let started_at = Instant::now();
        let session_id = SessionId::new();
        command.environment.extend(environment);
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
        // Windows: create the managed Job Object *before* the shell can execute, then attach it
        // atomically at CreateProcessW time (`PROC_THREAD_ATTRIBUTE_JOB_LIST`) so the shell and
        // every descendant it creates are contained from the first instruction. There is no
        // uncontained fallback: a failure to create the job fails the launch.
        #[cfg(windows)]
        let managed_job = nexus_process::ManagedJob::new_kill_on_close()
            .map_err(SessionSpawnError::ProcessContainmentUnavailable)?;
        let command = profile.command();
        #[cfg(windows)]
        let command = {
            let mut command = command;
            command.set_managed_job_handle(managed_job.as_raw_handle() as isize);
            command
        };
        let spawn_started_at = Instant::now();
        let child = pair
            .slave
            .spawn_command(command)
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

        let (raw_terminal_tx, raw_terminal_rx) = flume::bounded(BYTE_QUEUE_CAPACITY);
        let (semantic_tx, semantic_rx) = flume::bounded(BYTE_QUEUE_CAPACITY);
        let (writer_tx, writer_rx) = flume::bounded::<Vec<u8>>(WRITE_QUEUE_CAPACITY);
        let (core_tx, core_rx) = flume::bounded(CORE_QUEUE_CAPACITY);
        // Semantic/lifecycle snapshots are deliberately low-frequency and ordered. Running
        // terminal cells live only in `terminal_surface` and never make this queue unbounded.
        let (snapshot_tx, snapshot_rx) = flume::bounded(CORE_QUEUE_CAPACITY);
        let (event_tx, event_rx) = flume::bounded(EVENT_QUEUE_CAPACITY);
        let (resize_tx, resize_rx) = flume::bounded::<PtySize>(2);
        let resize_drain = resize_rx.clone();
        let (frame_request_tx, frame_request_rx) =
            flume::bounded::<TerminalWakeup>(TERMINAL_WAKEUP_QUEUE_CAPACITY);
        let frame_request_drain = frame_request_rx.clone();
        let (terminal_wakeup_tx, terminal_wakeup_rx) =
            flume::bounded::<TerminalWakeup>(TERMINAL_WAKEUP_QUEUE_CAPACITY);
        let terminal_wakeup_drain = terminal_wakeup_rx.clone();

        // Captured as weak handles before the senders are moved into the workers below, so the
        // watchdog can read live queue depths without owning any end of the pipeline.
        let gauges = SessionChannelGauges {
            pty_to_model: raw_terminal_tx.downgrade(),
            model_to_projection: semantic_tx.downgrade(),
            projection_to_ui: snapshot_tx.downgrade(),
            ui_to_pty: writer_tx.downgrade(),
            ui_to_projection: core_tx.downgrade(),
            session_events: event_tx.downgrade(),
            frame_requests: frame_request_tx.downgrade(),
            terminal_wakeups: terminal_wakeup_tx.downgrade(),
        };
        let (watchdog_guard, watchdog_shutdown) = flume::bounded::<()>(1);
        spawn_channel_watchdog(session_id, gauges.clone(), watchdog_shutdown);

        let terminal_surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
            dimensions,
            config.terminal.scrollback_lines,
            config.terminal.scrollback_budget_bytes(),
            GridBudget::global(),
            writer_tx.clone(),
            config.terminal.vt_engine,
        );
        // ConPTY reorders the trusted marker ahead of the rows it describes; every Unix shell
        // emits `C` after the prompt and echo are final, so its cursor is the exact output row.
        terminal_surface
            .set_boundary_clamps_to_submit_floor(markers_precede_screen_rows(&profile.pane_kind));
        // Forced welcome restoration replays the captured SSH MOTD into both the
        // authoritative terminal surface and the block projection. When disabled,
        // remote startup output is never restored and blocks stay clean.
        let restored_startup_output = if config.ssh.restore_welcome_blocks {
            profile.startup_output.clone()
        } else {
            Vec::new()
        };
        if !restored_startup_output.is_empty() {
            terminal_surface.advance(&restored_startup_output);
        }

        // Every worker is started fallibly: a failure after the shell has spawned must not panic
        // but return a staged error. The job (Windows) is dropped on the early return, which
        // terminates the shell via `KILL_ON_JOB_CLOSE`; no partially usable session escapes.
        spawn_reader_worker(
            &session_id,
            &mut pty_reader,
            raw_terminal_tx,
            event_tx.clone(),
        )
        .map_err(|source| SessionSpawnError::StartWorker {
            worker: "pty-reader",
            source,
        })?;
        spawn_writer_worker(&session_id, &mut pty_writer, writer_rx, event_tx.clone()).map_err(
            |source| SessionSpawnError::StartWorker {
                worker: "pty-writer",
                source,
            },
        )?;
        spawn_terminal_model_worker(
            session_id,
            raw_terminal_rx,
            semantic_tx,
            terminal_surface.clone(),
            frame_request_tx.clone(),
            frame_request_drain.clone(),
            event_tx.clone(),
        )
        .map_err(|source| SessionSpawnError::StartWorker {
            worker: "terminal-model",
            source,
        })?;
        spawn_terminal_frame_gate(
            session_id,
            frame_request_rx,
            terminal_wakeup_tx,
            terminal_wakeup_drain,
        )
        .map_err(|source| SessionSpawnError::StartWorker {
            worker: "terminal-frame-gate",
            source,
        })?;
        spawn_projection_worker(
            session_id,
            pane_id,
            profile.pane_kind.clone(),
            restored_startup_output,
            profile.integration_timeout,
            Duration::from_millis(config.blocks.submit_confirmation_timeout_ms),
            config.blocks.max_live_lines,
            nexus_terminal::BlockRetention {
                max_blocks: config.blocks.max_retained_blocks,
                max_output_bytes: config.blocks.max_total_output_bytes,
            },
            config.security.max_osc_payload_bytes,
            config.security.allow_file_links,
            semantic_rx,
            core_rx,
            snapshot_tx,
            writer_tx.clone(),
            event_tx.clone(),
            terminal_surface.clone(),
            frame_request_tx.clone(),
            frame_request_drain.clone(),
        )
        .map_err(|source| SessionSpawnError::StartWorker {
            worker: "projection",
            source,
        })?;
        spawn_resize_worker(
            &session_id,
            master,
            resize_rx,
            event_tx.clone(),
            terminal_surface.clone(),
            config.blocks.max_live_lines,
            frame_request_tx,
            frame_request_drain,
            core_tx.clone(),
        )
        .map_err(|source| SessionSpawnError::StartWorker {
            worker: "resize",
            source,
        })?;
        spawn_wait_worker(child, core_tx.clone(), event_tx).map_err(|source| {
            SessionSpawnError::StartWorker {
                worker: "child-wait",
                source,
            }
        })?;

        // The lifecycle lane is part of the session transport: like every other worker it is started
        // fallibly, and a failure here rolls the whole session back (the job is dropped with it).
        let killer = Arc::new(Mutex::new(killer));
        let (lifecycle_tx, lifecycle_rx) =
            flume::bounded::<LifecycleRequest>(LIFECYCLE_QUEUE_CAPACITY);
        spawn_lifecycle_supervisor(&session_id, lifecycle_rx, Arc::clone(&killer)).map_err(
            |source| SessionSpawnError::StartWorker {
                worker: "lifecycle",
                source,
            },
        )?;

        let control = Arc::new(SessionControl {
            session_id,
            core_tx,
            writer_tx: writer_tx.clone(),
            #[cfg(not(windows))]
            killer,
            lifecycle_tx,
            child_pid: process_id,
            #[cfg(windows)]
            _managed_job: Some(managed_job),
            gauges,
            _watchdog_guard: watchdog_guard,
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
            shell_family: profile.shell_family,
            shell_runtime: profile.shell_runtime,
            terminal: crate::PaneSurface::Local(terminal_surface),
            backend: crate::SessionBackendKind::InProc,
            terminal_wakeups: terminal_wakeup_rx,
            snapshots: snapshot_rx,
            events: event_rx,
            handle: SessionHandle::Local(control),
            resize: ResizeHandle::local(LocalResizeHandle {
                sender: resize_tx,
                drain: resize_drain,
            }),
        })
    }
}

#[derive(Debug)]
struct SubmitAcknowledgement {
    block_id: BlockId,
    bracketed_paste: bool,
    clear_native_line: bool,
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
    ReportAgent(Option<AgentStatus>),
    AcknowledgeClipboard(u64),
    ChildExited(Option<i32>),
    PublishSnapshot,
    ReflowCompletedOutputs {
        columns: u16,
    },
    Shutdown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LifecycleRequest {
    /// Terminate the managed process tree now. The request is a *request*: the native call happens on
    /// the lifecycle supervisor and its success is asynchronous.
    ForceStop,
}

enum WorkerMessage {
    Bytes(Result<Vec<u8>, flume::RecvError>),
    Command(Result<CoreCommand, flume::RecvError>),
}

/// The session's lifecycle supervisor.
///
/// Everything native and shutdown-shaped runs here: force-stop, and the tree termination that must
/// follow a shell that exits on its own. The lane is a dedicated bounded channel, so a full user-input
/// queue or a wedged writer can never delay a kill, and `SessionHandle::terminate()` never blocks the
/// caller's thread (handbook §8.4).
fn spawn_lifecycle_supervisor(
    session_id: &SessionId,
    requests: flume::Receiver<LifecycleRequest>,
    killer: Arc<Mutex<Box<dyn ChildKiller + Send + Sync>>>,
) -> io::Result<()> {
    let session_id = *session_id;
    thread::Builder::new()
        .name(format!("nexus-lifecycle-{session_id}"))
        .spawn(move || {
            // The loop ends when the last sender is dropped, i.e. when the session itself is gone.
            while let Ok(request) = requests.recv() {
                match request {
                    LifecycleRequest::ForceStop => {
                        let started_at = Instant::now();
                        let outcome = killer.lock().kill();
                        match outcome {
                            Ok(()) => tracing::info!(
                                %session_id,
                                elapsed_ms = started_at.elapsed().as_millis(),
                                "force-stop requested termination of the managed process tree"
                            ),
                            Err(error) => tracing::warn!(
                                %session_id,
                                %error,
                                "force-stop could not terminate the managed process tree"
                            ),
                        }
                    }
                }
            }
            tracing::debug!(%session_id, "lifecycle lane closed");
        })
        .map(|_| ())
}

fn spawn_reader_worker(
    session_id: &SessionId,
    reader: &mut Box<dyn Read + Send>,
    terminal_tx: flume::Sender<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
) -> io::Result<()> {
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
                        // One allocation, one downstream terminal model. The semantic observer is
                        // fed only after DEC2026 has released the same presentation unit.
                        if terminal_tx.send(buffer[..amount].to_vec()).is_err() {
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
        .map(|_| ())
}

fn spawn_writer_worker(
    session_id: &SessionId,
    writer: &mut Box<dyn Write + Send>,
    writer_rx: flume::Receiver<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
) -> io::Result<()> {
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
        .map(|_| ())
}

#[derive(Debug)]
struct TerminalReadBatch {
    bytes: Vec<u8>,
    reads: usize,
}

fn coalesce_terminal_reads(
    first: Vec<u8>,
    raw_rx: &flume::Receiver<Vec<u8>>,
    metrics: &mut TerminalPerformanceMetrics,
) -> TerminalReadBatch {
    metrics.record_read(first.len());
    let mut bytes = first;
    let mut reads = 1usize;
    while reads < TERMINAL_BURST_MAX_CHUNKS && bytes.len() < TERMINAL_BURST_MAX_BYTES {
        let Ok(next) = raw_rx.try_recv() else {
            break;
        };
        metrics.record_read(next.len());
        bytes.extend_from_slice(&next);
        reads = reads.saturating_add(1);
    }
    metrics.record_batch(reads);
    TerminalReadBatch { bytes, reads }
}

fn terminal_wakeup_priority(reason: TerminalWakeupReason) -> u8 {
    match reason {
        TerminalWakeupReason::Output => 0,
        TerminalWakeupReason::Resize => 1,
        TerminalWakeupReason::SynchronizedOutput => 2,
        TerminalWakeupReason::Lifecycle => 3,
    }
}

fn merge_terminal_wakeup(left: TerminalWakeup, right: TerminalWakeup) -> TerminalWakeup {
    let reason = if terminal_wakeup_priority(right.reason) >= terminal_wakeup_priority(left.reason)
    {
        right.reason
    } else {
        left.reason
    };
    TerminalWakeup {
        revision: left.revision.max(right.revision),
        reason,
    }
}

fn send_latest_wakeup(
    sender: &flume::Sender<TerminalWakeup>,
    drain: &flume::Receiver<TerminalWakeup>,
    wakeup: TerminalWakeup,
) -> bool {
    match sender.try_send(wakeup) {
        Ok(()) | Err(flume::TrySendError::Disconnected(_)) => false,
        Err(flume::TrySendError::Full(mut latest)) => {
            if let Ok(pending) = drain.try_recv() {
                latest = merge_terminal_wakeup(pending, latest);
            }
            let _ = sender.try_send(latest);
            true
        }
    }
}

fn request_terminal_wakeup(
    sender: &flume::Sender<TerminalWakeup>,
    drain: &flume::Receiver<TerminalWakeup>,
    surface: &TerminalSurfaceHandle,
    reason: TerminalWakeupReason,
) -> bool {
    send_latest_wakeup(
        sender,
        drain,
        TerminalWakeup {
            revision: surface.revision(),
            reason,
        },
    )
}

const TRUSTED_OSC_SCAN_LIMIT: usize = 32 * 1024;

#[derive(Debug)]
enum TrustedOscScanState {
    Ground,
    Escape,
    Osc,
    OscEscape,
    OscOverflow,
    OscOverflowEscape,
}

/// Tiny streaming OSC recognizer used only to align terminal-surface lifecycle
/// coordinates with trusted Nexus command-start markers. It intentionally does
/// not model terminal state: the authoritative emulator still consumes every byte
/// exactly once, while this scanner only returns byte offsets where a session-
/// matched private `event=C` OSC has just finished.
#[derive(Debug)]
struct TrustedCommandBoundaryScanner {
    expected_session: String,
    state: TrustedOscScanState,
    payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TrustedLifecycleBoundary {
    PromptStart,
    CommandStart,
}

impl TrustedCommandBoundaryScanner {
    fn new(session_id: SessionId) -> Self {
        Self {
            expected_session: session_id.to_string(),
            state: TrustedOscScanState::Ground,
            payload: Vec::with_capacity(256),
        }
    }

    /// Every trusted A/C marker in this batch, with the byte offset just past the marker.
    fn lifecycle_offsets(&mut self, bytes: &[u8]) -> Vec<(usize, TrustedLifecycleBoundary)> {
        let mut offsets = Vec::new();
        for (index, byte) in bytes.iter().copied().enumerate() {
            if let Some(boundary) = self.advance_byte(byte) {
                offsets.push((index + 1, boundary));
            }
        }
        offsets
    }

    #[cfg(test)]
    fn command_start_offsets(&mut self, bytes: &[u8]) -> Vec<usize> {
        self.lifecycle_offsets(bytes)
            .into_iter()
            .filter_map(|(offset, boundary)| {
                (boundary == TrustedLifecycleBoundary::CommandStart).then_some(offset)
            })
            .collect()
    }

    fn advance_byte(&mut self, byte: u8) -> Option<TrustedLifecycleBoundary> {
        use TrustedOscScanState::{Escape, Ground, Osc, OscEscape, OscOverflow, OscOverflowEscape};
        match self.state {
            Ground => match byte {
                0x1b => self.state = Escape,
                0x9d => {
                    self.payload.clear();
                    self.state = Osc;
                }
                _ => {}
            },
            Escape => {
                if byte == b']' {
                    self.payload.clear();
                    self.state = Osc;
                } else if byte != 0x1b {
                    self.state = Ground;
                }
            }
            Osc => match byte {
                0x07 => return self.finish_osc(),
                0x1b => self.state = OscEscape,
                _ if self.payload.len() < TRUSTED_OSC_SCAN_LIMIT => self.payload.push(byte),
                _ => self.state = OscOverflow,
            },
            OscEscape => {
                if byte == b'\\' {
                    return self.finish_osc();
                }
                // An embedded ESC cannot occur in a valid Nexus private marker. Drop this
                // candidate instead of trying to recover payload bytes and risking a false hit.
                self.payload.clear();
                self.state = if byte == 0x1b { Escape } else { Ground };
            }
            OscOverflow => match byte {
                0x07 => {
                    self.payload.clear();
                    self.state = Ground;
                }
                0x1b => self.state = OscOverflowEscape,
                _ => {}
            },
            OscOverflowEscape => {
                if byte == b'\\' {
                    self.payload.clear();
                    self.state = Ground;
                } else if byte != 0x1b {
                    self.state = OscOverflow;
                }
            }
        }
        None
    }

    fn finish_osc(&mut self) -> Option<TrustedLifecycleBoundary> {
        let boundary = std::str::from_utf8(&self.payload).ok().and_then(|payload| {
            let mut fields = payload.split(';');
            if fields.next() != Some("633") || fields.next() != Some("Nexus") {
                return None;
            }
            let mut session_matches = false;
            let mut version_matches = false;
            let mut boundary = None;
            for field in fields {
                if let Some(value) = field.strip_prefix("session=") {
                    session_matches = value == self.expected_session;
                } else if field == "version=2" {
                    version_matches = true;
                } else if field == "event=C" {
                    boundary = Some(TrustedLifecycleBoundary::CommandStart);
                } else if field == "event=A" && boundary.is_none() {
                    boundary = Some(TrustedLifecycleBoundary::PromptStart);
                }
            }
            (session_matches && version_matches).then_some(boundary)?
        });
        self.payload.clear();
        self.state = TrustedOscScanState::Ground;
        boundary
    }
}

fn advance_terminal_with_lifecycle_boundaries(
    bytes: &[u8],
    terminal: &TerminalSurfaceHandle,
    scanner: &mut TrustedCommandBoundaryScanner,
) {
    let boundaries = scanner.lifecycle_offsets(bytes);
    let mut start = 0usize;
    for (end, boundary) in boundaries {
        if end > start {
            terminal.advance(&bytes[start..end]);
        }
        match boundary {
            TrustedLifecycleBoundary::CommandStart => {
                let _ = terminal.confirm_active_block_output_boundary_at_cursor();
            }
            TrustedLifecycleBoundary::PromptStart => {
                terminal.note_prompt_row_at_cursor();
            }
        }
        start = end;
    }
    if start < bytes.len() {
        terminal.advance(&bytes[start..]);
    }
}

fn apply_terminal_frame(
    frame: SynchronizedOutputFrame,
    terminal: &TerminalSurfaceHandle,
    boundary_scanner: &mut TrustedCommandBoundaryScanner,
    semantic_tx: &flume::Sender<Vec<u8>>,
    frame_request_tx: &flume::Sender<TerminalWakeup>,
    frame_request_drain: &flume::Receiver<TerminalWakeup>,
    metrics: &mut TerminalPerformanceMetrics,
) -> bool {
    let (bytes, sync_reason) = match frame {
        SynchronizedOutputFrame::Immediate(bytes) => (bytes, None),
        SynchronizedOutputFrame::Synchronized { bytes, reason } => (bytes, Some(reason)),
    };
    if bytes.is_empty() {
        return true;
    }

    advance_terminal_with_lifecycle_boundaries(&bytes, terminal, boundary_scanner);
    metrics.record_frame(bytes.len(), sync_reason);
    // Semantic projection sees exactly the bytes that mutated the authoritative grid, in the same
    // order, but it is not allowed to publish those live cells back to the renderer.
    if semantic_tx.send(bytes).is_err() {
        return false;
    }
    let reason = if sync_reason.is_some() {
        TerminalWakeupReason::SynchronizedOutput
    } else {
        TerminalWakeupReason::Output
    };
    metrics.wakeup_requests = metrics.wakeup_requests.saturating_add(1);
    if request_terminal_wakeup(frame_request_tx, frame_request_drain, terminal, reason) {
        metrics.wakeup_coalesced = metrics.wakeup_coalesced.saturating_add(1);
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn spawn_terminal_model_worker(
    session_id: SessionId,
    raw_rx: flume::Receiver<Vec<u8>>,
    semantic_tx: flume::Sender<Vec<u8>>,
    terminal: TerminalSurfaceHandle,
    frame_request_tx: flume::Sender<TerminalWakeup>,
    frame_request_drain: flume::Receiver<TerminalWakeup>,
    event_tx: flume::Sender<SessionEvent>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(format!("nexus-terminal-model-{session_id}"))
        .spawn(move || {
            let mut framer = SynchronizedOutputFramer::new(SynchronizedOutputConfig {
                timeout: SYNCHRONIZED_OUTPUT_WATCHDOG,
                max_buffer_bytes: SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES,
            });
            let mut metrics = TerminalPerformanceMetrics::default();
            let mut boundary_scanner = TrustedCommandBoundaryScanner::new(session_id);
            let mut observed_sync_activations = framer.activation_count();

            loop {
                let first = match framer.remaining_timeout() {
                    Some(wait) => match raw_rx.recv_timeout(wait) {
                        Ok(bytes) => bytes,
                        Err(flume::RecvTimeoutError::Timeout) => {
                            if let Some(frame) = framer.flush_timeout() {
                                let reason = match &frame {
                                    SynchronizedOutputFrame::Synchronized { reason, .. } => {
                                        Some(*reason)
                                    }
                                    SynchronizedOutputFrame::Immediate(_) => None,
                                };
                                if !apply_terminal_frame(
                                    frame,
                                    &terminal,
                                    &mut boundary_scanner,
                                    &semantic_tx,
                                    &frame_request_tx,
                                    &frame_request_drain,
                                    &mut metrics,
                                ) {
                                    break;
                                }
                                tracing::warn!(
                                    %session_id,
                                    ?reason,
                                    "DEC 2026 synchronized output watchdog released one coherent model frame"
                                );
                            }
                            metrics.report_if_due(session_id, terminal.revision());
                            continue;
                        }
                        Err(flume::RecvTimeoutError::Disconnected) => break,
                    },
                    None => match raw_rx.recv() {
                        Ok(bytes) => bytes,
                        Err(_) => break,
                    },
                };

                let batch = coalesce_terminal_reads(first, &raw_rx, &mut metrics);
                tracing::trace!(
                    %session_id,
                    input_reads = batch.reads,
                    bytes = batch.bytes.len(),
                    "coalesced PTY reads before authoritative terminal mutation"
                );
                let flushed = framer.push(&batch.bytes);
                let activations = framer.activation_count();
                metrics.sync_frames_started = metrics.sync_frames_started.saturating_add(
                    activations.saturating_sub(observed_sync_activations),
                );
                observed_sync_activations = activations;
                for frame in flushed {
                    if !apply_terminal_frame(
                        frame,
                        &terminal,
                        &mut boundary_scanner,
                        &semantic_tx,
                        &frame_request_tx,
                        &frame_request_drain,
                        &mut metrics,
                    ) {
                        return;
                    }
                }
                metrics.report_if_due(session_id, terminal.revision());
            }

            for frame in framer.finish() {
                if !apply_terminal_frame(
                    frame,
                    &terminal,
                    &mut boundary_scanner,
                    &semantic_tx,
                    &frame_request_tx,
                    &frame_request_drain,
                    &mut metrics,
                ) {
                    break;
                }
            }
            let _ = event_tx.try_send(SessionEvent::Warning(
                "authoritative terminal model worker stopped".to_owned(),
            ));
        })
        .map(|_| ())
}

fn spawn_terminal_frame_gate(
    session_id: SessionId,
    requests: flume::Receiver<TerminalWakeup>,
    wakeups: flume::Sender<TerminalWakeup>,
    wakeup_drain: flume::Receiver<TerminalWakeup>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(format!("nexus-terminal-frame-gate-{session_id}"))
        .spawn(move || {
            let mut last_output_emit = Instant::now()
                .checked_sub(TERMINAL_FRAME_PERIOD)
                .unwrap_or_else(Instant::now);
            let mut emitted = 0u64;
            let mut coalesced = 0u64;
            while let Ok(mut pending) = requests.recv() {
                while let Ok(newer) = requests.try_recv() {
                    pending = merge_terminal_wakeup(pending, newer);
                    coalesced = coalesced.saturating_add(1);
                }

                if matches!(pending.reason, TerminalWakeupReason::Output) {
                    loop {
                        let remaining =
                            TERMINAL_FRAME_PERIOD.saturating_sub(last_output_emit.elapsed());
                        if remaining.is_zero() {
                            break;
                        }
                        match requests.recv_timeout(remaining) {
                            Ok(newer) => {
                                pending = merge_terminal_wakeup(pending, newer);
                                coalesced = coalesced.saturating_add(1);
                                while let Ok(newer) = requests.try_recv() {
                                    pending = merge_terminal_wakeup(pending, newer);
                                    coalesced = coalesced.saturating_add(1);
                                }
                                if !matches!(pending.reason, TerminalWakeupReason::Output) {
                                    break;
                                }
                            }
                            Err(flume::RecvTimeoutError::Timeout) => break,
                            Err(flume::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                }

                if send_latest_wakeup(&wakeups, &wakeup_drain, pending) {
                    coalesced = coalesced.saturating_add(1);
                }
                emitted = emitted.saturating_add(1);
                if matches!(pending.reason, TerminalWakeupReason::Output) {
                    last_output_emit = Instant::now();
                }
                if emitted.is_multiple_of(300) {
                    tracing::debug!(
                        %session_id,
                        emitted,
                        coalesced,
                        "terminal frame gate sample"
                    );
                }
            }
        })
        .map(|_| ())
}

fn coalesce_semantic_bytes(first: Vec<u8>, bytes_rx: &flume::Receiver<Vec<u8>>) -> Vec<u8> {
    let mut bytes = first;
    let mut chunks = 1usize;
    while chunks < TERMINAL_BURST_MAX_CHUNKS && bytes.len() < TERMINAL_BURST_MAX_BYTES {
        let Ok(next) = bytes_rx.try_recv() else {
            break;
        };
        bytes.extend_from_slice(&next);
        chunks = chunks.saturating_add(1);
    }
    bytes
}

/// Whether a prompt prefix ends in a shell prompt sigil.
///
/// `ConPTY` echoes the prompt and the submitted command into the block. The prompt is user
/// configurable, but every common shell ends it with one of these characters; requiring one keeps
/// a real output row that happens to end with the command text from being mistaken for the echo.
fn prompt_ends(prefix: &str) -> bool {
    prefix.ends_with(['>', '$', '#', '%', ']', '\u{276f}', '\u{3bb}'])
}

/// Materialize a completed block's output from the authoritative terminal grid.
///
/// Returns whether the block ended up with non-empty frozen output. That answer is what decides
/// whether a completion has to wait for the grid: see [`DeferredCompletion`].
fn freeze_surface_output(
    engine: &mut ProjectionEngine,
    terminal: &TerminalSurfaceHandle,
    block_id: BlockId,
    max_live_lines: usize,
    prompt_cells: Option<usize>,
    prompt_under_cursor: bool,
) -> bool {
    let capture = terminal.capture_progress(block_id);
    let mut frame = terminal.frame_for_completed_block(
        max_live_lines.max(1),
        prompt_cells,
        prompt_under_cursor,
    );
    if frame.block_id != Some(block_id) {
        tracing::warn!(
            %block_id,
            surface_block = ?frame.block_id,
            "could not freeze completed output from the authoritative terminal anchor"
        );
        return false;
    }
    // Windows ConPTY can echo the submitted command on its own row below the prompt. The
    // submit floor keeps that row in the block, so a completed `pwd` showed `pwd` as its first
    // output line. The block already renders the command in its header, so drop the leading echo
    // rows. PowerShell can echo the prompt and the command on one row (`PS C:\Users\me> pwd`) or
    // wrap them over several rows (`PS C:\Users\me>` / `pwd`), and only ConPTY surfaces keep the
    // submit floor.
    if frame.output_start_line == 0
        && terminal.boundary_clamps_to_submit_floor()
        && let Some(record) = engine.block_record(block_id)
    {
        let command = record.command.trim();
        if !command.is_empty() {
            // Rebuild the echoed input from the leading rows. A wrapped row boundary either
            // dropped a space or split a word, so compare both a tight and a space-joined form.
            let mut tight = String::new();
            let mut spaced = String::new();
            let mut drop_rows = 0;
            for (index, line) in frame.lines.iter().take(8).enumerate() {
                let text = line.plain_text();
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                tight.push_str(text);
                if !spaced.is_empty() {
                    spaced.push(' ');
                }
                spaced.push_str(text);
                let prompt_prefix = [&tight, &spaced]
                    .into_iter()
                    .find_map(|candidate| candidate.strip_suffix(command).map(str::trim_end));
                if let Some(prefix) = prompt_prefix
                    && (prefix.is_empty() || prompt_ends(prefix))
                {
                    drop_rows = index + 1;
                    break;
                }
            }
            if drop_rows > 0 {
                frame.lines = Arc::new(frame.lines[drop_rows..].to_vec());
                frame.output_start_line = frame.output_start_line.saturating_add(drop_rows);
                frame.output_total_lines = frame.output_total_lines.saturating_sub(drop_rows);
                tracing::debug!(
                    %block_id,
                    drop_rows,
                    "dropped the echoed command rows from a ConPTY block"
                );
            }
        }
    }
    let frozen = !frame.lines.is_empty();
    if let Some(store) = nexus_output_store::global().filter(|store| store.is_enabled()) {
        let captured_lines = capture.map_or(0, |(lines, _)| lines);
        let total_lines = frame.output_total_lines.max(captured_lines);
        // The live capture owns the block prefix; the engine ring only decides whether the frame
        // itself is truncated. When the capture already covers the frame's first row the block is
        // complete on disk, so it must not be reported as truncated to the timeline.
        let truncated_before = frame.truncated_before && captured_lines < frame.output_start_line;
        let frame_start = frame.output_start_line;
        let append_from = frame_start.max(captured_lines);
        if append_from < total_lines {
            let offset = append_from.saturating_sub(frame_start);
            let lines = frame.lines.get(offset..).unwrap_or(&[]).to_vec();
            if !lines.is_empty() {
                store.append_rows(block_id, append_from, frame.columns, lines);
            }
        }
        let meta = block_store_meta(engine, block_id);
        store.finish_block(meta, total_lines, frame.columns, truncated_before);
        // Keep a short resident tail for an immediate first paint and an inexpensive
        // selection/copy of the visible rows. The timeline materializes at most 192 lines of one
        // block (`effective_materialized_line_limit`), so a larger preview only duplicates rows
        // that scrolling would page from SQLite anyway. Seven panes × 500 retained blocks made a
        // 512-row preview the largest avoidable copy in the process.
        let preview_len = frame.lines.len().min(192);
        let preview_start = total_lines.saturating_sub(preview_len);
        let preview = if preview_len == 0 {
            Vec::new()
        } else {
            frame.lines[frame.lines.len() - preview_len..].to_vec()
        };
        let _ = engine.freeze_durable_output(
            block_id,
            std::sync::Arc::new(preview),
            0,
            preview_start,
            total_lines,
            truncated_before,
            Some(frame.columns),
        );
        return frozen || total_lines > 0;
    }
    let _ = engine.freeze_completed_output(
        block_id,
        frame.lines,
        frame.output_start_line,
        frame.output_total_lines,
        frame.truncated_before,
        Some(frame.columns),
    );
    frozen
}

fn block_store_meta(
    engine: &ProjectionEngine,
    block_id: BlockId,
) -> nexus_output_store::StoredBlockMeta {
    let Some(block) = engine.block_record(block_id) else {
        return nexus_output_store::StoredBlockMeta {
            block_id,
            status: "completed".to_owned(),
            ..nexus_output_store::StoredBlockMeta::default()
        };
    };
    let to_ms = |time: time::OffsetDateTime| {
        i64::try_from(time.unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
    };
    nexus_output_store::StoredBlockMeta {
        block_id,
        session_id: block.session_id.to_string(),
        pane_id: block.pane_id.to_string(),
        command: block.command.clone(),
        cwd: block
            .cwd_before
            .as_ref()
            .map(|path| path.display().to_string()),
        status: match block.status {
            nexus_domain::BlockStatus::Interrupted => "interrupted".to_owned(),
            nexus_domain::BlockStatus::Cancelled => "cancelled".to_owned(),
            _ => "completed".to_owned(),
        },
        created_at_ms: to_ms(block.created_at),
        completed_at_ms: block.completed_at.map(to_ms),
        exit_code: block.exit_code,
    }
}

/// Whether this session's shell hands its lifecycle markers over before the screen rows they
/// describe.
///
/// Windows shells run under `ConPTY`, a screen-scraping host: PowerShell's `prompt` function writes
/// the paired OSC 133 markers into the console buffer and `ConPTY` delivers those bytes to us ahead of
/// the screen diff that holds the command's own output. Freezing a completion synchronously with
/// the marker therefore materializes an empty block — a header, an exit code, and nothing in
/// between — even though the output is already on its way. A POSIX shell writes markers and output
/// into the same ordered byte stream, so its completion is authoritative the moment it arrives.
const fn markers_precede_screen_rows(pane_kind: &nexus_domain::PaneKind) -> bool {
    cfg!(windows) && matches!(pane_kind, nexus_domain::PaneKind::LocalShell)
}

/// A block whose completion marker arrived before the grid rows that carry its output.
///
/// A completion is never *decided* by a timer here: the trusted `D` marker already proved the
/// command finished. The budget only bounds how long the materialization waits for the grid to
/// catch up; if the rows never arrive, the block simply keeps the empty output it already has.
#[derive(Clone, Copy, Debug)]
struct DeferredCompletion {
    block_id: BlockId,
    /// Extended every time more of the block's rows arrive, so the freeze waits for the surface to
    /// stop changing instead of catching a half-delivered screen diff.
    quiet_deadline: Instant,
    /// Absolute cap: a block must not stay unfrozen just because its output is long.
    hard_deadline: Instant,
}

impl DeferredCompletion {
    fn new(block_id: BlockId) -> Self {
        let now = Instant::now();
        Self {
            block_id,
            quiet_deadline: now + COMPLETION_SETTLE_BUDGET,
            hard_deadline: now + COMPLETION_SETTLE_CAP,
        }
    }

    /// More of the block's rows arrived: give the surface another quiet period to finish with them.
    fn extended(self) -> Self {
        Self {
            quiet_deadline: (Instant::now() + COMPLETION_SETTLE_BUDGET).min(self.hard_deadline),
            ..self
        }
    }

    fn deadline(self) -> Instant {
        self.quiet_deadline.min(self.hard_deadline)
    }
}

/// How long a completion waits for the grid to stop changing.
///
/// Long enough for a `ConPTY` screen diff to arrive (single-digit milliseconds in practice) and short
/// enough that a quiet pane never looks stuck.
const COMPLETION_SETTLE_BUDGET: Duration = Duration::from_millis(40);

/// Absolute ceiling on the settle wait, so a block whose output streams for a long time is still
/// materialized promptly (with whatever the retention budget kept).
const COMPLETION_SETTLE_CAP: Duration = Duration::from_millis(500);

/// Freeze a deferred completion now and release its surface anchor.
fn settle_deferred_completion(
    engine: &mut ProjectionEngine,
    terminal: &TerminalSurfaceHandle,
    pending: DeferredCompletion,
    max_live_lines: usize,
) {
    let prompt_cells = engine.prompt_cells_since_marker();
    // The rows the markers preceded are here now, and the row under the cursor is the prompt the
    // shell drew below them — no cell arithmetic can say that, because the output rows landed after
    // the `A` window the clamp normally relies on.
    let frozen = freeze_surface_output(
        engine,
        terminal,
        pending.block_id,
        max_live_lines,
        Some(prompt_cells),
        true,
    );
    terminal.finish_block(pending.block_id);
    if frozen {
        tracing::debug!(
            block_id = %pending.block_id,
            "froze a completion whose output rows arrived after its shell-integration markers"
        );
    }
}

fn reconcile_surface_block(
    engine: &mut ProjectionEngine,
    terminal: &TerminalSurfaceHandle,
    before: Option<BlockId>,
    after: Option<BlockId>,
    keep_anchored: Option<BlockId>,
) -> bool {
    if before == after {
        return false;
    }
    if let Some(block_id) = before
        && Some(block_id) != keep_anchored
    {
        terminal.finish_block(block_id);
    }
    let mut left_alternate_screen = false;
    if let Some(block_id) = after {
        left_alternate_screen = terminal.begin_block(block_id);
    }
    if left_alternate_screen {
        // The authoritative grid force-left an alternate screen that no program will ever
        // restore (a force-killed TUI). The semantic projection parses the same byte stream and
        // would otherwise stay in `AlternateScreenCapture` for the rest of the session, so replay
        // the one escape sequence the dead program never sent — into the projection only, never
        // into the PTY.
        engine.advance(b"\x1b[?1049l");
        return true;
    }
    after.is_some()
}

fn publish_engine_snapshot(
    sender: &flume::Sender<ProjectionSnapshot>,
    engine: &mut ProjectionEngine,
) {
    // This channel carries semantic/lifecycle state only and is bounded. Backpressure here cannot
    // duplicate or lose terminal bytes because the authoritative terminal model is upstream.
    let _ = sender.send(engine.snapshot());
}

#[allow(clippy::too_many_arguments)]
fn spawn_projection_worker(
    session_id: SessionId,
    pane_id: PaneId,
    pane_kind: nexus_domain::PaneKind,
    _startup_output: Vec<u8>,
    integration_timeout: Duration,
    submit_confirmation_timeout: Duration,
    max_live_lines: usize,
    retention: nexus_terminal::BlockRetention,
    max_osc_payload_bytes: usize,
    allow_file_links: bool,
    bytes_rx: flume::Receiver<Vec<u8>>,
    core_rx: flume::Receiver<CoreCommand>,
    snapshot_tx: flume::Sender<ProjectionSnapshot>,
    writer_tx: flume::Sender<Vec<u8>>,
    event_tx: flume::Sender<SessionEvent>,
    terminal: TerminalSurfaceHandle,
    frame_request_tx: flume::Sender<TerminalWakeup>,
    frame_request_drain: flume::Receiver<TerminalWakeup>,
) -> io::Result<()> {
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
                engine.set_retention(retention);
                engine.set_pane_kind(pane_kind.clone());
                // Windows ConPTY rewrites the screen and drops `?1049`, so the projection has
                // to recognise the repaint pattern that a fullscreen program produces.
                engine.set_screen_takeover_detection(cfg!(windows));
                let markers_precede_rows = markers_precede_screen_rows(&pane_kind);
                // Welcome/MOTD bytes are NOT advanced here because the PTY replays
                // the same bytes shortly after session start. Feeding them to the
                // projection VTE parser twice corrupts parser state: SSH MOTD often
                // contains ANSI escape sequences, and the double parse breaks the
                // subsequent OSC 133 markers from the RC file, causing command echo
                // to leak into block output. The terminal surface already renders the
                // welcome from the explicit advance in spawn_resolved().
                let started_at = Instant::now();
                let mut integration_timed_out = false;
                let mut pending_unconfirmed: Option<(BlockId, Instant)> = None;
                let mut pending_completion: Option<DeferredCompletion> = None;
                publish_engine_snapshot(&snapshot_tx, &mut engine);

                loop {
                    let integration_deadline = (!integration_timed_out)
                        .then(|| integration_timeout.saturating_sub(started_at.elapsed()));
                    let confirmation_deadline = pending_unconfirmed.map(|(_, submitted_at)| {
                        submit_confirmation_timeout.saturating_sub(submitted_at.elapsed())
                    });
                    // A deferred completion is released once the surface goes quiet for the settle
                    // budget (or by its hard cap): the rows may arrive with the following batches,
                    // or never (a command that printed nothing), and a quiet pane must not hold the
                    // anchor.
                    let settle_deadline = pending_completion
                        .map(|pending| pending.deadline().saturating_duration_since(Instant::now()));
                    let wait = [integration_deadline, confirmation_deadline, settle_deadline]
                        .into_iter()
                        .flatten()
                        .min();
                    let selector = flume::Selector::new()
                        .recv(&bytes_rx, WorkerMessage::Bytes)
                        .recv(&core_rx, WorkerMessage::Command);
                    let message = match wait {
                        Some(wait) => selector.wait_timeout(wait).ok(),
                        None => Some(selector.wait()),
                    };
                    // Captured before the message is handled: a completion detected *by* this
                    // message keeps waiting for the batch after it, which is where the grid rows
                    // that carry its output arrive.
                    let settling = pending_completion;
                    pending_completion = None;
                    // A pending completion is released when the surface stops changing. Arriving
                    // terminal bytes mean it has not: extend the quiet period and settle after the
                    // batch that finally completes the block's screen content. Anything else (a
                    // command, or the quiet deadline itself) is the moment to freeze.
                    let mut settle_now = settling.is_some();
                    if let (Some(pending), Some(WorkerMessage::Bytes(_))) =
                        (settling, message.as_ref())
                    {
                        settle_now = false;
                        pending_completion = Some(pending.extended());
                    }

                    match message {
                        Some(WorkerMessage::Bytes(Ok(bytes))) => {
                            let bytes = coalesce_semantic_bytes(bytes, &bytes_rx);
                            let before = engine.active_block_id();
                            engine.advance(&bytes);
                            for reply in engine.take_terminal_replies() {
                                let _ = writer_tx.try_send(reply);
                            }
                            let after = engine.active_block_id();
                            // Cells printed since the last trusted prompt start. When the
                            // completing batch carried a fresh A, this count matches the
                            // live cursor column exactly and tells the freeze whether the
                            // row under the cursor is purely the next prompt's text.
                            let prompt_cells = engine.prompt_cells_since_marker();
                            let mut anchored_above = None;
                            if let Some(block_id) = before
                                && after != Some(block_id)
                            {
                                if markers_precede_rows {
                                    // The rows the shell printed are still on their way (`ConPTY`
                                    // delivers the markers first). Hold the anchor and freeze once
                                    // the surface has settled, so the block gets its output instead
                                    // of the prompt row the marker froze on.
                                    pending_completion = Some(DeferredCompletion::new(block_id));
                                    anchored_above = Some(block_id);
                                } else {
                                    freeze_surface_output(
                                        &mut engine,
                                        &terminal,
                                        block_id,
                                        max_live_lines,
                                        Some(prompt_cells),
                                        false,
                                    );
                                }
                            }
                            let lifecycle_changed =
                                reconcile_surface_block(&mut engine, &terminal, before, after, anchored_above);
                            // Trusted C-boundary coordinates are handled by the terminal-model
                            // worker in byte order. This semantic worker observes lifecycle only;
                            // re-anchoring here would use a cursor that may already be past short
                            // output from the same coalesced PTY batch.
                            let critical_dirty = engine.take_critical_dirty();
                            if lifecycle_changed || critical_dirty {
                                publish_engine_snapshot(&snapshot_tx, &mut engine);
                            }
                            if lifecycle_changed {
                                request_terminal_wakeup(
                                    &frame_request_tx,
                                    &frame_request_drain,
                                    &terminal,
                                    TerminalWakeupReason::Lifecycle,
                                );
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
                            let before = engine.active_block_id();
                            let block_id = engine.submit_command_with_history_policy(
                                &command,
                                suppress_shell_history,
                            );
                            reconcile_surface_block(&mut engine, &terminal, before, Some(block_id), None);
                            pending_unconfirmed = Some((block_id, Instant::now()));
                            let bracketed_paste = engine.bracketed_paste_enabled();
                            let clear_native_line = engine.native_line_clear_supported();
                            let bytes = encode_command(
                                command.text(),
                                bracketed_paste,
                                suppress_shell_history,
                                clear_native_line,
                            );
                            match writer_tx.try_send(bytes) {
                                Ok(()) => {}
                                Err(flume::TrySendError::Full(bytes)) => {
                                    if writer_tx
                                        .send_timeout(bytes, Duration::from_millis(250))
                                        .is_err()
                                    {
                                        engine.fail_submission(
                                            block_id,
                                            "PTY write queue remained full while submitting command",
                                        );
                                        terminal.finish_block(block_id);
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
                                    terminal.finish_block(block_id);
                                    let _ = event_tx.send(SessionEvent::Fatal(
                                        "PTY writer closed while submitting command".to_owned(),
                                    ));
                                }
                            }
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                            request_terminal_wakeup(
                                &frame_request_tx,
                                &frame_request_drain,
                                &terminal,
                                TerminalWakeupReason::Lifecycle,
                            );
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::EmptyPrompt { source }))) => {
                            let before = engine.active_block_id();
                            engine.record_empty_prompt(source);
                            let after = engine.active_block_id();
                            reconcile_surface_block(&mut engine, &terminal, before, after, None);
                            pending_unconfirmed = None;
                            let bytes = encode_empty_prompt(engine.native_line_clear_supported());
                            if writer_tx.try_send(bytes).is_err() {
                                let _ = event_tx.try_send(SessionEvent::Warning(
                                    "Empty prompt could not be written because the PTY queue is busy"
                                        .to_owned(),
                                ));
                            }
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                            request_terminal_wakeup(
                                &frame_request_tx,
                                &frame_request_drain,
                                &terminal,
                                TerminalWakeupReason::Lifecycle,
                            );
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::Submit { command, ack }))) => {
                            let before = engine.active_block_id();
                            let block_id = engine.submit_command(&command);
                            reconcile_surface_block(&mut engine, &terminal, before, Some(block_id), None);
                            pending_unconfirmed = Some((block_id, Instant::now()));
                            let bracketed_paste = engine.bracketed_paste_enabled();
                            let clear_native_line = engine.native_line_clear_supported();
                            let _ = ack.send(SubmitAcknowledgement {
                                block_id,
                                bracketed_paste,
                                clear_native_line,
                            });
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                            request_terminal_wakeup(
                                &frame_request_tx,
                                &frame_request_drain,
                                &terminal,
                                TerminalWakeupReason::Lifecycle,
                            );
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::InterruptRequested))) => {
                            pending_unconfirmed = None;
                            engine.note_interrupt_requested();
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ClearVisualHistory))) => {
                            engine.clear_visual_history();
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::RemoveBlock(block_id)))) => {
                            engine.remove_block(block_id);
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ReportAgent(status)))) => {
                            engine.apply_agent_status(status);
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                            request_terminal_wakeup(
                                &frame_request_tx,
                                &frame_request_drain,
                                &terminal,
                                TerminalWakeupReason::Lifecycle,
                            );
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::AcknowledgeClipboard(
                            request_id,
                        )))) => {
                            engine.acknowledge_clipboard_request(request_id);
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ChildExited(code)))) => {
                            pending_unconfirmed = None;
                            let before = engine.active_block_id();
                            if let Some(block_id) = before {
                                // No engine.advance precedes this branch, so the cell
                                // counter is stale by construction — the clamp must stay off.
                                freeze_surface_output(
                                    &mut engine,
                                    &terminal,
                                    block_id,
                                    max_live_lines,
                                    None,
                                    false,
                                );
                            }
                            engine.child_exited(code);
                            reconcile_surface_block(&mut engine, &terminal, before, None, None);
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                            request_terminal_wakeup(
                                &frame_request_tx,
                                &frame_request_drain,
                                &terminal,
                                TerminalWakeupReason::Lifecycle,
                            );
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::PublishSnapshot))) => {
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        Some(WorkerMessage::Command(Ok(CoreCommand::ReflowCompletedOutputs {
                            columns,
                        }))) => {
                            let started = std::time::Instant::now();
                            let changed = engine.reflow_completed_outputs(columns);
                            if changed > 0 {
                                tracing::debug!(
                                    %session_id,
                                    columns,
                                    changed,
                                    elapsed_ms = started.elapsed().as_millis(),
                                    "reflowed completed block outputs for the new geometry"
                                );
                                publish_engine_snapshot(&snapshot_tx, &mut engine);
                            }
                        }
                        None => {}
                    }

                    // The surface has stopped changing (or the settle budget expired): this is the
                    // immutable boundary for the completed block.
                    if settle_now
                        && let Some(pending) = settling
                    {
                        settle_deferred_completion(&mut engine, &terminal, pending, max_live_lines);
                        publish_engine_snapshot(&snapshot_tx, &mut engine);
                        request_terminal_wakeup(
                            &frame_request_tx,
                            &frame_request_drain,
                            &terminal,
                            TerminalWakeupReason::Lifecycle,
                        );
                    }

                    if !integration_timed_out && started_at.elapsed() >= integration_timeout {
                        integration_timed_out = true;
                        if engine.integration_timeout() {
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                    }
                    if let Some((block_id, submitted_at)) = pending_unconfirmed
                        && submitted_at.elapsed() >= submit_confirmation_timeout
                    {
                        if engine.mark_running_unconfirmed(block_id) {
                            // With no trusted C marker there is no byte-ordered boundary to
                            // confirm. Keep the conservative pre-submit anchor rather than
                            // jumping to a future cursor and potentially discarding output.
                            publish_engine_snapshot(&snapshot_tx, &mut engine);
                        }
                        pending_unconfirmed = None;
                    }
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
        .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
fn spawn_resize_worker(
    session_id: &SessionId,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    resize_rx: flume::Receiver<PtySize>,
    event_tx: flume::Sender<SessionEvent>,
    terminal: TerminalSurfaceHandle,
    max_live_lines: usize,
    frame_request_tx: flume::Sender<TerminalWakeup>,
    frame_request_drain: flume::Receiver<TerminalWakeup>,
    core_tx: flume::Sender<CoreCommand>,
) -> io::Result<()> {
    let session_id = *session_id;
    thread::Builder::new()
        .name(format!("nexus-pty-resize-{session_id}"))
        .spawn(move || {
            // Tracks the last column count the grid actually accepted, so rows-only drags
            // never wake the projection worker for a no-op reflow.
            let mut applied_columns = terminal.dimensions().cols;
            while let Ok(mut size) = resize_rx.recv() {
                while let Ok(newer) = resize_rx.try_recv() {
                    size = newer;
                }
                if let Err(error) = master.lock().resize(size) {
                    let _ = event_tx
                        .try_send(SessionEvent::Warning(format!("PTY resize failed: {error}")));
                    continue;
                }
                terminal.resize(
                    TerminalDimensions {
                        cols: size.cols,
                        rows: size.rows,
                        pixel_width: size.pixel_width,
                        pixel_height: size.pixel_height,
                    },
                    max_live_lines,
                );
                if let Some(columns) = reflow_target_after_resize(&mut applied_columns, size.cols) {
                    // Completed blocks freeze physical rows at the width they were captured
                    // at; Warp re-wraps that history on every real column change. The
                    // bounded queue may drop under backpressure harmlessly — the next real
                    // column change re-sends and the engine skips same-width blocks.
                    let _ = core_tx.try_send(CoreCommand::ReflowCompletedOutputs { columns });
                }
                request_terminal_wakeup(
                    &frame_request_tx,
                    &frame_request_drain,
                    &terminal,
                    TerminalWakeupReason::Resize,
                );
            }
        })
        .map(|_| ())
}

/// Decide whether an applied PTY resize changed the column count and therefore needs the
/// semantic projection to re-wrap completed blocks. Returns the new target columns, or
/// `None` for rows-only / same-width resizes.
fn reflow_target_after_resize(applied_columns: &mut u16, requested_cols: u16) -> Option<u16> {
    if requested_cols == 0 || requested_cols == *applied_columns {
        return None;
    }
    *applied_columns = requested_cols;
    Some(requested_cols)
}

fn spawn_wait_worker(
    mut child: Box<dyn portable_pty::Child + Send>,
    core_tx: flume::Sender<CoreCommand>,
    event_tx: flume::Sender<SessionEvent>,
) -> io::Result<()> {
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
        .map(|_| ())
}

fn prepare_command(command: &str, source: CommandSource) -> io::Result<PreparedCommand> {
    PreparedCommand::prepare(command, source).map_err(command_rejection_to_io)
}

fn command_rejection_to_io(error: CommandRejection) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

fn encode_command(
    command: &str,
    bracketed_paste: bool,
    suppress_shell_history: bool,
    clear_native_line: bool,
) -> Vec<u8> {
    let private_prefix = suppress_shell_history && !command.starts_with(' ');
    let mut bytes = Vec::with_capacity(command.len() + NATIVE_LINE_CLEAR_SEQUENCE.len() + 17);
    if clear_native_line {
        bytes.extend_from_slice(NATIVE_LINE_CLEAR_SEQUENCE);
    }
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

fn encode_empty_prompt(clear_native_line: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(NATIVE_LINE_CLEAR_SEQUENCE.len() + 1);
    if clear_native_line {
        bytes.extend_from_slice(NATIVE_LINE_CLEAR_SEQUENCE);
    }
    bytes.push(b'\r');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_gauge_reports_saturation_without_dividing_by_zero() {
        let empty = SessionChannelGauge {
            name: "test",
            len: 0,
            capacity: 128,
        };
        assert_eq!(empty.saturation_percent(), 0);
        let saturated = SessionChannelGauge {
            name: "test",
            len: 128,
            capacity: 128,
        };
        assert_eq!(saturated.saturation_percent(), 100);
        let half = SessionChannelGauge {
            name: "test",
            len: 64,
            capacity: 128,
        };
        assert_eq!(half.saturation_percent(), 50);
        // An unbounded queue has no meaningful saturation.
        let unbounded = SessionChannelGauge {
            name: "test",
            len: 10,
            capacity: 0,
        };
        assert_eq!(unbounded.saturation_percent(), 0);
        // A queue can never report more than fully saturated.
        let over = SessionChannelGauge {
            name: "test",
            len: 300,
            capacity: 128,
        };
        assert_eq!(over.saturation_percent(), 100);
    }

    #[test]
    fn channel_watchdog_gauges_do_not_keep_a_pipeline_alive() {
        // The gauges must be weak: holding strong senders would stop the worker threads from
        // observing disconnect when a tab closes, leaking one thread per closed tab.
        let (bytes_tx, bytes_rx) = flume::bounded::<Vec<u8>>(4);
        let (snapshot_tx, _snapshot_rx) = flume::bounded::<ProjectionSnapshot>(4);
        let (core_tx, _core_rx) = flume::bounded::<CoreCommand>(4);
        let (event_tx, _event_rx) = flume::bounded::<SessionEvent>(4);
        let (wakeup_tx, _wakeup_rx) = flume::bounded::<TerminalWakeup>(4);
        let gauges = SessionChannelGauges {
            pty_to_model: bytes_tx.downgrade(),
            model_to_projection: bytes_tx.downgrade(),
            projection_to_ui: snapshot_tx.downgrade(),
            ui_to_pty: bytes_tx.downgrade(),
            ui_to_projection: core_tx.downgrade(),
            session_events: event_tx.downgrade(),
            frame_requests: wakeup_tx.downgrade(),
            terminal_wakeups: wakeup_tx.downgrade(),
        };
        let sample = gauges.sample();
        assert_eq!(sample.len(), 8);
        assert!(sample.iter().all(|gauge| gauge.capacity == 4));
        assert!(
            sample.iter().all(|gauge| gauge.len == 0),
            "a freshly created queue is empty"
        );

        drop(bytes_tx);
        drop(snapshot_tx);
        drop(core_tx);
        drop(event_tx);
        drop(wakeup_tx);
        assert!(bytes_rx.is_disconnected());
        // Every gauge reports a disconnected channel as an empty unbounded queue rather than
        // panicking on an upgrade that can no longer succeed.
        let after_close = gauges.sample();
        assert!(
            after_close
                .iter()
                .all(|gauge| gauge.len == 0 && gauge.capacity == 0)
        );
    }

    #[test]
    fn terminal_frame_gate_uses_warp_like_sixty_hz_ceiling() {
        assert_eq!(TERMINAL_FRAME_PERIOD, Duration::from_micros(16_667));
        assert!(TERMINAL_FRAME_PERIOD <= Duration::from_millis(17));
        assert_eq!(TERMINAL_WAKEUP_QUEUE_CAPACITY, 1);
        assert_eq!(SYNCHRONIZED_OUTPUT_WATCHDOG, Duration::from_millis(150));
        assert_eq!(SYNCHRONIZED_OUTPUT_MAX_BUFFER_BYTES, 2 * 1024 * 1024);
    }

    #[test]
    fn reflow_target_follows_only_real_column_changes() {
        let mut applied = 80u16;
        // A genuine column change re-wraps completed history at the new width.
        assert_eq!(reflow_target_after_resize(&mut applied, 120), Some(120));
        assert_eq!(applied, 120);
        // Rows-only and same-width resizes never wake the projection worker.
        assert_eq!(reflow_target_after_resize(&mut applied, 120), None);
        assert_eq!(applied, 120);
        assert_eq!(reflow_target_after_resize(&mut applied, 0), None);
        assert_eq!(applied, 120);
        assert_eq!(reflow_target_after_resize(&mut applied, 90), Some(90));
        assert_eq!(applied, 90);
    }

    #[test]
    fn trusted_scanner_reports_prompt_and_command_boundaries() {
        let session_id = SessionId::new();
        let marker = |event: &str| {
            format!("\x1b]633;Nexus;session={session_id};version=2;shell=bash;event={event}\x1b\\")
                .into_bytes()
        };
        let mut scanner = TrustedCommandBoundaryScanner::new(session_id);
        let prompt = marker("A");
        assert_eq!(
            scanner.lifecycle_offsets(&prompt),
            vec![(prompt.len(), TrustedLifecycleBoundary::PromptStart)]
        );
        let command = marker("C");
        assert_eq!(
            scanner.lifecycle_offsets(&command),
            vec![(command.len(), TrustedLifecycleBoundary::CommandStart)]
        );
        // The public OSC 133 pair is not trusted and must not move either anchor.
        assert!(
            scanner
                .lifecycle_offsets(b"\x1b]133;A\x07\x1b]133;C\x07")
                .is_empty()
        );
    }

    #[test]
    fn trusted_command_boundary_scanner_survives_split_private_osc() {
        let session_id = SessionId::new();
        let marker = format!(
            "\x1b]633;Nexus;session={session_id};version=2;shell=bash;event=C;caps=osc133,osc7,line-clear\x1b\\"
        )
        .into_bytes();
        let split = marker.len() - 3;
        let mut scanner = TrustedCommandBoundaryScanner::new(session_id);
        assert!(scanner.command_start_offsets(&marker[..split]).is_empty());
        assert_eq!(
            scanner.command_start_offsets(&marker[split..]),
            vec![marker.len() - split]
        );

        let foreign = format!(
            "\x1b]633;Nexus;session={};version=2;shell=bash;event=C\x07",
            SessionId::new()
        );
        assert!(scanner.command_start_offsets(foreign.as_bytes()).is_empty());
    }

    #[test]
    fn byte_ordered_command_boundary_keeps_short_output_in_active_surface() {
        let session_id = SessionId::new();
        let surface = TerminalSurfaceHandle::new(
            TerminalDimensions {
                cols: 40,
                rows: 8,
                ..TerminalDimensions::default()
            },
            1_000,
        );
        surface.advance(b"$ ");
        let block_id = BlockId::new();
        let _ = surface.begin_block(block_id);

        let private_c = format!(
            "\x1b]633;Nexus;session={session_id};version=2;shell=bash;event=C;caps=osc133,osc7,line-clear\x1b\\"
        );
        let chunk = format!("pwd\r\n{private_c}\x1b]133;C\x1b\\/root\r\n");
        let mut scanner = TrustedCommandBoundaryScanner::new(session_id);
        advance_terminal_with_lifecycle_boundaries(chunk.as_bytes(), &surface, &mut scanner);

        let frame = surface.frame_for_active_block(100);
        assert!(
            frame
                .lines
                .iter()
                .any(|line| line.plain_text().contains("/root")),
            "trusted C must anchor before same-batch short output: {:?}",
            frame
                .lines
                .iter()
                .map(nexus_domain::StyledLine::plain_text)
                .collect::<Vec<_>>()
        );
        assert!(
            frame
                .lines
                .iter()
                .all(|line| !line.plain_text().contains("pwd")),
            "command echo must remain above the confirmed output boundary"
        );
    }

    /// A command that prints exactly one line (or nothing) must freeze only its body when the
    /// shell coalesces `echo + trusted C + output + trusted D + trusted A + PS1` into one read.
    /// The trusted A anchor recorded by the scanner is the hard boundary; without it `true` and
    /// silent builtins kept the prompt row because the old clamp refused to cross the extent
    /// floor. Repeats exercise the anchor across row drift and both VT engines.
    #[test]
    fn coalesced_one_line_commands_never_freeze_the_prompt_across_repeats() {
        #[allow(unused_mut)]
        let mut engines = vec![nexus_domain::VtEngineKind::Alacritty];
        #[cfg(feature = "vt-ghostty")]
        engines.push(nexus_domain::VtEngineKind::Ghostty);
        let session_id = SessionId::new();
        let commands: [(&str, &str); 4] = [
            ("pwd", "/root"),
            ("whoami", "root"),
            ("hostname", "usknz-4-min"),
            ("true", ""),
        ];
        let marker = |event: &str| {
            format!("\x1b]633;Nexus;session={session_id};version=2;shell=bash;event={event}\x1b\\")
                .into_bytes()
        };
        for engine in engines {
            for (command, output) in commands {
                for repeat in 0..20 {
                    let (writer, _reader) = flume::bounded(8);
                    let surface = TerminalSurfaceHandle::new_budgeted_with_writer_for_engine(
                        TerminalDimensions {
                            cols: 40,
                            rows: 8,
                            ..TerminalDimensions::default()
                        },
                        1_000,
                        usize::MAX,
                        GridBudget::unlimited(),
                        writer,
                        engine,
                    );
                    surface.advance(b"root@usknz-4-min:~# ");
                    let block = BlockId::new();
                    let _ = surface.begin_block(block);

                    let mut chunk = Vec::new();
                    chunk.extend_from_slice(command.as_bytes());
                    chunk.extend_from_slice(b"\r\n");
                    chunk.extend(marker("C"));
                    chunk.extend(b"\x1b]133;C\x1b\\");
                    if !output.is_empty() {
                        chunk.extend_from_slice(output.as_bytes());
                        chunk.extend_from_slice(b"\r\n");
                    }
                    chunk.extend(marker("D"));
                    chunk.extend(b"\x1b]133;D\x1b\\");
                    chunk.extend(marker("A"));
                    chunk.extend(b"\x1b]133;A\x1b\\");
                    chunk.extend_from_slice(b"root@usknz-4-min:~# ");

                    let mut scanner = TrustedCommandBoundaryScanner::new(session_id);
                    advance_terminal_with_lifecycle_boundaries(&chunk, &surface, &mut scanner);
                    let frame = surface.frame_for_completed_block(100, None, false);
                    let plain = frame
                        .lines
                        .iter()
                        .map(|line| line.plain_text().trim_end().to_owned())
                        .collect::<Vec<_>>();
                    let expected: Vec<String> = if output.is_empty() {
                        Vec::new()
                    } else {
                        vec![output.to_owned()]
                    };
                    assert_eq!(
                        plain, expected,
                        "{engine:?} `{command}` repeat {repeat} froze the wrong body"
                    );
                    assert!(
                        plain.iter().all(|line| !line.contains("root@")),
                        "{engine:?} `{command}` repeat {repeat} leaked the prompt: {plain:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn terminal_read_batch_coalesces_without_byte_loss() {
        let (tx, rx) = flume::unbounded();
        tx.send(b"def".to_vec()).unwrap();
        tx.send(b"ghi".to_vec()).unwrap();
        let mut metrics = TerminalPerformanceMetrics::default();
        let batch = coalesce_terminal_reads(b"abc".to_vec(), &rx, &mut metrics);
        assert_eq!(batch.bytes, b"abcdefghi");
        assert_eq!(batch.reads, 3);
        assert_eq!(metrics.pty_reads, 3);
        assert_eq!(metrics.terminal_batches, 1);
        assert_eq!(metrics.terminal_coalesced_reads, 2);
    }

    #[test]
    fn latest_wakeup_keeps_newest_revision_and_strongest_reason() {
        let (tx, rx) = flume::bounded(1);
        tx.send(TerminalWakeup {
            revision: 2,
            reason: TerminalWakeupReason::Output,
        })
        .unwrap();
        assert!(send_latest_wakeup(
            &tx,
            &rx,
            TerminalWakeup {
                revision: 4,
                reason: TerminalWakeupReason::Lifecycle
            },
        ));
        assert_eq!(
            rx.recv().unwrap(),
            TerminalWakeup {
                revision: 4,
                reason: TerminalWakeupReason::Lifecycle
            }
        );
    }

    #[test]
    fn enter_is_carriage_return() {
        assert_eq!(encode_command("pwd", false, false, false), b"pwd\r");
    }

    #[test]
    fn private_submission_prefixes_transport_without_mutating_command_text() {
        assert_eq!(
            encode_command("echo secret", false, true, false),
            b" echo secret\r"
        );
        assert_eq!(
            encode_command(" echo secret", false, true, false),
            b" echo secret\r"
        );
        assert_eq!(
            encode_command("printf 'one\ntwo'", true, true, false),
            b"\x1b[200~ printf 'one\ntwo'\x1b[201~\r"
        );
    }

    #[test]
    fn submission_transport_preserves_utf8_bytes() {
        let command = "uv run summaries /Users/example/Desktop/subtitles/ --label=тест-😀";
        let mut expected = command.as_bytes().to_vec();
        expected.push(b'\r');
        assert_eq!(encode_command(command, false, false, false), expected);

        let mut bracketed = b"\x1b[200~".to_vec();
        bracketed.extend_from_slice(format!("{command}\necho готово").as_bytes());
        bracketed.extend_from_slice(b"\x1b[201~\r");
        assert_eq!(
            encode_command(&format!("{command}\necho готово"), true, false, false),
            bracketed
        );
    }

    #[test]
    fn native_submission_clears_verified_shell_line_before_command_bytes() {
        assert_eq!(
            encode_command("just dev", false, false, true),
            b"\x1b[99;78~just dev\r"
        );
        assert_eq!(encode_empty_prompt(true), b"\x1b[99;78~\r");
        assert_eq!(encode_empty_prompt(false), b"\r");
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
            encode_command("echo one\necho two", true, false, false),
            b"\x1b[200~echo one\necho two\x1b[201~\r"
        );
    }
}
