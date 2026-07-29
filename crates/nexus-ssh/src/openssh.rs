use crate::{
    askpass::{AskpassBroker, PromptRouter},
    model::{
        ConnectionId, ConnectionKey, ConnectionStatus, ForwardKind, ForwardSpec, HostKeyPolicy,
        OpenSshCapabilities, PasswordReference, RemoteMode, SshEvent, SshHost, SshTerminalSpec,
    },
};
use nexus_domain::{PaneKind, RemoteInteractionMode, SshConfig};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const ERROR_CAPTURE_LIMIT: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) struct MasterConnection {
    pub id: ConnectionId,
    pub host: SshHost,
    pub socket_path: PathBuf,
    child: Mutex<Child>,
    _askpass: AskpassBroker,
    ssh: PathBuf,
}

impl MasterConnection {
    pub fn terminal_spec(&self) -> SshTerminalSpec {
        let mut args = vec![OsString::from("-tt")];
        args.extend(control_client_args(&self.socket_path));
        args.push(OsString::from(self.host.target()));
        if self.host.remote_mode == RemoteMode::Enhanced {
            let bootstrap = self.host.remote_shell.as_deref().unwrap_or("$SHELL -l");
            args.push(OsString::from(format!(
                "NEXUS_REMOTE=1 NEXUS_SESSION_ID={} TERM_PROGRAM=NexusTerminal {bootstrap}",
                nexus_session::SessionCommand::SESSION_ID_PLACEHOLDER
            )));
        }
        SshTerminalSpec {
            host: self.host.clone(),
            connection_id: self.id,
            executable: self.ssh.clone(),
            args,
            environment: Vec::new(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
            enhanced_requested: self.host.remote_mode == RemoteMode::Enhanced,
        }
    }

    pub fn stop(&self) {
        let _ = Command::new(&self.ssh)
            .args(control_client_args(&self.socket_path))
            .args([OsString::from("-O"), OsString::from("exit")])
            .arg(self.host.target())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.lock().kill();
    }
}

impl Drop for MasterConnection {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
pub(crate) struct ForwardProcess {
    child: Child,
}

impl ForwardProcess {
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
pub(crate) struct ConnectionBroker {
    config: SshConfig,
    capabilities: OpenSshCapabilities,
    socket_directory: tempfile::TempDir,
    connections: HashMap<ConnectionKey, Arc<MasterConnection>>,
    forwards: HashMap<crate::model::ForwardId, ForwardProcess>,
    event_tx: flume::Sender<SshEvent>,
    prompt_router: Arc<PromptRouter>,
}

impl ConnectionBroker {
    pub fn new(
        config: SshConfig,
        event_tx: flume::Sender<SshEvent>,
        prompt_router: Arc<PromptRouter>,
    ) -> anyhow::Result<Self> {
        let capabilities = discover_openssh(config.openssh_path.as_deref())?;
        if !capabilities.control_master {
            anyhow::bail!("the installed OpenSSH client does not support ControlMaster")
        }
        let socket_directory = tempfile::Builder::new()
            .prefix("nexus-ssh-control-")
            .tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(socket_directory.path(), fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self {
            config,
            capabilities,
            socket_directory,
            connections: HashMap::new(),
            forwards: HashMap::new(),
            event_tx,
            prompt_router,
        })
    }

    #[must_use]
    pub fn capabilities(&self) -> OpenSshCapabilities {
        self.capabilities.clone()
    }

