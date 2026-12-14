use crate::{
    askpass::PromptRouter,
    model::{
        ConflictStrategy, ForwardId, ForwardSpec, OpenSshCapabilities, PromptId, RemoteEditId,
        RemoteEditSnapshot, RemoteEditState, RemoteEntry, RemoteMetadata, RemotePath, SshEvent,
        SshHost, SshHostDraft, SshHostId, SshTerminalSpec, TransferDirection, TransferId,
        TransferSnapshot, TransferState,
    },
    openssh::{ConnectionBroker, MasterConnection, terminal_command},
    sftp::SftpClient,
    store::HostStore,
};
use nexus_domain::SshConfig;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

const COMMAND_QUEUE_CAPACITY: usize = 64;
const EVENT_QUEUE_CAPACITY: usize = 256;

type TransferCancellationMap = HashMap<TransferId, (SshHostId, Arc<AtomicBool>)>;
type RemoteEditMap = HashMap<(SshHostId, String), RemoteEditSnapshot>;

#[derive(Debug)]
enum ServiceCommand {
    ListHosts(flume::Sender<anyhow::Result<Vec<SshHost>>>),
    SaveHost(Box<SshHostDraft>, flume::Sender<anyhow::Result<SshHost>>),
    DeleteHost(SshHostId, flume::Sender<anyhow::Result<bool>>),
    ImportSshConfig(PathBuf, flume::Sender<anyhow::Result<usize>>),
    OpenTerminal(SshHostId, flume::Sender<anyhow::Result<SshTerminalSpec>>),
    Disconnect(SshHostId, flume::Sender<anyhow::Result<bool>>),
    ListDirectory {
        host_id: SshHostId,
        path: RemotePath,
        reply: flume::Sender<anyhow::Result<Vec<RemoteEntry>>>,
    },
    ReadSmallFile {
        host_id: SshHostId,
        path: RemotePath,
        max_bytes: usize,
        reply: flume::Sender<anyhow::Result<Vec<u8>>>,
    },
    StartTransfer(TransferRequest),
    StartRemoteEdit {
        id: RemoteEditId,
        host_id: SshHostId,
        path: RemotePath,
    },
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
    event_tx: flume::Sender<SshEvent>,
    event_rx: flume::Receiver<SshEvent>,
    prompt_router: Arc<PromptRouter>,
    cancellations: Arc<Mutex<TransferCancellationMap>>,
    remote_edits: Arc<Mutex<RemoteEditMap>>,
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
        let remote_edits = Arc::new(Mutex::new(HashMap::new()));
        let worker_router = Arc::clone(&prompt_router);
        let worker_cancellations = Arc::clone(&cancellations);
        let worker_remote_edits = Arc::clone(&remote_edits);
        let panic_event_tx = event_tx.clone();
        let worker_event_tx = event_tx.clone();
        thread::Builder::new()
            .name("nexus-ssh-service".to_owned())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_worker(
                        config,
                        command_rx,
                        worker_event_tx,
                        worker_router,
                        worker_cancellations,
                        worker_remote_edits,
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
            event_tx,
            event_rx,
            prompt_router,
            cancellations,
            remote_edits,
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
        self.request(|reply| ServiceCommand::SaveHost(Box::new(draft), reply))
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

    pub fn read_small_file(
        &self,
        host_id: SshHostId,
        path: RemotePath,
        max_bytes: usize,
    ) -> anyhow::Result<flume::Receiver<anyhow::Result<Vec<u8>>>> {
        self.request(|reply| ServiceCommand::ReadSmallFile {
            host_id,
            path,
            max_bytes,
            reply,
        })
    }

    pub fn start_transfer(&self, request: TransferRequest) -> anyhow::Result<TransferId> {
        let id = request.id;
        self.command_tx
            .try_send(ServiceCommand::StartTransfer(request))
            .map_err(|error| map_try_send(&error))?;
        Ok(id)
    }

    pub fn start_remote_edit(
        &self,
        host_id: SshHostId,
        path: RemotePath,
    ) -> anyhow::Result<RemoteEditId> {
        let key = (host_id, path.as_str().to_owned());
        if let Some(existing) = self.remote_edits.lock().get(&key).cloned() {
            let mut focus = existing.clone();
            if focus.local_path.is_some()
                && matches!(
                    focus.state,
                    RemoteEditState::Ready
                        | RemoteEditState::Watching
                        | RemoteEditState::Saved
                        | RemoteEditState::Conflict
                )
            {
                focus.state = RemoteEditState::Ready;
            }
            let _ = self.event_tx.try_send(SshEvent::RemoteEditUpdated(focus));
            return Ok(existing.id);
        }
        let id = RemoteEditId::new();
        let snapshot = RemoteEditSnapshot {
            id,
            host_id,
            remote_path: path.clone(),
            local_path: None,
            state: RemoteEditState::Preparing,
            error: None,
        };
        let rollback_key = key.clone();
        self.remote_edits.lock().insert(key, snapshot.clone());
        let _ = self
            .event_tx
            .try_send(SshEvent::RemoteEditUpdated(snapshot));
        if let Err(error) =
            self.command_tx
                .try_send(ServiceCommand::StartRemoteEdit { id, host_id, path })
        {
            self.remote_edits.lock().remove(&rollback_key);
            return Err(map_try_send(&error));
        }
        Ok(id)
    }

    #[must_use]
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

    #[must_use]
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
            .map_err(|error| map_try_send(&error))?;
        Ok(reply_rx)
    }
}

