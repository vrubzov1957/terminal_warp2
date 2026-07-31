use crate::{
    askpass::PromptRouter,
    model::{
        ConflictStrategy, ForwardId, ForwardSpec, OpenSshCapabilities, PromptId, RemoteEntry,
        RemotePath, SshEvent, SshHost, SshHostDraft, SshHostId, SshTerminalSpec, TransferDirection,
        TransferId, TransferSnapshot, TransferState,
    },
    openssh::{ConnectionBroker, terminal_command},
    sftp::SftpClient,
    store::HostStore,
};
use nexus_domain::SshConfig;
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

const COMMAND_QUEUE_CAPACITY: usize = 64;
const EVENT_QUEUE_CAPACITY: usize = 256;

type TransferCancellationMap = HashMap<TransferId, (SshHostId, Arc<AtomicBool>)>;

#[derive(Debug)]
enum ServiceCommand {
    ListHosts(flume::Sender<anyhow::Result<Vec<SshHost>>>),
    SaveHost(SshHostDraft, flume::Sender<anyhow::Result<SshHost>>),
    DeleteHost(SshHostId, flume::Sender<anyhow::Result<bool>>),
    ImportSshConfig(PathBuf, flume::Sender<anyhow::Result<usize>>),
    OpenTerminal(SshHostId, flume::Sender<anyhow::Result<SshTerminalSpec>>),
    Disconnect(SshHostId, flume::Sender<anyhow::Result<bool>>),
    ListDirectory {
        host_id: SshHostId,
        path: RemotePath,
        reply: flume::Sender<anyhow::Result<Vec<RemoteEntry>>>,
    },
    StartTransfer(TransferRequest),
    StartForward(ForwardSpec, flume::Sender<anyhow::Result<()>>),
    StopForward(ForwardId, flume::Sender<anyhow::Result<bool>>),
    Capabilities(flume::Sender<anyhow::Result<OpenSshCapabilities>>),
}

#[derive(Clone, Debug)]
pub struct TransferRequest {
    pub id: TransferId,
    pub host_id: SshHostId,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: RemotePath,
    pub conflict: ConflictStrategy,
}

impl TransferRequest {
    #[must_use]
    pub fn upload(host_id: SshHostId, local_path: PathBuf, remote_path: RemotePath) -> Self {
        Self {
            id: TransferId::new(),
            host_id,
            direction: TransferDirection::Upload,
            local_path,
            remote_path,
            conflict: ConflictStrategy::Ask,
        }
    }

    #[must_use]
    pub fn download(host_id: SshHostId, remote_path: RemotePath, local_path: PathBuf) -> Self {
        Self {
            id: TransferId::new(),
            host_id,
            direction: TransferDirection::Download,
            local_path,
            remote_path,
            conflict: ConflictStrategy::Ask,
        }
    }
}

#[derive(Clone)]
pub struct SshService {
    command_tx: flume::Sender<ServiceCommand>,
    event_rx: flume::Receiver<SshEvent>,
    prompt_router: Arc<PromptRouter>,
    cancellations: Arc<Mutex<TransferCancellationMap>>,
}

impl std::fmt::Debug for SshService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshService").finish_non_exhaustive()
    }
}

