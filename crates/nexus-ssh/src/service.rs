//! SSH service layer.
//!
//! Coordinates host store, connection broker, SFTP transfers, and event dispatch.

use crate::model::{ConnectionId, SshHost, TransferDirection};
use std::path::PathBuf;

pub struct SshService;

impl SshService {
    pub fn new() -> Self {
        Self
    }
}

pub struct TransferRequest {
    pub host_id: uuid::Uuid,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: String,
}

pub fn session_command(
    host: &SshHost,
    _connection_id: ConnectionId,
    _remote_command: Option<String>,
) -> nexus_session::SessionCommand {
    let mut args = vec![
        std::ffi::OsString::from("-o"),
        std::ffi::OsString::from("ControlMaster=auto"),
        std::ffi::OsString::from("-o"),
        std::ffi::OsString::from("ControlPath=~/.nexus/ssh/master-%r@%h:%p"),
        std::ffi::OsString::from("-t"),
    ];
    let target = host.target();
    args.push(std::ffi::OsString::from(&target));

    let cwd = std::path::PathBuf::from("/");
    let pane_kind = nexus_domain::PaneKind::Ssh {
        host_id: host.id.to_string(),
        connection_id: _connection_id.to_string(),
        remote_mode: nexus_domain::RemoteInteractionMode::Classic,
    };

    nexus_session::SessionCommand::external("/usr/bin/ssh", args, cwd, pane_kind)
}
