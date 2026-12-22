//! Local Nexus daemon: PTY, VT model and archive ownership.
//!
//! The daemon contains no GPUI/AppKit code. It owns one `SessionIo` per pane, broadcasts
//! `TerminalSurfaceFrame`/`ProjectionSnapshot` values to subscribed clients, and keeps running
//! after the GUI disconnects. The protocol lives in `nexus-ipc`; the transport is a Unix socket
//! (Windows named pipe is compile-gated in `nexus-ipc::platform`).

use flume::{Receiver, Sender};
use nexus_activity::SessionTopologyStore;
use nexus_domain::{
    AppConfig, BlockRecord, BlockStatus, PaneId, PaneKind, ProjectionSnapshot, SessionId,
    SessionStatus, TerminalDimensions,
};
use nexus_ipc::{
    CONTROL_API_VERSION, ClientMessage, ControlAction, ControlReply, ErrorCode, PaneAttached,
    PaneCapture, PaneCommand, PaneCommandResult, PaneEvent, PaneInfo, PaneMeta, PaneSpawnSpec,
    Request, Response, ServerEvent, ServerMessage, ServerStatus, SessionInfo, ShutdownMode,
    TerminalLaunchSettings, Welcome,
    paths::{DaemonPaths, DaemonRecord, now_unix_ms, product_version},
    platform, read_client_message, write_server_message,
};
use nexus_session::{
    PaneSurface, SessionEvent, SessionHandle, SessionIo, SessionManager, ShellProfile,
    TerminalGridStats, TerminalSurfaceFrame, TerminalSurfaceHandle,
};
use parking_lot::{Condvar, Mutex, RwLock};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tracing::{debug, info, warn};

mod layout;

/// The daemon's terminal protocol. A debug-only override lets the lifecycle tests run a real
/// daemon that speaks an older protocol, so replacement is exercised end to end without keeping
/// an old binary around.
fn daemon_protocol() -> u32 {
    #[cfg(debug_assertions)]
    if let Some(value) = std::env::var("NEXUS_DAEMON_PROTOCOL_OVERRIDE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
    {
        return value;
    }
    nexus_ipc::PROTOCOL_VERSION
}

struct PaneHost {
    key: String,
    session_id: SessionId,
    pane_id: PaneId,
    shell_family: nexus_domain::ShellFamily,
    shell_runtime: nexus_domain::ShellRuntime,
    bootstrap_elapsed_ms: u64,
    pane_kind: PaneKind,
    meta: RwLock<PaneMeta>,
    dimensions: RwLock<TerminalDimensions>,
    handle: SessionHandle,
    resize: nexus_session::ResizeHandle,
    surface: TerminalSurfaceHandle,
    max_live_lines: usize,
    latest_viewport: RwLock<Option<TerminalSurfaceFrame>>,
    latest_active: RwLock<Option<TerminalSurfaceFrame>>,
    latest_stats: RwLock<TerminalGridStats>,
    latest_snapshot: RwLock<ProjectionSnapshot>,
    /// Cold history loaded from the session topology when this pane had no live PTY. The daemon,
    /// not the GUI, owns this merge so a reattached client renders the server's authoritative
    /// state. The field is empty for a pane that was created fresh or reused while alive.
    restored_snapshot: RwLock<Option<ProjectionSnapshot>>,
    alive: AtomicBool,
    /// Last child exit code, retained after `alive` turns false so `nexus wait` can report it even
    /// when it starts after the command already finished.
    last_exit: RwLock<Option<i32>>,
    /// Exit notification pair: `exit_signal` is notified whenever `alive`/`last_exit` change, so
    /// `WaitPane` does not poll the pane every 50 ms while holding a worker thread.
    exit_lock: Mutex<()>,
    exit_signal: Condvar,
    attached: Mutex<HashSet<u64>>,
    owner: Mutex<Option<u64>>,
}

impl PaneHost {
    fn refresh_frames(
        &self,
    ) -> Option<(
        u64,
        TerminalSurfaceFrame,
        Option<TerminalSurfaceFrame>,
        TerminalGridStats,
    )> {
        let viewport = self.surface.try_frame_for_viewport()?;
        let active = if self.surface.active_block().is_some() {
            self.surface.try_frame_for_active_block(self.max_live_lines)
        } else {
            None
        };
        let stats = self.surface.grid_stats();
        let revision = self.surface.revision();
        *self.latest_viewport.write() = Some(viewport.clone());
        self.latest_active.write().clone_from(&active);
        *self.latest_stats.write() = stats;
        Some((revision, viewport, active, stats))
    }

    /// Prefer the live daemon blocks and keep archived cold history that the live engine does not
    /// yet know about. The archived copy of a block that is still running wins only if the live
    /// snapshot lacks that id (for example immediately after a force-kill, before the replacement
    /// shell has produced its first prompt).
    fn merged_snapshot(&self, mut live: ProjectionSnapshot) -> ProjectionSnapshot {
        let restored = self.restored_snapshot.read();
        let Some(restored) = restored.as_ref() else {
            return live;
        };
        live.blocks = merge_restored_blocks(std::mem::take(&mut live.blocks), &restored.blocks);
        live
    }

    fn capture_payload(&self) -> PaneCapture {
        let _ = self.refresh_frames();
        PaneCapture {
            pane_key: self.key.clone(),
            dimensions: *self.dimensions.read(),
            viewport: self.latest_viewport.read().clone(),
            active_block: self.latest_active.read().clone(),
            snapshot: self.latest_snapshot.read().clone(),
            stats: *self.latest_stats.read(),
        }
    }

    fn attached_payload(&self, reused: bool, client_id: u64) -> PaneAttached {
        let _ = self.refresh_frames();
        let viewport = self.latest_viewport.read().clone();
        let active_block = self.latest_active.read().clone();
        let stats = *self.latest_stats.read();
        let snapshot = self.latest_snapshot.read().clone();
        let dimensions = *self.dimensions.read();
        *self.owner.lock() = Some(client_id);
        PaneAttached {
            pane_key: self.key.clone(),
            process_session_id: self.session_id,
            process_pane_id: self.pane_id,
            shell_family: self.shell_family,
            shell_runtime: self.shell_runtime,
            bootstrap_elapsed_ms: self.bootstrap_elapsed_ms,
            dimensions,
            viewport,
            active_block,
            stats,
            snapshot,
            reused,
        }
    }

    fn pane_info(&self) -> PaneInfo {
        let meta = self.meta.read().clone();
        let snapshot = self.latest_snapshot.read().clone();
        let running_command = snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| block.is_running())
            .map(|block| block.command.trim().to_owned())
            .filter(|command| !command.is_empty());
        let dimensions = *self.dimensions.read();
        PaneInfo {
            pane_key: self.key.clone(),
            process_session_id: self.session_id,
            process_pane_id: self.pane_id,
            meta,
            pane_kind: self.pane_kind.clone(),
            cwd: snapshot.cwd.clone(),
            title: snapshot.title.clone(),
            agent_status: snapshot.agent_status.clone(),
            running_command,
            shell_family: self.shell_family,
            shell_runtime: self.shell_runtime,
            dimensions,
            alive: self.alive.load(Ordering::Acquire),
            attached_clients: self.attached.lock().len(),
        }
    }
}

