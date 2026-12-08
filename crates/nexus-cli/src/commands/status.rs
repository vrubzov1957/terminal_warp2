use crate::context::Context;
use crate::error::Result;
use serde_json::json;

pub fn run(context: &Context) -> Result<i32> {
    let client = context.connect()?;
    let status = client.status()?;
    if context.json {
        context.write_json(&json!({
            "pid": status.pid,
            "endpoint": status.socket,
            "protocol": status.protocol,
            "nexus_version": status.product_version,
            "started_at_unix_ms": status.started_at_unix_ms,
            "panes": status.panes,
            "alive_panes": status.alive_panes,
            "clients": status.clients,
            "idle_timeout_secs": status.idle_timeout_secs,
        }))?;
    } else {
        let text = format!(
            "endpoint: {}\npid: {}\nversion: {}\nprotocol: {}\npanes: {} ({} alive)\nclients: {}\nidle timeout: {}s\n",
            status.socket,
            status.pid,
            status.product_version,
            status.protocol,
            status.panes,
            status.alive_panes,
            status.clients,
            status.idle_timeout_secs
        );
        context.write_text(&text)?;
    }
    Ok(0)
}
