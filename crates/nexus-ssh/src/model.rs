use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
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
            favorite: false,
            auth_mode: AuthMode::Auto,
            identity_file: None,
            keychain_ref: None,
            proxy_jump: None,
            initial_remote_path: None,
            remote_shell: None,
            remote_mode: RemoteMode::Classic,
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

    #[must_use]
    pub fn join(&self, child: &str) -> Result<Self, String> {
        if child.is_empty() || child == "." || child == ".." || child.contains('/') {
            return Err("remote child name is not a single safe path component".to_owned());
        }
        let mut joined = self.0.clone();
        if !joined.ends_with('/') {
            joined.push('/');
        }
        joined.push_str(child);
        Ok(Self(joined))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteFileKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteMetadata {
    pub path: RemotePath,
    pub kind: RemoteFileKind,
    pub size: u64,
    pub permissions: u32,
    pub modified_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub path: RemotePath,
    pub metadata: RemoteMetadata,
    pub utf8_safe: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    #[default]
    Upload,
    Download,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictStrategy {
    #[default]
    Prompt,
    Overwrite,
    Skip,
    Rename,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    #[default]
    Pending,
    Connecting,
    Transferring,
    Verifying,
    Completed,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TransferSnapshot {
    pub id: TransferId,
    pub connection_id: ConnectionId,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: RemotePath,
    pub state: TransferState,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub error_message: Option<String>,
    pub started_at: Option<OffsetDateTime>,
    pub completed_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    #[default]
    Disconnected,
    Connecting,
    Authenticating,
    Connected,
    Disconnecting,
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SshEvent {
    Connected(ConnectionId),
    Disconnected(ConnectionId),
    TransferStarted(TransferSnapshot),
    TransferProgress(TransferId, u64, u64),
    TransferCompleted(TransferId),
    TransferFailed(TransferId, String),
    HostKeyPrompt(PromptId, String, String),
    AuthPrompt(PromptId, AuthPromptKind, String),
    Error(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthPrompt {
    pub id: PromptId,
    pub kind: AuthPromptKind,
    pub prompt: String,
    pub echo: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthPromptKind {
    #[default]
    Password,
    Passphrase,
    OTP,
    Confirmation,
    KeyboardInteractive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenSshCapabilities {
    pub version: String,
    pub supports_control_master: bool,
    pub supports_sftp: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SshTerminalSpec {
    pub host_id: SshHostId,
    pub connection_id: ConnectionId,
    pub remote_cwd: Option<RemotePath>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardKind {
    #[default]
    Local,
    Remote,
    Dynamic,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForwardSpec {
    pub kind: ForwardKind,
    pub local_host: String,
    pub local_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
}

pub fn local_file_name(local_path: &Path) -> String {
    local_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "unnamed".to_owned())
}