impl std::fmt::Debug for PaneHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaneHost")
            .field("key", &self.key)
            .field("session_id", &self.session_id)
            .field("pane_id", &self.pane_id)
            .finish_non_exhaustive()
    }
}

struct ClientConn {
    id: u64,
    tx: Sender<ServerMessage>,
    panes: Mutex<HashSet<String>>,
    /// A read-only `Subscribe` client: lifecycle events by default, frames only when requested.
    watch_only: AtomicBool,
    watch_all: AtomicBool,
    watch_frames: AtomicBool,
    #[cfg_attr(not(unix), allow(dead_code))]
    peer_uid: Option<u32>,
}

impl ClientConn {
    fn watches(&self, pane_key: &str) -> bool {
        self.watch_all.load(Ordering::Acquire) || self.panes.lock().contains(pane_key)
    }

    /// Attached GUI clients always want frames. A read-only CLI subscriber opts in explicitly to
    /// avoid copying the viewport on every PTY wakeup while it only watches lifecycle events.
    fn wants_frames(&self) -> bool {
        !self.watch_only.load(Ordering::Acquire) || self.watch_frames.load(Ordering::Acquire)
    }
}

impl std::fmt::Debug for ClientConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConn")
            .field("id", &self.id)
            .field("peer_uid", &self.peer_uid)
            .finish_non_exhaustive()
    }
}

/// A request that may block for seconds (PTY spawn, pane-exit wait) and therefore runs off the
/// per-client read thread. Responses carry the request id, so replies may arrive out of order.
type SlowRequest = (Arc<DaemonState>, Arc<ClientConn>, u64, Request);

/// Requests that can block on shell bootstrap or a long pane wait run on this small pool.
const SLOW_REQUEST_WORKERS: usize = 8;
/// Waiting work is queued instead of blocking the read loop; a full queue answers "busy" rather
/// than stalling every later request on the same connection.
const SLOW_REQUEST_QUEUE: usize = 128;

struct DaemonState {
    paths: DaemonPaths,
    started_unix_ms: i64,
    idle_timeout: Duration,
    exit_empty: bool,
    config: AppConfig,
    panes: RwLock<HashMap<String, Arc<PaneHost>>>,
    clients: RwLock<HashMap<u64, Arc<ClientConn>>>,
    next_client: AtomicU64,
    shutdown: Arc<AtomicBool>,
    layout: Arc<Mutex<layout::LayoutService>>,
    /// Queue for blocking requests; consumed by the fixed worker pool started with the daemon.
    slow_requests: Sender<SlowRequest>,
    /// Serializes `CreateOrAttachPane` so two clients cannot spawn the same pane key concurrently.
    pane_spawn_lock: Mutex<()>,
}

impl DaemonState {
    fn has_frame_subscribers(&self, pane_key: &str) -> bool {
        self.clients
            .read()
            .values()
            .any(|client| client.watches(pane_key) && client.wants_frames())
    }

    fn broadcast_pane(&self, pane_key: &str, event: &ServerEvent) {
        let sends_frames = matches!(
            event,
            ServerEvent::PaneFrame { .. } | ServerEvent::PaneSnapshot { .. }
        );
        let clients = self.clients.read();
        for client in clients.values() {
            if !client.watches(pane_key) {
                continue;
            }
            if sends_frames && !client.wants_frames() {
                continue;
            }
            let _ = client.tx.try_send(ServerMessage::Event(event.clone()));
        }
    }

    fn broadcast_all(&self, event: &ServerEvent) {
        let clients = self.clients.read();
        for client in clients.values() {
            let _ = client.tx.try_send(ServerMessage::Event(event.clone()));
        }
    }

    fn broadcast_layout_changed(&self, revision: u64) {
        self.broadcast_all(&ServerEvent::LayoutChanged { revision });
    }

    fn server_status(&self) -> ServerStatus {
        let panes = self.panes.read();
        let alive = panes
            .values()
            .filter(|pane| pane.alive.load(Ordering::Acquire))
            .count();
        ServerStatus {
            pid: std::process::id(),
            socket: self.paths.endpoint.clone(),
            protocol: daemon_protocol(),
            product_version: product_version().to_owned(),
            started_at_unix_ms: self.started_unix_ms,
            panes: panes.len(),
            alive_panes: alive,
            clients: self.clients.read().len(),
            idle_timeout_secs: self.idle_timeout.as_secs(),
        }
    }

    fn sessions(&self) -> Vec<SessionInfo> {
        let mut grouped: HashMap<String, SessionInfo> = HashMap::new();
        for pane in self.panes.read().values() {
            let meta = pane.meta.read();
            let session_id = if !meta.workspace_session_id.is_empty() {
                meta.workspace_session_id.clone()
            } else if !meta.tab_id.is_empty() {
                // Legacy panes predate workspace-session publication. Group by tab rather than by
                // process session: every split pane has its own process session, which would list
                // one "session" per pane.
                meta.tab_id.clone()
            } else {
                pane.session_id.to_string()
            };
            let label = if !meta.workspace_session_label.is_empty() {
                meta.workspace_session_label.clone()
            } else if !meta.tab_label.is_empty() {
                // The GUI does not publish a workspace session label yet; the tab title is the
                // closest stable human name and keeps `nexus ls` readable.
                meta.tab_label.clone()
            } else if meta.workspace_session_id.is_empty() {
                "Daemon".to_owned()
            } else {
                session_id.clone()
            };
            let entry = grouped
                .entry(session_id.clone())
                .or_insert_with(|| SessionInfo {
                    workspace_session_id: session_id,
                    label,
                    panes: 0,
                    alive_panes: 0,
                });
            entry.panes += 1;
            if pane.alive.load(Ordering::Acquire) {
                entry.alive_panes += 1;
            }
        }
        let mut sessions: Vec<_> = grouped.into_values().collect();
        sessions.sort_by(|left, right| left.label.cmp(&right.label));
        sessions
    }

    fn panes(&self) -> Vec<PaneInfo> {
        let mut panes: Vec<_> = self
            .panes
            .read()
            .values()
            .map(|pane| pane.pane_info())
            .collect();
        panes.sort_by(|left, right| left.pane_key.cmp(&right.pane_key));
        panes
    }

    fn remove_pane(&self, pane_key: &str, exit_code: Option<i32>) {
        let pane = self.panes.write().remove(pane_key);
        let Some(pane) = pane else { return };
        let _ = pane.handle.terminate();
        pane.alive.store(false, Ordering::Release);
        for client in self.clients.read().values() {
            client.panes.lock().remove(pane_key);
        }
        self.broadcast_pane(
            pane_key,
            &ServerEvent::PaneClosed {
                pane_key: pane_key.to_owned(),
                exit_code,
            },
        );
    }

    fn detach_client(&self, client_id: u64) {
        let client = self.clients.write().remove(&client_id);
        let Some(client) = client else { return };
        for pane in self.panes.read().values() {
            pane.attached.lock().remove(&client_id);
        }
        client.panes.lock().clear();
    }