impl SshService {
    #[must_use]
    pub fn open(config: SshConfig) -> Self {
        let (command_tx, command_rx) = flume::bounded(COMMAND_QUEUE_CAPACITY);
        let (event_tx, event_rx) = flume::bounded(EVENT_QUEUE_CAPACITY);
        let prompt_router = Arc::new(PromptRouter::default());
        let cancellations = Arc::new(Mutex::new(HashMap::new()));
        let worker_router = Arc::clone(&prompt_router);
        let worker_cancellations = Arc::clone(&cancellations);
        let panic_event_tx = event_tx.clone();
        thread::Builder::new()
            .name("nexus-ssh-service".to_owned())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_worker(
                        config,
                        command_rx,
                        event_tx,
                        worker_router,
                        worker_cancellations,
                    );
                }));
                if result.is_err() {
                    let _ = panic_event_tx.try_send(SshEvent::Warning(
                        "SSH service worker panicked; active SSH operations were isolated"
                            .to_owned(),
                    ));
                }
            })
            .expect("spawn SSH service worker");
        Self {
            command_tx,
            event_rx,
            prompt_router,
            cancellations,
        }
    }

    #[must_use]
    pub fn events(&self) -> flume::Receiver<SshEvent> {
        self.event_rx.clone()
    }

    pub fn list_hosts(&self) -> anyhow::Result<flume::Receiver<anyhow::Result<Vec<SshHost>>>> {
        self.request(ServiceCommand::ListHosts)
    }

    pub fn save_host(
        &self,
        draft: SshHostDraft,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<SshHost>>> {
        self.request(|reply| ServiceCommand::SaveHost(draft, reply))
    }

    pub fn delete_host(
        &self,
        id: SshHostId,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
        self.request(|reply| ServiceCommand::DeleteHost(id, reply))
    }

    pub fn import_ssh_config(
        &self,
        path: PathBuf,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<usize>>> {
        self.request(|reply| ServiceCommand::ImportSshConfig(path, reply))
    }

    pub fn open_terminal(
        &self,
        id: SshHostId,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<SshTerminalSpec>>> {
        self.request(|reply| ServiceCommand::OpenTerminal(id, reply))
    }

    pub fn disconnect(
        &self,
        id: SshHostId,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
        self.request(|reply| ServiceCommand::Disconnect(id, reply))
    }

    pub fn list_directory(
        &self,
        host_id: SshHostId,
        path: RemotePath,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<Vec<RemoteEntry>>>> {
        self.request(|reply| ServiceCommand::ListDirectory {
            host_id,
            path,
            reply,
        })
    }

    pub fn start_transfer(&self, request: TransferRequest) -> anyhow::Result<TransferId> {
        let id = request.id;
        self.command_tx
            .try_send(ServiceCommand::StartTransfer(request))
            .map_err(map_try_send)?;
        Ok(id)
    }

    pub fn cancel_transfer(&self, id: TransferId) -> bool {
        self.cancellations
            .lock()
            .get(&id)
            .is_some_and(|(_, token)| {
                token.store(true, Ordering::Relaxed);
                true
            })
    }

    pub fn start_forward(
        &self,
        spec: ForwardSpec,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<()>>> {
        self.request(|reply| ServiceCommand::StartForward(spec, reply))
    }

    pub fn stop_forward(
        &self,
        id: ForwardId,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
        self.request(|reply| ServiceCommand::StopForward(id, reply))
    }

    pub fn capabilities(
        &self,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<OpenSshCapabilities>>> {
        self.request(ServiceCommand::Capabilities)
    }

    pub fn respond_to_prompt(
        &self,
        prompt_id: PromptId,
        response: Option<String>,
        remember: bool,
    ) -> bool {
        self.prompt_router.respond(prompt_id, response, remember)
    }

    fn request<T: Send + 'static>(
        &self,
        build: impl FnOnce(flume::Sender<anyhow::Result<T>>) -> ServiceCommand,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<T>>> {
        let (reply_tx, reply_rx) = flume::bounded(1);
        self.command_tx
            .try_send(build(reply_tx))
            .map_err(map_try_send)?;
        Ok(reply_rx)
    }
}

fn run_worker(
    config: SshConfig,
    command_rx: flume::Receiver<ServiceCommand>,
    event_tx: flume::Sender<SshEvent>,
    prompt_router: Arc<PromptRouter>,
    cancellations: Arc<Mutex<TransferCancellationMap>>,
) {
    let mut store = match HostStore::open_default() {
        Ok(store) => Some(store),
        Err(error) => {
            let _ = event_tx.try_send(SshEvent::Warning(format!(
                "SSH host workspace is unavailable: {error}"
            )));
            None
        }
    };
    let mut broker = if config.enabled {
        match ConnectionBroker::new(config.clone(), event_tx.clone(), prompt_router) {
            Ok(broker) => Some(broker),
            Err(error) => {
                let _ = event_tx.try_send(SshEvent::Warning(format!(
                    "SSH runtime is unavailable: {error}"
                )));
                None
            }
        }
    } else {
        None
    };

    loop {
        let command = match command_rx.recv_timeout(Duration::from_millis(750)) {
            Ok(command) => command,
            Err(flume::RecvTimeoutError::Timeout) => {
                if let Some(store) = store.as_mut() {
                    match store.refresh_if_changed() {
                        Ok(Some(hosts)) => {
                            let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
                            emit_store_diagnostics(store, &event_tx);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            let _ = event_tx.try_send(SshEvent::Warning(format!(
                                "SSH host workspace refresh failed: {error}"
                            )));
                        }
                    }
                }
                continue;
            }
            Err(flume::RecvTimeoutError::Disconnected) => break,
        };
        match command {
            ServiceCommand::ListHosts(reply) => {
                let result = store
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH host workspace is unavailable"))
                    .and_then(HostStore::list_hosts);
                if let Some(store) = store.as_mut() {
                    emit_store_diagnostics(store, &event_tx);
                }
                let _ = reply.send(result);
            }
            ServiceCommand::SaveHost(draft, reply) => {
                let result = store
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH host workspace is unavailable"))
                    .and_then(|store| store.upsert(draft));
                if result.is_ok()
                    && let Some(store) = store.as_mut()
                    && let Ok(hosts) = store.list_hosts()
                {
                    let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
                    emit_store_diagnostics(store, &event_tx);
                }
                let _ = reply.send(result);
            }
            ServiceCommand::DeleteHost(id, reply) => {
                if let Some(broker) = broker.as_mut() {
                    broker.disconnect_host(id);
                }
                let result = store
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH host workspace is unavailable"))
                    .and_then(|store| store.delete(id));
                if result.as_ref().is_ok_and(|deleted| *deleted)
                    && let Some(store) = store.as_mut()
                    && let Ok(hosts) = store.list_hosts()
                {
                    let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
                    emit_store_diagnostics(store, &event_tx);
                }
                let _ = reply.send(result);
            }
            ServiceCommand::ImportSshConfig(path, reply) => {
                let result = (|| {
                    let aliases = crate::config_import::discover_aliases(&path)?;
                    let store = store
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("SSH host workspace is unavailable"))?;
                    let imported = store.import_aliases(&aliases)?;
                    let hosts = store.list_hosts()?;
                    let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
                    emit_store_diagnostics(store, &event_tx);
                    Ok(imported)
                })();
                let _ = reply.send(result);
            }
            ServiceCommand::OpenTerminal(id, reply) => {
                let result: anyhow::Result<SshTerminalSpec> = (|| {
                    let host = store
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("SSH host workspace is unavailable"))?
                        .get_host(id)?
                        .ok_or_else(|| anyhow::anyhow!("SSH host was not found"))?;
                    let connection = broker
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))?
                        .connect(host)?;
                    if let Some(store) = store.as_mut() {
                        let _ = store.mark_connected(id);
                    }
                    Ok(connection.terminal_spec())
                })();
                if let Err(error) = &result {
                    let _ = event_tx.try_send(SshEvent::ConnectionStatus {
                        host_id: id,
                        connection_id: None,
                        status: crate::model::ConnectionStatus::Failed,
                        detail: Some(error.to_string()),
                    });
                }
                let _ = reply.send(result);
            }
            ServiceCommand::Disconnect(id, reply) => {
                let result = broker
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
                    .map(|broker| broker.disconnect_host(id));
                let _ = reply.send(result);
            }
            ServiceCommand::ListDirectory {
                host_id,
                path,
                reply,
            } => {
                let connection = broker
                    .as_ref()
                    .and_then(|broker| broker.connection_for_host(host_id));
                let event_tx = event_tx.clone();
                let reply_for_worker = reply.clone();
                let spawn_result = thread::Builder::new()
                    .name(format!("nexus-sftp-list-{host_id}"))
                    .spawn(move || {
                        let result = (|| {
                            let connection = connection
                                .ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
                            let mut client = SftpClient::connect(&connection)?;
                            let entries = client.list_directory(&path)?;
                            let _ = event_tx.try_send(SshEvent::RemoteDirectory {
                                host_id,
                                path: path.clone(),
                                entries: entries.clone(),
                            });
                            Ok(entries)
                        })();
                        let _ = reply_for_worker.send(result);
                    });
                if let Err(error) = spawn_result {
                    let _ = reply.send(Err(anyhow::anyhow!(
                        "failed to start SFTP directory worker: {error}"
                    )));
                }
            }
            ServiceCommand::StartTransfer(request) => {
                let active = cancellations.lock();
                if active.len() >= config.max_transfers {
                    drop(active);
                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
                        &request,
                        "global transfer concurrency limit reached",
                    )));
                    continue;
                }
                let active_for_host = active
                    .values()
                    .filter(|(host_id, _)| *host_id == request.host_id)
                    .count();
                drop(active);
                if active_for_host >= config.max_transfers_per_host {
                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
                        &request,
                        "per-host transfer concurrency limit reached",
                    )));
                    continue;
                }
                let connection = broker
                    .as_ref()
                    .and_then(|broker| broker.connection_for_host(request.host_id));
                let Some(connection) = connection else {
                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
                        &request,
                        "host is not connected",
                    )));
                    continue;
                };
                let cancelled = Arc::new(AtomicBool::new(false));
                cancellations
                    .lock()
                    .insert(request.id, (request.host_id, Arc::clone(&cancelled)));
                let _ = event_tx.try_send(SshEvent::TransferUpdated(transfer_snapshot(
                    &request,
                    TransferState::Queued,
                )));
                let event_for_transfer = event_tx.clone();
                let cancellations_for_transfer = Arc::clone(&cancellations);
                let chunk_size = config.transfer_chunk_bytes;
                let transfer_id = request.id;
                let request_for_thread = request.clone();
                let spawn_result = thread::Builder::new()
                    .name(format!("nexus-transfer-{transfer_id}"))
                    .spawn(move || {
                        let initial =
                            transfer_snapshot(&request_for_thread, TransferState::Connecting);
                        let latest = Arc::new(Mutex::new(initial.clone()));
                        let _ = event_for_transfer.try_send(SshEvent::TransferUpdated(initial));
                        let result = (|| {
                            let mut client = SftpClient::connect(&connection)?;
                            let latest_for_progress = Arc::clone(&latest);
                            let publish = |snapshot: TransferSnapshot| {
                                *latest_for_progress.lock() = snapshot.clone();
                                let _ = event_for_transfer
                                    .try_send(SshEvent::TransferUpdated(snapshot));
                            };
                            match request_for_thread.direction {
                                TransferDirection::Upload => client.upload(
                                    request_for_thread.id,
                                    &connection.host,
                                    &request_for_thread.local_path,
                                    &request_for_thread.remote_path,
                                    request_for_thread.conflict,
                                    chunk_size,
                                    &cancelled,
                                    publish,
                                ),
                                TransferDirection::Download => client.download(
                                    request_for_thread.id,
                                    &connection.host,
                                    &request_for_thread.remote_path,
                                    &request_for_thread.local_path,
                                    request_for_thread.conflict,
                                    chunk_size,
                                    &cancelled,
                                    publish,
                                ),
                            }
                        })();
                        let mut final_snapshot = latest.lock().clone();
                        final_snapshot.state = match result {
                            Ok(()) => TransferState::Completed,
                            Err(ref error) if cancelled.load(Ordering::Relaxed) => {
                                final_snapshot.error = Some(error.to_string());
                                TransferState::Cancelled
                            }
                            Err(ref error) => {
                                final_snapshot.error = Some(error.to_string());
                                TransferState::Failed
                            }
                        };
                        let _ =
                            event_for_transfer.try_send(SshEvent::TransferUpdated(final_snapshot));
                        cancellations_for_transfer.lock().remove(&transfer_id);
                    });
                if let Err(error) = spawn_result {
                    cancellations.lock().remove(&transfer_id);
                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
                        &request,
                        &format!("failed to start transfer worker: {error}"),
                    )));
                }
            }
            ServiceCommand::StartForward(spec, reply) => {
                let result = broker
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
                    .and_then(|broker| broker.start_forward(spec));
                let _ = reply.send(result);
            }
            ServiceCommand::StopForward(id, reply) => {
                let result = broker
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
                    .map(|broker| broker.stop_forward(id));
                let _ = reply.send(result);
            }
            ServiceCommand::Capabilities(reply) => {
                let result = broker
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
                    .map(ConnectionBroker::capabilities);
                let _ = reply.send(result);
            }
        }
    }
}

