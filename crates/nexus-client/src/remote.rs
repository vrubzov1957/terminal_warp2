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
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tracing::debug;

/// Handshake and path discovery both go through the user's ssh process. A dead link must fail
/// with an actionable message instead of hanging a CLI or a GUI task forever.
const TUNNEL_READY_TIMEOUT: Duration = Duration::from_secs(12);
const TUNNEL_POLL: Duration = Duration::from_millis(40);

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
        || value.starts_with("unix://")
        || value.starts_with("https://")
        || value.starts_with('/')
        || value.starts_with("./")
        || value.starts_with("../")
        || value.starts_with('~')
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
    #[error("ssh to {target} failed: {detail}")]
    Ssh { target: String, detail: String },
    #[error("the SSH tunnel to {target} did not become ready within {}s", TUNNEL_READY_TIMEOUT.as_secs())]
    TunnelTimeout { target: String },
    #[error("remote endpoint I/O: {0}")]
    Io(#[from] io::Error),
}

impl From<RemoteError> for DaemonError {
    fn from(value: RemoteError) -> Self {
        DaemonError::Unavailable(value.to_string())
    }
}

/// Connect to a remote daemon over the user's system `ssh`.
///
/// A local Unix socket is forwarded to the remote daemon socket, so every frame, capture and
/// input message uses the ordinary `nexus-ipc` protocol. The returned client owns the tunnel; the
/// ssh child is killed when the client is closed or dropped.
pub fn connect_remote(endpoint: &str, client_name: &str) -> Result<DaemonClient, DaemonError> {
    let tunnel = SshTunnel::open(endpoint)?;
    let local = tunnel.local_socket.clone();
    match DaemonClient::connect_to_as_with_tunnel(&local, client_name, Some(Arc::new(tunnel))) {
        Ok(client) => Ok(client),
        Err(DaemonError::Protocol(message)) => Err(DaemonError::Unavailable(format!(
            "the SSH tunnel to {endpoint} opened, but the remote daemon did not answer: {message}. \
             Check `systemctl --user status nexus-daemon` on that host"
        ))),
        Err(error) => Err(error),
    }
}

/// Resolve an endpoint string that may be a local path, `unix://`, `ssh://` or an SSH host.
pub fn connect_endpoint(endpoint: &str, client_name: &str) -> Result<DaemonClient, DaemonError> {
    if endpoint.starts_with("https://") || endpoint.starts_with("http://") {
        return Err(DaemonError::Unavailable(
            RemoteError::UnsupportedTransport(endpoint.to_owned()).to_string(),
        ));
    }
    if endpoint.starts_with("ssh://") || looks_like_bare_ssh(endpoint) {
        return connect_remote(endpoint, client_name);
    }
    let path = endpoint.strip_prefix("unix://").unwrap_or(endpoint);
    DaemonClient::connect_to_as(path, client_name)
}

fn looks_like_bare_ssh(value: &str) -> bool {
    value.contains('@') && !value.contains('/') && !value.contains(char::is_whitespace)
}

pub(crate) struct SshTunnel {
    local_socket: String,
    remote_socket: String,
    child: Mutex<Option<Child>>,
    killed: AtomicBool,
}

impl std::fmt::Debug for SshTunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshTunnel")
            .field("local_socket", &self.local_socket)
            .field("remote_socket", &self.remote_socket)
            .finish_non_exhaustive()
    }
}

impl SshTunnel {
    fn open(endpoint: &str) -> Result<Self, RemoteError> {
        let ssh = SshEndpoint::parse(endpoint)?;
        let remote_socket = remote_daemon_endpoint(&ssh)?;
        if remote_socket.is_empty() {
            return Err(RemoteError::HelperMissing(ssh.destination.clone()));
        }
        let local_socket = local_forward_path(endpoint)?;
        // A stale socket from a crashed process would make `-L` fail when bind is attempted.
        let _ = fs::remove_file(&local_socket);
        if let Some(parent) = Path::new(&local_socket).parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            }
        }

        let mut command = ssh_command(&ssh);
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
            .arg(format!("{local_socket}:{remote_socket}"))
            .arg("--")
            .arg(&ssh.destination)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        debug!(?local_socket, ?remote_socket, destination = %ssh.destination, "starting ssh tunnel");
        let child = command.spawn().map_err(|error| RemoteError::Ssh {
            target: ssh.destination.clone(),
            detail: error.to_string(),
        })?;
        let tunnel = Self {
            local_socket: local_socket.clone(),
            remote_socket,
            child: Mutex::new(Some(child)),
            killed: AtomicBool::new(false),
        };

        let deadline = Instant::now() + TUNNEL_READY_TIMEOUT;
        while Instant::now() < deadline {
            if platform::connect(&local_socket).is_ok() {
                return Ok(tunnel);
            }
            if tunnel.child_exited() {
                let detail = tunnel.take_exit_detail();
                let _ = fs::remove_file(&local_socket);
                return Err(RemoteError::Ssh {
                    target: ssh.destination,
                    detail,
                });
            }
            std::thread::sleep(TUNNEL_POLL);
        }
        let _ = fs::remove_file(&local_socket);
        Err(RemoteError::TunnelTimeout {
            target: ssh.destination,
        })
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
        let _ = fs::remove_file(&self.local_socket);
    }
}

impl Drop for SshTunnel {
    fn drop(&mut self) {
        self.kill();
    }
}

fn ssh_command(ssh: &SshEndpoint) -> Command {
    let mut command = Command::new("ssh");
    if let Some(port) = ssh.port {
        command.arg("-p").arg(port.to_string());
    }
    command
}

/// Ask the remote helper where its daemon socket lives. This is a single short-lived ssh command
/// that never prints or stores credentials.
fn remote_daemon_endpoint(ssh: &SshEndpoint) -> Result<String, RemoteError> {
    let mut command = ssh_command(ssh);
    command
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("ConnectTimeout=10")
        .arg(&ssh.destination)
        .arg(
            "sh -lc 'if command -v nexus-daemon >/dev/null 2>&1; then exec nexus-daemon \
             --print-endpoint; elif [ -x \"$HOME/.local/bin/nexus-daemon\" ]; then exec \
             \"$HOME/.local/bin/nexus-daemon\" --print-endpoint; else echo \
             NEXUS_DAEMON_MISSING >&2; exit 127; fi'",
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command.output().map_err(|error| RemoteError::Ssh {
        target: ssh.destination.clone(),
        detail: error.to_string(),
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

/// macOS `sockaddr_un` is about 104 bytes, so the forward socket gets the same hash + `/tmp`
/// treatment as the local daemon endpoint.
fn local_forward_path(endpoint: &str) -> io::Result<String> {
    let uid = nexus_process::current_uid().unwrap_or(0);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in endpoint.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let directory = std::env::temp_dir().join(format!("nexus-r-{uid}-{hash:016x}"));
    fs::create_dir_all(&directory)?;
    Ok(directory.join("d.sock").display().to_string())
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
    fn reconnect_policy_retries_three_times_with_a_short_backoff() {
        let policy = ReconnectPolicy::default();
        assert_eq!(policy.attempts, 3);
        assert_eq!(policy.delay_before(1), Duration::ZERO);
        assert_eq!(policy.delay_before(2), Duration::from_secs(1));
        assert_eq!(policy.delay_before(3), Duration::from_secs(3));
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
