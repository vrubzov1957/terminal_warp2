use crate::context::Context;
use crate::error::{CliError, Result};
use nexus_client::{DaemonClient, DaemonError, DaemonInspection};
use serde_json::json;

pub fn run(context: &Context) -> Result<i32> {
    match context.connect_daemon() {
        Ok(client) => status_of_client(context, &client),
        Err(DaemonError::Incompatible { .. }) => {
            match nexus_client::inspect_daemon(&context.endpoint) {
                Ok(Some(info)) => status_of_inspection(context, &info),
                Ok(None) => Err(CliError::Unavailable(format!(
                    "no Nexus daemon is running at {}",
                    context.endpoint
                ))),
                Err(error) => Err(error.into()),
            }
        }
        // A missing daemon is normal for `status`: keep the actionable "cannot reach" hint
        // instead of surfacing the raw OS error.
        Err(error) => Err(context.connect_error(error)),
    }
}

fn status_of_client(context: &Context, client: &DaemonClient) -> Result<i32> {
    let status = client.status()?;
    if context.json {
        context.write_json(&json!({
            "pid": status.pid,
            "endpoint": status.socket,
            "protocol": status.protocol,
            "required_protocol": nexus_ipc::PROTOCOL_VERSION,
            "compatible": status.protocol == nexus_ipc::PROTOCOL_VERSION,
            "nexus_version": status.product_version,
            "started_at_unix_ms": status.started_at_unix_ms,
            "panes": status.panes,
            "alive_panes": status.alive_panes,
            "clients": status.clients,
            "idle_timeout_secs": status.idle_timeout_secs,
        }))?;
    } else {
        let text = format!(
            "endpoint: {}\npid: {}\nversion: {}\nprotocol: {} (this build: {})\npanes: {} ({} alive)\nclients: {}\nidle timeout: {}s\n",
            status.socket,
            status.pid,
            status.product_version,
            status.protocol,
            nexus_ipc::PROTOCOL_VERSION,
            status.panes,
            status.alive_panes,
            status.clients,
            status.idle_timeout_secs
        );
        context.write_text(&text)?;
    }
    Ok(0)
}

/// An older daemon is still a useful diagnostic. Reporting its real protocol is better than
/// collapsing every mismatch into "cannot connect"; the exit code stays 0 because the command
/// answered the question.
fn status_of_inspection(context: &Context, info: &DaemonInspection) -> Result<i32> {
    if context.json {
        context.write_json(&json!({
            "pid": info.pid,
            "endpoint": info.endpoint,
            "protocol": info.protocol,
            "required_protocol": info.required_protocol,
            "compatible": info.is_compatible(),
            "outdated": info.is_outdated(),
            "newer": info.is_newer(),
            "nexus_version": info.product_version,
            "panes": info.panes,
            "alive_panes": info.alive_panes,
            "clients": info.clients,
            "idle_timeout_secs": info.idle_timeout_secs,
        }))?;
    } else {
        context.write_text(&format!(
            "endpoint: {}\npid: {}\nversion: {}\nprotocol: {} (this build: {})\npanes: {} ({} alive)\nclients: {}\nidle timeout: {}s\n{}",
            info.endpoint,
            info.pid,
            info.product_version,
            info.protocol,
            info.required_protocol,
            info.panes,
            info.alive_panes,
            info.clients,
            info.idle_timeout_secs,
            if info.is_outdated() {
                "status: outdated; `nexus server restart` replaces it (this ends its panes)\n"
            } else if info.is_newer() {
                "status: newer than this build; update Nexus Terminal\n"
            } else {
                "status: compatible\n"
            }
        ))?;
    }
    Ok(0)
}
