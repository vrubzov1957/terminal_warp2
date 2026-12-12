//! Remote daemon endpoints: the user's `ssh` carries a Unix-socket forward to a remote
//! `nexus-daemon`.
//!
//! This mirrors the Rex transport: no listening TCP port, no stored SSH secret and no custom
//! protocol. `ssh -L` forwards a private local socket to the remote daemon socket, and the normal
//! `nexus-ipc` client speaks to that local socket. The system OpenSSH client uses the user's
//! `~/.ssh/config`, agent and `ProxyJump` unchanged.
//!
//! The host inventory is deliberately small and file-backed. It is shared by the GUI and the CLI
//! so `nexus hosts add work ssh://me@build` works even when the GUI is closed.

use crate::{DaemonClient, DaemonError};
use nexus_ipc::platform;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tracing::{debug, info, warn};

/// Handshake and path discovery both go through the user's ssh process. A dead link must fail
/// with an actionable message instead of hanging a CLI or a GUI task forever.
const TUNNEL_READY_TIMEOUT: Duration = Duration::from_secs(12);
const TUNNEL_POLL: Duration = Duration::from_millis(40);
/// One background helper pass starts no new host after this budget, so several slow or
/// unreachable hosts cannot keep one cycle running for minutes. Each ssh command has its own cap.
const HELPER_UPDATE_CYCLE_BUDGET: Duration = Duration::from_secs(60);

static SSH_CAPTURE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// How a dropped remote link is retried before the UI asks the user.
///
/// Rex's client shows `Reconnecting (attempt N)` and retries in the background; the exact
/// schedule is not documented. Three attempts keeps a flaky link recoverable without an
/// unbounded ssh loop, and matches the behaviour observed in the Rex app before it shows its
/// manual retry cover. The first attempt is immediate because the drop itself is the trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub attempts: u32,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self { attempts: 3 }
    }
}

impl ReconnectPolicy {
    /// Wait before `attempt` (1-based). Attempt 1 is immediate; later attempts back off.
    #[must_use]
    pub fn delay_before(self, attempt: u32) -> Duration {
        match attempt {
            0 | 1 => Duration::ZERO,
            2 => Duration::from_secs(1),
            _ => Duration::from_secs(3),
        }
    }
}

/// One entry in the host inventory.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteHost {
    /// Stable identifier stored in `SessionEndpoint::RemoteDaemon`.
    pub id: String,
    pub label: String,
    /// One or more endpoints tried in order, matching the Rex host model. The first is used by
    /// this iteration; a socket path can be added later without a schema change.
    pub endpoints: Vec<String>,
    #[serde(default)]
    pub created_at_ms: i64,
}

impl RemoteHost {
    #[must_use]
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoints.first().map(String::as_str)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct HostInventory {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    hosts: Vec<RemoteHost>,
}

const INVENTORY_SCHEMA_VERSION: u32 = 1;

/// File-backed host inventory at `data_dir/hosts.json`.
#[derive(Clone, Debug)]
pub struct RemoteHostStore {
    path: PathBuf,
}

impl RemoteHostStore {
    #[must_use]
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn open_default() -> io::Result<Self> {
        let data = nexus_domain::AppConfig::data_dir().map_err(|error| {
            io::Error::other(format!("cannot resolve the Nexus data dir: {error}"))
        })?;
        Ok(Self::at(data.join("hosts.json")))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> io::Result<Vec<RemoteHost>> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let inventory: HostInventory = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        Ok(inventory.hosts)
    }

    pub fn add(&self, label: &str, endpoints: Vec<String>) -> io::Result<RemoteHost> {
        let label = label.trim();
        if label.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "host label is empty",
            ));
        }
        if endpoints.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a host needs at least one endpoint",
            ));
        }
        let mut hosts = self.load()?;
        if hosts
            .iter()
            .any(|host| host.label.eq_ignore_ascii_case(label))
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("a host named {label:?} already exists"),
            ));
        }
        let host = RemoteHost {
            id: uuid::Uuid::new_v4().to_string(),
            label: label.to_owned(),
            endpoints,
            created_at_ms: now_ms(),
        };
        hosts.push(host.clone());
        self.save(&hosts)?;
        Ok(host)
    }

    pub fn remove(&self, target: &str) -> io::Result<Option<RemoteHost>> {
        let mut hosts = self.load()?;
        let before = hosts.len();
        let removed = hosts
            .iter()
            .position(|host| host_matches(host, target))
            .map(|index| hosts.remove(index));
        if removed.is_some() && hosts.len() != before {
            self.save(&hosts)?;
        }
        Ok(removed)
    }

    #[must_use]
    pub fn find(&self, target: &str) -> Option<RemoteHost> {
        self.load()
            .ok()?
            .into_iter()
            .find(|host| host_matches(host, target))
    }

    /// Resolve a `--server` value that may be a host label, a host id or a raw endpoint.
    #[must_use]
    pub fn resolve(&self, target: &str) -> Option<String> {
        if looks_like_endpoint(target) {
            return Some(target.to_owned());
        }
        self.find(target)
            .and_then(|host| host.endpoint().map(str::to_owned))
    }

    fn save(&self, hosts: &[RemoteHost]) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let inventory = HostInventory {
            schema_version: INVENTORY_SCHEMA_VERSION,
            hosts: hosts.to_vec(),
        };
        let payload = serde_json::to_vec_pretty(&inventory)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        let temporary = self.path.with_extension("json.tmp");
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&payload)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(temporary, &self.path)
    }
}

#[must_use]
pub fn host_matches(host: &RemoteHost, target: &str) -> bool {
    host.label.eq_ignore_ascii_case(target)
        || host.id == target
        || host.endpoints.iter().any(|endpoint| endpoint == target)
}

#[must_use]
pub fn looks_like_endpoint(value: &str) -> bool {
    value.starts_with("ssh://")
        || value.starts_with("tcp://")
        || value.starts_with("unix://")
        || value.starts_with("https://")
        || value.starts_with('/')
        || value.starts_with("./")
        || value.starts_with("../")
        || value.starts_with('~')
        // Windows AF_UNIX endpoints are absolute drive or UNC paths (`C:\...\d.sock`,
        // `\\server\share\...`). `Path::is_absolute` also covers `/...` on Unix.
        || std::path::Path::new(value).is_absolute()
        // The add dialog also accepts a bare `user@host`, matching Rex's `--server` wording.
        || (value.contains('@') && !value.contains('/') && !value.contains(char::is_whitespace))
}