    fn shutdown(&self, reason: &str) {
        if self.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        info!(%reason, "nexus-daemon shutdown requested");
        self.broadcast_all(&ServerEvent::ServerShuttingDown {
            reason: reason.to_owned(),
        });
        let keys: Vec<String> = self.panes.read().keys().cloned().collect();
        for key in keys {
            self.remove_pane(&key, None);
        }
    }
}

/// Bootstrap the daemon's launchd job from a **separate app bundle** (`Nexus Server.app`).
///
/// macOS background-task policy is keyed by the app that submits a launchd job. A job submitted
/// by the GUI is torn down when the GUI quits (and a denied background item is torn down even
/// when it used disclaimed responsibility). The helper app has its own bundle identity, so the
/// same job survives the GUI exactly like Rex's `Rex Server.app`.
fn bootstrap_job(args: &[String]) -> i32 {
    let mut domain = None;
    let mut label = None;
    let mut plist = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--domain" => {
                index += 1;
                domain = args.get(index).cloned();
            }
            "--label" => {
                index += 1;
                label = args.get(index).cloned();
            }
            "--plist" => {
                index += 1;
                plist = args.get(index).cloned();
            }
            other => {
                eprintln!("nexus-daemon bootstrap-job: unknown argument {other}");
                return 2;
            }
        }
        index += 1;
    }
    let (Some(domain), Some(_label), Some(plist)) = (domain, label, plist) else {
        eprintln!("nexus-daemon bootstrap-job: --domain, --label and --plist are required");
        return 2;
    };
    let status = std::process::Command::new("/bin/launchctl")
        .args(["bootstrap", &domain, &plist])
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("nexus-daemon bootstrap-job: launchctl bootstrap exited {status}");
            return 1;
        }
        Err(error) => {
            eprintln!("nexus-daemon bootstrap-job: cannot run launchctl bootstrap: {error}");
            return 1;
        }
    }
    // `RunAtLoad` starts the server; do not kickstart it here. `kickstart -k` would kill the
    // instance bootstrap just started, leaving the job in a SIGTERM loop.
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "bootstrap-job") {
        std::process::exit(bootstrap_job(&args[1..]));
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("nexus-daemon {}", product_version());
        return;
    }
    let mut idle_timeout = Duration::from_secs(15);
    let mut exit_empty = false;
    let mut data_dir: Option<std::path::PathBuf> = None;
    let mut socket_override: Option<String> = None;
    let mut log_file: Option<std::path::PathBuf> = None;
    let mut print_endpoint = false;
    let mut print_endpoint_file: Option<std::path::PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "run" => {}
            "--data-dir" => {
                index += 1;
                if let Some(directory) = args.get(index) {
                    data_dir = Some(std::path::PathBuf::from(directory));
                }
            }
            "--socket" => {
                index += 1;
                if let Some(endpoint) = args.get(index) {
                    socket_override = Some(endpoint.clone());
                }
            }
            "--log-file" => {
                index += 1;
                if let Some(path) = args.get(index) {
                    log_file = Some(std::path::PathBuf::from(path));
                }
            }
            "--idle-timeout" => {
                index += 1;
                if let Some(seconds) = args.get(index).and_then(|value| value.parse::<u64>().ok()) {
                    // `0` is the documented "never stop" value used by the remote systemd unit.
                    idle_timeout = Duration::from_secs(seconds);
                }
            }
            // Rex calls this `--exit-empty`: stop as soon as no pane and no client remain,
            // without the grace period that `--idle-timeout` measures. `--idle-timeout 0` still
            // means "never stop" for an always-on remote service.
            "--exit-empty" => exit_empty = true,
            "--print-endpoint" => print_endpoint = true,
            "--print-endpoint-file" => {
                index += 1;
                if let Some(path) = args.get(index) {
                    print_endpoint_file = Some(std::path::PathBuf::from(path));
                }
            }
            "--help" | "-h" => {
                println!(
                    "nexus-daemon [run] [--data-dir PATH] [--socket PATH] [--log-file PATH] \
                     [--idle-timeout SECONDS] [--exit-empty] [--print-endpoint] \
                     [--print-endpoint-file PATH]"
                );
                return;
            }
            other => {
                eprintln!("nexus-daemon: unknown argument {other}");
                std::process::exit(2);
            }
        }
        index += 1;
    }
    let mut paths = match data_dir {
        Some(directory) => DaemonPaths::under(directory),
        None => match DaemonPaths::resolve() {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("nexus-daemon: cannot resolve data directory: {error}");
                std::process::exit(2);
            }
        },
    };
    if let Some(endpoint) = socket_override {
        paths.endpoint = endpoint;
        // `--socket` means the caller owns the endpoint directory; do not remove it on exit.
        paths.endpoint_directory = None;
    }
    if print_endpoint {
        // Remote clients use this to point `ssh -L` at the right socket without guessing the
        // hashed data-directory path. A `--socket` value wins; otherwise the installer's marker
        // file records the stable path used by the systemd unit. Keep stdout to one line.
        let endpoint = if paths.endpoint_directory.is_none() {
            paths.endpoint.clone()
        } else {
            print_endpoint_file
                .or_else(default_endpoint_marker)
                .and_then(|path| std::fs::read_to_string(path).ok())
                .map(|value| value.lines().next().unwrap_or_default().trim().to_owned())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| paths.endpoint.clone())
        };
        println!("{endpoint}");
        return;
    }
    if let Err(error) = paths.ensure_directory() {
        eprintln!("nexus-daemon: cannot create data directory: {error}");
        std::process::exit(2);
    }
    if let Some(log_file) = log_file
        && let Err(error) = nexus_process::redirect_stderr_to(&log_file)
    {
        eprintln!(
            "nexus-daemon: cannot redirect stderr to {}: {error}",
            log_file.display()
        );
    }
    if let Err(error) = run(&paths, idle_timeout, exit_empty) {
        eprintln!("nexus-daemon: {error}");
        std::process::exit(1);
    }
}

