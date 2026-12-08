//! Local Nexus daemon: PTY, VT model and archive ownership.
//!
//! The daemon contains no GPUI/AppKit code. It owns one `SessionIo` per pane, broadcasts
//! `TerminalSurfaceFrame`/`ProjectionSnapshot` values to subscribed clients, and keeps running
//! after the GUI disconnects. The protocol lives in `nexus-ipc`; the transport is a Unix socket
//! (Windows named pipe is compile-gated in `nexus-ipc::platform`).

use flume::{Receiver, Sender};
use nexus_domain::{
    AppConfig, PaneId, PaneKind, ProjectionSnapshot, SessionId, TerminalDimensions,
};
use nexus_ipc::{
    ClientMessage, ErrorCode, PaneAttached, PaneCommand, PaneCommandResult, PaneEvent, PaneInfo,
    PaneMeta, PaneSpawnSpec, Request, Response, ServerEvent, ServerMessage, ServerStatus,
    SessionInfo, ShutdownMode, TerminalLaunchSettings, Welcome,
    paths::{DaemonPaths, DaemonRecord, now_unix_ms, product_version},
    platform, read_client_message, write_server_message,
};
use nexus_session::{
    PaneSurface, SessionEvent, SessionHandle, SessionIo, SessionManager, ShellProfile,
    TerminalGridStats, TerminalSurfaceFrame, TerminalSurfaceHandle,
};
use parking_lot::{Mutex, RwLock};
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

const PROTOCOL: u32 = nexus_ipc::PROTOCOL_VERSION;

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
    alive: AtomicBool,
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
        let dimensions = *self.dimensions.read();
        PaneInfo {
            pane_key: self.key.clone(),
            process_session_id: self.session_id,
            process_pane_id: self.pane_id,
            meta,
            pane_kind: self.pane_kind.clone(),
            cwd: snapshot.cwd.clone(),
            title: snapshot.title.clone(),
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
    #[cfg_attr(not(unix), allow(dead_code))]
    peer_uid: Option<u32>,
}

impl std::fmt::Debug for ClientConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConn")
            .field("id", &self.id)
            .field("peer_uid", &self.peer_uid)
            .finish_non_exhaustive()
    }
}

struct DaemonState {
    paths: DaemonPaths,
    started_unix_ms: i64,
    idle_timeout: Duration,
    config: AppConfig,
    panes: RwLock<HashMap<String, Arc<PaneHost>>>,
    clients: RwLock<HashMap<u64, Arc<ClientConn>>>,
    next_client: AtomicU64,
    shutdown: Arc<AtomicBool>,
}

impl DaemonState {
    fn has_subscribers(&self, pane_key: &str) -> bool {
        self.clients
            .read()
            .values()
            .any(|client| client.panes.lock().contains(pane_key))
    }

    fn broadcast_pane(&self, pane_key: &str, event: &ServerEvent) {
        let clients = self.clients.read();
        for client in clients.values() {
            if client.panes.lock().contains(pane_key) {
                let _ = client.tx.try_send(ServerMessage::Event(event.clone()));
            }
        }
    }