/// `ssh://[user@]host[:port]`. The `ssh://` form is echoed back by `Welcome.socket` and by the
/// host inventory, so accepting it directly keeps `nexus -S ssh://...` stable for scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshEndpoint {
    pub destination: String,
    pub port: Option<u16>,
}

impl SshEndpoint {
    pub fn parse(value: &str) -> Result<Self, RemoteError> {
        if value.starts_with("https://") || value.starts_with("http://") {
            return Err(RemoteError::UnsupportedTransport(value.to_owned()));
        }
        // The add dialog accepts `user@host` as well as `ssh://user@host`; both mean ssh.
        let rest = value.strip_prefix("ssh://").unwrap_or(value);
        let rest = rest.trim_end_matches('/');
        if rest.is_empty() {
            return Err(RemoteError::InvalidEndpoint(value.to_owned()));
        }
        let (host_part, port) = match rest.rsplit_once(':') {
            Some((host, port))
                if !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit()) =>
            {
                (host, Some(parse_port(port, value)?))
            }
            _ => (rest, None),
        };
        if host_part.is_empty() {
            return Err(RemoteError::InvalidEndpoint(value.to_owned()));
        }
        Ok(Self {
            destination: host_part.to_owned(),
            port,
        })
    }

    #[must_use]
    pub fn display(&self) -> String {
        match self.port {
            Some(port) => format!("ssh://{}:{port}", self.destination),
            None => format!("ssh://{}", self.destination),
        }
    }
}

fn parse_port(port: &str, value: &str) -> Result<u16, RemoteError> {
    port.parse::<u16>()
        .map_err(|_| RemoteError::InvalidEndpoint(value.to_owned()))
}

#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("invalid remote endpoint {0:?}; expected ssh://[user@]host[:port] or unix:///path")]
    InvalidEndpoint(String),
    #[error(
        "{0} is a secure TCP endpoint; TLS listeners are not available in iteration 157. Use \
         ssh://user@host or a socket path"
    )]
    UnsupportedTransport(String),
    #[error(
        "the Nexus daemon helper is not installed on {0}; run `nexus server install {0}` or \
         install ~/.local/bin/nexus-daemon on that host"
    )]
    HelperMissing(String),
    #[error("no Linux helper is available for {0}; build one for that architecture")]
    HelperForArch(String),
    #[error("ssh to {target} failed: {detail}")]
    Ssh { target: String, detail: String },
    #[error("the SSH tunnel to {target} did not become ready within {}s", TUNNEL_READY_TIMEOUT.as_secs())]
    TunnelTimeout { target: String },
    #[error("remote endpoint I/O: {0}")]
    Io(#[from] io::Error),
}

/// What kind of remote failure the UI should present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteFailureKind {
    /// ssh could not reach the host at all (network, DNS, auth, port, socket).
    Unreachable,
    /// ssh reached the host but the Nexus helper/daemon is not installed or not answering.
    DaemonMissing,
    /// Bad endpoint or another error that is neither of the two states above.
    Other,
}

/// A classified remote connection failure.
///
/// The GUI shows different alerts for the two actionable states: "cannot reach this host" versus
/// "this host is reachable, install the daemon". The exact install command travels with the
/// failure so the alert can copy it without reconstructing the endpoint.
#[derive(Clone, Debug)]
pub struct RemoteFailure {
    pub kind: RemoteFailureKind,
    pub endpoint: String,
    pub detail: String,
    pub install_command: Option<String>,
}

impl RemoteFailure {
    #[must_use]
    pub fn unreachable(endpoint: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            kind: RemoteFailureKind::Unreachable,
            endpoint: endpoint.into(),
            detail: detail.into(),
            install_command: None,
        }
    }

    #[must_use]
    pub fn daemon_missing(endpoint: impl Into<String>, detail: impl Into<String>) -> Self {
        let endpoint = endpoint.into();
        Self {
            install_command: Some(format!("nexus server install {endpoint}")),
            kind: RemoteFailureKind::DaemonMissing,
            endpoint,
            detail: detail.into(),
        }
    }

    #[must_use]
    pub fn other(endpoint: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            kind: RemoteFailureKind::Other,
            endpoint: endpoint.into(),
            detail: detail.into(),
            install_command: None,
        }
    }
}

impl From<RemoteError> for DaemonError {
    fn from(value: RemoteError) -> Self {
        let failure = match &value {
            RemoteError::InvalidEndpoint(endpoint)
            | RemoteError::UnsupportedTransport(endpoint) => {
                RemoteFailure::other(endpoint.clone(), value.to_string())
            }
            RemoteError::HelperMissing(target) => {
                RemoteFailure::daemon_missing(target.clone(), value.to_string())
            }
            RemoteError::HelperForArch(target) => RemoteFailure {
                kind: RemoteFailureKind::DaemonMissing,
                endpoint: target.clone(),
                detail: value.to_string(),
                install_command: None,
            },
            RemoteError::Ssh { target, .. } | RemoteError::TunnelTimeout { target } => {
                RemoteFailure::unreachable(target.clone(), value.to_string())
            }
            RemoteError::Io(_) => RemoteFailure::unreachable("", value.to_string()),
        };
        DaemonError::RemoteFailure(failure)
    }
}

/// Connect to a remote daemon over the user's system `ssh`.
///
/// A local Unix socket is forwarded to the remote daemon socket, so every frame, capture and
/// input message uses the ordinary `nexus-ipc` protocol. The returned client owns the tunnel; the
/// ssh child is killed when the client is closed or dropped.
pub fn connect_remote(endpoint: &str, client_name: &str) -> Result<DaemonClient, DaemonError> {
    connect_remote_via(endpoint, None, client_name)
}