fn run(
    paths: &DaemonPaths,
    idle_timeout: Duration,
    exit_empty: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let paths = paths.clone();
    let config = AppConfig::load_or_default().unwrap_or_else(|error| {
        eprintln!("nexus-daemon: using default configuration: {error}");
        AppConfig::default()
    });
    let logging = nexus_domain::LoggingConfig {
        file_enabled: false,
        stderr_enabled: true,
        ..config.logging.clone()
    };
    let _ = nexus_logging::init(&logging);
    paths.ensure_directory()?;

    // The daemon is the only archive writer in daemon mode.
    let _store = nexus_output_store::install_default();

    if let Err(error) = remove_stale_endpoint(&paths) {
        return Err(error.into());
    }
    let listener = platform::bind(&paths.endpoint)?;
    let shutdown = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        use signal_hook::iterator::SignalsInfo;
        use signal_hook::iterator::exfiltrator::WithOrigin;
        let mut signals = SignalsInfo::<WithOrigin>::new([SIGHUP, SIGINT, SIGTERM])?;
        let shutdown = Arc::clone(&shutdown);
        std::thread::Builder::new()
            .name("nexus-daemon-signals".to_owned())
            .spawn(move || {
                if let Some(origin) = signals.forever().next() {
                    let signo = origin.signal;
                    let sender = origin.process.map(|process| process.pid);
                    warn!(signo, ?sender, "nexus-daemon received a termination signal");
                    shutdown.store(true, Ordering::Release);
                }
            })?;
    }

    let started_unix_ms = now_unix_ms();
    let (slow_tx, slow_rx) = flume::bounded::<SlowRequest>(SLOW_REQUEST_QUEUE);
    let state = Arc::new(DaemonState {
        paths: paths.clone(),
        started_unix_ms,
        idle_timeout,
        exit_empty,
        config,
        panes: RwLock::new(HashMap::new()),
        clients: RwLock::new(HashMap::new()),
        next_client: AtomicU64::new(1),
        shutdown,
        layout: layout::LayoutService::open(&paths.directory),
        slow_requests: slow_tx,
        pane_spawn_lock: Mutex::new(()),
    });
    for index in 0..SLOW_REQUEST_WORKERS {
        let jobs = slow_rx.clone();
        let shutdown = Arc::clone(&state.shutdown);
        std::thread::Builder::new()
            .name(format!("nexus-daemon-worker-{index}"))
            .spawn(move || {
                loop {
                    if shutdown.load(Ordering::Acquire) {
                        break;
                    }
                    let job = match jobs.recv_timeout(Duration::from_secs(1)) {
                        Ok(job) => job,
                        Err(flume::RecvTimeoutError::Timeout) => continue,
                        Err(flume::RecvTimeoutError::Disconnected) => break,
                    };
                    let (state, client, id, request) = job;
                    let response = handle_request(&state, &client, request);
                    let _ = client.tx.send(ServerMessage::Response { id, response });
                }
            })?;
    }
    paths.write_record(&DaemonRecord {
        pid: std::process::id(),
        endpoint: paths.endpoint.clone(),
        protocol: daemon_protocol(),
        product_version: product_version().to_owned(),
        started_at_unix_ms: started_unix_ms,
    })?;
    info!(endpoint = %paths.endpoint, pid = std::process::id(), "nexus-daemon listening");

    let mut idle_since: Option<Instant> = None;
    while !state.shutdown.load(Ordering::Acquire) {
        match platform::accept(&listener) {
            Ok((stream, uid)) => {
                idle_since = None;
                let state = Arc::clone(&state);
                std::thread::Builder::new()
                    .name("nexus-daemon-client".to_owned())
                    .spawn(move || handle_client(state, stream, uid))?;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                warn!(%error, "accept failed");
                std::thread::sleep(Duration::from_millis(100));
            }
        }

        let no_clients = state.clients.read().is_empty();
        let no_alive = !state
            .panes
            .read()
            .values()
            .any(|pane| pane.alive.load(Ordering::Acquire));
        if no_clients && no_alive {
            if state.exit_empty {
                info!("no panes or clients remain; stopping nexus-daemon");
                break;
            }
            if state.idle_timeout > Duration::ZERO {
                let since = idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= state.idle_timeout {
                    info!("idle timeout reached; stopping nexus-daemon");
                    break;
                }
            }
        } else {
            idle_since = None;
        }
    }

    state.shutdown("daemon stopped");
    platform::remove_endpoint(&paths.endpoint);
    paths.remove_endpoint_directory();
    paths.remove_record();
    nexus_output_store::flush_global();
    info!("nexus-daemon stopped");
    Ok(())
}

/// Stable descriptor written by `nexus server install` on a remote host. The daemon reads it only
/// for `--print-endpoint`; it never changes which socket `run` binds.
fn default_endpoint_marker() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("NEXUS_ENDPOINT_FILE") {
        return Some(std::path::PathBuf::from(path));
    }
    std::env::var_os("HOME")
        .map(|home| std::path::PathBuf::from(home).join(".config/nexus/remote-endpoint"))
}

fn remove_stale_endpoint(paths: &DaemonPaths) -> io::Result<()> {
    if platform::connect(&paths.endpoint).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!(
                "another nexus-daemon is already listening on {}",
                paths.endpoint
            ),
        ));
    }
    platform::remove_endpoint(&paths.endpoint);
    Ok(())
}

/// Answer one version-independent lifecycle request. This is the only path a new build may use
/// against a daemon whose terminal protocol it does not understand; keep it small and stable.
fn handle_control(state: &DaemonState, stream: &mut platform::LocalStream, action: ControlAction) {
    let status = state.server_status();
    let (ok, message) = match action {
        ControlAction::Status => (true, String::new()),
        ControlAction::Shutdown => {
            state.shutdown("control shutdown");
            (true, String::new())
        }
        ControlAction::ShutdownIfIdle => {
            if status.clients == 0 && status.alive_panes == 0 {
                state.shutdown("control idle shutdown");
                (true, String::new())
            } else {
                (
                    false,
                    format!(
                        "daemon is not idle ({} live pane(s), {} client(s))",
                        status.alive_panes, status.clients
                    ),
                )
            }
        }
    };
    let reply = ControlReply {
        ok,
        control_api: CONTROL_API_VERSION,
        protocol: daemon_protocol(),
        product_version: product_version().to_owned(),
        pid: std::process::id(),
        panes: status.panes,
        alive_panes: status.alive_panes,
        clients: status.clients,
        idle_timeout_secs: status.idle_timeout_secs,
        message,
    };
    let _ = write_server_message(stream, &ServerMessage::Control(reply));
}