    pub fn connect(&mut self, host: SshHost) -> anyhow::Result<Arc<MasterConnection>> {
        let key = connection_key(&host);
        if let Some(connection) = self.connections.get(&key)
            && self.check(connection)
        {
            return Ok(Arc::clone(connection));
        }
        self.connections.remove(&key);
        if self.connections.len() >= self.config.max_connections {
            anyhow::bail!("SSH connection limit reached")
        }

        let connection_id = ConnectionId::new();
        let socket_path = self.socket_directory.path().join(control_socket_name(&key));
        let _ = fs::remove_file(&socket_path);
        let askpass = AskpassBroker::start(
            host.id,
            PasswordReference::for_host(&host),
            self.event_tx.clone(),
            Arc::clone(&self.prompt_router),
        )?;
        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Authenticating,
            detail: None,
        });
        let mut command = Command::new(&self.capabilities.executable);
        command
            .args(["-M", "-N"])
            .args(master_args(&host, &socket_path, &self.config))
            .arg(host.target())
            .env("SSH_ASKPASS", std::env::current_exe()?)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("NEXUS_ASKPASS_SOCKET", askpass.socket_path())
            .env("DISPLAY", "nexus:0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let deadline = Instant::now() + Duration::from_millis(self.config.connect_timeout_ms);
        let mut last_error = String::new();
        loop {
            if self.check_socket(&socket_path, &host) {
                break;
            }
            if let Some(status) = child.try_wait()? {
                if let Some(stderr) = child.stderr.take() {
                    let mut bytes = Vec::new();
                    let _ = stderr
                        .take(ERROR_CAPTURE_LIMIT as u64)
                        .read_to_end(&mut bytes);
                    last_error = String::from_utf8_lossy(&bytes).trim().to_owned();
                }
                anyhow::bail!(
                    "OpenSSH master exited with {status}: {}",
                    if last_error.is_empty() {
                        "no diagnostic output"
                    } else {
                        &last_error
                    }
                );
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                anyhow::bail!("timed out waiting for OpenSSH master connection")
            }
            thread::sleep(Duration::from_millis(80));
        }
        if let Some(mut stderr) = child.stderr.take() {
            let host_id = host.id;
            let event_tx = self.event_tx.clone();
            let _ = thread::Builder::new()
                .name(format!("nexus-ssh-master-stderr-{host_id}"))
                .spawn(move || {
                    let mut buffer = [0_u8; 4 * 1024];
                    loop {
                        match stderr.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(amount) => {
                                let message =
                                    String::from_utf8_lossy(&buffer[..amount]).trim().to_owned();
                                if !message.is_empty() {
                                    let _ = event_tx.try_send(SshEvent::Warning(format!(
                                        "SSH master {host_id}: {message}"
                                    )));
                                }
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                });
        }
        let connection = Arc::new(MasterConnection {
            id: connection_id,
            host: host.clone(),
            socket_path,
            child: Mutex::new(child),
            _askpass: askpass,
            ssh: self.capabilities.executable.clone(),
        });
        self.connections.insert(key, Arc::clone(&connection));
        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
            host_id: host.id,
            connection_id: Some(connection_id),
            status: ConnectionStatus::Connected,
            detail: None,
        });
        Ok(connection)
    }

    pub fn connection_for_host(
        &self,
        host_id: crate::model::SshHostId,
    ) -> Option<Arc<MasterConnection>> {
        self.connections
            .values()
            .find(|connection| connection.host.id == host_id)
            .cloned()
    }

    pub fn disconnect_host(&mut self, host_id: crate::model::SshHostId) -> bool {
        let key = self
            .connections
            .iter()
            .find_map(|(key, connection)| (connection.host.id == host_id).then(|| key.clone()));
        let Some(key) = key else {
            return false;
        };
        if let Some(connection) = self.connections.remove(&key) {
            connection.stop();
            let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
                host_id,
                connection_id: Some(connection.id),
                status: ConnectionStatus::Offline,
                detail: None,
            });
        }
        true
    }

