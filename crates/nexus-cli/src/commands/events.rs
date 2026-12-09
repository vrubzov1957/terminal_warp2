use crate::context::Context;
use crate::error::{CliError, Result};
use crate::target::{Catalog, Selection, short_id};
use nexus_ipc::{PaneEvent, ServerEvent};
use serde_json::{Value, json};

pub fn run(context: &Context, session: Option<&str>, frames: bool) -> Result<i32> {
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let (pane_keys, all) = match session {
        Some(session) => {
            let panes = catalog.resolve_panes(&Selection {
                session: Some(session.to_owned()),
                ..Selection::default()
            })?;
            if panes.is_empty() {
                return Err(CliError::Target(format!(
                    "session {session:?} has no live panes"
                )));
            }
            (
                panes
                    .into_iter()
                    .map(|pane| pane.pane_key)
                    .collect::<Vec<_>>(),
                false,
            )
        }
        None => (Vec::new(), true),
    };
    let events = client.take_events().ok_or_else(|| {
        CliError::Command("this connection already has an event stream".to_owned())
    })?;
    client.subscribe(pane_keys, all, frames)?;

    while let Ok(event) = events.recv() {
        let shutting_down = matches!(event, ServerEvent::ServerShuttingDown { .. });
        if context.json {
            context.write_ndjson(&event_json(&event))?;
        } else {
            context.write_text(&format!("{}\n", human_event(&event)))?;
        }
        if shutting_down {
            return Ok(0);
        }
    }
    Err(CliError::Unavailable(
        "the daemon closed the event stream".to_owned(),
    ))
}

fn event_json(event: &ServerEvent) -> Value {
    match event {
        ServerEvent::PaneFrame {
            pane_key,
            revision,
            viewport,
            active_block,
            stats,
        } => json!({
            "type": "pane_frame",
            "pane_key": pane_key,
            "revision": revision,
            "viewport_lines": viewport.as_ref().map_or(0, |frame| frame.lines.len()),
            "active_block_lines": active_block.as_ref().map_or(0, |frame| frame.lines.len()),
            "columns": stats.columns,
            "rows": stats.rows,
        }),
        ServerEvent::PaneSnapshot { pane_key, snapshot } => json!({
            "type": "pane_snapshot",
            "pane_key": pane_key,
            "generation": snapshot.generation,
            "blocks": snapshot.blocks.len(),
            "status": format!("{:?}", snapshot.status),
        }),
        ServerEvent::PaneEvent { pane_key, event } => {
            let (kind, exit_code, message) = match event {
                PaneEvent::ChildExited(code) => ("child_exited", *code, None),
                PaneEvent::ReaderClosed => ("reader_closed", None, None),
                PaneEvent::Warning(message) => ("warning", None, Some(message)),
                PaneEvent::Fatal(message) => ("fatal", None, Some(message)),
                PaneEvent::PaneCrashed(message) => ("pane_crashed", None, Some(message)),
            };
            json!({
                "type": "pane_event",
                "pane_key": pane_key,
                "event": kind,
                "exit_code": exit_code,
                "message": message,
            })
        }
        ServerEvent::PaneClosed {
            pane_key,
            exit_code,
        } => json!({
            "type": "pane_closed",
            "pane_key": pane_key,
            "exit_code": exit_code,
        }),
        ServerEvent::PaneAttached {
            pane_key,
            client_id,
        } => json!({
            "type": "pane_attached",
            "pane_key": pane_key,
            "client_id": client_id,
        }),
        ServerEvent::PaneDetached {
            pane_key,
            client_id,
        } => json!({
            "type": "pane_detached",
            "pane_key": pane_key,
            "client_id": client_id,
        }),
        ServerEvent::LayoutChanged { revision } => json!({
            "type": "layout_changed",
            "revision": revision,
        }),
        ServerEvent::ServerShuttingDown { reason } => json!({
            "type": "server_shutting_down",
            "reason": reason,
        }),
    }
}

fn human_event(event: &ServerEvent) -> String {
    match event {
        ServerEvent::PaneFrame {
            pane_key,
            revision,
            stats,
            ..
        } => format!(
            "frame    {} rev={revision} {}x{}",
            short_id(pane_key),
            stats.columns,
            stats.rows
        ),
        ServerEvent::PaneSnapshot { pane_key, snapshot } => format!(
            "snapshot {} generation={} blocks={}",
            short_id(pane_key),
            snapshot.generation,
            snapshot.blocks.len()
        ),
        ServerEvent::PaneEvent { pane_key, event } => match event {
            PaneEvent::ChildExited(code) => {
                format!(
                    "exit     {} code={}",
                    short_id(pane_key),
                    code.map_or_else(|| "-".to_owned(), |code| code.to_string())
                )
            }
            PaneEvent::ReaderClosed => format!("closed   {} reader", short_id(pane_key)),
            PaneEvent::Warning(message) => {
                format!("warning  {} {message}", short_id(pane_key))
            }
            PaneEvent::Fatal(message) => format!("fatal    {} {message}", short_id(pane_key)),
            PaneEvent::PaneCrashed(message) => {
                format!("crashed  {} {message}", short_id(pane_key))
            }
        },
        ServerEvent::PaneClosed {
            pane_key,
            exit_code,
        } => format!(
            "pane     {} closed code={}",
            short_id(pane_key),
            exit_code.map_or_else(|| "-".to_owned(), |code| code.to_string())
        ),
        ServerEvent::PaneAttached {
            pane_key,
            client_id,
        } => format!("attached {} client={client_id}", short_id(pane_key)),
        ServerEvent::PaneDetached {
            pane_key,
            client_id,
        } => format!("detached {} client={client_id}", short_id(pane_key)),
        ServerEvent::LayoutChanged { revision } => format!("layout   revision={revision}"),
        ServerEvent::ServerShuttingDown { reason } => format!("server shutting down: {reason}"),
    }
}