#[allow(clippy::needless_pass_by_value)] // Thread entry point owns its state handle.
fn handle_client(
    state: Arc<DaemonState>,
    mut stream: platform::LocalStream,
    peer_uid: Option<u32>,
) {
    let _ = platform::set_read_timeout(&stream, Some(Duration::from_secs(10)));
    let hello = read_client_message(&mut stream);
    let _ = platform::set_read_timeout(&stream, None);
    let hello = match hello {
        Ok(Some(ClientMessage::Control { action })) => {
            // The control API deliberately runs before `Hello`, so a new app can retire a daemon
            // whose terminal protocol it cannot speak. It is still gated by the same-uid socket
            // policy; a cross-uid caller must not be able to stop another user's shells.
            #[cfg(unix)]
            if let (Some(uid), Some(peer)) = (peer_uid, current_uid())
                && uid != peer
            {
                warn!(%uid, %peer, "rejecting a control client from another uid");
                return;
            }
            handle_control(&state, &mut stream, action);
            return;
        }
        Ok(Some(ClientMessage::Request {
            id,
            request: Request::Hello { protocol, client },
        })) => (id, protocol, client),
        Ok(_) => {
            let _ = write_server_message(
                &mut stream,
                &ServerMessage::Response {
                    id: 0,
                    response: Response::Error {
                        code: ErrorCode::Protocol,
                        message: "Hello must be the first message".to_owned(),
                    },
                },
            );
            return;
        }
        Err(error) => {
            debug!(%error, "client handshake read failed");
            return;
        }
    };
    let (hello_id, protocol, client_info) = hello;
    if protocol != daemon_protocol() {
        let _ = write_server_message(
            &mut stream,
            &ServerMessage::Response {
                id: hello_id,
                response: Response::Error {
                    code: ErrorCode::Protocol,
                    message: format!(
                        "protocol {protocol} is not supported; this daemon speaks {}",
                        daemon_protocol()
                    ),
                },
            },
        );
        return;
    }
    #[cfg(unix)]
    if let (Some(uid), Some(peer)) = (peer_uid, current_uid())
        && uid != peer
    {
        warn!(%uid, %peer, "rejecting a client from another uid");
        let _ = write_server_message(
            &mut stream,
            &ServerMessage::Response {
                id: hello_id,
                response: Response::Error {
                    code: ErrorCode::Protocol,
                    message: "peer uid does not match the daemon owner".to_owned(),
                },
            },
        );
        return;
    }

    let client_id = state.next_client.fetch_add(1, Ordering::AcqRel);
    let (tx, rx) = flume::bounded::<ServerMessage>(256);
    let client = Arc::new(ClientConn {
        id: client_id,
        tx: tx.clone(),
        panes: Mutex::new(HashSet::new()),
        watch_only: AtomicBool::new(false),
        watch_all: AtomicBool::new(false),
        watch_frames: AtomicBool::new(false),
        peer_uid,
    });
    state.clients.write().insert(client_id, Arc::clone(&client));
    info!(
        client_id,
        name = %client_info.name,
        version = %client_info.version,
        platform = %client_info.platform,
        "client connected"
    );
    let _ = tx.send(ServerMessage::Response {
        id: hello_id,
        response: Response::Welcome(Welcome {
            protocol: daemon_protocol(),
            product_version: product_version().to_owned(),
            pid: std::process::id(),
            socket: state.paths.endpoint.clone(),
            started_at_unix_ms: state.started_unix_ms,
        }),
    });
    let writer_stream = match platform::try_clone(&stream) {
        Ok(stream) => stream,
        Err(error) => {
            warn!(%error, client_id, "cannot clone client socket for writes");
            state.detach_client(client_id);
            return;
        }
    };
    spawn_writer(writer_stream, rx);

    loop {
        match read_client_message(&mut stream) {
            Ok(Some(message)) => {
                if !dispatch_client_message(&state, &client, message) {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                debug!(%error, client_id, "client read failed");
                break;
            }
        }
    }

    state.detach_client(client_id);
    info!(client_id, "client disconnected");
}

fn spawn_writer(mut stream: platform::LocalStream, rx: Receiver<ServerMessage>) {
    let _ = std::thread::Builder::new()
        .name("nexus-daemon-client-writer".to_owned())
        .spawn(move || {
            while let Ok(message) = rx.recv() {
                if let Err(error) = write_server_message(&mut stream, &message) {
                    debug!(%error, "client write failed");
                    break;
                }
            }
        });
}

fn dispatch_client_message(
    state: &Arc<DaemonState>,
    client: &Arc<ClientConn>,
    message: ClientMessage,
) -> bool {
    match message {
        ClientMessage::Request { id, request } => {
            // A shell bootstrap can take seconds under a real profile, and `WaitPane` can block
            // until the child exits. Handling either inline in this loop delayed every later
            // resize/close/layout request on the same socket (head-of-line blocking). Queue them
            // on the worker pool instead; the id keeps the reply matched.
            if matches!(
                request,
                Request::CreateOrAttachPane { .. } | Request::WaitPane { .. }
            ) {
                let job = (Arc::clone(state), Arc::clone(client), id, request);
                if let Err(error) = state.slow_requests.try_send(job) {
                    let _ = client.tx.send(ServerMessage::Response {
                        id,
                        response: Response::Error {
                            code: ErrorCode::Io,
                            message: format!("daemon request queue is full: {error}"),
                        },
                    });
                }
            } else {
                let response = handle_request(state, client, request);
                let _ = client.tx.send(ServerMessage::Response { id, response });
            }
        }
        ClientMessage::Control { .. } => {
            // Control is only valid as the first message; `handle_client` consumes it before
            // `Hello`. Ignore a late one instead of confusing it with a pane request.
        }
        ClientMessage::Input { pane_key, bytes } => {
            if let Some(pane) = state.panes.read().get(&pane_key) {
                let _ = pane.handle.write_raw(bytes);
            }
        }
        ClientMessage::Resize {
            pane_key,
            dimensions,
        } => {
            if let Some(pane) = state.panes.read().get(&pane_key) {
                let owner = *pane.owner.lock();
                if owner.is_none() || owner == Some(client.id) {
                    *pane.dimensions.write() = dimensions;
                    pane.resize.resize(dimensions);
                }
            }
        }
        ClientMessage::Command { pane_key, command } => {
            if let Some(pane) = state.panes.read().get(&pane_key).cloned() {
                let _ = apply_command_response(&pane, command);
            }
        }
        ClientMessage::DetachPane { pane_key } => {
            client.panes.lock().remove(&pane_key);
            if let Some(pane) = state.panes.read().get(&pane_key) {
                pane.attached.lock().remove(&client.id);
            }
            state.broadcast_pane(
                &pane_key,
                &ServerEvent::PaneDetached {
                    pane_key: pane_key.clone(),
                    client_id: client.id,
                },
            );
        }
    }
    true
}

fn handle_request(
    state: &Arc<DaemonState>,
    client: &Arc<ClientConn>,
    request: Request,
) -> Response {
    match request {
        Request::Hello { .. } => Response::Error {
            code: ErrorCode::Protocol,
            message: "Hello is only valid as the first message".to_owned(),
        },
        Request::ServerStatus => Response::ServerStatus(state.server_status()),
        Request::ListSessions => Response::Sessions(state.sessions()),
        Request::ListPanes => Response::Panes(state.panes()),
        Request::GetLayout => match state.layout.lock().snapshot() {
            Ok(result) => Response::Layout(Box::new(result)),
            Err((code, message)) => Response::Error { code, message },
        },
        Request::MutateLayout {
            expected_revision,
            idempotency_key,
            command,
        } => {
            match state
                .layout
                .lock()
                .mutate(expected_revision, idempotency_key.as_deref(), command)
            {
                Ok(result) => {
                    state.broadcast_layout_changed(result.revision);
                    Response::Layout(Box::new(result))
                }
                Err((code, message)) => Response::Error { code, message },
            }
        }
        Request::MutateLayoutBatch {
            expected_revision,
            idempotency_key,
            commands,
        } => {
            match state.layout.lock().mutate_batch(
                expected_revision,
                idempotency_key.as_deref(),
                commands,
            ) {
                Ok(result) => {
                    state.broadcast_layout_changed(result.revision);
                    Response::Layout(Box::new(result))
                }
                Err((code, message)) => Response::Error { code, message },
            }
        }
        Request::CreateOrAttachPane {
            pane_key,
            spec,
            launch,
            dimensions,
            theme_key,
            meta,
        } => create_or_attach(
            state, client, pane_key, spec, launch, dimensions, theme_key, meta,
        ),
        Request::AttachPane {
            pane_key,
            dimensions,
        } => {
            let Some(pane) = state.panes.read().get(&pane_key).cloned() else {
                return Response::Error {
                    code: ErrorCode::NotFound,
                    message: format!("pane {pane_key} is not running"),
                };
            };
            client.watch_only.store(false, Ordering::Release);
            client.panes.lock().insert(pane_key.clone());
            pane.attached.lock().insert(client.id);
            *pane.dimensions.write() = dimensions;
            pane.resize.resize(dimensions);
            let attached = pane.attached_payload(true, client.id);
            Response::PaneAttached(Box::new(attached))
        }
        Request::SetPaneMeta { pane_key, meta } => {
            let Some(pane) = state.panes.read().get(&pane_key).cloned() else {
                return Response::Error {
                    code: ErrorCode::NotFound,
                    message: format!("pane {pane_key} is not running"),
                };
            };
            *pane.meta.write() = meta;
            Response::Ok
        }
        Request::Subscribe {
            pane_keys,
            all,
            frames,
        } => {
            client.watch_only.store(true, Ordering::Release);
            client.watch_all.store(all, Ordering::Release);
            client.watch_frames.store(frames, Ordering::Release);
            client.panes.lock().extend(pane_keys);
            Response::Ok
        }
        Request::CapturePane { pane_key } => {
            let Some(pane) = state.panes.read().get(&pane_key).cloned() else {
                return Response::Error {
                    code: ErrorCode::NotFound,
                    message: format!("pane {pane_key} is not running"),
                };
            };
            Response::Capture(Box::new(pane.capture_payload()))
        }
        Request::WaitPane {
            pane_key,
            timeout_ms,
        } => {
            let deadline = timeout_ms.map(|millis| Instant::now() + Duration::from_millis(millis));
            loop {
                let Some(pane) = state.panes.read().get(&pane_key).cloned() else {
                    return Response::Wait {
                        exit_code: None,
                        timed_out: false,
                        alive: false,
                    };
                };
                if let Some(code) = *pane.last_exit.read() {
                    return Response::Wait {
                        exit_code: Some(code),
                        timed_out: false,
                        alive: false,
                    };
                }
                if !pane.alive.load(Ordering::Acquire) {
                    return Response::Wait {
                        exit_code: None,
                        timed_out: false,
                        alive: false,
                    };
                }
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Response::Wait {
                        exit_code: None,
                        timed_out: true,
                        alive: true,
                    };
                }
                // The broadcaster notifies `exit_signal` under the same lock whenever the exit
                // state changes. Re-check under the lock before sleeping so an exit between the
                // checks above and this wait cannot be lost. The one-second cap also notices a
                // pane removed from the map without a notification.
                let mut exit = pane.exit_lock.lock();
                if !pane.alive.load(Ordering::Acquire) || pane.last_exit.read().is_some() {
                    continue;
                }
                let wait = deadline.map_or(Duration::from_secs(1), |deadline| {
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(1))
                });
                let _ = pane.exit_signal.wait_for(&mut exit, wait);
            }
        }
        Request::ClosePane { pane_key } => {
            // Bind the check so the read guard is released before `remove_pane` takes the write
            // lock. Keeping it in the `if` scrutinee self-deadlocks the same way a dead reattach
            // does.
            let exists = state.panes.read().contains_key(&pane_key);
            if exists {
                state.remove_pane(&pane_key, None);
                Response::Ok
            } else {
                Response::Error {
                    code: ErrorCode::NotFound,
                    message: format!("pane {pane_key} is not running"),
                }
            }
        }
        Request::Command { pane_key, command } => {
            let Some(pane) = state.panes.read().get(&pane_key).cloned() else {
                return Response::Error {
                    code: ErrorCode::NotFound,
                    message: format!("pane {pane_key} is not running"),
                };
            };
            apply_command_response(&pane, command)
        }
        Request::Shutdown { mode } => match mode {
            ShutdownMode::KillAll => {
                state.shutdown("shutdown requested");
                Response::Ok
            }
        },
    }
}

