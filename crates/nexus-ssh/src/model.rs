use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};
use time::OffsetDateTime;
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(SshHostId);
id_type!(ConnectionId);
id_type!(PromptId);
id_type!(TransferId);
id_type!(ForwardId);
id_type!(RemoteEditId);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    #[default]
    Auto,
    Agent,
    IdentityFile,
    HardwareKey,
    Password,
    KeyboardInteractive,
    SshConfig,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostKeyPolicy {
    #[default]
    Ask,
    AcceptNew,
    Strict,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteMode {
    #[default]
    Classic,
    Enhanced,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SshHostPlatform {
    #[default]
    Auto,
    Linux,
    Ubuntu,
    Debian,
    Fedora,
    Rhel,
    Centos,
    Alpine,
    Arch,
    Macos,
    Windows,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SshHost {
    pub id: SshHostId,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub ssh_config_alias: Option<String>,
    pub folder: Option<String>,
    pub tags: Vec<String>,
    #[serde(default)]
    pub platform: SshHostPlatform,
    pub favorite: bool,
    pub auth_mode: AuthMode,
    pub identity_file: Option<PathBuf>,
    pub keychain_ref: Option<String>,
    pub proxy_jump: Option<String>,
    pub initial_remote_path: Option<RemotePath>,
    pub remote_shell: Option<String>,
    pub remote_mode: RemoteMode,
    pub host_key_policy: HostKeyPolicy,
    pub color: Option<String>,
    pub last_connected_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl SshHost {
    #[must_use]
    pub fn target(&self) -> String {
        if let Some(alias) = &self.ssh_config_alias {
            return alias.clone();
        }
        if self.username.is_empty() {
            self.hostname.clone()
        } else {
            format!("{}@{}", self.username, self.hostname)
        }
    }

    #[must_use]
    pub fn display_address(&self) -> String {
        if let Some(alias) = &self.ssh_config_alias {
            return alias.clone();
        }
        self.connection_address()
    }

    /// The host's real `user@host:port` endpoint, independent of any SSH config alias.
    ///
    /// `display_address` prefers the alias because that is what belongs in the UI, but that alias
    /// then hides the actual endpoint from anything that searches a host by address — a user who
    /// types the machine they know finds nothing. Both forms must stay searchable, so the endpoint
    /// is exposed separately instead of only through the display preference.
    #[must_use]
    pub fn connection_address(&self) -> String {
        format!("{}@{}:{}", self.username, self.hostname, self.port)
    }
}

#[derive(Clone, Debug)]
pub struct SshHostDraft {
    pub id: Option<SshHostId>,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub ssh_config_alias: Option<String>,
    pub folder: Option<String>,
    pub tags: Vec<String>,
    pub platform: SshHostPlatform,
    pub favorite: bool,
    pub auth_mode: AuthMode,
    pub identity_file: Option<PathBuf>,
    pub keychain_ref: Option<String>,
    pub proxy_jump: Option<String>,
    pub initial_remote_path: Option<RemotePath>,
    pub remote_shell: Option<String>,
    pub remote_mode: RemoteMode,
    pub host_key_policy: HostKeyPolicy,
    pub color: Option<String>,
}

impl Default for SshHostDraft {
    fn default() -> Self {
        Self {
            id: None,
            label: String::new(),
            hostname: String::new(),
            port: 22,
            username: std::env::var("USER").unwrap_or_default(),
            ssh_config_alias: None,
            folder: None,
            tags: Vec::new(),
            platform: SshHostPlatform::Auto,
            favorite: false,
            auth_mode: AuthMode::Auto,
            identity_file: None,
            keychain_ref: None,
            proxy_jump: None,
            initial_remote_path: None,
            remote_shell: None,
            // Default new drafts to Enhanced Bash blocks; non-Bash/Windows/unreachable hosts
            // fall back to a Classic shell automatically in `terminal_spec_for`.
            remote_mode: RemoteMode::Enhanced,
            host_key_policy: HostKeyPolicy::Ask,
            color: None,
        }
    }
}

impl SshHostDraft {
    pub fn validate(&self) -> Result<(), String> {
        if self.ssh_config_alias.as_deref().is_none_or(str::is_empty)
            && self.hostname.trim().is_empty()
        {
            return Err("hostname or ssh-config alias is required".to_owned());
        }
        if self.port == 0 {
            return Err("SSH port must be between 1 and 65535".to_owned());
        }
        if self.label.trim().is_empty() {
            return Err("display label is required".to_owned());
        }
        if self
            .proxy_jump
            .as_deref()
            .is_some_and(|value| value.bytes().any(|byte| byte.is_ascii_control()))
        {
            return Err("ProxyJump contains control characters".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RemotePath(String);

impl RemotePath {
    pub fn new(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if value.is_empty() {
            return Err("remote path cannot be empty".to_owned());
        }
        if value.as_bytes().contains(&0) || value.contains('\n') || value.contains('\r') {
            return Err("remote path contains unsupported control characters".to_owned());
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn home() -> Self {
        Self(".".to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join(&self, child: &str) -> Result<Self, String> {
        if child.is_empty() || child == "." || child == ".." || child.contains('/') {
            return Err("remote child name is not a single safe path component".to_owned());
        }
        let base = self.0.trim_end_matches('/');
        Self::new(format!("{base}/{child}"))
    }

    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let trimmed = self.0.trim_end_matches('/');
        let index = trimmed.rfind('/')?;
        let parent = if index == 0 { "/" } else { &trimmed[..index] };
        Self::new(parent.to_owned()).ok()
    }
}

impl fmt::Display for RemotePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    #[default]
    Offline,
    Resolving,
    TrustRequired,
    Authenticating,
    Connected,
    Degraded,
    Reconnecting,
    Failed,
    Closing,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ConnectionKey {
    pub host_id: SshHostId,
    pub target: String,
    pub port: u16,
    pub identity_file: Option<PathBuf>,
    pub proxy_jump: Option<String>,
    pub host_key_policy: HostKeyPolicy,
}

#[derive(Clone, Debug)]
pub struct OpenSshCapabilities {
    pub executable: PathBuf,
    pub version: String,
    pub control_master: bool,
    pub control_persist: bool,
    pub sftp_subsystem: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthPromptKind {
    Password,
    Passphrase,
    OneTimeCode,
    HostKeyConfirmation,
    SecurityKeyTouch,
    Other,
}

impl AuthPromptKind {
    #[must_use]
    pub const fn is_secret(self) -> bool {
        matches!(self, Self::Password | Self::Passphrase | Self::OneTimeCode)
    }
}

#[derive(Clone, Debug)]
pub struct AuthPrompt {
    pub id: PromptId,
    pub host_id: SshHostId,
    /// Connection that raised the prompt, so the UI can name the owning pane.
    pub connection_id: Option<ConnectionId>,
    pub kind: AuthPromptKind,
    pub message: String,
    pub deadline: std::time::Instant,
}

#[derive(Clone, Debug)]
pub struct SshTerminalSpec {
    pub host: SshHost,
    pub connection_id: ConnectionId,
    pub executable: PathBuf,
    pub args: Vec<std::ffi::OsString>,
    pub environment: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    pub cwd: PathBuf,
    /// Connection-level server Banner captured while establishing the OpenSSH
    /// `ControlMaster`. Multiplexed terminal channels do not receive it again.
    pub startup_output: Vec<u8>,
    pub enhanced_requested: bool,
    /// Human-readable local diagnostic for the enhanced/fallback decision.
    pub integration_detail: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RemoteFileKind {
    File,
    Directory,
    Symlink,
    #[default]
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteMetadata {
    pub size: Option<u64>,
    pub permissions: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub accessed_at: Option<u32>,
    pub modified_at: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct RemoteEntry {
    pub name: String,
    pub path: RemotePath,
    pub kind: RemoteFileKind,
    pub metadata: RemoteMetadata,
    /// False when the server returned a filename that cannot be represented
    /// losslessly by the UTF-8-only MVP path model. Such rows remain visible
    /// but destructive/download actions are disabled.
    pub operable: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransferDirection {
    #[default]
    Upload,
    Download,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransferState {
    #[default]
    Queued,
    Connecting,
    Running,
    Finalizing,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ConflictStrategy {
    #[default]
    Ask,
    Overwrite,
    Skip,
    Rename,
    Resume,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RemoteEditState {
    #[default]
    Preparing,
    Downloading,
    Ready,
    Watching,
    Uploading,
    Saved,
    Conflict,
    Failed,
    Closed,
}

#[derive(Clone, Debug)]
pub struct RemoteEditSnapshot {
    pub id: RemoteEditId,
    pub host_id: SshHostId,
    pub remote_path: RemotePath,
    pub local_path: Option<PathBuf>,
    pub state: RemoteEditState,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TransferSnapshot {
    pub id: TransferId,
    pub host_id: SshHostId,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: RemotePath,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub bytes_per_second: f64,
    pub eta: Option<Duration>,
    pub attempts: u32,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForwardKind {
    Local,
    Remote,
    Dynamic,
}

#[derive(Clone, Debug)]
pub struct ForwardSpec {
    pub id: ForwardId,
    pub host_id: SshHostId,
    pub kind: ForwardKind,
    pub bind_address: String,
    pub bind_port: u16,
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
}

impl ForwardSpec {
    #[must_use]
    pub fn exposes_publicly(&self) -> bool {
        !matches!(
            self.bind_address.as_str(),
            "127.0.0.1" | "::1" | "localhost"
        )
    }
}

#[derive(Clone, Debug)]
pub enum SshEvent {
    HostsChanged(Vec<SshHost>),
    ConnectionStatus {
        host_id: SshHostId,
        connection_id: Option<ConnectionId>,
        status: ConnectionStatus,
        detail: Option<String>,
    },
    AuthenticationPrompt(AuthPrompt),
    AuthenticationCancelled {
        host_id: SshHostId,
    },
    RemoteDirectory {
        host_id: SshHostId,
        path: RemotePath,
        entries: Vec<RemoteEntry>,
    },
    TransferUpdated(TransferSnapshot),
    RemoteEditUpdated(RemoteEditSnapshot),
    ForwardStatus {
        id: ForwardId,
        running: bool,
        detail: Option<String>,
    },
    Warning(String),
}

// The fields are read by the Unix askpass broker; on Windows `AskpassBroker::start` is not
// implemented, so the struct is constructed but never inspected there.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Clone, Debug)]
pub struct PasswordReference {
    pub service: String,
    pub account: String,
}

impl PasswordReference {
    #[must_use]
    pub fn for_host(host: &SshHost) -> Self {
        Self {
            service: "dev.nexus.NexusTerminal.ssh".to_owned(),
            account: host.id.to_string(),
        }
    }
}

#[must_use]
pub fn local_file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "transfer".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_host_draft_defaults_to_enhanced_mode() {
        assert_eq!(SshHostDraft::default().remote_mode, RemoteMode::Enhanced);
    }
}
