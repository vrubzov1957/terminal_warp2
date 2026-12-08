use crate::context::{Context, write_table};
use crate::error::Result;
use crate::target::{Catalog, short_id};
use serde_json::json;

pub fn run(context: &Context, panes: bool) -> Result<i32> {
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    if panes {
        if context.json {
            let values: Vec<_> = catalog
                .panes
                .iter()
                .map(|pane| {
                    json!({
                        "pane_key": pane.pane_key,
                        "label": pane_label(pane),
                        "session_id": pane.meta.workspace_session_id,
                        "tab_id": pane.meta.tab_id,
                        "process_session_id": pane.process_session_id.to_string(),
                        "process_pane_id": pane.process_pane_id.to_string(),
                        "cwd": pane.cwd,
                        "title": pane.title,
                        "alive": pane.alive,
                        "attached_clients": pane.attached_clients,
                        "dimensions": {
                            "cols": pane.dimensions.cols,
                            "rows": pane.dimensions.rows,
                        },
                    })
                })
                .collect();
            context.write_json(&json!({ "panes": values }))?;
        } else {
            let mut rows = vec![vec![
                "LABEL".to_owned(),
                "PANE".to_owned(),
                "TAB".to_owned(),
                "SESSION".to_owned(),
                "ALIVE".to_owned(),
            ]];
            for pane in &catalog.panes {
                rows.push(vec![
                    pane_label(pane).to_owned(),
                    short_id(&pane.pane_key).to_owned(),
                    short_id(&pane.meta.tab_id).to_owned(),
                    short_id(&pane.meta.workspace_session_id).to_owned(),
                    pane.alive.to_string(),
                ]);
            }
            write_table(&rows);
        }
    } else if context.json {
        let values: Vec<_> = catalog
            .sessions
            .iter()
            .map(|session| {
                json!({
                    "session_id": session.workspace_session_id,
                    "label": session.label,
                    "panes": session.panes,
                    "alive_panes": session.alive_panes,
                })
            })
            .collect();
        context.write_json(&json!({ "sessions": values }))?;
    } else {
        let mut rows = vec![vec![
            "LABEL".to_owned(),
            "ID".to_owned(),
            "PANES".to_owned(),
            "ALIVE".to_owned(),
        ]];
        for session in &catalog.sessions {
            rows.push(vec![
                session.label.clone(),
                short_id(&session.workspace_session_id).to_owned(),
                session.panes.to_string(),
                session.alive_panes.to_string(),
            ]);
        }
        write_table(&rows);
    }
    Ok(0)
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
