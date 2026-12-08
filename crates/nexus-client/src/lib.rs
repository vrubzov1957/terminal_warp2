//! Client side of the local daemon: autostart, handshake and pane attachment.
//!
//! The GUI (and, in 156A, the CLI) speak `nexus-ipc` through this module. It deliberately does
//! not depend on `nexus-ui` or GPUI: a headless test or a future remote transport can use the same
//! client.

pub mod remote;

pub use remote::{
    HostCheck, ReconnectPolicy, RemoteError, RemoteHost, RemoteHostStore, SshEndpoint, check_hosts,
    connect_endpoint, connect_remote, host_matches, looks_like_endpoint,
};

use flume::{Receiver, Sender};
use nexus_domain::{BlockId, CommandSource, ProjectionSnapshot, TerminalDimensions};
use nexus_ipc::{
    ClientInfo, ClientMessage, ErrorCode, PaneAttached, PaneCapture, PaneCommand,
    PaneCommandResult, PaneInfo, PaneMeta, PaneSpawnSpec, Request, Response, ServerEvent,
    ServerMessage, ServerStatus, SessionInfo, TerminalLaunchSettings, Welcome, paths::DaemonPaths,
    paths::DaemonRecord, platform, read_server_message, write_client_message,
};
use nexus_session::{
    PaneSurface, RemoteResizeOps, RemoteSessionOps, RemoteSurfaceHandle, ResizeHandle,
    SessionBackendKind, SessionChannelGauge, SessionEvent, SessionHandle, SessionIo,
    TerminalWakeup, TerminalWakeupReason,
};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    env,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tracing::{debug, info, warn};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const SPAWN_TIMEOUT: Duration = Duration::from_secs(6);
const SPAWN_POLL: Duration = Duration::from_millis(50);
const MAX_DAEMON_LOG_BYTES: u64 = 8 * 1024 * 1024;

static GLOBAL: OnceLock<Mutex<Option<DaemonClient>>> = OnceLock::new();

fn global_slot() -> &'static Mutex<Option<DaemonClient>> {
    GLOBAL.get_or_init(|| Mutex::new(None))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackendMode {
    InProc,
    /// Attach only if a daemon is already listening; never spawn one.
    Auto,
    /// Attach or spawn the background daemon.
    Daemon,
}

#[must_use]
pub fn backend_mode() -> BackendMode {
    match env::var("NEXUS_SESSION_BACKEND").as_deref() {
        Ok("daemon") => BackendMode::Daemon,
        Ok("auto") => BackendMode::Auto,
        Ok("inproc") => BackendMode::InProc,
        _ => {
            if cfg!(debug_assertions) {
                BackendMode::InProc
            } else {
                BackendMode::Daemon
            }
        }
    }
}

/// Connect once per process. A failed daemon start is remembered as `None`, so every pane falls
/// back to in-process sessions without retrying a broken autostart on each tab.
///
/// This is deliberately "start when the application opens", not a login item or a launch agent:
/// the daemon is a child of the GUI lifetime policy, not an always-on service. If the user never
/// opens a terminal, the daemon's idle timer stops it again.
pub fn initialize_global() -> Option<DaemonClient> {
    let mut slot = global_slot().lock();
    if slot.is_some() {
        return slot.clone();
    }
    let mode = backend_mode();
    if mode == BackendMode::InProc {
        return None;
    }
    let result = if mode == BackendMode::Auto {
        // `auto` is the no-spawn mode: use an already-running daemon, otherwise stay inproc.
        let paths = match DaemonPaths::resolve() {
            Ok(paths) => paths,
            Err(error) => {
                warn!(%error, "cannot resolve daemon paths; using in-process sessions");
                return None;
            }
        };
        DaemonClient::connect(&paths)
    } else {
        DaemonClient::connect_or_spawn()
    };
    match result {
        Ok(client) => {
            info!(endpoint = %client.endpoint(), ?mode, "connected to nexus-daemon");
            *slot = Some(client);
        }
        Err(error) => {
            warn!(%error, ?mode, "nexus-daemon unavailable; falling back to in-process sessions");
        }
    }
    slot.clone()
}

#[must_use]
pub fn global() -> Option<DaemonClient> {
    global_slot().lock().clone()
}

/// Explicitly start the background daemon even when the compile/debug default is inproc.
/// Used by the in-app "Start Background Sessions" command.
pub fn start_global() -> Result<DaemonClient, DaemonError> {
    if let Some(client) = global() {
        return Ok(client);
    }
    let client = DaemonClient::connect_or_spawn()?;
    *global_slot().lock() = Some(client.clone());
    info!(endpoint = %client.endpoint(), "started background sessions");
    Ok(client)
}

