use crate::context::Context;
use crate::error::Result;
use serde_json::json;
use std::env;

pub fn run(context: &Context) -> Result<i32> {
    let env_pane = env_value("NEXUS_PANE_KEY");
    let env_session = env_value("NEXUS_SESSION_ID");
    let env_tab = env_value("NEXUS_TAB_ID");
    let env_server = env_value("NEXUS_SERVER");
    let bin_dir = env_value("NEXUS_BIN_DIR");

    let client = context.connect().ok();
    let status = client.as_ref().and_then(|client| client.status().ok());
    let pane = match (env_pane.as_deref(), client.as_ref()) {
        (Some(key), Some(client)) => client
            .list_panes()
            .ok()
            .and_then(|panes| panes.into_iter().find(|pane| pane.pane_key == key)),
        _ => None,
    };
    let version = status.as_ref().map_or_else(
        || nexus_ipc::paths::product_version().to_owned(),
        |status| status.product_version.clone(),
    );
    let protocol = status
        .as_ref()
        .map_or(nexus_ipc::PROTOCOL_VERSION, |status| status.protocol);
    // The daemon metadata is the workspace session (the grouping `ls`/`-s` use). The environment
    // value is the process session owned by the shell runtime and would otherwise shadow it.
    let process_session_id = env_session
        .clone()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            pane.as_ref()
                .map(|pane| pane.process_session_id.to_string())
        });
    let session_id = pane
        .as_ref()
        .map(|pane| pane.meta.workspace_session_id.clone())
        .filter(|value| !value.is_empty())
        .or_else(|| process_session_id.clone());
    let tab_id = env_tab
        .clone()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            pane.as_ref()
                .map(|pane| pane.meta.tab_id.clone())
                .filter(|value| !value.is_empty())
        });

    // A peer principal is identified by uid on Unix. Windows has no uid for the daemon socket;
    // report null instead of failing to compile or inventing a numeric id.
    #[cfg(unix)]
    let uid = nexus_process::current_uid();
    #[cfg(not(unix))]
    let uid = None::<u32>;

    if context.json {
        context.write_json(&json!({
            "principal": {
                "kind": "peer",
                "uid": uid,
            },
            "endpoint": context.endpoint,
            "daemon_running": status.is_some(),
            "pid": status.as_ref().map(|status| status.pid),
            "nexus_version": version,
            "protocol": protocol,
            "pane_key": env_pane,
            "session_id": session_id,
            "process_session_id": process_session_id,
            "tab_id": tab_id,
            "server": env_server,
            "bin_dir": bin_dir,
        }))?;
    } else {
        let text = format!(
            "endpoint: {}\ndaemon: {}\nversion: {}\npane: {}\nsession: {}\nprocess session: {}\ntab: {}\nserver: {}\nbin dir: {}\n",
            context.endpoint,
            if status.is_some() {
                "running"
            } else {
                "not running"
            },
            version,
            env_pane.as_deref().unwrap_or("-"),
            session_id.as_deref().unwrap_or("-"),
            process_session_id.as_deref().unwrap_or("-"),
            tab_id.as_deref().unwrap_or("-"),
            env_server.as_deref().unwrap_or("-"),
            bin_dir.as_deref().unwrap_or("-"),
        );
        context.write_text(&text)?;
    }
    Ok(0)
}

fn env_value(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}
