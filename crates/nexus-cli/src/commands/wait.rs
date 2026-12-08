use crate::context::Context;
use crate::error::{CliError, Result};
use crate::target::{Catalog, Positional, Selection};
use serde_json::json;
use std::time::Duration;

pub fn run(
    context: &Context,
    target: Option<&str>,
    timeout: Option<Duration>,
    selection: &Selection,
) -> Result<i32> {
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let pane = match target {
        Some(target) => match catalog.resolve_positional(target)? {
            Positional::Pane(pane) => pane,
            Positional::Session { session, panes } => match panes.as_slice() {
                [pane] => pane.clone(),
                _ => {
                    return Err(CliError::Target(format!(
                        "session {} contains {} panes; wait needs one pane",
                        session.workspace_session_id,
                        panes.len()
                    )));
                }
            },
        },
        None => catalog.resolve_one(selection)?,
    };

    let outcome = client.wait_pane(&pane.pane_key, timeout)?;
    if context.json {
        context.write_json(&json!({
            "pane_key": pane.pane_key,
            "exit_code": outcome.exit_code,
            "timed_out": outcome.timed_out,
            "alive": outcome.alive,
        }))?;
    }
    if outcome.timed_out {
        return Err(CliError::Command(format!(
            "pane {} is still running{}",
            pane.pane_key,
            timeout.map_or_else(String::new, |timeout| format!(
                " after {}s",
                timeout.as_secs_f32()
            ))
        )));
    }
    match outcome.exit_code {
        Some(code) => Ok(code.rem_euclid(256)),
        None if !outcome.alive => Err(CliError::Command(format!(
            "pane {} ended without an exit code",
            pane.pane_key
        ))),
        None => Err(CliError::Command(format!(
            "pane {} is alive but reported no exit code",
            pane.pane_key
        ))),
    }
}
