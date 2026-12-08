use crate::context::Context;
use crate::error::Result;
use serde_json::json;

pub fn start(context: &Context) -> Result<i32> {
    let client = if context.server.is_some() {
        // An explicit endpoint is never started implicitly: the caller owns that server.
        context.connect()?
    } else {
        context.connect_or_start()?
    };
    let status = client.status()?;
    if context.json {
        context.write_json(&json!({
            "started": true,
            "pid": status.pid,
            "endpoint": status.socket,
            "protocol": status.protocol,
            "nexus_version": status.product_version,
        }))?;
    } else {
        context.write_text(&format!(
            "Nexus daemon ready\nendpoint: {}\npid: {}\n",
            status.socket, status.pid
        ))?;
    }
    Ok(0)
}

pub fn stop(context: &Context) -> Result<i32> {
    let client = context.connect()?;
    let status = client.status().ok();
    client.kill_all()?;
    if context.json {
        context.write_json(&json!({
            "stopped": true,
            "endpoint": context.endpoint,
            "pid": status.as_ref().map(|status| status.pid),
        }))?;
    } else {
        context.write_text("Nexus daemon stopped; every pane it owned was terminated\n")?;
    }
    Ok(0)
}