fn transfer_snapshot(request: &TransferRequest, state: TransferState) -> TransferSnapshot {
    TransferSnapshot {
        id: request.id,
        host_id: request.host_id,
        direction: request.direction,
        local_path: request.local_path.clone(),
        remote_path: request.remote_path.clone(),
        state,
        bytes_done: 0,
        bytes_total: None,
        bytes_per_second: 0.0,
        eta: None,
        attempts: 1,
        error: None,
    }
}

fn emit_store_diagnostics(store: &mut HostStore, event_tx: &flume::Sender<SshEvent>) {
    for diagnostic in store.take_diagnostics() {
        let _ = event_tx.try_send(SshEvent::Warning(format!(
            "Ignored invalid SSH host file: {diagnostic}"
        )));
    }
}

fn failed_transfer(request: &TransferRequest, message: &str) -> TransferSnapshot {
    let mut snapshot = transfer_snapshot(request, TransferState::Failed);
    snapshot.error = Some(message.to_owned());
    snapshot
}

fn map_try_send(error: flume::TrySendError<ServiceCommand>) -> anyhow::Error {
    match error {
        flume::TrySendError::Full(_) => anyhow::anyhow!("SSH service queue is busy"),
        flume::TrySendError::Disconnected(_) => anyhow::anyhow!("SSH service is closed"),
    }
}

#[must_use]
pub fn session_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
    terminal_command(spec)
}