    fn broadcast_all(&self, event: &ServerEvent) {
        let clients = self.clients.read();
        for client in clients.values() {
            let _ = client.tx.try_send(ServerMessage::Event(event.clone()));
        }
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
            protocol: PROTOCOL,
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
            let session_id = if meta.workspace_session_id.is_empty() {
                pane.session_id.to_string()
            } else {
                meta.workspace_session_id.clone()
            };
            let label = if meta.workspace_session_label.is_empty() {
                if meta.workspace_session_id.is_empty() {
                    "Daemon".to_owned()
                } else {
                    session_id.clone()
                }
            } else {
                meta.workspace_session_label.clone()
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
        self.broadcast_all(&ServerEvent::ServerShuttingDown {
            reason: reason.to_owned(),
        });
        let keys: Vec<String> = self.panes.read().keys().cloned().collect();
        for key in keys {
            self.remove_pane(&key, None);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("nexus-daemon {}", product_version());
        return;
    }
    let mut paths = match DaemonPaths::resolve() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("nexus-daemon: cannot resolve data directory: {error}");
            std::process::exit(2);
        }
    };
    let mut idle_timeout = Duration::from_secs(15);
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "run" => {}
            "--socket" => {
                index += 1;
                if let Some(endpoint) = args.get(index) {
                    paths.endpoint.clone_from(endpoint);
                }
            }
            "--idle-timeout" => {
                index += 1;
                if let Some(seconds) = args.get(index).and_then(|value| value.parse::<u64>().ok()) {
                    idle_timeout = Duration::from_secs(seconds);
                }
            }
            "--help" | "-h" => {
                println!("nexus-daemon [run] [--socket PATH] [--idle-timeout SECONDS]");
                return;
            }
            other => {
                eprintln!("nexus-daemon: unknown argument {other}");
                std::process::exit(2);
            }
        }
        index += 1;
    }
    if let Err(error) = run(&paths, idle_timeout) {
        eprintln!("nexus-daemon: {error}");
        std::process::exit(1);
    }
}

fn run(paths: &DaemonPaths, idle_timeout: Duration) -> Result<(), Box<dyn std::error::Error>> {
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
        let term = Arc::clone(&shutdown);
        let _ = signal_hook::flag::register(signal_hook::consts::SIGTERM, term);
        let int = Arc::clone(&shutdown);
        let _ = signal_hook::flag::register(signal_hook::consts::SIGINT, int);
        let hup = Arc::clone(&shutdown);
        let _ = signal_hook::flag::register(signal_hook::consts::SIGHUP, hup);
    }

    let started_unix_ms = now_unix_ms();
    let state = Arc::new(DaemonState {
        paths: paths.clone(),
        started_unix_ms,
        idle_timeout,
        config,
        panes: RwLock::new(HashMap::new()),
        clients: RwLock::new(HashMap::new()),
        next_client: AtomicU64::new(1),
        shutdown,
    });
    paths.write_record(&DaemonRecord {
        pid: std::process::id(),
        endpoint: paths.endpoint.clone(),
        protocol: PROTOCOL,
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
            let since = idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= state.idle_timeout {
                info!("idle timeout reached; stopping nexus-daemon");
                break;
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
    if protocol != PROTOCOL {
        let _ = write_server_message(
            &mut stream,
            &ServerMessage::Response {
                id: hello_id,
                response: Response::Error {
                    code: ErrorCode::Protocol,
                    message: format!(
                        "protocol {protocol} is not supported; this daemon speaks {PROTOCOL}"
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
            protocol: PROTOCOL,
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
            let response = handle_request(state, client, request);
            let _ = client.tx.send(ServerMessage::Response { id, response });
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
        Request::ClosePane { pane_key } => {
            if state.panes.read().contains_key(&pane_key) {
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
    if let Some(existing) = state.panes.read().get(&pane_key).cloned() {
        if existing.alive.load(Ordering::Acquire) {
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
    let extra_environment = [
        ("NEXUS_PANE_KEY".to_owned(), pane_key.clone()),
        ("NEXUS_SERVER".to_owned(), state.paths.endpoint.clone()),
        ("NEXUS_BIN_DIR".to_owned(), bin_dir),
    ]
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
        alive: AtomicBool::new(true),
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
                if !state.has_subscribers(&pane.key) {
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
                *pane.latest_snapshot.write() = snapshot.clone();
                if state.has_subscribers(&pane.key) {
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
                        pane.alive.store(false, Ordering::Release);
                        *code
                    }
                    SessionEvent::ReaderClosed
                    | SessionEvent::Fatal(_)
                    | SessionEvent::PaneCrashed(_) => {
                        pane.alive.store(false, Ordering::Release);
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

#[cfg(not(unix))]
fn current_uid() -> Option<u32> {
    None
}
