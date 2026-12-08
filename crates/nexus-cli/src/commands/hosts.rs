//! `nexus hosts`: the label -> endpoint address book used by `--server`.

use crate::context::{Context, write_table};
use crate::error::{CliError, Result};
use nexus_client::{RemoteHostStore, check_hosts};
use serde_json::json;

fn store() -> Result<RemoteHostStore> {
    RemoteHostStore::open_default().map_err(|error| {
        CliError::Command(format!("cannot open the Nexus host inventory: {error}"))
    })
}

pub fn list(context: &Context) -> Result<i32> {
    let hosts = store()?.load().map_err(|error| {
        CliError::Command(format!("cannot read the Nexus host inventory: {error}"))
    })?;
    if context.json {
        context.write_json(&json!({
            "path": store()?.path().display().to_string(),
            "hosts": hosts.iter().map(|host| json!({
                "id": host.id,
                "label": host.label,
                "endpoints": host.endpoints,
                "created_at_ms": host.created_at_ms,
            })).collect::<Vec<_>>(),
        }))?;
    } else if hosts.is_empty() {
        context.write_text(
            "No remote hosts. Add one with:\n  nexus hosts add studio ssh://me@studio\n",
        )?;
    } else {
        let mut rows = vec![vec![
            "LABEL".to_owned(),
            "ID".to_owned(),
            "ENDPOINT".to_owned(),
        ]];
        for host in &hosts {
            rows.push(vec![
                host.label.clone(),
                host.id.clone(),
                host.endpoints.join(", "),
            ]);
        }
        write_table(&rows);
    }
    Ok(0)
}

pub fn add(context: &Context, label: &str, endpoints: &[String]) -> Result<i32> {
    if endpoints.is_empty() {
        return Err(CliError::Usage(
            "at least one endpoint is required: nexus hosts add LABEL ENDPOINT...".to_owned(),
        ));
    }
    let host = store()?
        .add(label, endpoints.to_vec())
        .map_err(|error| CliError::Command(error.to_string()))?;
    if context.json {
        context.write_json(&json!({
            "id": host.id,
            "label": host.label,
            "endpoints": host.endpoints,
        }))?;
    } else {
        context.write_text(&format!(
            "Added {} ({})\nReach it with: nexus -S {}\n",
            host.label, host.id, host.label
        ))?;
    }
    Ok(0)
}

pub fn remove(context: &Context, target: &str) -> Result<i32> {
    match store()?
        .remove(target)
        .map_err(|error| CliError::Command(error.to_string()))?
    {
        Some(host) => {
            if context.json {
                context
                    .write_json(&json!({"removed": true, "id": host.id, "label": host.label}))?;
            } else {
                context.write_text(&format!("Removed {}\n", host.label))?;
            }
            Ok(0)
        }
        None => Err(CliError::Target(format!("no host matches {target:?}"))),
    }
}

pub fn check(context: &Context) -> Result<i32> {
    let hosts = store()?.load().map_err(|error| {
        CliError::Command(format!("cannot read the Nexus host inventory: {error}"))
    })?;
    let results = check_hosts(&hosts);
    let all_reachable = results.iter().all(|result| result.reachable);
    if context.json {
        context.write_json(&json!({
            "hosts": results.iter().map(|result| json!({
                "label": result.label,
                "endpoint": result.endpoint,
                "reachable": result.reachable,
                "detail": result.detail,
            })).collect::<Vec<_>>(),
            "all_reachable": all_reachable,
        }))?;
    } else if results.is_empty() {
        context.write_text("No remote hosts to check.\n")?;
    } else {
        let mut rows = vec![vec![
            "LABEL".to_owned(),
            "STATUS".to_owned(),
            "ENDPOINT".to_owned(),
            "DETAIL".to_owned(),
        ]];
        for result in &results {
            rows.push(vec![
                result.label.clone(),
                if result.reachable {
                    "reachable".to_owned()
                } else {
                    "not reachable".to_owned()
                },
                result.endpoint.clone(),
                result.detail.clone(),
            ]);
        }
        write_table(&rows);
    }
    Ok(i32::from(!all_reachable))
}