/// Why a remote-file request has no master connection.
///
/// Direct (non-multiplexed) sessions, which is what a Windows OpenSSH client gets, cannot reuse
/// the pane's authentication for SFTP, so the message names that instead of the generic
/// "host is not connected" that would read like a UI bug.
fn missing_connection_error(broker: Option<&ConnectionBroker>) -> String {
    broker.map_or_else(
        || "SSH runtime is unavailable".to_owned(),
        |broker| {
            if broker.multiplexed() {
                "host is not connected".to_owned()
            } else {
                "this OpenSSH client cannot multiplex; remote file browsing needs a \
                 ControlMaster-capable client"
                    .to_owned()
            }
        },
    )
}

// Worker entrypoint intentionally owns all thread-lifetime resources.
#[allow(clippy::needless_pass_by_value)]
fn run_worker(
    config: SshConfig,
    command_rx: flume::Receiver<ServiceCommand>,
    event_tx: flume::Sender<SshEvent>,
    prompt_router: Arc<PromptRouter>,
    cancellations: Arc<Mutex<TransferCancellationMap>>,
    remote_edits: Arc<Mutex<RemoteEditMap>>,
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
    let health_interval = Duration::from_secs(config.keepalive_interval_seconds.clamp(2, 5));
    let mut last_health_probe = Instant::now();

    loop {
        if last_health_probe.elapsed() >= health_interval {
            if let Some(broker) = broker.as_mut() {
                broker.poll_connections();
            }
            last_health_probe = Instant::now();
        }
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
                    .and_then(|store| store.upsert(*draft));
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
                    let broker = broker
                        .as_mut()
                        .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))?;
                    // A client without ControlMaster support cannot share an authenticated
                    // master, so the pane runs its own ssh and authenticates in the terminal.
                    let spec = if broker.multiplexed() {
                        broker.connect(&host)?.terminal_spec()
                    } else {
                        broker.direct_terminal_spec(&host)
                    };
                    if let Some(store) = store.as_mut() {
                        let _ = store.mark_connected(id);
                    }
                    Ok(spec)
                })();
                if let Err(error) = &result {
                    let _ = event_tx.send(SshEvent::ConnectionStatus {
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
                let connection_error = missing_connection_error(broker.as_ref());
                let event_tx = event_tx.clone();
                let reply_for_worker = reply.clone();
                let spawn_result = thread::Builder::new()
                    .name(format!("nexus-sftp-list-{host_id}"))
                    .spawn(move || {
                        let result = (|| {
                            let connection =
                                connection.ok_or_else(|| anyhow::anyhow!("{connection_error}"))?;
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
            ServiceCommand::ReadSmallFile {
                host_id,
                path,
                max_bytes,
                reply,
            } => {
                let connection = broker
                    .as_ref()
                    .and_then(|broker| broker.connection_for_host(host_id));
                let connection_error = missing_connection_error(broker.as_ref());
                let reply_for_worker = reply.clone();
                let spawn_result = thread::Builder::new()
                    .name(format!("nexus-sftp-read-{host_id}"))
                    .spawn(move || {
                        let result = (|| {
                            let connection =
                                connection.ok_or_else(|| anyhow::anyhow!("{connection_error}"))?;
                            let mut client = SftpClient::connect(&connection)?;
                            client.read_small_file(&path, max_bytes)
                        })();
                        let _ = reply_for_worker.send(result);
                    });
                if let Err(error) = spawn_result {
                    let _ = reply.send(Err(anyhow::anyhow!(
                        "failed to start bounded SFTP read worker: {error}"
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
                        // Progress snapshots are coalescible, but the terminal state is
                        // authoritative for queue cleanup and SFTP directory refresh.
                        let _ = event_for_transfer.send(SshEvent::TransferUpdated(final_snapshot));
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
            ServiceCommand::StartRemoteEdit { id, host_id, path } => {
                let connection = broker
                    .as_ref()
                    .and_then(|broker| broker.connection_for_host(host_id));
                let event_for_edit = event_tx.clone();
                let edits_for_worker = Arc::clone(&remote_edits);
                let path_for_thread = path.clone();
                let spawn_result = thread::Builder::new()
                    .name(format!("nexus-remote-edit-{id}"))
                    .spawn(move || {
                        run_remote_edit(
                            id,
                            host_id,
                            path_for_thread,
                            connection,
                            event_for_edit,
                            edits_for_worker,
                        );
                    });
                if let Err(error) = spawn_result {
                    publish_remote_edit(
                        &event_tx,
                        &remote_edits,
                        RemoteEditSnapshot {
                            id,
                            host_id,
                            remote_path: path,
                            local_path: None,
                            state: RemoteEditState::Failed,
                            error: Some(format!("failed to start remote edit worker: {error}")),
                        },
                    );
                }
            }
            ServiceCommand::StartForward(spec, reply) => {
                let result = broker
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
                    .and_then(|broker| broker.start_forward(&spec));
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
                // Probe the client even when the broker could not start, so the advisory names
                // the real cause instead of "install OpenSSH" for every startup failure.
                let result = broker.as_ref().map_or_else(
                    || crate::openssh::discover_openssh(config.openssh_path.as_deref()),
                    |broker| Ok(ConnectionBroker::capabilities(broker)),
                );
                let _ = reply.send(result);
            }
        }
    }
}

// Remote-edit worker owns its path, sender, and shared state for the thread lifetime.
#[allow(clippy::needless_pass_by_value)]
fn run_remote_edit(
    id: RemoteEditId,
    host_id: SshHostId,
    remote_path: RemotePath,
    connection: Option<Arc<MasterConnection>>,
    event_tx: flume::Sender<SshEvent>,
    remote_edits: Arc<Mutex<RemoteEditMap>>,
) {
    let key = (host_id, remote_path.as_str().to_owned());
    let result = (|| -> anyhow::Result<()> {
        let connection = connection.ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
        let edit_root = remote_edit_root(id)?;
        let local_path = edit_root.join(remote_edit_file_name(&remote_path));
        let mut client = SftpClient::connect(&connection)?;
        let baseline = client
            .metadata(&remote_path)?
            .ok_or_else(|| anyhow::anyhow!("remote file does not exist"))?;
        validate_remote_edit_file_type(&baseline)?;
        if baseline.size.is_some_and(|size| size > 20 * 1024 * 1024) {
            anyhow::bail!("remote file exceeds the 20 MiB edit limit")
        }
        publish_remote_edit(
            &event_tx,
            &remote_edits,
            RemoteEditSnapshot {
                id,
                host_id,
                remote_path: remote_path.clone(),
                local_path: Some(local_path.clone()),
                state: RemoteEditState::Downloading,
                error: None,
            },
        );
        let cancelled = AtomicBool::new(false);
        client.download(
            TransferId::new(),
            &connection.host,
            &remote_path,
            &local_path,
            ConflictStrategy::Overwrite,
            128 * 1024,
            &cancelled,
            |_| {},
        )?;
        secure_remote_edit_file(&local_path)?;
        let mut probe = fs::File::open(&local_path)?;
        let mut head = vec![0_u8; 8 * 1024];
        let amount = probe.read(&mut head)?;
        if head[..amount].contains(&0) {
            anyhow::bail!("remote file appears to be binary and was not opened for text editing")
        }
        publish_remote_edit(
            &event_tx,
            &remote_edits,
            RemoteEditSnapshot {
                id,
                host_id,
                remote_path: remote_path.clone(),
                local_path: Some(local_path.clone()),
                state: RemoteEditState::Ready,
                error: None,
            },
        );
        publish_remote_edit(
            &event_tx,
            &remote_edits,
            RemoteEditSnapshot {
                id,
                host_id,
                remote_path: remote_path.clone(),
                local_path: Some(local_path.clone()),
                state: RemoteEditState::Watching,
                error: None,
            },
        );

        let mut baseline = remote_fingerprint(&baseline);
        // Editors on macOS commonly save by writing a sibling file and atomically
        // renaming it over the original. Track mtime/length plus file identity, and
        // hash content only after the inexpensive stamp changes. This catches both
        // in-place and atomic-save workflows without rereading the file twice a second.
        let initial_stamp = local_file_stamp(&local_path)?;
        let mut local_fingerprint = local_file_fingerprint(&local_path, initial_stamp)?;
        let expires_at = std::time::Instant::now() + Duration::from_hours(12);
        let mut closed = false;
        let mut missing_polls = 0_u8;
        while std::time::Instant::now() < expires_at {
            thread::sleep(Duration::from_millis(450));
            let changed_stamp = match local_file_stamp(&local_path) {
                Ok(value) => {
                    missing_polls = 0;
                    value
                }
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
                {
                    // Some editors briefly unlink the old file before renaming the
                    // replacement. Tolerate that transient window before treating the
                    // edit session as closed.
                    missing_polls = missing_polls.saturating_add(1);
                    if missing_polls < 5 {
                        continue;
                    }
                    publish_remote_edit(
                        &event_tx,
                        &remote_edits,
                        RemoteEditSnapshot {
                            id,
                            host_id,
                            remote_path: remote_path.clone(),
                            local_path: Some(local_path.clone()),
                            state: RemoteEditState::Closed,
                            error: None,
                        },
                    );
                    closed = true;
                    break;
                }
                Err(error) => return Err(error),
            };
            if changed_stamp == local_fingerprint.stamp {
                continue;
            }
            thread::sleep(Duration::from_millis(350));
            let stable_stamp = local_file_stamp(&local_path)?;
            if stable_stamp != changed_stamp {
                continue;
            }
            let stable_fingerprint = local_file_fingerprint(&local_path, stable_stamp)?;
            if stable_fingerprint.digest == local_fingerprint.digest {
                local_fingerprint = stable_fingerprint;
                continue;
            }
            let mut client = SftpClient::connect(&connection)?;
            let current = client
                .metadata(&remote_path)?
                .ok_or_else(|| anyhow::anyhow!("remote file disappeared while being edited"))?;
            if remote_fingerprint(&current) != baseline {
                publish_remote_edit(
                    &event_tx,
                    &remote_edits,
                    RemoteEditSnapshot {
                        id,
                        host_id,
                        remote_path: remote_path.clone(),
                        local_path: Some(local_path.clone()),
                        state: RemoteEditState::Conflict,
                        error: Some(
                            "remote file changed since download; local copy was preserved and not uploaded"
                                .to_owned(),
                        ),
                    },
                );
                return Ok(());
            }
            publish_remote_edit(
                &event_tx,
                &remote_edits,
                RemoteEditSnapshot {
                    id,
                    host_id,
                    remote_path: remote_path.clone(),
                    local_path: Some(local_path.clone()),
                    state: RemoteEditState::Uploading,
                    error: None,
                },
            );
            client.upload(
                TransferId::new(),
                &connection.host,
                &local_path,
                &remote_path,
                ConflictStrategy::Overwrite,
                128 * 1024,
                &cancelled,
                |_| {},
            )?;
            baseline = client
                .metadata(&remote_path)?
                .map_or(baseline, |metadata| remote_fingerprint(&metadata));
            local_fingerprint = stable_fingerprint;
            publish_remote_edit(
                &event_tx,
                &remote_edits,
                RemoteEditSnapshot {
                    id,
                    host_id,
                    remote_path: remote_path.clone(),
                    local_path: Some(local_path.clone()),
                    state: RemoteEditState::Saved,
                    error: None,
                },
            );
        }
        if !closed {
            publish_remote_edit(
                &event_tx,
                &remote_edits,
                RemoteEditSnapshot {
                    id,
                    host_id,
                    remote_path: remote_path.clone(),
                    local_path: Some(local_path),
                    state: RemoteEditState::Closed,
                    error: Some(
                        "remote edit watcher expired after 12 hours; reopen the file to continue syncing"
                            .to_owned(),
                    ),
                },
            );
        }
        Ok(())
    })();

    if let Err(error) = result {
        let local_path = remote_edits
            .lock()
            .get(&key)
            .and_then(|snapshot| snapshot.local_path.clone());
        publish_remote_edit(
            &event_tx,
            &remote_edits,
            RemoteEditSnapshot {
                id,
                host_id,
                remote_path: remote_path.clone(),
                local_path,
                state: RemoteEditState::Failed,
                error: Some(error.to_string()),
            },
        );
    }
    if remote_edits.lock().get(&key).is_some_and(|snapshot| {
        matches!(
            snapshot.state,
            RemoteEditState::Closed | RemoteEditState::Failed
        )
    }) {
        remote_edits.lock().remove(&key);
    }
}

fn publish_remote_edit(
    event_tx: &flume::Sender<SshEvent>,
    remote_edits: &Arc<Mutex<RemoteEditMap>>,
    snapshot: RemoteEditSnapshot,
) {
    remote_edits.lock().insert(
        (snapshot.host_id, snapshot.remote_path.as_str().to_owned()),
        snapshot.clone(),
    );
    let _ = event_tx.send(SshEvent::RemoteEditUpdated(snapshot));
}

fn remote_edit_root(id: RemoteEditId) -> anyhow::Result<PathBuf> {
    let root = std::env::temp_dir()
        .join("nexus-terminal-remote-edit")
        .join(id.to_string());
    fs::create_dir_all(&root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    }
    Ok(root)
}

// On Windows the body reduces to `Ok(())` (no POSIX mode bits), so clippy sees the wrapper
// as unnecessary there; on Unix the `?` above keeps the `Result` meaningful.
#[cfg_attr(not(unix), allow(clippy::unnecessary_wraps))]
fn secure_remote_edit_file(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    // Windows has no POSIX mode bits; the file inherits the remote-edit root's ACL.
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn remote_edit_file_name(path: &RemotePath) -> String {
    path.as_str()
        .rsplit('/')
        .find(|value| !value.is_empty())
        .map(|value| {
            value
                .chars()
                .map(|ch| {
                    if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                        ch
                    } else {
                        '_'
                    }
                })
                .take(160)
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "remote-file".to_owned())
}

fn validate_remote_edit_file_type(metadata: &RemoteMetadata) -> anyhow::Result<()> {
    let Some(mode) = metadata.permissions.map(|value| value & 0o170_000) else {
        return Ok(());
    };
    match mode {
        0 | 0o100_000 => Ok(()),
        0o040_000 => anyhow::bail!("remote path is a directory, not an editable file"),
        0o120_000 => {
            anyhow::bail!("remote path is a symbolic link; edit its resolved target explicitly")
        }
        _ => anyhow::bail!("remote path is not a regular file"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LocalFileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LocalFileFingerprint {
    stamp: LocalFileStamp,
    digest: [u8; 32],
}

fn local_file_stamp(path: &Path) -> anyhow::Result<LocalFileStamp> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        anyhow::bail!("local edit copy is no longer a regular file")
    }
    Ok(LocalFileStamp {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        device: metadata.dev(),
        #[cfg(unix)]
        inode: metadata.ino(),
    })
}

fn local_file_fingerprint(
    path: &Path,
    stamp: LocalFileStamp,
) -> anyhow::Result<LocalFileFingerprint> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let amount = file.read(&mut buffer)?;
        if amount == 0 {
            break;
        }
        hasher.update(&buffer[..amount]);
    }
    Ok(LocalFileFingerprint {
        stamp,
        digest: hasher.finalize().into(),
    })
}

fn remote_fingerprint(metadata: &RemoteMetadata) -> (Option<u64>, Option<u32>, Option<u32>) {
    (metadata.size, metadata.modified_at, metadata.permissions)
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

fn map_try_send(error: &flume::TrySendError<ServiceCommand>) -> anyhow::Error {
    match error {
        flume::TrySendError::Full(_) => anyhow::anyhow!("SSH service queue is busy"),
        flume::TrySendError::Disconnected(_) => anyhow::anyhow!("SSH service is closed"),
    }
}

#[must_use]
pub fn session_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
    terminal_command(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_edit_accepts_regular_files_and_rejects_directories() {
        let regular = RemoteMetadata {
            permissions: Some(0o100_644),
            ..RemoteMetadata::default()
        };
        let directory = RemoteMetadata {
            permissions: Some(0o040_755),
            ..RemoteMetadata::default()
        };
        assert!(validate_remote_edit_file_type(&regular).is_ok());
        assert!(validate_remote_edit_file_type(&directory).is_err());
    }

    #[test]
    fn remote_edit_rejects_symbolic_links() {
        let symlink = RemoteMetadata {
            permissions: Some(0o120_777),
            ..RemoteMetadata::default()
        };
        assert!(validate_remote_edit_file_type(&symlink).is_err());
    }

    #[test]
    fn remote_edit_temp_name_is_sanitized() {
        let path = RemotePath::new("/etc/my config?.toml").expect("valid remote path");
        assert_eq!(remote_edit_file_name(&path), "my_config_.toml");
    }

    #[test]
    fn remote_edit_fingerprint_detects_same_length_content_change() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("remote.txt");
        fs::write(&path, b"alpha").expect("write baseline");
        let baseline_stamp = local_file_stamp(&path).expect("baseline stamp");
        let baseline = local_file_fingerprint(&path, baseline_stamp).expect("baseline hash");
        fs::write(&path, b"bravo").expect("write changed content");
        let changed_stamp = local_file_stamp(&path).expect("changed stamp");
        let changed = local_file_fingerprint(&path, changed_stamp).expect("changed hash");
        assert_ne!(baseline.digest, changed.digest);
    }
}