    pub fn start_forward(&mut self, spec: ForwardSpec) -> anyhow::Result<()> {
        let connection = self
            .connection_for_host(spec.host_id)
            .ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
        if spec.exposes_publicly() {
            let _ = self.event_tx.try_send(SshEvent::Warning(format!(
                "Forward {} binds to {}; verify firewall exposure",
                spec.id, spec.bind_address
            )));
        }
        let forwarding = forwarding_argument(&spec)?;
        let mut command = Command::new(&self.capabilities.executable);
        command
            .arg("-N")
            .args(control_client_args(&connection.socket_path))
            .arg(forwarding.0)
            .arg(forwarding.1)
            .arg(connection.host.target())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        if let Some(stderr) = child.stderr.take() {
            let event_tx = self.event_tx.clone();
            let forward_id = spec.id;
            let _ = thread::Builder::new()
                .name(format!("nexus-ssh-forward-stderr-{forward_id}"))
                .spawn(move || {
                    let mut bytes = Vec::new();
                    let _ = stderr
                        .take(ERROR_CAPTURE_LIMIT as u64)
                        .read_to_end(&mut bytes);
                    let message = String::from_utf8_lossy(&bytes).trim().to_owned();
                    if !message.is_empty() {
                        let _ = event_tx.try_send(SshEvent::ForwardStatus {
                            id: forward_id,
                            running: false,
                            detail: Some(message),
                        });
                    }
                });
        }
        self.forwards.insert(spec.id, ForwardProcess { child });
        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
            id: spec.id,
            running: true,
            detail: None,
        });
        Ok(())
    }

    pub fn stop_forward(&mut self, id: crate::model::ForwardId) -> bool {
        let Some(mut process) = self.forwards.remove(&id) else {
            return false;
        };
        process.stop();
        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
            id,
            running: false,
            detail: None,
        });
        true
    }

    fn check(&self, connection: &MasterConnection) -> bool {
        self.check_socket(&connection.socket_path, &connection.host)
    }

    fn check_socket(&self, socket_path: &Path, host: &SshHost) -> bool {
        Command::new(&self.capabilities.executable)
            .args(control_client_args(socket_path))
            .args([OsString::from("-O"), OsString::from("check")])
            .arg(host.target())
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

impl Drop for ConnectionBroker {
    fn drop(&mut self) {
        for (_, mut forward) in self.forwards.drain() {
            forward.stop();
        }
        for (_, connection) in self.connections.drain() {
            connection.stop();
        }
    }
}

pub(crate) fn terminal_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
    let remote_mode = if spec.enhanced_requested {
        RemoteInteractionMode::Enhanced
    } else {
        RemoteInteractionMode::Classic
    };
    nexus_session::SessionCommand::external(
        spec.executable.clone(),
        spec.args.clone(),
        spec.cwd.clone(),
        PaneKind::Ssh {
            host_id: spec.host.id.to_string(),
            connection_id: spec.connection_id.to_string(),
            remote_mode,
        },
    )
    .with_environment(spec.environment.clone())
}

fn discover_openssh(configured: Option<&Path>) -> anyhow::Result<OpenSshCapabilities> {
    let executable = configured
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/usr/bin/ssh"));
    let output = Command::new(&executable)
        .arg("-V")
        .output()
        .map_err(|error| anyhow::anyhow!("unable to execute {}: {error}", executable.display()))?;
    let version = String::from_utf8_lossy(if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    })
    .trim()
    .to_owned();
    if !output.status.success() && version.is_empty() {
        anyhow::bail!("{} is not a working OpenSSH client", executable.display())
    }
    let multiplex_probe = Command::new(&executable)
        .args([
            "-G",
            "-F",
            "/dev/null",
            "-o",
            "ControlMaster=yes",
            "-o",
            "ControlPersist=1s",
            "localhost",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    Ok(OpenSshCapabilities {
        executable,
        version,
        control_master: cfg!(unix) && multiplex_probe,
        control_persist: cfg!(unix) && multiplex_probe,
        sftp_subsystem: true,
    })
}

fn connection_key(host: &SshHost) -> ConnectionKey {
    ConnectionKey {
        host_id: host.id,
        target: host.target(),
        port: host.port,
        identity_file: host.identity_file.clone(),
        proxy_jump: host.proxy_jump.clone(),
        host_key_policy: host.host_key_policy,
    }
}

fn control_socket_name(key: &ConnectionKey) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.host_id.0.as_bytes());
    hasher.update(key.target.as_bytes());
    hasher.update(key.port.to_be_bytes());
    if let Some(identity) = &key.identity_file {
        hasher.update(identity.as_os_str().as_encoded_bytes());
    }
    if let Some(jump) = &key.proxy_jump {
        hasher.update(jump.as_bytes());
    }
    hasher.update([key.host_key_policy as u8]);
    let digest = hasher.finalize();
    let short = digest[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("{short}.sock")
}