/// Connect to a remote daemon through an intermediate SSH host.
///
/// The system OpenSSH client builds the tunnel with `-J <proxy>`, so the connection to `endpoint`
/// originates on the proxy machine. The daemon protocol and the local socket forward are
/// unchanged; only the transport gains one hop.
pub fn connect_remote_via(
    endpoint: &str,
    proxy_endpoint: Option<&str>,
    client_name: &str,
) -> Result<DaemonClient, DaemonError> {
    let tunnel = Arc::new(SshTunnel::open_via(endpoint, proxy_endpoint)?);
    let deadline = Instant::now() + TUNNEL_READY_TIMEOUT;
    let last = loop {
        tunnel_debug("connecting to the local forward");
        let stream = match tunnel.connect_local() {
            Ok(stream) => stream,
            Err(error) => {
                tunnel_debug(format!("local connect failed: {error}"));
                if Instant::now() >= deadline {
                    break DaemonError::RemoteFailure(RemoteFailure::unreachable(
                        endpoint,
                        error.to_string(),
                    ));
                }
                std::thread::sleep(TUNNEL_POLL);
                continue;
            }
        };
        tunnel_debug("local stream connected; starting handshake");
        match DaemonClient::from_stream(stream, client_name, Some(Arc::clone(&tunnel))) {
            Ok(client) => {
                tunnel_debug("handshake complete");
                return Ok(client);
            }
            Err(error @ DaemonError::Incompatible { .. }) => return Err(error),
            Err(DaemonError::Protocol(message)) => {
                return Err(DaemonError::RemoteFailure(RemoteFailure::daemon_missing(
                    endpoint,
                    format!(
                        "the SSH tunnel to {endpoint} opened, but the remote daemon did not \
                         answer: {message}. Check `systemctl --user status nexus-daemon` on that \
                         host"
                    ),
                )));
            }
            Err(error) => {
                tunnel_debug(format!("handshake failed: {error}"));
                if Instant::now() >= deadline {
                    break error;
                }
                std::thread::sleep(TUNNEL_POLL);
            }
        }
    };
    Err(match last {
        error @ DaemonError::RemoteFailure(_) => error,
        error => DaemonError::RemoteFailure(RemoteFailure::daemon_missing(
            endpoint,
            format!(
                "the SSH tunnel to {endpoint} opened, but the remote daemon did not answer: \
                 {error}"
            ),
        )),
    })
}

/// Resolve an endpoint string that may be a local path, `unix://`, `ssh://` or an SSH host.
pub fn connect_endpoint(endpoint: &str, client_name: &str) -> Result<DaemonClient, DaemonError> {
    connect_endpoint_via(endpoint, None, client_name)
}

/// Like [`connect_endpoint`], but an `ssh://` endpoint is reached through `proxy_endpoint`.
pub fn connect_endpoint_via(
    endpoint: &str,
    proxy_endpoint: Option<&str>,
    client_name: &str,
) -> Result<DaemonClient, DaemonError> {
    if endpoint.starts_with("https://") || endpoint.starts_with("http://") {
        return Err(DaemonError::RemoteFailure(RemoteFailure::other(
            endpoint,
            RemoteError::UnsupportedTransport(endpoint.to_owned()).to_string(),
        )));
    }
    if endpoint.starts_with("ssh://") || looks_like_bare_ssh(endpoint) {
        return connect_remote_via(endpoint, proxy_endpoint, client_name);
    }
    if proxy_endpoint.is_some() {
        // A jump host only makes sense for SSH. Silently ignoring it would hide a configuration
        // mistake, so the caller gets a clear error instead.
        return Err(DaemonError::RemoteFailure(RemoteFailure::other(
            endpoint,
            "an SSH jump host was requested for a non-SSH endpoint".to_owned(),
        )));
    }
    if let Some(address) = endpoint.strip_prefix("tcp://") {
        let stream = platform::connect_tcp(address)?;
        return DaemonClient::from_stream(stream, client_name, None);
    }
    let path = endpoint.strip_prefix("unix://").unwrap_or(endpoint);
    DaemonClient::connect_to_as(path, client_name)
}

fn looks_like_bare_ssh(value: &str) -> bool {
    value.contains('@') && !value.contains('/') && !value.contains(char::is_whitespace)
}

fn tunnel_debug(message: impl std::fmt::Display) {
    if std::env::var_os("NEXUS_DEBUG_TUNNEL").is_some() {
        eprintln!("[nexus-tunnel] {message}");
    }
}

pub(crate) struct SshTunnel {
    /// Local path (Unix) or `127.0.0.1:port` (Windows TCP forward).
    local_address: String,
    /// True when `local_address` is a loopback TCP port instead of a Unix socket.
    local_is_tcp: bool,
    remote_socket: String,
    child: Mutex<Option<Child>>,
    killed: AtomicBool,
}

impl std::fmt::Debug for SshTunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshTunnel")
            .field("local_address", &self.local_address)
            .field("local_is_tcp", &self.local_is_tcp)
            .field("remote_socket", &self.remote_socket)
            .finish_non_exhaustive()
    }
}

impl SshTunnel {
    fn open_via(endpoint: &str, proxy_endpoint: Option<&str>) -> Result<Self, RemoteError> {
        let ssh = SshEndpoint::parse(endpoint)?;
        let proxy = proxy_endpoint.map(SshEndpoint::parse).transpose()?;
        tunnel_debug(format!("endpoint parsed: {endpoint}"));
        let remote_socket = remote_daemon_endpoint(&ssh, proxy.as_ref())?;
        tunnel_debug(format!("remote socket: {remote_socket}"));
        if remote_socket.is_empty() {
            return Err(RemoteError::HelperMissing(ssh.destination.clone()));
        }
        let (local_address, local_is_tcp) = local_forward_target(endpoint)?;
        tunnel_debug(format!("local target: {local_address} tcp={local_is_tcp}"));
        // A stale socket from a crashed process would make `-L` fail when bind is attempted.
        if !local_is_tcp {
            let _ = fs::remove_file(&local_address);
            if let Some(parent) = Path::new(&local_address).parent() {
                fs::create_dir_all(parent)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
                }
            }
        }