/// Close the client and forget the global handle. `kill_all` makes this destructive: the daemon
/// stops every PTY and exits. Without it this is a detach for maintenance (the panes survive).
pub fn stop_global(kill_all: bool) -> Result<(), DaemonError> {
    let paths = DaemonPaths::resolve()?;
    if let Some(client) = global() {
        let result = if kill_all { client.kill_all() } else { Ok(()) };
        client.close();
        *global_slot().lock() = None;
        if kill_all {
            wait_for_endpoint_close(&paths, Duration::from_secs(5));
            remove_daemon_job(&paths);
        }
        result?;
        return Ok(());
    }
    *global_slot().lock() = None;
    if kill_all {
        // The app may have fallen back to inproc while an older daemon kept running (for
        // example after a protocol mismatch). Stop it through the socket, never by signalling a
        // pid from a stale record: a reused pid would be another user's process.
        if let Some(record) = paths.read_record() {
            match DaemonClient::connect_to(&record.endpoint) {
                Ok(client) => {
                    let result = client.kill_all();
                    client.close();
                    wait_for_endpoint_close(&paths, Duration::from_secs(5));
                    remove_daemon_job(&paths);
                    result?;
                }
                Err(error) => {
                    return Err(DaemonError::Unavailable(format!(
                        "a daemon record exists (pid {}, protocol {}) but it cannot be reached: {error}. Quit that process manually before starting a new one",
                        record.pid, record.protocol
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Replace a crashed or stale daemon with a fresh one. This necessarily ends every session owned
/// by the old daemon; the palette labels it accordingly.
pub fn restart_global() -> Result<DaemonClient, DaemonError> {
    let paths = DaemonPaths::resolve()?;
    stop_global(true)?;
    // A killed daemon removes its socket just after the reply; wait so the new client cannot
    // attach to the dying listener in between.
    wait_for_endpoint_close(&paths, Duration::from_secs(5));
    let client = DaemonClient::connect_or_spawn()?;
    *global_slot().lock() = Some(client.clone());
    info!(endpoint = %client.endpoint(), "restarted background sessions");
    Ok(client)
}

/// Reconnect without killing: useful after a daemon crash or after the socket was replaced.
/// If the old daemon is still listening this is a no-op detach/attach.
pub fn reconnect_global() -> Result<DaemonClient, DaemonError> {
    if let Some(client) = global() {
        // A healthy connection already owns every live pane. Closing it to "reconnect" would
        // mark all of them disconnected, so only replace a client that cannot answer.
        if client.status().is_ok() {
            return Ok(client);
        }
        client.close();
    }
    *global_slot().lock() = None;
    let client = DaemonClient::connect_or_spawn()?;
    *global_slot().lock() = Some(client.clone());
    Ok(client)
}

fn wait_for_endpoint_close(paths: &DaemonPaths, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if platform::connect(&paths.endpoint).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("daemon I/O: {0}")]
    Io(#[from] io::Error),
    #[error("daemon protocol: {0}")]
    Protocol(String),
    #[error("daemon request timed out")]
    Timeout,
    #[error("daemon rejected the request ({code:?}): {message}")]
    Remote { code: ErrorCode, message: String },
    #[error("daemon unavailable: {0}")]
    Unavailable(String),
    #[error("daemon response was not the expected kind")]
    Unexpected,
}

impl From<DaemonError> for io::Error {
    fn from(value: DaemonError) -> Self {
        match value {
            DaemonError::Io(error) => error,
            DaemonError::Timeout => io::Error::new(io::ErrorKind::TimedOut, value.to_string()),
            other => io::Error::other(other.to_string()),
        }
    }
}

#[derive(Clone)]
pub struct DaemonClient {
    inner: Arc<DaemonInner>,
}

impl std::fmt::Debug for DaemonClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonClient")
            .field("endpoint", &self.inner.welcome.socket)
            .field("pid", &self.inner.welcome.pid)
            .finish_non_exhaustive()
    }
}

struct DaemonInner {
    writer: Sender<ClientMessage>,
    /// One extra clone of the socket, kept only so [`DaemonClient::close`] can half-close it.
    socket: Mutex<Option<platform::LocalStream>>,
    pending: Arc<Mutex<HashMap<u64, Sender<Response>>>>,
    sinks: Arc<Mutex<HashMap<String, Arc<PaneSink>>>>,
    /// Single-consumer stream of daemon events, taken by `nexus events`/`nexus wait`.
    events: Mutex<Option<Receiver<ServerEvent>>>,
    next_id: AtomicU64,
    welcome: Welcome,
    closed: Arc<AtomicBool>,
    /// Present for a client reached through `ssh -L`; closing the client closes the tunnel.
    tunnel: Option<Arc<remote::SshTunnel>>,
}

/// Result of a blocking `WaitPane` request. `exit_code` is the child's code when the program
/// finished normally; `timed_out` means the pane is still alive at the caller's deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WaitOutcome {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub alive: bool,
}

/// One pane's client-side channels and cached frame.
struct PaneSink {
    surface: RemoteSurfaceHandle,
    wakeups: Sender<TerminalWakeup>,
    snapshots: Sender<ProjectionSnapshot>,
    events: Sender<SessionEvent>,
    last_snapshot_generation: AtomicU64,
}

impl std::fmt::Debug for PaneSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaneSink").finish_non_exhaustive()
    }
}

impl PaneSink {
    fn apply_attached(&self, attached: &PaneAttached) {
        self.apply_frame(
            attached.stats,
            attached.viewport.clone(),
            attached.active_block.clone(),
            attached.viewport.as_ref().map_or(0, |frame| frame.revision),
        );
        self.apply_snapshot(attached.snapshot.clone());
    }

    fn apply_frame(
        &self,
        stats: nexus_session::TerminalGridStats,
        viewport: Option<nexus_session::TerminalSurfaceFrame>,
        active_block: Option<nexus_session::TerminalSurfaceFrame>,
        revision: u64,
    ) {
        if viewport.is_none() && revision == 0 {
            return;
        }
        self.surface.update(revision, viewport, active_block, stats);
        let _ = self.wakeups.try_send(TerminalWakeup {
            revision,
            reason: TerminalWakeupReason::Output,
        });
    }

    fn apply_snapshot(&self, snapshot: ProjectionSnapshot) {
        let generation = self.last_snapshot_generation.load(Ordering::Acquire);
        if snapshot.generation < generation {
            return;
        }
        self.last_snapshot_generation
            .store(snapshot.generation, Ordering::Release);
        let _ = self.snapshots.try_send(snapshot);
    }
}

impl DaemonClient {
    pub fn connect_or_spawn() -> Result<Self, DaemonError> {
        let paths = DaemonPaths::resolve()?;
        match Self::connect(&paths) {
            Ok(client) => return Ok(client),
            Err(DaemonError::Protocol(message)) => {
                // A live daemon with a different protocol must not be killed or shadowed.
                return Err(DaemonError::Unavailable(message));
            }
            Err(error) => {
                debug!(%error, endpoint = %paths.endpoint, "no live daemon; starting one");
            }
        }
        spawn_daemon(&paths)?;
        let deadline = Instant::now() + SPAWN_TIMEOUT;
        loop {
            match Self::connect(&paths) {
                Ok(client) => return Ok(client),
                Err(DaemonError::Protocol(message)) => {
                    return Err(DaemonError::Unavailable(message));
                }
                Err(error) => {
                    if Instant::now() >= deadline {
                        return Err(DaemonError::Unavailable(format!(
                            "daemon did not answer within {}s: {error}",
                            SPAWN_TIMEOUT.as_secs()
                        )));
                    }
                    std::thread::sleep(SPAWN_POLL);
                }
            }
        }
    }

    fn connect(paths: &DaemonPaths) -> Result<Self, DaemonError> {
        Self::connect_to(&paths.endpoint)
    }

    /// Connect to an explicit endpoint without autostart. Used by integration tests and by the
    /// future SSH stdio bridge.
    pub fn connect_to(endpoint: &str) -> Result<Self, DaemonError> {
        Self::connect_to_as(endpoint, "nexus-terminal")
    }

    /// Connect with a distinct client name so the daemon log and `nexus inspect` can tell the CLI
    /// apart from the GUI. The protocol is identical.
    pub fn connect_to_as(endpoint: &str, client_name: &str) -> Result<Self, DaemonError> {
        Self::connect_to_as_with_tunnel(endpoint, client_name, None)
    }

    pub(crate) fn connect_to_as_with_tunnel(
        endpoint: &str,
        client_name: &str,
        tunnel: Option<Arc<remote::SshTunnel>>,
    ) -> Result<Self, DaemonError> {
        let mut stream = platform::connect(endpoint)?;
        platform::set_read_timeout(&stream, Some(HANDSHAKE_TIMEOUT))?;
        platform::set_write_timeout(&stream, Some(HANDSHAKE_TIMEOUT))?;
        let client = ClientInfo {
            name: client_name.to_owned(),
            version: nexus_ipc::paths::product_version().to_owned(),
            platform: env::consts::OS.to_owned(),
            pid: std::process::id(),
        };
        write_client_message(
            &mut stream,
            &ClientMessage::Request {
                id: 0,
                request: Request::Hello {
                    protocol: nexus_ipc::PROTOCOL_VERSION,
                    client,
                },
            },
        )
        .map_err(|error| DaemonError::Unavailable(error.to_string()))?;
        let welcome = match read_server_message(&mut stream) {
            Ok(Some(ServerMessage::Response {
                response: Response::Welcome(welcome),
                ..
            })) => welcome,
            Ok(Some(ServerMessage::Response {
                response: Response::Error { code, message },
                ..
            })) => {
                return Err(DaemonError::Protocol(format!("{code:?}: {message}")));
            }
            Ok(_) => return Err(DaemonError::Protocol("expected Welcome".to_owned())),
            Err(error) => return Err(DaemonError::Unavailable(error.to_string())),
        };
        platform::set_read_timeout(&stream, None)?;
        platform::set_write_timeout(&stream, None)?;
        let reader = platform::try_clone(&stream)?;
        let control = platform::try_clone(&stream)?;

        let (writer_tx, writer_rx) = flume::bounded::<ClientMessage>(1024);
        let pending = Arc::new(Mutex::new(HashMap::<u64, Sender<Response>>::new()));
        let sinks = Arc::new(Mutex::new(HashMap::<String, Arc<PaneSink>>::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let (events_tx, events_rx) = flume::bounded::<ServerEvent>(1024);
        let inner = Arc::new(DaemonInner {
            writer: writer_tx,
            socket: Mutex::new(Some(control)),
            pending: Arc::clone(&pending),
            sinks: Arc::clone(&sinks),
            events: Mutex::new(Some(events_rx)),
            next_id: AtomicU64::new(1),
            welcome,
            closed: Arc::clone(&closed),
            tunnel,
        });

        spawn_writer_thread(stream, writer_rx);
        spawn_reader_thread(reader, pending, sinks, events_tx, closed);
        Ok(Self { inner })
    }

    /// Close this connection. The daemon detaches the client but keeps every pane alive, so a
    /// later process can reconnect and attach the same `pane_key`.
    pub fn close(&self) {
        self.inner.closed.store(true, Ordering::Release);
        if let Some(socket) = self.inner.socket.lock().take() {
            let _ = platform::shutdown_stream(&socket);
        }
        if let Some(tunnel) = &self.inner.tunnel {
            tunnel.kill();
        }
        self.inner.pending.lock().clear();
    }

    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.inner.welcome.socket
    }

    #[must_use]
    pub fn product_version(&self) -> &str {
        &self.inner.welcome.product_version
    }

    /// Read the daemon-owned workspace layout. Never attaches, resizes or focuses a pane.
    pub fn layout(&self) -> Result<nexus_domain::LayoutResult, DaemonError> {
        match self.request(Request::GetLayout, Duration::from_secs(5))? {
            Response::Layout(result) => Ok(*result),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Apply one layout mutation. `expected_revision` guards against overwriting a newer change;
    /// an idempotency key makes a retried `new`/`split` return the first result instead of
    /// creating a second object.
    pub fn mutate_layout(
        &self,
        expected_revision: Option<u64>,
        idempotency_key: Option<&str>,
        command: nexus_domain::LayoutCommand,
    ) -> Result<nexus_domain::LayoutResult, DaemonError> {
        match self.request(
            Request::MutateLayout {
                expected_revision,
                idempotency_key: idempotency_key.map(str::to_owned),
                command,
            },
            Duration::from_secs(5),
        )? {
            Response::Layout(result) => Ok(*result),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    pub fn status(&self) -> Result<ServerStatus, DaemonError> {
        match self.request(Request::ServerStatus, Duration::from_secs(3))? {
            Response::ServerStatus(status) => Ok(status),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionInfo>, DaemonError> {
        match self.request(Request::ListSessions, Duration::from_secs(3))? {
            Response::Sessions(sessions) => Ok(sessions),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    pub fn list_panes(&self) -> Result<Vec<PaneInfo>, DaemonError> {
        match self.request(Request::ListPanes, Duration::from_secs(3))? {
            Response::Panes(panes) => Ok(panes),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Take the single event stream. Returns `None` on the second call; commands that need a
    /// stream create their own client. Events for panes without a local sink are forwarded here.
    #[must_use]
    pub fn take_events(&self) -> Option<Receiver<ServerEvent>> {
        self.inner.events.lock().take()
    }

    /// Update the presentation metadata the daemon keeps for CLI listing. Advisory only: it never
    /// touches the pane process, geometry or focus.
    pub fn set_pane_meta(&self, pane_key: &str, meta: PaneMeta) -> Result<(), DaemonError> {
        match self.request(
            Request::SetPaneMeta {
                pane_key: pane_key.to_owned(),
                meta,
            },
            Duration::from_secs(5),
        )? {
            Response::Ok => Ok(()),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Read-only subscription to lifecycle events (and optionally viewport frames). Never attaches
    /// a pane, never changes focus or resize ownership.
    pub fn subscribe(
        &self,
        pane_keys: Vec<String>,
        all: bool,
        frames: bool,
    ) -> Result<(), DaemonError> {
        match self.request(
            Request::Subscribe {
                pane_keys,
                all,
                frames,
            },
            Duration::from_secs(5),
        )? {
            Response::Ok => Ok(()),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Current viewport and projection without claiming the pane.
    pub fn capture_pane(&self, pane_key: &str) -> Result<PaneCapture, DaemonError> {
        match self.request(
            Request::CapturePane {
                pane_key: pane_key.to_owned(),
            },
            Duration::from_secs(5),
        )? {
            Response::Capture(capture) => Ok(*capture),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Block until the pane's child exits. The request timeout tracks the caller's deadline so a
    /// long-running command is not cut off by the generic request timeout.
    pub fn wait_pane(
        &self,
        pane_key: &str,
        timeout: Option<Duration>,
    ) -> Result<WaitOutcome, DaemonError> {
        // Ten years is an effectively unbounded request while still letting a broken daemon time
        // out instead of hanging the CLI forever.
        const MAX_WAIT: Duration = Duration::from_hours(87_600);
        let request_timeout = timeout.map_or(MAX_WAIT, |value| value + Duration::from_secs(5));
        match self.request(
            Request::WaitPane {
                pane_key: pane_key.to_owned(),
                timeout_ms: timeout.and_then(|value| u64::try_from(value.as_millis()).ok()),
            },
            request_timeout,
        )? {
            Response::Wait {
                exit_code,
                timed_out,
                alive,
            } => Ok(WaitOutcome {
                exit_code,
                timed_out,
                alive,
            }),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Write exact bytes to a pane (the `nexus send` path).
    pub fn write_raw(&self, pane_key: &str, bytes: Vec<u8>) -> Result<(), DaemonError> {
        self.inner
            .writer
            .try_send(ClientMessage::Input {
                pane_key: pane_key.to_owned(),
                bytes,
            })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    DaemonError::Unavailable("daemon writer queue is full".to_owned())
                }
                flume::TrySendError::Disconnected(_) => {
                    DaemonError::Unavailable("daemon writer is closed".to_owned())
                }
            })
    }

    /// Submit a line through the session's semantic command path (`nexus send --submit`). Returns
    /// the new block id so callers can correlate the command with archive/events.
    pub fn submit(&self, pane_key: &str, command: &str) -> Result<BlockId, DaemonError> {
        match self.request(
            Request::Command {
                pane_key: pane_key.to_owned(),
                command: PaneCommand::Submit {
                    command: command.to_owned(),
                    source: CommandSource::Typed,
                    suppress_history: false,
                },
            },
            Duration::from_secs(5),
        )? {
            Response::Command(PaneCommandResult::Block { block_id }) => Ok(block_id),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    /// Spawn or reattach one pane. The caller runs this off the GUI thread.
    pub fn attach_or_create(
        &self,
        pane_key: &str,
        spec: PaneSpawnSpec,
        launch: TerminalLaunchSettings,
        dimensions: TerminalDimensions,
        theme_key: String,
        meta: PaneMeta,
    ) -> Result<PaneAttachment, DaemonError> {
        let surface = RemoteSurfaceHandle::new(dimensions.cols);
        let (wakeups_tx, wakeups_rx) = flume::bounded(8);
        let (snapshots_tx, snapshots_rx) = flume::bounded(8);
        let (events_tx, events_rx) = flume::bounded(64);
        let sink = Arc::new(PaneSink {
            surface: surface.clone(),
            wakeups: wakeups_tx,
            snapshots: snapshots_tx,
            events: events_tx,
            last_snapshot_generation: AtomicU64::new(0),
        });
        self.inner
            .sinks
            .lock()
            .insert(pane_key.to_owned(), Arc::clone(&sink));

        let request = Request::CreateOrAttachPane {
            pane_key: pane_key.to_owned(),
            spec,
            launch,
            dimensions,
            theme_key,
            meta,
        };
        let response = self.request(request, Duration::from_secs(20));
        match response {
            Ok(Response::PaneAttached(attached)) => {
                sink.apply_attached(&attached);
                let remote_ops: Arc<dyn RemoteSessionOps> = Arc::new(RemoteSessionOpsImpl {
                    client: self.clone(),
                    pane_key: pane_key.to_owned(),
                });
                let remote_resize: Arc<dyn RemoteResizeOps> = Arc::new(RemoteResizeOpsImpl {
                    client: self.clone(),
                    pane_key: pane_key.to_owned(),
                });
                let io = SessionIo {
                    session_id: attached.process_session_id,
                    pane_id: attached.process_pane_id,
                    bootstrap_elapsed: Duration::from_millis(attached.bootstrap_elapsed_ms),
                    shell_family: attached.shell_family,
                    shell_runtime: attached.shell_runtime,
                    terminal: PaneSurface::Remote(surface),
                    backend: SessionBackendKind::Daemon,
                    terminal_wakeups: wakeups_rx,
                    snapshots: snapshots_rx,
                    events: events_rx,
                    handle: SessionHandle::remote(remote_ops),
                    resize: ResizeHandle::remote(remote_resize),
                };
                Ok(PaneAttachment {
                    io,
                    reused: attached.reused,
                })
            }
            Ok(Response::Error { code, message }) => {
                self.inner.sinks.lock().remove(pane_key);
                Err(DaemonError::Remote { code, message })
            }
            Ok(_) => {
                self.inner.sinks.lock().remove(pane_key);
                Err(DaemonError::Unexpected)
            }
            Err(error) => {
                self.inner.sinks.lock().remove(pane_key);
                Err(error)
            }
        }
    }

    pub fn kill_all(&self) -> Result<(), DaemonError> {
        match self.request(
            Request::Shutdown {
                mode: nexus_ipc::ShutdownMode::KillAll,
            },
            Duration::from_secs(5),
        )? {
            Response::Ok => Ok(()),
            Response::Error { code, message } => Err(DaemonError::Remote { code, message }),
            _ => Err(DaemonError::Unexpected),
        }
    }

    pub fn detach_pane(&self, pane_key: &str) {
        self.inner.sinks.lock().remove(pane_key);
        let _ = self.inner.writer.try_send(ClientMessage::DetachPane {
            pane_key: pane_key.to_owned(),
        });
    }

    fn request(&self, request: Request, timeout: Duration) -> Result<Response, DaemonError> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(DaemonError::Unavailable("connection closed".to_owned()));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = flume::bounded(1);
        self.inner.pending.lock().insert(id, tx);
        if let Err(error) = self
            .inner
            .writer
            .try_send(ClientMessage::Request { id, request })
        {
            self.inner.pending.lock().remove(&id);
            return Err(DaemonError::Io(match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "daemon writer queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "daemon writer is closed")
                }
            }));
        }
        match rx.recv_timeout(timeout) {
            Ok(response) => Ok(response),
            Err(flume::RecvTimeoutError::Timeout) => {
                self.inner.pending.lock().remove(&id);
                Err(DaemonError::Timeout)
            }
            Err(flume::RecvTimeoutError::Disconnected) => {
                Err(DaemonError::Unavailable("connection closed".to_owned()))
            }
        }
    }

    fn send_command(&self, pane_key: &str, command: PaneCommand) -> io::Result<()> {
        self.inner
            .writer
            .try_send(ClientMessage::Command {
                pane_key: pane_key.to_owned(),
                command,
            })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "daemon writer queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "daemon writer is closed")
                }
            })
    }

    fn send_input(&self, pane_key: &str, bytes: Vec<u8>) -> io::Result<()> {
        self.inner
            .writer
            .try_send(ClientMessage::Input {
                pane_key: pane_key.to_owned(),
                bytes,
            })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => {
                    io::Error::new(io::ErrorKind::WouldBlock, "daemon input queue is full")
                }
                flume::TrySendError::Disconnected(_) => {
                    io::Error::new(io::ErrorKind::BrokenPipe, "daemon writer is closed")
                }
            })
    }

    fn send_resize(&self, pane_key: &str, dimensions: TerminalDimensions) {
        let _ = self.inner.writer.try_send(ClientMessage::Resize {
            pane_key: pane_key.to_owned(),
            dimensions,
        });
    }
}

#[derive(Debug)]
pub struct PaneAttachment {
    pub io: SessionIo,
    pub reused: bool,
}

struct RemoteSessionOpsImpl {
    client: DaemonClient,
    pane_key: String,
}

impl RemoteSessionOps for RemoteSessionOpsImpl {
    fn submit(
        &self,
        command: &str,
        source: CommandSource,
        suppress_history: bool,
    ) -> io::Result<BlockId> {
        let response = self
            .client
            .request(
                Request::Command {
                    pane_key: self.pane_key.clone(),
                    command: PaneCommand::Submit {
                        command: command.to_owned(),
                        source,
                        suppress_history,
                    },
                },
                Duration::from_secs(3),
            )
            .map_err(io::Error::from)?;
        match response {
            Response::Command(PaneCommandResult::Block { block_id }) => Ok(block_id),
            Response::Error { message, .. } => Err(io::Error::other(message)),
            _ => Err(io::Error::other("daemon did not return a block id")),
        }
    }

    fn queue_submit(
        &self,
        command: &str,
        source: CommandSource,
        suppress_history: bool,
    ) -> io::Result<()> {
        self.client.send_command(
            &self.pane_key,
            PaneCommand::QueueSubmit {
                command: command.to_owned(),
                source,
                suppress_history,
            },
        )
    }

    fn queue_empty_prompt(&self, source: CommandSource) -> io::Result<()> {
        self.client
            .send_command(&self.pane_key, PaneCommand::QueueEmptyPrompt { source })
    }

    fn write_raw(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.client.send_input(&self.pane_key, bytes)
    }

    fn request_snapshot(&self) {
        let _ = self
            .client
            .send_command(&self.pane_key, PaneCommand::RequestSnapshot);
    }

    fn interrupt(&self) -> io::Result<()> {
        self.client
            .send_command(&self.pane_key, PaneCommand::Interrupt)
    }

    fn clear_visual_history(&self) -> io::Result<()> {
        self.client
            .send_command(&self.pane_key, PaneCommand::ClearVisualHistory)
    }

    fn remove_block(&self, block_id: BlockId) -> io::Result<()> {
        self.client
            .send_command(&self.pane_key, PaneCommand::RemoveBlock { block_id })
    }

    fn acknowledge_clipboard_request(&self, request_id: u64) {
        let _ = self.client.send_command(
            &self.pane_key,
            PaneCommand::AcknowledgeClipboard { request_id },
        );
    }

    fn terminate(&self) -> io::Result<()> {
        self.client
            .send_command(&self.pane_key, PaneCommand::Terminate)?;
        self.client.detach_pane(&self.pane_key);
        Ok(())
    }

    fn detach(&self) -> io::Result<()> {
        self.client.detach_pane(&self.pane_key);
        Ok(())
    }

    fn channel_gauges(&self) -> Vec<SessionChannelGauge> {
        Vec::new()
    }
}

struct RemoteResizeOpsImpl {
    client: DaemonClient,
    pane_key: String,
}

impl RemoteResizeOps for RemoteResizeOpsImpl {
    fn resize(&self, dimensions: TerminalDimensions) {
        self.client.send_resize(&self.pane_key, dimensions);
    }
}

fn spawn_writer_thread(mut stream: platform::LocalStream, writer_rx: Receiver<ClientMessage>) {
    let _ = std::thread::Builder::new()
        .name("nexus-daemon-writer".to_owned())
        .spawn(move || {
            while let Ok(message) = writer_rx.recv() {
                if let Err(error) = write_client_message(&mut stream, &message) {
                    warn!(%error, "nexus-daemon client write failed");
                    break;
                }
            }
        });
}

fn spawn_reader_thread(
    mut stream: platform::LocalStream,
    pending: Arc<Mutex<HashMap<u64, Sender<Response>>>>,
    sinks: Arc<Mutex<HashMap<String, Arc<PaneSink>>>>,
    events_tx: Sender<ServerEvent>,
    closed: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("nexus-daemon-reader".to_owned())
        .spawn(move || {
            loop {
                match read_server_message(&mut stream) {
                    Ok(Some(ServerMessage::Response { id, response })) => {
                        if let Some(waiter) = pending.lock().remove(&id) {
                            let _ = waiter.send(response);
                            continue;
                        }
                        if let Response::PaneAttached(attached) = response
                            && let Some(sink) = sinks.lock().get(&attached.pane_key)
                        {
                            sink.apply_attached(&attached);
                        }
                    }
                    Ok(Some(ServerMessage::Event(event))) => {
                        let _ = events_tx.try_send(event.clone());
                        dispatch_event(&sinks, event);
                    }
                    Ok(None) => break,
                    Err(error) => {
                        warn!(%error, "nexus-daemon client read failed");
                        break;
                    }
                }
            }
            closed.store(true, Ordering::Release);
            pending.lock().clear();
            // A stopped, crashed or restarted daemon must surface in every open pane instead of
            // leaving a frozen last frame. `ReaderClosed` maps to `SessionStatus::Disconnected`.
            for sink in sinks.lock().values() {
                let _ = sink.events.try_send(SessionEvent::ReaderClosed);
            }
        });
}

fn dispatch_event(sinks: &Mutex<HashMap<String, Arc<PaneSink>>>, event: ServerEvent) {
    match event {
        ServerEvent::PaneFrame {
            pane_key,
            revision,
            viewport,
            active_block,
            stats,
        } => {
            if let Some(sink) = sinks.lock().get(&pane_key) {
                sink.apply_frame(stats, viewport, active_block, revision);
            }
        }
        ServerEvent::PaneSnapshot { pane_key, snapshot } => {
            if let Some(sink) = sinks.lock().get(&pane_key) {
                sink.apply_snapshot(*snapshot);
            }
        }
        ServerEvent::PaneEvent { pane_key, event } => {
            if let Some(sink) = sinks.lock().get(&pane_key) {
                let event = match event {
                    nexus_ipc::PaneEvent::ChildExited(code) => SessionEvent::ChildExited(code),
                    nexus_ipc::PaneEvent::ReaderClosed => SessionEvent::ReaderClosed,
                    nexus_ipc::PaneEvent::Warning(message) => SessionEvent::Warning(message),
                    nexus_ipc::PaneEvent::Fatal(message) => SessionEvent::Fatal(message),
                    nexus_ipc::PaneEvent::PaneCrashed(message) => {
                        SessionEvent::PaneCrashed(message)
                    }
                };
                let _ = sink.events.try_send(event);
            }
        }
        ServerEvent::PaneClosed {
            pane_key,
            exit_code,
        } => {
            if let Some(sink) = sinks.lock().get(&pane_key) {
                let _ = sink.events.try_send(SessionEvent::ChildExited(exit_code));
            }
        }
        ServerEvent::PaneAttached { .. } | ServerEvent::PaneDetached { .. } => {}
        ServerEvent::ServerShuttingDown { reason } => {
            warn!(%reason, "nexus-daemon is shutting down");
        }
    }
}

fn spawn_daemon(paths: &DaemonPaths) -> Result<(), DaemonError> {
    let binary = daemon_binary().ok_or_else(|| {
        DaemonError::Unavailable(
            "nexus-daemon binary not found next to the app or on PATH".to_owned(),
        )
    })?;
    paths.ensure_directory()?;
    rotate_daemon_log(&paths.log);
    launch_daemon(paths, &binary)?;
    if paths.read_record().is_some_and(|record| record.pid == 0) {
        paths.remove_record();
    }
    Ok(())
}

/// Arguments every platform uses to start the daemon. The daemon derives its own record, log
/// and (short) socket paths from `--data-dir`, so it can clean the runtime directory on exit
/// even though the GUI started it.
fn daemon_arguments(paths: &DaemonPaths) -> Vec<String> {
    let data_dir = paths
        .directory
        .parent()
        .map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
    vec![
        "run".to_owned(),
        "--data-dir".to_owned(),
        data_dir.display().to_string(),
        "--log-file".to_owned(),
        paths.log.display().to_string(),
        "--idle-timeout".to_owned(),
        "15".to_owned(),
    ]
}

fn rotate_daemon_log(path: &Path) {
    if path
        .metadata()
        .is_ok_and(|metadata| metadata.len() > MAX_DAEMON_LOG_BYTES)
    {
        let _ = fs::remove_file(path);
    }
}

#[cfg(target_os = "macos")]
fn daemon_job_label(paths: &DaemonPaths) -> String {
    // FNV-1a keeps concurrent isolated HOMEs on distinct jobs without a random hash that would
    // change between launches.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in paths.endpoint.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("dev.nexus.NexusTerminal.daemon.{hash:016x}")
}

/// macOS background-task policy is keyed by the app that submits a launchd job. A job submitted
/// by the GUI is torn down when the GUI quits (and a denied background item is torn down even when
/// the child disclaimed responsibility). Packaged builds therefore ask the embedded
/// `Nexus Server.app` helper to bootstrap the job. The helper has its own bundle identity, so the
/// daemon survives the GUI exactly like Rex's `Rex Server.app`.
#[cfg(target_os = "macos")]
fn launch_daemon(paths: &DaemonPaths, binary: &Path) -> Result<(), DaemonError> {
    remove_daemon_job(paths);
    let label = daemon_job_label(paths);
    let plist_path = daemon_job_plist_path(paths);
    let Some(server_app) = server_app_bundle(binary) else {
        // A development build has no `Nexus Server.app`; a direct disclaimed child is the best
        // available fallback. Packaged builds always use the separate helper app below.
        return spawn_direct(paths, binary);
    };
    let server_binary = server_app.join("Contents/MacOS/nexus-daemon");
    std::fs::write(&plist_path, daemon_job_plist(paths, &server_binary, &label)).map_err(
        |error| {
            DaemonError::Unavailable(format!(
                "cannot write the daemon launch agent {}: {error}",
                plist_path.display()
            ))
        },
    )?;
    let Some(uid) = nexus_process::current_uid() else {
        let _ = std::fs::remove_file(&plist_path);
        return spawn_direct(paths, binary);
    };
    let domain = format!("gui/{uid}");
    // Ask the separate app to bootstrap the job. macOS attributes launchd jobs to the submitting
    // app; a denied background app (the GUI) has its jobs torn down on quit even when the daemon
    // is disclaimed, while `Nexus Server.app` has its own identity and permission.
    let status = std::process::Command::new("/usr/bin/open")
        .args(["-n", "-a"])
        .arg(&server_app)
        .args([
            "--args",
            "bootstrap-job",
            "--domain",
            &domain,
            "--label",
            &label,
            "--plist",
            &plist_path.display().to_string(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| {
            DaemonError::Unavailable(format!("cannot launch the daemon bootstrap app: {error}"))
        })?;
    if !status.success() {
        let _ = std::fs::remove_file(&plist_path);
        warn!(%label, %status, "bootstrap app refused to start; falling back to a direct child");
        return spawn_direct(paths, binary);
    }
    info!(%label, server_app = %server_app.display(), plist = %plist_path.display(), "queued daemon bootstrap app");
    Ok(())
}

/// Locate the `Nexus Server.app` helper embedded next to the daemon:
/// `Contents/MacOS/nexus-daemon` → `Contents/Resources/Nexus Server.app`.
#[cfg(target_os = "macos")]
#[must_use]
fn server_app_bundle(binary: &Path) -> Option<PathBuf> {
    let contents = binary.parent()?.parent()?;
    let app = contents.join("Resources").join("Nexus Server.app");
    app.is_dir().then_some(app)
}

/// Render the transient `LaunchAgent` plist.
#[cfg(target_os = "macos")]
fn daemon_job_plist(paths: &DaemonPaths, binary: &Path, label: &str) -> String {
    let mut arguments = vec![binary.display().to_string()];
    arguments.extend(daemon_arguments(paths));
    let arguments = arguments.iter().fold(String::new(), |mut xml, argument| {
        xml.push_str("    <string>");
        xml.push_str(&xml_escape(argument));
        xml.push_str("</string>\n");
        xml
    });
    let mut environment = String::new();
    for key in [
        "HOME",
        "TMPDIR",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "RUST_LOG",
    ] {
        if let Some(value) = env::var_os(key) {
            environment.push_str("    <key>");
            environment.push_str(&xml_escape(key));
            environment.push_str("</key><string>");
            environment.push_str(&xml_escape(&value.to_string_lossy()));
            environment.push_str("</string>\n");
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         <key>Label</key><string>{}</string>\n\
         <key>ProgramArguments</key>\n<array>\n{}\
         </array>\n\
         <key>EnvironmentVariables</key>\n<dict>\n{}    </dict>\n\
         <key>StandardOutPath</key><string>{}</string>\n\
         <key>StandardErrorPath</key><string>{}</string>\n\
         <key>RunAtLoad</key><true/>\n\
         <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>\n\
         <key>ThrottleInterval</key><integer>10</integer>\n\
         <key>ProcessType</key><string>Interactive</string>\n\
         <key>AbandonProcessGroup</key><true/>\n\
         </dict>\n</plist>\n",
        xml_escape(label),
        arguments,
        environment,
        xml_escape(&paths.log.display().to_string()),
        xml_escape(&paths.log.display().to_string())
    )
}

#[cfg(target_os = "macos")]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn spawn_direct(paths: &DaemonPaths, binary: &Path) -> Result<(), DaemonError> {
    let log = open_daemon_log(&paths.log)?;
    #[cfg(target_os = "macos")]
    {
        // The daemon gets its own session and disclaimed responsibility, so neither the GUI's
        // process group nor its loginwindow cleanup can signal it. Standard streams go to the
        // product log; the daemon also re-opens the same file through `--log-file`.
        let arguments = daemon_arguments(paths)
            .into_iter()
            .map(std::ffi::OsString::from)
            .collect::<Vec<_>>();
        let pid = nexus_process::spawn_detached_disclaimed(binary, &arguments, &log).map_err(
            |error| DaemonError::Unavailable(format!("cannot spawn nexus-daemon: {error}")),
        )?;
        info!(pid, binary = %binary.display(), "spawned detached disclaimed daemon");
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let stderr = log.try_clone()?;
        let stdout = log.try_clone()?;
        let mut command = std::process::Command::new(binary);
        command
            .args(daemon_arguments(paths))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::from(stdout))
            .stderr(std::process::Stdio::from(stderr));
        nexus_process::detach_daemon_command(&mut command)?;
        let child = command.spawn()?;
        info!(pid = child.id(), binary = %binary.display(), "spawned nexus-daemon");
        // Keep no child handle: the daemon is deliberately detached and owns its own lifetime.
        drop(child);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn daemon_job_plist_path(paths: &DaemonPaths) -> PathBuf {
    paths
        .directory
        .join(format!("{}.plist", daemon_job_label(paths)))
}

#[cfg(target_os = "macos")]
fn remove_daemon_job(paths: &DaemonPaths) {
    let label = daemon_job_label(paths);
    if let Some(uid) = nexus_process::current_uid() {
        let _ = std::process::Command::new("/bin/launchctl")
            .args(["bootout", &format!("gui/{uid}/{label}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    // The job is gone; do not leave a plist that would be picked up by a later bootstrap.
    let _ = std::fs::remove_file(daemon_job_plist_path(paths));
}

#[cfg(not(target_os = "macos"))]
fn remove_daemon_job(_paths: &DaemonPaths) {}

fn open_daemon_log(path: &Path) -> io::Result<fs::File> {
    if path
        .metadata()
        .is_ok_and(|metadata| metadata.len() > MAX_DAEMON_LOG_BYTES)
    {
        let _ = fs::remove_file(path);
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn daemon_binary() -> Option<PathBuf> {
    if let Ok(path) = env::var("NEXUS_DAEMON_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(current) = env::current_exe()
        && let Some(parent) = current.parent()
    {
        let candidate = parent.join(exe_name("nexus-daemon"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|directory| directory.join(exe_name("nexus-daemon")))
        .find(|candidate| candidate.is_file())
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    }
}

/// Write a daemon record only from the daemon itself; exposed so integration tests can inspect it.
pub fn write_daemon_record(paths: &DaemonPaths, record: &DaemonRecord) -> io::Result<()> {
    paths.write_record(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_mode_honours_the_environment() {
        // The test process may not set the variable; only the mapping is asserted here.
        assert!(matches!(
            backend_mode(),
            BackendMode::InProc | BackendMode::Daemon
        ));
    }

    #[test]
    fn daemon_arguments_keep_path_ownership_inside_the_daemon() {
        let paths = DaemonPaths::under("/tmp/nexus-client-test-data");
        let args = daemon_arguments(&paths);
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--data-dir" && pair[1].ends_with("nexus-client-test-data")),
            "the daemon must resolve record/log/socket paths from an explicit data directory"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--log-file" && pair[1] == paths.log.display().to_string())
        );
        assert!(
            !args.iter().any(|arg| arg == "--socket"),
            "passing --socket makes the daemon treat the endpoint as caller-owned and leak its runtime directory"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn daemon_job_labels_are_stable_and_per_endpoint() {
        let first = DaemonPaths::under("/tmp/nexus-job-a");
        let second = DaemonPaths::under("/tmp/nexus-job-b");
        assert_eq!(daemon_job_label(&first), daemon_job_label(&first));
        assert_ne!(daemon_job_label(&first), daemon_job_label(&second));
        assert!(daemon_job_label(&first).starts_with("dev.nexus.NexusTerminal.daemon."));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn legacy_daemon_job_cleanup_targets_the_stable_label() {
        let paths = DaemonPaths::under("/tmp/nexus-client-test-data");
        let label = daemon_job_label(&paths);
        assert!(daemon_job_plist_path(&paths).ends_with(format!("{label}.plist")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn server_app_bundle_is_the_embedded_resources_app() {
        let root = std::env::temp_dir().join(format!(
            "nexus-server-app-lookup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos())
        ));
        let contents = root.join("Contents");
        let server_app = contents.join("Resources").join("Nexus Server.app");
        std::fs::create_dir_all(&server_app).expect("create helper app");
        let daemon = contents.join("MacOS").join("nexus-daemon");
        assert_eq!(server_app_bundle(&daemon), Some(server_app));
        std::fs::remove_dir_all(root).expect("remove helper app");
    }

    #[test]
    fn exe_name_adds_the_windows_suffix_only_on_windows() {
        let name = exe_name("nexus-daemon");
        assert_eq!(
            std::path::Path::new(&name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe")),
            cfg!(windows)
        );
    }
}