#[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
fn create_or_attach(
    state: &Arc<DaemonState>,
    client: &Arc<ClientConn>,
    pane_key: String,
    spec: PaneSpawnSpec,
    launch: TerminalLaunchSettings,
    dimensions: TerminalDimensions,
    theme_key: String,
    meta: PaneMeta,
) -> Response {
    // Multiple windows may ask for the same pane key at once. Serialize the check-and-spawn so a
    // second request attaches to the first pane instead of spawning and leaking a second shell.
    let _spawn_guard = state.pane_spawn_lock.lock();
    // The read guard must be dropped before `remove_pane` takes the write lock. Keeping
    // `state.panes.read()` in the `if let` scrutinee would hold it for the whole block and
    // self-deadlock a reattach to a pane whose command already exited.
    let existing = state.panes.read().get(&pane_key).cloned();
    if let Some(existing) = existing {
        if existing.alive.load(Ordering::Acquire) {
            client.watch_only.store(false, Ordering::Release);
            client.panes.lock().insert(pane_key.clone());
            existing.attached.lock().insert(client.id);
            *existing.dimensions.write() = dimensions;
            existing.resize.resize(dimensions);
            let attached = existing.attached_payload(true, client.id);
            return Response::PaneAttached(Box::new(attached));
        }
        state.remove_pane(&pane_key, None);
    }

    match spawn_pane(
        state,
        pane_key.clone(),
        spec,
        launch,
        dimensions,
        theme_key,
        meta,
    ) {
        Ok(pane) => {
            state
                .panes
                .write()
                .insert(pane_key.clone(), Arc::clone(&pane));
            client.watch_only.store(false, Ordering::Release);
            client.panes.lock().insert(pane_key.clone());
            pane.attached.lock().insert(client.id);
            let attached = pane.attached_payload(false, client.id);
            Response::PaneAttached(Box::new(attached))
        }
        Err(message) => Response::Error {
            code: ErrorCode::Internal,
            message,
        },
    }
}

/// Load the last archived snapshot for `pane_key` and normalize it for a fresh PTY.
///
/// The daemon owns session history. The GUI still owns the tab/split topology file, but a cold
/// pane no longer depends on the GUI to seed its view: the daemon reads the same archive, marks
/// the old running block as interrupted (without a wall of diagnostic text) and merges that
/// history into the first snapshot it broadcasts.
fn archived_pane_snapshot(
    pane_key: &str,
    pane_id: PaneId,
    data_dir: &std::path::Path,
) -> Option<ProjectionSnapshot> {
    let store = SessionTopologyStore::at_data_dir(data_dir);
    let state = match store.load() {
        Ok(state) => state,
        Err(error) => {
            tracing::warn!(%error, "cannot read the archived pane snapshot");
            return None;
        }
    };
    let archived = state.tabs.iter().find_map(|tab| {
        if tab.pane_key == pane_key {
            return Some(tab.snapshot.clone());
        }
        tab.panes
            .iter()
            .find(|pane| pane.pane_key == pane_key)
            .map(|pane| pane.snapshot.clone())
    })?;
    let archived = normalize_archived_snapshot(archived, pane_id);
    tracing::info!(
        %pane_key,
        blocks = archived.blocks.len(),
        "restored cold pane history from the session archive"
    );
    Some(archived)
}

/// Live blocks win by id, archived blocks stay as history, and restored `Running` records become
/// `Interrupted`. This is the server-side twin of the GUI merge used before the daemon owned
/// history; keeping it here means a reattached client never has to reconstruct archive state.
fn merge_restored_blocks(live: Vec<BlockRecord>, restored: &[BlockRecord]) -> Vec<BlockRecord> {
    if restored.is_empty() {
        return live;
    }
    let mut blocks = live;
    blocks.extend(restored.iter().cloned());
    blocks.sort_by_key(|block| block.created_at);
    blocks.dedup_by_key(|block| block.id);
    blocks
}