        let mut command = ssh_command_via(&ssh, proxy.as_ref());
        for option in [
            "-N",
            "-T",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "StreamLocalBindUnlink=yes",
            "-o",
            "StreamLocalBindMask=0177",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=5",
            "-o",
            "ControlMaster=no",
            "-o",
            "ControlPath=none",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
        ] {
            command.arg(option);
        }
        command
            .arg("-L")
            .arg(format!("{local_address}:{remote_socket}"))
            .arg("--")
            .arg(&ssh.destination)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        debug!(
            ?local_address,
            local_is_tcp,
            ?remote_socket,
            destination = %ssh.destination,
            "starting ssh tunnel"
        );
        tunnel_debug(format!("spawning ssh: {command:?}"));
        let child = command.spawn().map_err(|error| RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: error.to_string(),
        })?;
        tunnel_debug(format!("ssh spawned pid={}", child.id()));
        let tunnel = Self {
            local_address: local_address.clone(),
            local_is_tcp,
            remote_socket,
            child: Mutex::new(Some(child)),
            killed: AtomicBool::new(false),
        };

        let deadline = Instant::now() + TUNNEL_READY_TIMEOUT;
        while Instant::now() < deadline {
            if tunnel.connect_local().is_ok() {
                tunnel_debug("local forward is accepting");
                return Ok(tunnel);
            }
            if tunnel.child_exited() {
                tunnel_debug("ssh child exited before the forward was ready");
                let detail = tunnel.take_exit_detail();
                tunnel.remove_local_endpoint();
                return Err(RemoteError::Ssh {
                    target: ssh.destination,
                    detail,
                });
            }
            std::thread::sleep(TUNNEL_POLL);
        }
        tunnel.remove_local_endpoint();
        Err(RemoteError::TunnelTimeout {
            target: ssh.destination,
        })
    }

    fn connect_local(&self) -> io::Result<platform::LocalStream> {
        if self.local_is_tcp {
            platform::connect_tcp(&self.local_address)
        } else {
            platform::connect(&self.local_address)
        }
    }

    fn remove_local_endpoint(&self) {
        if !self.local_is_tcp {
            let _ = fs::remove_file(&self.local_address);
        }
    }

    fn child_exited(&self) -> bool {
        let mut child = self.child.lock().expect("ssh tunnel mutex");
        child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(Some(_)) | Err(_)))
    }

    fn take_exit_detail(&self) -> String {
        let mut child = self.child.lock().expect("ssh tunnel mutex");
        match child.take() {
            Some(child) => match child.wait_with_output() {
                Ok(output) => {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                    if stderr.is_empty() {
                        format!("ssh exited with {}", output.status)
                    } else {
                        stderr
                    }
                }
                Err(error) => error.to_string(),
            },
            None => "ssh exited".to_owned(),
        }
    }

    pub(crate) fn kill(&self) {
        if self.killed.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut child) = self.child.lock()
            && let Some(mut child) = child.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.remove_local_endpoint();
    }
}

impl Drop for SshTunnel {
    fn drop(&mut self) {
        self.kill();
    }
}

fn ssh_command(ssh: &SshEndpoint) -> Command {
    ssh_command_via(ssh, None)
}

fn ssh_command_via(ssh: &SshEndpoint, proxy: Option<&SshEndpoint>) -> Command {
    // A GUI process must not allocate a console for every host check or tunnel. On Windows 11
    // with Windows Terminal as the default terminal, a plain `ssh.exe` spawn flashes an empty
    // black window; `silent_command` suppresses it without changing the SSH contract.
    let mut command = nexus_process::silent_command("ssh");
    if let Some(port) = ssh.port {
        command.arg("-p").arg(port.to_string());
    }
    if let Some(proxy) = proxy {
        command.arg("-J").arg(proxy_jump_destination(proxy));
    }
    command
}

/// `-J` takes `[user@]host[:port]`, not the `ssh://` form used by the inventory.
fn proxy_jump_destination(proxy: &SshEndpoint) -> String {
    match proxy.port {
        Some(port) => format!("{}:{port}", proxy.destination),
        None => proxy.destination.clone(),
    }
}