fn master_args(host: &SshHost, socket: &Path, config: &SshConfig) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-S"),
        socket.as_os_str().to_owned(),
        OsString::from("-o"),
        OsString::from("ControlMaster=yes"),
        OsString::from("-o"),
        OsString::from(format!(
            "ControlPersist={}s",
            config.control_persist_seconds
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ConnectTimeout={}",
            config.connect_timeout_ms.div_ceil(1000)
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ServerAliveInterval={}",
            config.keepalive_interval_seconds
        )),
        OsString::from("-o"),
        OsString::from(format!(
            "ServerAliveCountMax={}",
            config.keepalive_count_max
        )),
        OsString::from("-o"),
        OsString::from("ForwardAgent=no"),
        OsString::from("-o"),
        OsString::from("ForwardX11=no"),
        OsString::from("-o"),
        OsString::from("UpdateHostKeys=yes"),
        OsString::from("-o"),
        OsString::from(format!(
            "StrictHostKeyChecking={}",
            match host.host_key_policy {
                HostKeyPolicy::Ask => "ask",
                HostKeyPolicy::AcceptNew => "accept-new",
                HostKeyPolicy::Strict => "yes",
            }
        )),
    ];
    if host.ssh_config_alias.is_none() {
        args.extend([OsString::from("-p"), OsString::from(host.port.to_string())]);
        if let Some(identity) = &host.identity_file {
            args.extend([OsString::from("-i"), identity.as_os_str().to_owned()]);
        }
        if let Some(jump) = &host.proxy_jump {
            args.extend([OsString::from("-J"), OsString::from(jump)]);
        }
    }
    args
}

pub(crate) fn control_client_args(socket: &Path) -> Vec<OsString> {
    vec![OsString::from("-S"), socket.as_os_str().to_owned()]
}

fn forwarding_argument(spec: &ForwardSpec) -> anyhow::Result<(OsString, OsString)> {
    let flag = match spec.kind {
        ForwardKind::Local => "-L",
        ForwardKind::Remote => "-R",
        ForwardKind::Dynamic => "-D",
    };
    let value = match spec.kind {
        ForwardKind::Dynamic => format!("{}:{}", spec.bind_address, spec.bind_port),
        ForwardKind::Local | ForwardKind::Remote => {
            let target_host = spec
                .target_host
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("forward target host is required"))?;
            let target_port = spec
                .target_port
                .ok_or_else(|| anyhow::anyhow!("forward target port is required"))?;
            format!(
                "{}:{}:{target_host}:{target_port}",
                spec.bind_address, spec.bind_port
            )
        }
    };
    Ok((OsString::from(flag), OsString::from(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMode, SshHostDraft};
    use time::OffsetDateTime;

    fn host() -> SshHost {
        let now = OffsetDateTime::UNIX_EPOCH;
        let draft = SshHostDraft {
            label: "Test".to_owned(),
            hostname: "example.com".to_owned(),
            port: 22,
            username: "dev".to_owned(),
            auth_mode: AuthMode::Agent,
            ..SshHostDraft::default()
        };
        SshHost {
            id: draft.id.unwrap_or_default(),
            label: draft.label,
            hostname: draft.hostname,
            port: draft.port,
            username: draft.username,
            ssh_config_alias: None,
            folder: None,
            tags: Vec::new(),
            favorite: false,
            auth_mode: draft.auth_mode,
            identity_file: None,
            keychain_ref: None,
            proxy_jump: None,
            initial_remote_path: None,
            remote_shell: None,
            remote_mode: RemoteMode::Classic,
            host_key_policy: HostKeyPolicy::Ask,
            color: None,
            last_connected_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn socket_name_is_short_and_stable() {
        let key = connection_key(&host());
        let name = control_socket_name(&key);
        assert!(name.len() < 40);
        assert_eq!(name, control_socket_name(&key));
    }

    #[test]
    fn public_bind_is_detected() {
        let spec = ForwardSpec {
            id: crate::model::ForwardId::new(),
            host_id: crate::model::SshHostId::new(),
            kind: ForwardKind::Local,
            bind_address: "0.0.0.0".to_owned(),
            bind_port: 8080,
            target_host: Some("127.0.0.1".to_owned()),
            target_port: Some(80),
        };
        assert!(spec.exposes_publicly());
    }
}