fn normalize_archived_snapshot(
    mut archived: ProjectionSnapshot,
    pane_id: PaneId,
) -> ProjectionSnapshot {
    archived.pane_id = pane_id;
    archived.active_block = None;
    archived.status = SessionStatus::Exited;
    for block in &mut archived.blocks {
        if block.is_running() {
            block.status = BlockStatus::Interrupted;
            block.flags.interrupted = true;
            block.flags.metadata_unreliable = true;
        }
    }
    archived
}

#[allow(clippy::needless_pass_by_value)]
fn spawn_pane(
    state: &Arc<DaemonState>,
    pane_key: String,
    spec: PaneSpawnSpec,
    launch: TerminalLaunchSettings,
    dimensions: TerminalDimensions,
    theme_key: String,
    meta: PaneMeta,
) -> Result<Arc<PaneHost>, String> {
    if theme_key.trim().is_empty() {
        let _ = nexus_domain::theme::set_active_theme_key("merino-dark");
    } else {
        let _ = nexus_domain::theme::set_active_theme_key(&theme_key);
    }

    let mut config = state.config.clone();
    config.blocks.max_live_lines = launch.max_live_lines.max(1);
    config.terminal.scrollback_lines = launch.scrollback_lines.max(1);
    config.terminal.vt_engine = launch.vt_engine;

    let (command, pane_kind) = match spec {
        PaneSpawnSpec::LocalShell {
            shell,
            cwd,
            environment,
            environment_remove,
        } => {
            // A remote client does not know this account's home. An empty cwd is the explicit
            // "start in the daemon's home" request, not the filesystem root.
            let cwd = if cwd.as_os_str().is_empty() {
                std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .or_else(|| std::env::current_dir().ok())
                    .unwrap_or_else(|| std::path::PathBuf::from("/"))
            } else {
                cwd
            };
            let command = ShellProfile::local_workspace(
                &shell,
                cwd,
                environment
                    .into_iter()
                    .map(|(key, value)| (key.into(), value.into())),
                environment_remove.into_iter().map(Into::into),
            )
            .map_err(|error| format!("cannot resolve local shell: {error}"))?;
            (command, PaneKind::LocalShell)
        }
        PaneSpawnSpec::External {
            executable,
            args,
            cwd,
            environment,
            environment_remove,
            pane_kind,
            integration_timeout_ms,
            shell_family,
            shell_runtime,
            startup_output,
        } => {
            let command = nexus_session::SessionCommand::from_external_parts(
                executable,
                args.into_iter().map(Into::into).collect(),
                cwd,
                environment
                    .into_iter()
                    .map(|(key, value)| (key.into(), value.into()))
                    .collect(),
                environment_remove.into_iter().map(Into::into).collect(),
                pane_kind.clone(),
                Duration::from_millis(integration_timeout_ms),
                shell_family,
                shell_runtime,
                startup_output,
            );
            (command, pane_kind)
        }
    };

    let bin_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
        .map_or_default(|path| path.display().to_string());
    // The CLI ships next to the daemon. Prepending that directory makes `nexus` resolve inside
    // every daemon-owned shell even before the GUI installs the `~/.local/bin` symlink, and
    // matches Rex's `REX_BIN_DIR` contract.
    let path_value = {
        let mut entries = Vec::from([std::path::PathBuf::from(&bin_dir)]);
        if let Some(existing) = std::env::var_os("PATH") {
            entries.extend(std::env::split_paths(&existing));
        }
        std::env::join_paths(entries).unwrap_or_else(|_| std::ffi::OsString::from(&bin_dir))
    };
    let mut extra_environment = vec![
        ("NEXUS_PANE_KEY".to_owned(), pane_key.clone()),
        ("NEXUS_SERVER".to_owned(), state.paths.endpoint.clone()),
        ("NEXUS_BIN_DIR".to_owned(), bin_dir),
        ("PATH".to_owned(), path_value.to_string_lossy().into_owned()),
    ];
    // `NEXUS_SESSION_ID` is owned by the session runtime (the PTY/process session used by shell
    // integration), so the daemon must not overwrite it with the workspace id. The tab id is the
    // stable layout identity the CLI can expose from the environment.
    if !meta.tab_id.is_empty() {
        extra_environment.push(("NEXUS_TAB_ID".to_owned(), meta.tab_id.clone()));
    }
    let extra_environment = extra_environment
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()));

    let io = SessionManager::spawn_command_with_environment(&config, command, extra_environment)
        .map_err(|error| format!("cannot spawn pane {pane_key}: {error}"))?;
    let SessionIo {
        session_id,
        pane_id,
        bootstrap_elapsed,
        shell_family,
        shell_runtime,
        terminal,
        backend: _,
        terminal_wakeups,
        snapshots,
        events,
        handle,
        resize,
    } = io;
    let PaneSurface::Local(surface) = terminal else {
        return Err("daemon received a non-local surface".to_owned());
    };
    let data_dir = state
        .paths
        .directory
        .parent()
        .map_or_else(|| std::path::Path::new("/"), |parent| parent);
    let restored = archived_pane_snapshot(&pane_key, pane_id, data_dir);
    let snapshot = ProjectionSnapshot::empty(pane_id);
    let pane = Arc::new(PaneHost {
        key: pane_key.clone(),
        session_id,
        pane_id,
        shell_family,
        shell_runtime,
        bootstrap_elapsed_ms: u64::try_from(bootstrap_elapsed.as_millis()).unwrap_or(u64::MAX),
        pane_kind,
        meta: RwLock::new(meta),
        dimensions: RwLock::new(dimensions),
        handle,
        resize,
        surface: surface.clone(),
        max_live_lines: config.blocks.max_live_lines.max(1),
        latest_viewport: RwLock::new(None),
        latest_active: RwLock::new(None),
        latest_stats: RwLock::new(surface.grid_stats()),
        latest_snapshot: RwLock::new(snapshot),
        restored_snapshot: RwLock::new(restored),
        alive: AtomicBool::new(true),
        last_exit: RwLock::new(None),
        exit_lock: Mutex::new(()),
        exit_signal: Condvar::new(),
        attached: Mutex::new(HashSet::new()),
        owner: Mutex::new(None),
    });
    pane.resize.resize(dimensions);

    spawn_wakeup_broadcaster(state, Arc::clone(&pane), terminal_wakeups);
    spawn_snapshot_broadcaster(state, Arc::clone(&pane), snapshots);
    spawn_event_broadcaster(state, Arc::clone(&pane), events);
    info!(pane_key = %pane_key, %session_id, %pane_id, "pane started");
    Ok(pane)
}

fn spawn_wakeup_broadcaster(
    state: &Arc<DaemonState>,
    pane: Arc<PaneHost>,
    wakeups: Receiver<nexus_session::TerminalWakeup>,
) {
    let state = Arc::clone(state);
    let _ = std::thread::Builder::new()
        .name(format!("nexus-daemon-frames-{}", pane.key))
        .spawn(move || {
            while wakeups.recv().is_ok() {
                if !state.has_frame_subscribers(&pane.key) {
                    continue;
                }
                let Some((revision, viewport, active_block, grid_stats)) = pane.refresh_frames()
                else {
                    continue;
                };
                state.broadcast_pane(
                    &pane.key,
                    &ServerEvent::PaneFrame {
                        pane_key: pane.key.clone(),
                        revision,
                        viewport: Some(viewport),
                        active_block,
                        stats: grid_stats,
                    },
                );
            }
        });
}

