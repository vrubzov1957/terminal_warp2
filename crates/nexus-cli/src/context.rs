//! Connection and output context shared by every command.

use crate::error::{CliError, Result};
use nexus_client::{DaemonClient, RemoteHostStore, looks_like_endpoint};
use nexus_ipc::paths::DaemonPaths;
use serde::Serialize;
use std::{
    env,
    io::{self, IsTerminal, Write},
    time::Duration,
};

pub const CLIENT_NAME: &str = "nexus";

#[derive(Clone, Debug)]
pub struct Context {
    pub json: bool,
    pub server: Option<String>,
    pub endpoint: String,
}

impl Context {
    pub fn new(json: bool, server: Option<String>) -> Result<Self> {
        let requested = server.clone().or_else(|| {
            env::var("NEXUS_SERVER")
                .ok()
                .filter(|value| !value.is_empty())
        });
        let endpoint = match requested {
            Some(value) if looks_like_endpoint(&value) => value,
            Some(label) => RemoteHostStore::open_default()
                .ok()
                .and_then(|store| store.resolve(&label))
                .ok_or_else(|| {
                    CliError::Target(format!(
                        "no host named {label:?}; add it with `nexus hosts add {label} \
                         ssh://user@host` or pass an ssh:// endpoint"
                    ))
                })?,
            None => {
                DaemonPaths::resolve()
                    .map_err(|error| {
                        CliError::Unavailable(format!(
                            "cannot resolve the daemon endpoint: {error}"
                        ))
                    })?
                    .endpoint
            }
        };
        Ok(Self {
            json,
            server,
            endpoint,
        })
    }

    /// Attach to a running daemon. Never starts one: a missing daemon is exit 4 with an
    /// actionable message, which is what scripts and agents need.
    pub fn connect(&self) -> Result<DaemonClient> {
        self.connect_daemon()
            .map_err(|error| self.connect_error(error))
    }

    /// Turn a raw connection failure into an actionable CLI error. Lifecycle mismatches keep
    /// their own wording; a missing endpoint explains how to start (or install) the daemon.
    pub fn connect_error(&self, error: nexus_client::DaemonError) -> CliError {
        match error {
            nexus_client::DaemonError::Incompatible { .. }
            | nexus_client::DaemonError::Outdated { .. }
            | nexus_client::DaemonError::Newer { .. } => CliError::Unavailable(error.to_string()),
            error if self.endpoint.starts_with("ssh://") || self.endpoint.starts_with("tcp://") => {
                CliError::Unavailable(format!(
                    "cannot reach the remote Nexus daemon at {}: {error}. Install or update the \
                 helper with `nexus server install {}`",
                    self.endpoint, self.endpoint
                ))
            }
            error => CliError::Unavailable(format!(
                "cannot reach the Nexus daemon at {}: {error}. Start Nexus Terminal or run \
                 `nexus server start`",
                self.endpoint
            )),
        }
    }

    /// True when this command targets a daemon reached through a tunnel rather than the local
    /// socket. Layout commands use the remote daemon's own shell and home instead of the client's.
    #[must_use]
    pub fn is_remote(&self) -> bool {
        self.endpoint.starts_with("ssh://") || self.endpoint.starts_with("tcp://")
    }

    /// Stable host id for `SessionEndpoint::RemoteDaemon`; falls back to the endpoint when the
    /// host was passed directly instead of through the inventory.
    #[must_use]
    pub fn remote_host_id(&self) -> String {
        RemoteHostStore::open_default()
            .ok()
            .and_then(|store| store.find(&self.endpoint))
            .map_or_else(|| self.endpoint.clone(), |host| host.id)
    }

    /// Raw connection used by lifecycle commands that need to distinguish a protocol mismatch
    /// from a missing daemon.
    pub fn connect_daemon(&self) -> std::result::Result<DaemonClient, nexus_client::DaemonError> {
        nexus_client::connect_endpoint(&self.endpoint, CLIENT_NAME)
    }

    /// Start a local daemon when none is running. Only `nexus server start` uses this.
    pub fn connect_or_start(&self) -> Result<DaemonClient> {
        if self.server.is_some()
            || self.endpoint.starts_with("ssh://")
            || self.endpoint.starts_with("tcp://")
        {
            return self.connect();
        }
        DaemonClient::connect_or_spawn().map_err(|error| {
            CliError::Unavailable(format!("cannot start the Nexus daemon: {error}"))
        })
    }

    /// JSON in a terminal is pretty for humans; a pipe receives one compact line.
    pub fn write_json<T: Serialize>(&self, value: &T) -> Result<()> {
        let stdout = io::stdout();
        let mut lock = stdout.lock();
        let rendered = if self.json && io::stdout().is_terminal() {
            serde_json::to_string_pretty(value)
        } else {
            serde_json::to_string(value)
        }
        .map_err(|error| CliError::Command(format!("cannot encode JSON: {error}")))?;
        writeln!(lock, "{rendered}")
            .and_then(|()| lock.flush())
            .map_err(|error| CliError::Command(format!("cannot write stdout: {error}")))
    }

    /// One NDJSON record, flushed immediately so a follow process streams.
    #[allow(clippy::unused_self)] // Kept as a method so command code has one output surface.
    pub fn write_ndjson<T: Serialize>(&self, value: &T) -> Result<()> {
        let stdout = io::stdout();
        let mut lock = stdout.lock();
        let rendered = serde_json::to_string(value)
            .map_err(|error| CliError::Command(format!("cannot encode JSON: {error}")))?;
        writeln!(lock, "{rendered}")
            .and_then(|()| lock.flush())
            .map_err(|error| CliError::Command(format!("cannot write stdout: {error}")))
    }

    #[allow(clippy::unused_self)] // Kept as a method so command code has one output surface.
    pub fn write_text(&self, text: &str) -> Result<()> {
        let stdout = io::stdout();
        let mut lock = stdout.lock();
        lock.write_all(text.as_bytes())
            .and_then(|()| lock.flush())
            .map_err(|error| CliError::Command(format!("cannot write stdout: {error}")))
    }
}

/// `500ms`, `2s`, `1m`, `1h`; a bare number means seconds.
pub fn parse_duration(value: &str) -> std::result::Result<Duration, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("duration is empty".to_owned());
    }
    let (number, unit) = value
        .char_indices()
        .find(|(_, character)| !character.is_ascii_digit())
        .map_or((value, ""), |(index, _)| value.split_at(index));
    let number: u64 = number
        .parse()
        .map_err(|_| format!("invalid duration {value:?}"))?;
    let multiplier = match unit {
        "" | "s" => 1,
        "ms" => return Ok(Duration::from_millis(number)),
        "m" => 60,
        "h" => 60 * 60,
        other => return Err(format!("unknown duration unit {other:?}")),
    };
    Ok(Duration::from_secs(number.saturating_mul(multiplier)))
}

/// Render an aligned table with a two-space gutter. Terminal tables are human-only; `--json`
/// never goes through this path.
pub fn write_table(rows: &[Vec<String>]) {
    if rows.is_empty() {
        return;
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0; columns];
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    for (row_index, row) in rows.iter().enumerate() {
        for (index, cell) in row.iter().enumerate() {
            let last = index + 1 == row.len();
            if last {
                let _ = write!(lock, "{cell}");
            } else {
                let _ = write!(lock, "{cell:<width$}  ", width = widths[index]);
            }
        }
        let _ = writeln!(lock);
        if row_index == 0 {
            let underline: Vec<String> = widths.iter().map(|width| "-".repeat(*width)).collect();
            let _ = writeln!(lock, "{}", underline.join("  "));
        }
    }
    let _ = lock.flush();
}