/// Run a child process with a bounded wait and file-backed stdout/stderr.
///
/// Windows OpenSSH keeps a pipe open after the remote command exits when the client is spawned
/// from a non-interactive session, so `Command::output()` can block forever even though `ssh`
/// itself finished. Temp files avoid that handle leak and also make the timeout deterministic.
/// The caller supplies stdin (a file for uploads, `Stdio::null()` for commands).
pub fn capture_command(
    command: &mut Command,
    stdin: Stdio,
    timeout: Duration,
) -> io::Result<std::process::Output> {
    let unique = format!(
        "nexus-ssh-{}-{}",
        std::process::id(),
        SSH_CAPTURE_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let stdout_path = std::env::temp_dir().join(format!("{unique}.out"));
    let stderr_path = std::env::temp_dir().join(format!("{unique}.err"));
    let stdout_file = fs::File::create(&stdout_path)?;
    let stderr_file = fs::File::create(&stderr_path)?;
    command
        .stdin(stdin)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));
    let mut child = command.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let stderr = fs::read(&stderr_path).unwrap_or_default();
            let _ = fs::remove_file(&stdout_path);
            let _ = fs::remove_file(&stderr_path);
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "ssh command timed out after {}s: {}",
                    timeout.as_secs(),
                    String::from_utf8_lossy(&stderr).trim()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = child.wait()?;
    let stdout = fs::read(&stdout_path)?;
    let stderr = fs::read(&stderr_path)?;
    let _ = fs::remove_file(&stdout_path);
    let _ = fs::remove_file(&stderr_path);
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// Ask the remote helper where its daemon socket lives. This is a single short-lived ssh command
/// that never prints or stores credentials.
fn remote_daemon_endpoint(
    ssh: &SshEndpoint,
    proxy: Option<&SshEndpoint>,
) -> Result<String, RemoteError> {
    let mut command = ssh_command_via(ssh, proxy);
    if std::env::var_os("NEXUS_DEBUG_TUNNEL").is_some() {
        command.arg("-v");
    }
    command
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("RequestTTY=no")
        .arg("-o")
        .arg("ConnectTimeout=10")
        .arg("-o")
        .arg("ServerAliveInterval=5")
        .arg("-o")
        .arg("ServerAliveCountMax=2")
        .arg(&ssh.destination)
        .arg(
            "if [ -x \"$HOME/.local/bin/nexus-daemon\" ]; then exec \
             \"$HOME/.local/bin/nexus-daemon\" --print-endpoint; elif command -v \
             nexus-daemon >/dev/null 2>&1; then exec nexus-daemon --print-endpoint; else \
             echo NEXUS_DAEMON_MISSING >&2; exit 127; fi",
        );
    tunnel_debug(format!(
        "endpoint command: {} {:?}",
        command.get_program().to_string_lossy(),
        command.get_args().collect::<Vec<_>>()
    ));
    let output =
        capture_command(&mut command, Stdio::null(), Duration::from_secs(15)).map_err(|error| {
            RemoteError::Ssh {
                target: ssh.destination.clone(),
                detail: error.to_string(),
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("NEXUS_DAEMON_MISSING") || output.status.code() == Some(127) {
            return Err(RemoteError::HelperMissing(ssh.display()));
        }
        return Err(RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: format!(
                "`nexus-daemon --print-endpoint` exited with {}: {}",
                output.status,
                stderr.trim()
            ),
        });
    }
    let line = String::from_utf8_lossy(&output.stdout);
    Ok(line.lines().next().unwrap_or_default().trim().to_owned())
}

/// A stable, per-process owner token for the short forward-socket directory.
#[cfg(not(windows))]
fn local_forward_owner() -> u32 {
    nexus_process::current_uid().unwrap_or(0)
}

/// macOS `sockaddr_un` is about 104 bytes, so the forward socket gets the same hash + `/tmp`
/// treatment as the local daemon endpoint.
#[cfg(not(windows))]
fn local_forward_path(endpoint: &str) -> io::Result<String> {
    let uid = local_forward_owner();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in endpoint.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let directory = std::env::temp_dir().join(format!("nexus-r-{uid}-{hash:016x}"));
    fs::create_dir_all(&directory)?;
    Ok(directory.join("d.sock").display().to_string())
}

/// Pick the local side of the `ssh -L` forward.
///
/// Unix hosts forward to a private Unix socket. Windows OpenSSH cannot bind a local Unix socket
/// (`w32_bind` returns `ENOTSUP`), so it forwards the remote Unix socket to a loopback TCP port
/// instead; the client then speaks the same protocol over TCP. The port is reserved with a
/// short-lived listener and released immediately before ssh binds it.
fn local_forward_target(endpoint: &str) -> io::Result<(String, bool)> {
    let _ = endpoint;
    #[cfg(windows)]
    {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        drop(listener);
        Ok((format!("127.0.0.1:{port}"), true))
    }
    #[cfg(not(windows))]
    {
        Ok((local_forward_path(endpoint)?, false))
    }
}

/// Verify every stored host once and return a human-readable result per host.
#[must_use]
pub fn check_hosts(hosts: &[RemoteHost]) -> Vec<HostCheck> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for host in hosts {
        let Some(endpoint) = host.endpoint() else {
            results.push(HostCheck {
                label: host.label.clone(),
                endpoint: String::new(),
                reachable: false,
                detail: "no endpoint".to_owned(),
            });
            continue;
        };
        let key = endpoint.to_owned();
        if !seen.insert(key.clone()) {
            continue;
        }
        let outcome = connect_endpoint(&key, "nexus-hosts-check")
            .and_then(|client| client.status().map(|status| status.product_version));
        results.push(match outcome {
            Ok(version) => HostCheck {
                label: host.label.clone(),
                endpoint: key,
                reachable: true,
                detail: format!("nexus {version}"),
            },
            Err(error) => HostCheck {
                label: host.label.clone(),
                endpoint: key,
                reachable: false,
                detail: error.to_string(),
            },
        });
    }
    results
}

#[derive(Clone, Debug, Serialize)]
pub struct HostCheck {
    pub label: String,
    pub endpoint: String,
    pub reachable: bool,
    pub detail: String,
}

/// How the background helper updater treats a remote daemon that still owns sessions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HelperUpdatePolicy {
    /// Replace the helper only when the remote daemon has no live pane and no other client.
    IdleOnly,
    /// Replace even when panes are live. Only an explicit `nexus server update --force` uses it.
    Force,
}

/// Outcome of one remote helper check/update. The daemon is identified by protocol and version;
/// the helper by its SHA-256 because a local rebuild often keeps the same version string.
#[derive(Clone, Debug, Serialize)]
pub struct HelperUpdate {
    pub endpoint: String,
    pub arch: String,
    pub updated: bool,
    pub deferred: bool,
    pub up_to_date: bool,
    pub previous_digest: Option<String>,
    pub digest: String,
    pub protocol: Option<u32>,
    pub version: Option<String>,
    pub detail: String,
}

const REMOTE_HELPER: &str = "$HOME/.local/bin/nexus-daemon";
const REMOTE_HELPER_NEW: &str = "$HOME/.local/bin/nexus-daemon.new";
const REMOTE_HELPER_UNIT: &str = "nexus-daemon.service";

