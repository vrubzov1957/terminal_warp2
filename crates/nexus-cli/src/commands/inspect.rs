use crate::context::Context;
use crate::error::{CliError, Result};
use crate::target::{Catalog, Positional, Selection};
use serde_json::json;
use std::env;
use std::fmt::Write as _;

pub fn run(context: &Context, target: Option<&str>, selection: &Selection) -> Result<i32> {
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let resolved = if let Some(target) = target {
        catalog.resolve_positional(target)?
    } else if selection.session.is_some() || selection.tab.is_some() || selection.pane.is_some() {
        let panes = catalog.resolve_panes(selection)?;
        if panes.len() == 1 {
            Positional::Pane(panes[0].clone())
        } else if let Some(session_name) = selection.session.as_deref() {
            let session = catalog
                .sessions
                .iter()
                .find(|session| {
                    session.workspace_session_id == panes[0].meta.workspace_session_id
                        || session.workspace_session_id == panes[0].meta.tab_id
                        || session.label.eq_ignore_ascii_case(session_name)
                        || session.workspace_session_id.ends_with(session_name)
                })
                .cloned();
            match session {
                Some(session) => Positional::Session { session, panes },
                None => {
                    return Err(CliError::Target(
                        "the selected panes do not share one session".to_owned(),
                    ));
                }
            }
        } else {
            return Err(CliError::Target(format!(
                "the selected target contains {} panes; narrow it with --pane",
                panes.len()
            )));
        }
    } else if let Some(key) = env::var("NEXUS_PANE_KEY")
        .ok()
        .filter(|value| !value.is_empty())
    {
        catalog.resolve_positional(&key)?
    } else {
        return Err(CliError::Target(
            "inspect needs a session or pane id/label".to_owned(),
        ));
    };

    match resolved {
        Positional::Pane(pane) => {
            if context.json {
                context.write_json(&pane_json(&pane))?;
            } else {
                context.write_text(&format!(
                    "pane: {}\nlabel: {}\nsession: {}\ntab: {}\nprocess session: {}\nprocess pane: {}\ncwd: {}\ntitle: {}\nagent: {}\nalive: {}\nattached clients: {}\nsize: {}x{}\nkind: {:?}\nshell: {:?}/{:?}\n",
                    pane.pane_key,
                    pane_label(&pane),
                    pane.meta.workspace_session_id,
                    pane.meta.tab_id,
                    pane.process_session_id,
                    pane.process_pane_id,
                    pane.cwd.as_deref().map_or_else(|| "-".to_owned(), |path| path.display().to_string()),
                    pane.title.as_deref().unwrap_or("-"),
                    pane.agent_status
                        .as_ref()
                        .map_or_else(|| "-".to_owned(), |status| format!("{} ({})", status.state.as_str(), status.app.as_deref().unwrap_or("agent"))),
                    pane.alive,
                    pane.attached_clients,
                    pane.dimensions.cols,
                    pane.dimensions.rows,
                    pane.pane_kind,
                    pane.shell_family,
                    pane.shell_runtime,
                ))?;
            }
        }
        Positional::Session { session, panes } => {
            if context.json {
                context.write_json(&json!({
                    "type": "session",
                    "session_id": session.workspace_session_id,
                    "label": session.label,
                    "panes": panes.iter().map(pane_json).collect::<Vec<_>>(),
                }))?;
            } else {
                let mut text = format!(
                    "session: {}\nlabel: {}\npanes: {}\n",
                    session.workspace_session_id,
                    session.label,
                    panes.len()
                );
                for pane in &panes {
                    let _ = writeln!(
                        text,
                        "  {} {} ({}x{})",
                        pane.pane_key,
                        pane_label(pane),
                        pane.dimensions.cols,
                        pane.dimensions.rows
                    );
                }
                context.write_text(&text)?;
            }
        }
    }
    Ok(0)
}

fn pane_json(pane: &nexus_ipc::PaneInfo) -> serde_json::Value {
    json!({
        "type": "pane",
        "pane_key": pane.pane_key,
        "label": pane_label(pane),
        "session_id": pane.meta.workspace_session_id,
        "session_label": pane.meta.workspace_session_label,
        "tab_id": pane.meta.tab_id,
        "tab_label": pane.meta.tab_label,
        "process_session_id": pane.process_session_id.to_string(),
        "process_pane_id": pane.process_pane_id.to_string(),
        "cwd": pane.cwd,
        "title": pane.title,
        "agent_status": pane.agent_status,
        "alive": pane.alive,
        "attached_clients": pane.attached_clients,
        "dimensions": {
            "cols": pane.dimensions.cols,
            "rows": pane.dimensions.rows,
            "pixel_width": pane.dimensions.pixel_width,
            "pixel_height": pane.dimensions.pixel_height,
        },
        "kind": format!("{:?}", pane.pane_kind),
        "shell_family": format!("{:?}", pane.shell_family),
        "shell_runtime": format!("{:?}", pane.shell_runtime),
    })
}

fn pane_label(pane: &nexus_ipc::PaneInfo) -> &str {
    if !pane.meta.pane_label.trim().is_empty() {
        &pane.meta.pane_label
    } else if let Some(title) = pane.title.as_deref()
        && !title.trim().is_empty()
    {
        title
    } else {
        "shell"
    }
}