fn spawn_snapshot_broadcaster(
    state: &Arc<DaemonState>,
    pane: Arc<PaneHost>,
    snapshots: Receiver<ProjectionSnapshot>,
) {
    let state = Arc::clone(state);
    let _ = std::thread::Builder::new()
        .name(format!("nexus-daemon-snapshots-{}", pane.key))
        .spawn(move || {
            while let Ok(snapshot) = snapshots.recv() {
                let snapshot = pane.merged_snapshot(snapshot);
                *pane.latest_snapshot.write() = snapshot.clone();
                if state.has_frame_subscribers(&pane.key) {
                    state.broadcast_pane(
                        &pane.key,
                        &ServerEvent::PaneSnapshot {
                            pane_key: pane.key.clone(),
                            snapshot: Box::new(snapshot),
                        },
                    );
                }
            }
        });
}

fn spawn_event_broadcaster(
    state: &Arc<DaemonState>,
    pane: Arc<PaneHost>,
    events: Receiver<SessionEvent>,
) {
    let state = Arc::clone(state);
    let _ = std::thread::Builder::new()
        .name(format!("nexus-daemon-events-{}", pane.key))
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let exit_code = match &event {
                    SessionEvent::ChildExited(code) => {
                        let exit = pane.exit_lock.lock();
                        pane.alive.store(false, Ordering::Release);
                        *pane.last_exit.write() = *code;
                        pane.exit_signal.notify_all();
                        drop(exit);
                        *code
                    }
                    SessionEvent::ReaderClosed
                    | SessionEvent::Fatal(_)
                    | SessionEvent::PaneCrashed(_) => {
                        let exit = pane.exit_lock.lock();
                        pane.alive.store(false, Ordering::Release);
                        pane.exit_signal.notify_all();
                        drop(exit);
                        None
                    }
                    SessionEvent::Warning(_) => None,
                };
                state.broadcast_pane(
                    &pane.key,
                    &ServerEvent::PaneEvent {
                        pane_key: pane.key.clone(),
                        event: PaneEvent::from(event),
                    },
                );
                if exit_code.is_some() {
                    state.broadcast_pane(
                        &pane.key,
                        &ServerEvent::PaneClosed {
                            pane_key: pane.key.clone(),
                            exit_code,
                        },
                    );
                }
            }
        });
}

fn apply_command_response(pane: &PaneHost, command: PaneCommand) -> Response {
    match command {
        PaneCommand::Submit {
            command,
            source: _,
            suppress_history: _,
        } => match pane.handle.submit(&command) {
            Ok(block_id) => Response::Command(PaneCommandResult::Block { block_id }),
            Err(error) => Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
        },
        PaneCommand::QueueSubmit {
            command,
            source,
            suppress_history,
        } => {
            let result = if suppress_history {
                pane.handle
                    .queue_submit_private_with_source(&command, source)
            } else {
                pane.handle.queue_submit_with_source(&command, source)
            };
            result.map_or_else(
                |error| Response::Error {
                    code: ErrorCode::Io,
                    message: error.to_string(),
                },
                |()| Response::Ok,
            )
        }
        PaneCommand::QueueEmptyPrompt { source } => {
            pane.handle.queue_empty_prompt(source).map_or_else(
                |error| Response::Error {
                    code: ErrorCode::Io,
                    message: error.to_string(),
                },
                |()| Response::Ok,
            )
        }
        PaneCommand::WriteRaw { bytes } => pane.handle.write_raw(bytes).map_or_else(
            |error| Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
            |()| Response::Ok,
        ),
        PaneCommand::Interrupt => pane.handle.interrupt().map_or_else(
            |error| Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
            |()| Response::Ok,
        ),
        PaneCommand::ClearVisualHistory => pane.handle.clear_visual_history().map_or_else(
            |error| Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
            |()| Response::Ok,
        ),
        PaneCommand::RemoveBlock { block_id } => pane.handle.remove_block(block_id).map_or_else(
            |error| Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
            |()| Response::Ok,
        ),
        PaneCommand::ReportAgent { status } => pane.handle.report_agent_status(status).map_or_else(
            |error| Response::Error {
                code: ErrorCode::Io,
                message: error.to_string(),
            },
            |()| Response::Ok,
        ),
        PaneCommand::RequestSnapshot => {
            pane.handle.request_snapshot();
            Response::Ok
        }
        PaneCommand::AcknowledgeClipboard { request_id } => {
            pane.handle.acknowledge_clipboard_request(request_id);
            Response::Ok
        }
        PaneCommand::Terminate => {
            let _ = pane.handle.terminate();
            Response::Ok
        }
        PaneCommand::Gauges => Response::Command(PaneCommandResult::Gauges {
            gauges: pane
                .handle
                .channel_gauges()
                .into_iter()
                .map(Into::into)
                .collect(),
        }),
    }
}

#[cfg(unix)]
fn current_uid() -> Option<u32> {
    nexus_process::current_uid()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{CommandSource, PaneId};

    fn archive_with_running_block() -> ProjectionSnapshot {
        let session = SessionId::new();
        let pane = PaneId::new();
        let block = BlockRecord::submitted(
            session,
            pane,
            "ping -i 1 127.0.0.1".to_owned(),
            CommandSource::Typed,
            None,
            1,
        );
        let mut snapshot = ProjectionSnapshot::empty(pane);
        snapshot.active_block = Some(block.id);
        snapshot.status = SessionStatus::Ready;
        snapshot.blocks = vec![block];
        snapshot
    }

    #[test]
    fn normalizing_cold_history_turns_a_running_block_into_an_interruption_without_a_diagnostic() {
        let archived = archive_with_running_block();
        let normalized = normalize_archived_snapshot(archived, PaneId::new());
        assert_eq!(normalized.blocks.len(), 1);
        assert_eq!(normalized.blocks[0].status, BlockStatus::Interrupted);
        assert!(normalized.blocks[0].flags.interrupted);
        assert!(normalized.blocks[0].diagnostics.is_empty());
        assert!(normalized.active_block.is_none());
    }

    #[test]
    fn a_live_block_replaces_the_archived_copy_but_other_history_survives() {
        let archived = archive_with_running_block();
        let mut live = ProjectionSnapshot::empty(PaneId::new());
        let mut live_block = archived.blocks[0].clone();
        live_block.status = BlockStatus::Running;
        live_block.diagnostics.clear();
        let live_id = live_block.id;
        live.blocks = vec![live_block];

        let merged = merge_restored_blocks(live.blocks.clone(), &archived.blocks);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, live_id);
        assert_eq!(merged[0].status, BlockStatus::Running);

        let different = archive_with_running_block();
        let merged = merge_restored_blocks(live.blocks, &different.blocks);
        assert_eq!(
            merged.len(),
            2,
            "unrelated archived history must stay visible"
        );
    }
}