/// Check one remote host and replace its helper when this build's Linux binary differs.
///
/// The upload is atomic (`cat > .new`, `chmod`, `mv`) and the service restarts only when the
/// remote daemon is idle or the caller forced it. The digest decides the update, so a rebuilt
/// helper with the same version string is still deployed.
pub fn update_remote_helper(
    endpoint: &str,
    policy: HelperUpdatePolicy,
) -> Result<HelperUpdate, RemoteError> {
    let ssh = SshEndpoint::parse(endpoint)?;
    let arch = remote_arch(&ssh)?;
    let helper = find_remote_helper(&arch)?;
    let local_digest = sha256_file(&helper)?;
    let remote_digest = remote_helper_digest(&ssh)?;
    let inspection = remote_daemon_inspection(&ssh);
    let protocol = inspection
        .as_ref()
        .ok()
        .and_then(|info| info.as_ref())
        .map(|info| info.protocol);
    let version = inspection
        .as_ref()
        .ok()
        .and_then(|info| info.as_ref())
        .map(|info| info.product_version.clone());
    // A stopped daemon is not a reason to re-upload an identical helper. Only a *reported*
    // protocol mismatch makes the installed helper stale.
    let protocol_matches = match &inspection {
        Ok(Some(info)) => info.protocol == nexus_ipc::PROTOCOL_VERSION,
        _ => true,
    };
    let up_to_date = remote_digest.as_deref() == Some(local_digest.as_str()) && protocol_matches;
    if up_to_date {
        return Ok(HelperUpdate {
            endpoint: endpoint.to_owned(),
            arch,
            updated: false,
            deferred: false,
            up_to_date: true,
            previous_digest: remote_digest,
            digest: local_digest,
            protocol,
            version,
            detail: "helper already matches this build".to_owned(),
        });
    }

    if policy == HelperUpdatePolicy::IdleOnly {
        match &inspection {
            Ok(Some(info)) if info.alive_panes > 0 || info.clients > 0 => {
                return Ok(HelperUpdate {
                    endpoint: endpoint.to_owned(),
                    arch,
                    updated: false,
                    deferred: true,
                    up_to_date: false,
                    previous_digest: remote_digest,
                    digest: local_digest,
                    protocol,
                    version,
                    detail: format!(
                        "update deferred: {} live pane(s), {} client(s) on the remote daemon",
                        info.alive_panes, info.clients
                    ),
                });
            }
            // A missing helper has no sessions to protect; install it. Any other inspection
            // failure means we cannot prove the daemon is idle, so do not replace it silently.
            Err(RemoteError::HelperMissing(_)) => {}
            Err(error) => {
                return Ok(HelperUpdate {
                    endpoint: endpoint.to_owned(),
                    arch,
                    updated: false,
                    deferred: true,
                    up_to_date: false,
                    previous_digest: remote_digest,
                    digest: local_digest,
                    protocol,
                    version,
                    detail: format!(
                        "update deferred: the remote daemon could not be inspected: {error}"
                    ),
                });
            }
            _ => {}
        }
    }

    upload_remote_helper(&ssh, &helper)?;
    restart_remote_service(&ssh)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut last_detail: Option<String>;
    loop {
        match remote_daemon_inspection(&ssh) {
            Ok(Some(info)) if info.protocol == nexus_ipc::PROTOCOL_VERSION => {
                return Ok(HelperUpdate {
                    endpoint: endpoint.to_owned(),
                    arch,
                    updated: true,
                    deferred: false,
                    up_to_date: true,
                    previous_digest: remote_digest,
                    digest: local_digest,
                    protocol: Some(info.protocol),
                    version: Some(info.product_version),
                    detail: "helper updated and verified".to_owned(),
                });
            }
            Ok(info) => {
                last_detail = Some(info.map_or_else(
                    || "daemon is not listening after restart".to_owned(),
                    |info| {
                        format!(
                            "daemon still reports protocol {} after restart",
                            info.protocol
                        )
                    },
                ));
            }
            Err(error) => last_detail = Some(error.to_string()),
        }
        if Instant::now() >= deadline {
            return Err(RemoteError::Ssh {
                target: ssh.destination.clone(),
                detail: format!(
                    "helper was uploaded but the new daemon did not answer: {}. Check \
                     `systemctl --user status {REMOTE_HELPER_UNIT}` on the host",
                    last_detail.unwrap_or_else(|| "no answer".to_owned())
                ),
            });
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn remote_arch(ssh: &SshEndpoint) -> Result<String, RemoteError> {
    let output = run_ssh(ssh, "uname -sm")?;
    let line = String::from_utf8_lossy(&output);
    match line.trim() {
        "Linux x86_64" => Ok("x86_64".to_owned()),
        "Linux aarch64" | "Linux arm64" => Ok("aarch64".to_owned()),
        other => Err(RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: format!(
                "remote host reports {other:?}; Nexus ships Linux x86_64 and aarch64 helpers"
            ),
        }),
    }
}

/// Candidate paths for a Linux helper shipped with a desktop package.
///
/// A macOS app keeps it under `Contents/Resources/linux/<arch>`. The portable Windows and Linux
/// folders put `Resources/linux/<arch>` next to the executable. The sibling daemon is the last
/// candidate because it is the local platform binary on a non-Linux host; `is_linux_elf` rejects
/// it when the architecture does not match.
#[must_use]
pub fn linux_helper_candidates(executable: &Path, arch: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let Some(directory) = executable.parent() else {
        return candidates;
    };
    candidates.push(
        directory
            .join("Resources/linux")
            .join(arch)
            .join("nexus-daemon"),
    );
    if let Some(contents) = directory.parent() {
        candidates.push(
            contents
                .join("Resources/linux")
                .join(arch)
                .join("nexus-daemon"),
        );
    }
    candidates.push(directory.join("nexus-daemon"));
    candidates
}

/// Find the Linux helper that matches the app bundle. This intentionally checks the installed
/// app's `Resources/linux/<arch>` first; a debug tree falls back to the build directories.
pub fn find_remote_helper(arch: &str) -> Result<PathBuf, RemoteError> {
    let mut candidates = Vec::new();
    if let Ok(path) =
        std::env::var("NEXUS_DAEMON_BINARY").or_else(|_| std::env::var("NEXUS_DAEMON_BIN"))
    {
        let path = PathBuf::from(path);
        if path.is_file() {
            candidates.push(path);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        candidates.extend(linux_helper_candidates(&exe, arch));
    }
    if let Ok(current) = std::env::current_dir() {
        candidates.push(
            current
                .join("target")
                .join(format!("{arch}-unknown-linux-musl"))
                .join("release/nexus-daemon"),
        );
        candidates.push(
            current
                .join("dist/linux-helper")
                .join(arch)
                .join("nexus-daemon"),
        );
        candidates.push(current.join("target/release/nexus-daemon"));
    }
    for candidate in candidates {
        if candidate.is_file() && is_linux_elf(&candidate, arch) {
            return Ok(candidate);
        }
    }
    Err(RemoteError::HelperForArch(format!(
        "Linux {arch}; build one with `cargo zigbuild --release -p nexus-daemon \
         --target {arch}-unknown-linux-musl`"
    )))
}

fn is_linux_elf(path: &Path, arch: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.len() < 20 || &bytes[..4] != b"\x7fELF" {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    match arch {
        "x86_64" => machine == 0x3e,
        "aarch64" => machine == 0xb7,
        _ => false,
    }
}

fn sha256_file(path: &Path) -> Result<String, RemoteError> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn remote_helper_digest(ssh: &SshEndpoint) -> Result<Option<String>, RemoteError> {
    let script = format!(
        "f={REMOTE_HELPER}; if [ ! -x \"$f\" ]; then echo missing; \
         elif command -v sha256sum >/dev/null 2>&1; then sha256sum \"$f\"; \
         else shasum -a 256 \"$f\"; fi"
    );
    let output = run_ssh(ssh, &script)?;
    let text = String::from_utf8_lossy(&output);
    let line = text.trim();
    if line == "missing" || line.is_empty() {
        return Ok(None);
    }
    let digest = line.split_whitespace().next().unwrap_or_default();
    if digest.len() == 64 && digest.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Ok(Some(digest.to_ascii_lowercase()))
    } else {
        Err(RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: format!("could not parse the remote helper digest from {line:?}"),
        })
    }
}

fn upload_remote_helper(ssh: &SshEndpoint, helper: &Path) -> Result<(), RemoteError> {
    let file = fs::File::open(helper)?;
    let script = format!(
        "mkdir -p \"$HOME/.local/bin\" && cat > {REMOTE_HELPER_NEW} && \
         chmod 755 {REMOTE_HELPER_NEW} && mv {REMOTE_HELPER_NEW} {REMOTE_HELPER}"
    );
    let mut command = ssh_command(ssh);
    if std::env::var_os("NEXUS_DEBUG_TUNNEL").is_some() {
        command.arg("-v");
    }
    command
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("RequestTTY=no")
        .arg("-o")
        .arg("ConnectTimeout=10")
        .arg("-o")
        .arg("ServerAliveInterval=5")
        .arg("-o")
        .arg("ServerAliveCountMax=2")
        .arg(&ssh.destination)
        .arg(script);
    let output = capture_command(&mut command, Stdio::from(file), Duration::from_secs(120))
        .map_err(|error| RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: error.to_string(),
        })?;
    if !output.status.success() {
        return Err(RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: format!(
                "upload failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        });
    }
    Ok(())
}

fn restart_remote_service(ssh: &SshEndpoint) -> Result<(), RemoteError> {
    let script = format!(
        "systemctl --user restart {REMOTE_HELPER_UNIT} 2>/dev/null || \
         systemctl --user start {REMOTE_HELPER_UNIT}"
    );
    let output = run_ssh(ssh, &script).map_err(|error| RemoteError::Ssh {
        target: ssh.destination.clone(),
        detail: format!(
            "{error}; the helper was replaced but its user service could not restart. Run \
             `nexus server install {endpoint}` to recreate the unit",
            endpoint = ssh.display()
        ),
    })?;
    let _ = output;
    Ok(())
}

fn remote_daemon_inspection(
    ssh: &SshEndpoint,
) -> Result<Option<crate::DaemonInspection>, RemoteError> {
    // `inspect_daemon` accepts `ssh://` and owns the tunnel, so this works for both the Unix
    // socket forward and the Windows loopback TCP forward.
    crate::inspect_daemon(&ssh.display()).map_err(|error| RemoteError::Ssh {
        target: ssh.destination.clone(),
        detail: error.to_string(),
    })
}

fn run_ssh(ssh: &SshEndpoint, script: &str) -> Result<Vec<u8>, RemoteError> {
    let mut command = ssh_command(ssh);
    command
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("RequestTTY=no")
        .arg("-o")
        .arg("ConnectTimeout=10")
        .arg("-o")
        .arg("ServerAliveInterval=5")
        .arg("-o")
        .arg("ServerAliveCountMax=2")
        .arg(&ssh.destination)
        .arg(script);
    // A background helper check must not sit on a half-open ssh session for a minute. The
    // per-command cap and server-alive probes bound the worst case; the updater also enforces a
    // per-cycle start budget so several slow hosts cannot extend one pass indefinitely.
    let output =
        capture_command(&mut command, Stdio::null(), Duration::from_secs(20)).map_err(|error| {
            RemoteError::Ssh {
                target: ssh.destination.clone(),
                detail: error.to_string(),
            }
        })?;
    if !output.status.success() {
        return Err(RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: format!(
                "remote command failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        });
    }
    Ok(output.stdout)
}

/// Start the background helper updater used by the app. It waits for startup, then checks every
/// stored host and retries every five minutes. A daemon with live panes is left alone until it
/// becomes idle; the next cycle updates it. Set `NEXUS_DISABLE_HELPER_UPDATER=1` to opt out.
pub fn spawn_remote_helper_updater() {
    if std::env::var("NEXUS_DISABLE_HELPER_UPDATER").as_deref() == Ok("1") {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("nexus-helper-updater".to_owned())
        .spawn(|| {
            // Do not compete with window creation, the first daemon attach or an ssh session.
            std::thread::sleep(Duration::from_secs(20));
            loop {
                match RemoteHostStore::open_default().and_then(|store| store.load()) {
                    Ok(hosts) => {
                        let cycle_started = Instant::now();
                        for host in hosts {
                            if cycle_started.elapsed() >= HELPER_UPDATE_CYCLE_BUDGET {
                                debug!(
                                    "remote helper update cycle budget reached; remaining hosts deferred"
                                );
                                break;
                            }
                            let Some(endpoint) = host.endpoint() else {
                                continue;
                            };
                            let started = Instant::now();
                            let outcome =
                                update_remote_helper(endpoint, HelperUpdatePolicy::IdleOnly);
                            let duration_ms =
                                u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                            match outcome {
                                Ok(update) if update.updated => info!(
                                    host = %host.label,
                                    endpoint = %endpoint,
                                    duration_ms,
                                    protocol = ?update.protocol,
                                    "updated the remote Nexus helper"
                                ),
                                Ok(update) if update.deferred => debug!(
                                    host = %host.label,
                                    endpoint = %endpoint,
                                    duration_ms,
                                    detail = %update.detail,
                                    "remote helper update deferred"
                                ),
                                Ok(update) => debug!(
                                    host = %host.label,
                                    endpoint = %endpoint,
                                    duration_ms,
                                    up_to_date = update.up_to_date,
                                    "remote helper check finished"
                                ),
                                Err(error) => warn!(
                                    host = %host.label,
                                    endpoint = %endpoint,
                                    duration_ms,
                                    %error,
                                    "remote helper update failed; the existing helper is untouched"
                                ),
                            }
                        }
                    }
                    Err(error) => {
                        debug!(%error, "remote helper updater cannot read the host inventory");
                    }
                }
                std::thread::sleep(Duration::from_secs(300));
            }
        });
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_detection_accepts_absolute_windows_and_unix_paths() {
        assert!(looks_like_endpoint("/tmp/nexus/d.sock"));
        #[cfg(windows)]
        {
            assert!(looks_like_endpoint(
                r"C:\Users\example\AppData\Local\Temp\nexus\d.sock"
            ));
            assert!(looks_like_endpoint(r"\\server\share\nexus\d.sock"));
        }
        assert!(!looks_like_endpoint("production"));
        // A bare `user@host` is accepted by the add dialog and by `--server`.
        assert!(looks_like_endpoint("user@build.example"));
    }

    #[test]
    fn reconnect_policy_retries_three_times_with_a_short_backoff() {
        let policy = ReconnectPolicy::default();
        assert_eq!(policy.attempts, 3);
        assert_eq!(policy.delay_before(1), Duration::ZERO);
        assert_eq!(policy.delay_before(2), Duration::from_secs(1));
        assert_eq!(policy.delay_before(3), Duration::from_secs(3));
    }

    #[test]
    fn remote_errors_split_unreachable_from_a_missing_helper() {
        let missing: DaemonError = RemoteError::HelperMissing("root@build".to_owned()).into();
        match missing {
            DaemonError::RemoteFailure(failure) => {
                assert_eq!(failure.kind, RemoteFailureKind::DaemonMissing);
                assert_eq!(
                    failure.install_command.as_deref(),
                    Some("nexus server install root@build")
                );
            }
            other => panic!("unexpected error: {other}"),
        }
        let unreachable: DaemonError = RemoteError::Ssh {
            target: "root@build".to_owned(),
            detail: "connection refused".to_owned(),
        }
        .into();
        match unreachable {
            DaemonError::RemoteFailure(failure) => {
                assert_eq!(failure.kind, RemoteFailureKind::Unreachable);
                assert!(failure.install_command.is_none());
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn ssh_endpoint_parses_user_and_port() {
        let endpoint = SshEndpoint::parse("ssh://deploy@build.example:2222").unwrap();
        assert_eq!(endpoint.destination, "deploy@build.example");
        assert_eq!(endpoint.port, Some(2222));
        assert_eq!(endpoint.display(), "ssh://deploy@build.example:2222");
    }

    #[test]
    fn ssh_endpoint_accepts_bare_host_and_user_like_the_add_dialog() {
        assert_eq!(
            SshEndpoint::parse("build.example").unwrap().destination,
            "build.example"
        );
        assert_eq!(
            SshEndpoint::parse("me@build.example").unwrap().destination,
            "me@build.example"
        );
        assert!(matches!(
            SshEndpoint::parse("https://build.example"),
            Err(RemoteError::UnsupportedTransport(_))
        ));
    }

    #[test]
    fn linux_helper_candidates_cover_portable_and_app_bundles() {
        let portable = Path::new("/opt/Nexus Terminal/nexus");
        let candidates = linux_helper_candidates(portable, "x86_64");
        assert_eq!(
            candidates[0],
            Path::new("/opt/Nexus Terminal/Resources/linux/x86_64/nexus-daemon")
        );
        assert_eq!(
            candidates[1],
            Path::new("/opt/Resources/linux/x86_64/nexus-daemon")
        );
        assert_eq!(candidates[2], Path::new("/opt/Nexus Terminal/nexus-daemon"));

        let app = Path::new("/Applications/Nexus Terminal.app/Contents/MacOS/nexus");
        let candidates = linux_helper_candidates(app, "aarch64");
        assert_eq!(
            candidates[0],
            Path::new(
                "/Applications/Nexus Terminal.app/Contents/MacOS/Resources/linux/aarch64/nexus-daemon"
            )
        );
        assert_eq!(
            candidates[1],
            Path::new(
                "/Applications/Nexus Terminal.app/Contents/Resources/linux/aarch64/nexus-daemon"
            )
        );
    }

    #[test]
    fn an_unknown_architecture_has_no_helper_binary() {
        assert!(matches!(
            find_remote_helper("mips"),
            Err(RemoteError::HelperForArch(_))
        ));
    }

    #[test]
    fn local_forward_target_matches_the_host_transport() {
        let (address, is_tcp) = local_forward_target("ssh://me@build").unwrap();
        #[cfg(windows)]
        {
            assert!(
                is_tcp,
                "Windows OpenSSH must forward to a loopback TCP port"
            );
            assert!(address.starts_with("127.0.0.1:"));
        }
        #[cfg(not(windows))]
        {
            assert!(!is_tcp, "Unix hosts keep the private Unix-socket forward");
            assert!(address.ends_with("d.sock"));
        }
    }

    #[test]
    fn proxy_jump_destination_uses_ssh_syntax() {
        assert_eq!(
            proxy_jump_destination(&SshEndpoint::parse("ssh://me@build").unwrap()),
            "me@build"
        );
        assert_eq!(
            proxy_jump_destination(&SshEndpoint::parse("ssh://me@build:2222").unwrap()),
            "me@build:2222"
        );
    }

    #[test]
    fn host_store_round_trips_and_resolves_labels() {
        let directory = tempfile::tempdir().unwrap();
        let store = RemoteHostStore::at(directory.path().join("hosts.json"));
        let host = store
            .add("studio", vec!["ssh://me@studio".to_owned()])
            .unwrap();
        assert_eq!(store.find("STUDIO").unwrap().id, host.id);
        assert_eq!(store.resolve("studio").as_deref(), Some("ssh://me@studio"));
        assert_eq!(store.resolve("ssh://other").as_deref(), Some("ssh://other"));
        assert!(store.add("Studio", vec!["ssh://x".to_owned()]).is_err());
        assert_eq!(store.remove("studio").unwrap().unwrap().id, host.id);
        assert!(store.load().unwrap().is_empty());
    }
}
